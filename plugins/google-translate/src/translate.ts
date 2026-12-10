// Route selection, swap rule, chunk budgeting, cooldown marker, and RAM memoization.

import type { QueryContext } from "#flash";

import {
  codePointLength,
  joinTranslatedChunks,
  splitIntoChunks,
  TRANSLATE_BUDGET_MS,
  type ChunkPart,
} from "./chunks.ts";
import { createKeyedRoute } from "./keyed.ts";
import { createKeylessRoute } from "./keyless.ts";
import { resolveLanguage, sameLanguage, type Language } from "./languages.ts";
import type { RouteOutcome, TranslateRoute, Translation } from "./route.ts";
import type { TranslateResult } from "./rows.ts";
import { FREE_CHARS_MONTH, readMonthlyUsage, recordMonthlyUsage } from "./usage.ts";

/** Fifteen-minute cooldown after the keyless endpoint refuses a request. */
export const KEYLESS_REST_MS = 15 * 60 * 1000;
const KEYLESS_REST_KEY = "keylessRefusedAt";
const MEMO_LIMIT = 256;

export interface TranslatorSettings {
  readonly targetName: string;
  readonly secondaryName: string;
  readonly apiKey: string;
  readonly paidUse: boolean;
}

export interface RawTranslatorSettings {
  readonly target?: unknown;
  readonly secondary?: unknown;
  readonly apiKey?: unknown;
  readonly paidUse?: unknown;
}

export function parseSettings(raw: RawTranslatorSettings): TranslatorSettings {
  const target = resolveLanguage(raw.target, "English");
  const secondaryRaw = typeof raw.secondary === "string" ? raw.secondary : "None";
  const secondaryName =
    secondaryRaw === "None" ? "None" : resolveLanguage(secondaryRaw, "English").name;
  const apiKey = typeof raw.apiKey === "string" ? raw.apiKey.trim() : "";
  const paidUse = Boolean(raw.paidUse);
  return {
    targetName: target.name,
    secondaryName,
    apiKey,
    paidUse,
  };
}

interface SequenceOutcome {
  readonly outcome: RouteOutcome;
  readonly charsSent: number;
}

async function runChunks(
  chunks: readonly ChunkPart[],
  from: string | "auto",
  to: string,
  route: TranslateRoute,
  ctx: Pick<QueryContext, "signal" | "log">,
  budgetMs: number,
  nowMs: () => number,
): Promise<SequenceOutcome> {
  const startedAt = nowMs();
  const translated: string[] = [];
  let detected = from;
  let pronunciation: string | undefined;
  let correction: string | undefined;
  let charsSent = 0;

  for (let i = 0; i < chunks.length; i += 1) {
    const chunk = chunks[i]!;
    const elapsed = Math.max(0, nowMs() - startedAt);
    const remaining = budgetMs - elapsed;
    if (remaining <= 0) {
      return { outcome: { kind: "timeout" }, charsSent };
    }
    const res = await route.translate(chunk.text, from, to, ctx, remaining);
    if (res.kind !== "ok") {
      return { outcome: res, charsSent };
    }
    charsSent += codePointLength(chunk.text);
    translated.push(res.translation.text);
    if (i === 0) {
      detected = res.translation.detected;
    }
    if (chunks.length === 1) {
      pronunciation = res.translation.pronunciation;
      correction = res.translation.correction;
    }
  }

  const combined: Translation = {
    text: joinTranslatedChunks(translated, chunks),
    detected,
    ...(pronunciation !== undefined ? { pronunciation } : {}),
    ...(correction !== undefined ? { correction } : {}),
  };
  return { outcome: { kind: "ok", translation: combined }, charsSent };
}

async function isKeylessResting(
  storage: Pick<QueryContext["storage"], "get" | "delete">,
  nowMs: number,
): Promise<boolean> {
  const raw = await storage.get(KEYLESS_REST_KEY);
  if (raw === undefined) {
    return false;
  }
  const timestamp = Number(raw);
  if (!Number.isFinite(timestamp) || nowMs - timestamp >= KEYLESS_REST_MS) {
    await storage.delete(KEYLESS_REST_KEY);
    return false;
  }
  return true;
}

