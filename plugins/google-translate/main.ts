import type { ListFilter, Plugin, PluginSettings, QueryAnswer, QueryContext, Row } from "#flash";
import { TYPING_PAUSE_MS, waitForTypingPause } from "#flash/helpers";

import {
  buildChooseLanguagePage,
  buildFullTranslationPage,
  buildStalePage,
} from "./src/pages.ts";
import { buildEmptyPromptRows, buildResultRows } from "./src/rows.ts";
import { clearKeylessRestMarker, TranslatorState } from "./src/translate.ts";

const QUICK_TARGET_LANGUAGES: ReadonlyArray<{ readonly value: string; readonly title: string }> = [
  { value: "default", title: "Auto (Settings)" },
  { value: "en", title: "English" },
  { value: "tr", title: "Turkish" },
  { value: "de", title: "German" },
  { value: "fr", title: "French" },
  { value: "es", title: "Spanish" },
  { value: "it", title: "Italian" },
  { value: "pt", title: "Portuguese" },
  { value: "nl", title: "Dutch" },
  { value: "ru", title: "Russian" },
  { value: "uk", title: "Ukrainian" },
  { value: "ja", title: "Japanese" },
  { value: "ko", title: "Korean" },
  { value: "zh-CN", title: "Chinese (Simplified)" },
  { value: "ar", title: "Arabic" },
];

function buildTargetFilter(selected: string | undefined): ListFilter {
  const active = selected && QUICK_TARGET_LANGUAGES.some((o) => o.value === selected) ? selected : "default";
  return {
    placeholder: "Target Language",
    selected: active,
    options: QUICK_TARGET_LANGUAGES.map((o) => ({ value: o.value, title: o.title })),
  };
}

export function createGoogleTranslatePlugin() {
  const state = new TranslatorState();
  let pendingClearRest = false;

  async function syncSettings(settings: PluginSettings, ctx?: Pick<QueryContext, "storage">) {
    state.setSettings(settings);
    if (state.getSettings().apiKey.length > 0) {
      if (ctx !== undefined) {
        await clearKeylessRestMarker(ctx.storage);
        pendingClearRest = false;
      } else {
        pendingClearRest = true;
      }
    }
  }

  return {
    async start(settings: PluginSettings, ctx: QueryContext) {
      await syncSettings(settings, ctx);
    },

    settingsChanged(settings: PluginSettings) {
      state.setSettings(settings);
      if (state.getSettings().apiKey.length > 0) {
        pendingClearRest = true;
      }
    },

    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      if (pendingClearRest) {
        pendingClearRest = false;
        await clearKeylessRestMarker(ctx.storage);
      }
      const typed = text.trim();
      const hasTyped = typed.length > 0;
      const sourceText = hasTyped ? typed : (ctx.input?.text.trim() ?? "");
      const targetFilter = ctx.filter?.trim();
      const hasTargetOverride =
        targetFilter !== undefined && targetFilter.length > 0 && targetFilter !== "default";
      const filter = buildTargetFilter(targetFilter);

      if (sourceText.length === 0) {
        const current = state.getSettings();
        return {
          rows: buildEmptyPromptRows(current.targetName, current.secondaryName),
          layout: { kind: "list" },
          multiline: true,
          window: "studio",
          filter,
        };
      }

      if (hasTyped) {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
      }

      const result = hasTargetOverride
        ? await state.translateIntoTargetCode(
            sourceText,
            targetFilter,
            ctx.input?.editable === false,
            ctx,
          )
        : await state.translateQuery(sourceText, ctx, !hasTyped);
      const rows: Row[] = buildResultRows(result, { views: ctx.views, os: ctx.os });
      return {
        rows,
        layout: { kind: "list" },
        multiline: true,
        window: "studio",
        filter,
        emptyView: {
          title: "Type text to translate",
          description: "Enter text, or open with selected or clipboard text.",
          icon: "globe",
        },
      };
    },

    async action(_row, act, ctx) {
      if (pendingClearRest) {
        pendingClearRest = false;
        await clearKeylessRestMarker(ctx.storage);
      }
      if (act.id === "retry") {
        state.clearMemo();
        await clearKeylessRestMarker(ctx.storage);
        return { refresh: true };
      }
      if (act.id === "backToRoot") {
        return { then: { kind: "popToRoot" } };
      }
      if (act.id === "chooseLanguage") {
        const snap = state.getActionSnapshot();
        const sourceText = snap.sourceText ?? ctx.input?.text.trim();
        if (!sourceText) {
          return { then: { kind: "replace", view: buildStalePage() } };
        }
        return {
          then: {
            kind: "push",
            view: buildChooseLanguagePage(snap.detectedCode),
          },
        };
      }
      if (act.id === "to") {
        const code =
          typeof act.data === "object" &&
          act.data !== null &&
          typeof (act.data as { code?: unknown }).code === "string"
            ? (act.data as { code: string }).code
            : undefined;
        const snap = state.getActionSnapshot();
        const sourceText = snap.sourceText ?? ctx.input?.text.trim();
        if (!sourceText || !code) {
          return { then: { kind: "replace", view: buildStalePage() } };
        }
        const notEditable =
          ctx.input !== undefined ? ctx.input.editable === false : snap.notEditable;
        const outcome = await state.translateIntoTargetCode(
          sourceText,
          code,
          notEditable,
          ctx,
        );
        if (outcome.kind === "ok") {
          const view = ctx.views.includes("detail")
            ? buildFullTranslationPage(outcome)
            : {
                id: "full-translation",
                kind: "list" as const,
                title: "Translation",
                rows: buildResultRows(outcome, { views: ctx.views, os: ctx.os }),
              };
          return {
            then: {
              kind: "replace",
              view,
            },
          };
        }
        return {
          then: {
            kind: "replace",
            view: {
              id: "translate-error",
              kind: "list",
              title: "Translate into",
              rows: buildResultRows(outcome, { views: ctx.views, os: ctx.os }),
            },
          },
        };
      }
      return {};
    },
  } satisfies Plugin;
}

export default createGoogleTranslatePlugin();