export async function clearKeylessRestMarker(
  storage: Pick<QueryContext["storage"], "delete">,
): Promise<void> {
  await storage.delete(KEYLESS_REST_KEY);
}

export class TranslatorState {
  private readonly memo = new Map<string, TranslateResult>();
  private lastSourceText: string | undefined;
  private lastDetectedCode = "auto";
  private lastNotEditable = false;
  private settings: TranslatorSettings = {
    targetName: "English",
    secondaryName: "None",
    apiKey: "",
    paidUse: false,
  };

  getSettings(): TranslatorSettings {
    return this.settings;
  }

  setSettings(raw: RawTranslatorSettings): void {
    this.settings = parseSettings(raw);
    this.memo.clear();
  }

  clearMemo(): void {
    this.memo.clear();
  }

  getActionSnapshot(): {
    sourceText: string | undefined;
    detectedCode: string;
    notEditable: boolean;
  } {
    return {
      sourceText: this.lastSourceText,
      detectedCode: this.lastDetectedCode,
      notEditable: this.lastNotEditable,
    };
  }

  private rememberMemo(key: string, value: TranslateResult): void {
    if (this.memo.size >= MEMO_LIMIT) {
      const oldest = this.memo.keys().next().value;
      if (oldest !== undefined) {
        this.memo.delete(oldest);
      }
    }
    this.memo.set(key, value);
  }

  private mapErrorOutcome(
    outcome: Exclude<RouteOutcome, { kind: "ok" }>,
    sourceText: string,
    fromCode: string,
    toCode: string,
    freeFallbackCap: boolean,
  ): TranslateResult {
    switch (outcome.kind) {
      case "refused":
        return freeFallbackCap
          ? { kind: "freeTierStop", sourceText, fromCode, toCode }
          : { kind: "refused", sourceText, fromCode, toCode };
      case "keyRefused":
        return { kind: "keyRefused", why: outcome.why };
      case "keyLimited":
        return { kind: "keyLimited" };
      case "unavailable":
        return { kind: "unavailable", sourceText, fromCode, toCode };
      case "unreachable":
        return { kind: "unreachable" };
      case "timeout":
        return { kind: "timeout" };
    }
  }

  private buildOkResult(args: {
    sourceText: string;
    translation: Translation;
    detectedCode: string;
    targetCode: string;
    usedKey: boolean;
    usedChars: number;
    freeFallbackCap: boolean;
    ctx: Pick<QueryContext, "input">;
    fromInput: boolean;
  }): TranslateResult {
    return {
      kind: "ok",
      sourceText: args.sourceText,
      text: args.translation.text,
      detectedCode: args.detectedCode,
      targetCode: args.targetCode,
      ...(args.translation.pronunciation !== undefined
        ? { pronunciation: args.translation.pronunciation }
        : {}),
      ...(args.translation.correction !== undefined
        ? { correction: args.translation.correction }
        : {}),
      usedKey: args.usedKey,
      ...(args.usedKey ? { usedChars: args.usedChars } : {}),
      freeFallbackCap: args.freeFallbackCap,
      ...(args.fromInput && args.ctx.input !== undefined
        ? { inputSource: args.ctx.input.source }
        : {}),
      notEditable: this.lastNotEditable,
      fromInput: args.fromInput,
    };
  }

  private async executeSwap(params: {
    sourceText: string;
    detected: string;
    target: Language;
    secondary: Language | undefined;
    chunks: readonly ChunkPart[];
    totalChars: number;
    route: TranslateRoute;
    useKey: boolean;
    freeFallbackCap: boolean;
    updatedUsage: number;
    startedAt: number;
    memoKey: string;
    fromInput: boolean;
    ctx: Pick<QueryContext, "signal" | "storage" | "log" | "input">;
    nowMs: () => number;
  }): Promise<TranslateResult> {
    const {
      sourceText,
      detected,
      target,
      secondary,
      chunks,
      totalChars,
      route,
      useKey,
      freeFallbackCap,
      memoKey,
      fromInput,
      ctx,
      nowMs,
      startedAt,
    } = params;
    let updatedUsage = params.updatedUsage;

    if (secondary === undefined || sameLanguage(secondary.code, target.code)) {
      return {
        kind: "alreadyInTarget",
        sourceText,
        detectedCode: detected,
        targetName: target.name,
      };
    }

    const swapCapFallback =
      useKey && !this.settings.paidUse && updatedUsage + totalChars > FREE_CHARS_MONTH;
    const swapUseKey = useKey && !swapCapFallback;
    const swapFreeFallbackCap = freeFallbackCap || swapCapFallback;
    const swapNow = nowMs();

    if (!swapUseKey && (await isKeylessResting(ctx.storage, swapNow))) {
      return swapFreeFallbackCap
        ? { kind: "freeTierStop", sourceText, fromCode: detected, toCode: secondary.code }
        : { kind: "refused", sourceText, fromCode: detected, toCode: secondary.code };
    }

    const remaining = TRANSLATE_BUDGET_MS - Math.max(0, swapNow - startedAt);
    if (remaining <= 0) {
      return { kind: "timeout" };
    }

    const swapRoute = swapUseKey ? route : createKeylessRoute();
    const second = await runChunks(
      chunks,
      detected,
      secondary.code,
      swapRoute,
      ctx,
      Math.max(1, remaining),
      nowMs,
    );
    if (swapUseKey && second.charsSent > 0) {
      updatedUsage = await recordMonthlyUsage(ctx.storage, swapNow, second.charsSent);
    }
    if (second.outcome.kind !== "ok") {
      if (!swapUseKey && second.outcome.kind === "refused") {
        await ctx.storage.set(KEYLESS_REST_KEY, String(swapNow));
      }
      return this.mapErrorOutcome(
        second.outcome,
        sourceText,
        detected,
        secondary.code,
        swapFreeFallbackCap,
      );
    }

    const swappedResult = this.buildOkResult({
      sourceText,
      translation: second.outcome.translation,
      detectedCode: detected,
      targetCode: secondary.code,
      usedKey: swapUseKey,
      usedChars: updatedUsage,
      freeFallbackCap: swapFreeFallbackCap,
      ctx,
      fromInput,
    });
    this.rememberMemo(memoKey, swappedResult);
    return swappedResult;
  }

  async translateQuery(
    sourceText: string,
    ctx: Pick<QueryContext, "signal" | "storage" | "log" | "input">,
    fromInput: boolean,
    nowMs: () => number = Date.now,
  ): Promise<TranslateResult> {
    const target = resolveLanguage(this.settings.targetName, "English");
    const secondary: Language | undefined =
      this.settings.secondaryName === "None"
        ? undefined
        : resolveLanguage(this.settings.secondaryName, "English");

    this.lastSourceText = sourceText;
    this.lastNotEditable = Boolean(fromInput && ctx.input?.editable === false);
    this.lastDetectedCode = "auto";

    const split = splitIntoChunks(sourceText);
    if (!split.ok) {
      return { kind: "tooLong", sourceText, toCode: target.code };
    }

    const now = nowMs();
    const startedAt = now;
    const hasKey = this.settings.apiKey.length > 0;
    const currentUsage = hasKey ? await readMonthlyUsage(ctx.storage, now) : 0;
    const freeFallbackCap =
      hasKey && !this.settings.paidUse && currentUsage + split.totalChars > FREE_CHARS_MONTH;
    const useKey = hasKey && !freeFallbackCap;

    const memoKey = [
      useKey ? "keyed" : "keyless",
      target.code,
      secondary?.code ?? "",
      String(this.settings.paidUse),
      String(freeFallbackCap),
      fromInput ? ctx.input?.source ?? "input" : "typed",
      String(this.lastNotEditable),
      sourceText,
    ].join("|");
    const cached = this.memo.get(memoKey);
    if (cached !== undefined) {
      if (cached.kind === "ok") {
        this.lastDetectedCode = cached.detectedCode;
      }
      return cached;
    }

    if (!useKey && (await isKeylessResting(ctx.storage, now))) {
      return freeFallbackCap
        ? { kind: "freeTierStop", sourceText, fromCode: "auto", toCode: target.code }
        : { kind: "refused", sourceText, fromCode: "auto", toCode: target.code };
    }

    const primaryRemaining = TRANSLATE_BUDGET_MS - Math.max(0, nowMs() - startedAt);
    if (primaryRemaining <= 0) {
      return { kind: "timeout" };
    }

    const route = useKey ? createKeyedRoute(this.settings.apiKey) : createKeylessRoute();
    const first = await runChunks(
      split.chunks,
      "auto",
      target.code,
      route,
      ctx,
      Math.max(1, primaryRemaining),
      nowMs,
    );

    let updatedUsage = currentUsage;
    if (useKey && first.charsSent > 0) {
      updatedUsage = await recordMonthlyUsage(ctx.storage, now, first.charsSent);
    }

    if (first.outcome.kind !== "ok") {
      if (!useKey && first.outcome.kind === "refused") {
        await ctx.storage.set(KEYLESS_REST_KEY, String(now));
      }
      return this.mapErrorOutcome(first.outcome, sourceText, "auto", target.code, freeFallbackCap);
    }

    const detected = first.outcome.translation.detected;
    this.lastDetectedCode = detected;

    if (sameLanguage(detected, target.code)) {
      return this.executeSwap({
        sourceText,
        detected,
        target,
        secondary,
        chunks: split.chunks,
        totalChars: split.totalChars,
        route,
        useKey,
        freeFallbackCap,
        updatedUsage,
        startedAt,
        memoKey,
        fromInput,
        ctx,
        nowMs,
      });
    }

    const okResult = this.buildOkResult({
      sourceText,
      translation: first.outcome.translation,
      detectedCode: detected,
      targetCode: target.code,
      usedKey: useKey,
      usedChars: updatedUsage,
      freeFallbackCap,
      ctx,
      fromInput,
    });
    this.rememberMemo(memoKey, okResult);
    return okResult;
  }

  async translateIntoTargetCode(
    sourceText: string,
    toCode: string,
    notEditable: boolean,
    ctx: Pick<QueryContext, "signal" | "storage" | "log" | "input">,
    nowMs: () => number = Date.now,
  ): Promise<TranslateResult> {
    const split = splitIntoChunks(sourceText);
    if (!split.ok) {
      return { kind: "tooLong", sourceText, toCode };
    }
    const now = nowMs();
    const hasKey = this.settings.apiKey.length > 0;
    const currentUsage = hasKey ? await readMonthlyUsage(ctx.storage, now) : 0;
    const freeFallbackCap =
      hasKey && !this.settings.paidUse && currentUsage + split.totalChars > FREE_CHARS_MONTH;
    const useKey = hasKey && !freeFallbackCap;
    if (!useKey && (await isKeylessResting(ctx.storage, now))) {
      return freeFallbackCap
        ? { kind: "freeTierStop", sourceText, fromCode: "auto", toCode }
        : { kind: "refused", sourceText, fromCode: "auto", toCode };
    }
    const route = useKey ? createKeyedRoute(this.settings.apiKey) : createKeylessRoute();
    const res = await runChunks(
      split.chunks,
      "auto",
      toCode,
      route,
      ctx,
      TRANSLATE_BUDGET_MS,
      nowMs,
    );
    let updatedUsage = currentUsage;
    if (useKey && res.charsSent > 0) {
      updatedUsage = await recordMonthlyUsage(ctx.storage, now, res.charsSent);
    }
    if (res.outcome.kind !== "ok") {
      if (!useKey && res.outcome.kind === "refused") {
        await ctx.storage.set(KEYLESS_REST_KEY, String(now));
      }
      return this.mapErrorOutcome(res.outcome, sourceText, "auto", toCode, freeFallbackCap);
    }
    return {
      kind: "ok",
      sourceText,
      text: res.outcome.translation.text,
      detectedCode: res.outcome.translation.detected,
      targetCode: toCode,
      usedKey: useKey,
      ...(useKey ? { usedChars: updatedUsage } : {}),
      freeFallbackCap,
      notEditable,
      fromInput: Boolean(ctx.input),
    };
  }
}
