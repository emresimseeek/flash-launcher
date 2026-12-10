// Launcher row formatting and views-capability fallback logic for Google Translate.

import type { Action, MetadataEntry, Os, Row } from "#flash";
import { queryString } from "#flash/helpers";

import { utf8ByteLength } from "./chunks.ts";
import { languageNameForCode } from "./languages.ts";
import {
  buildFullTranslationPage,
  buildHowToGetKeyPage,
  orderedTranslationActions,
} from "./pages.ts";
import type { KeyRefusalReason } from "./route.ts";
import { formatCount, FREE_CHARS_WARN } from "./usage.ts";

/** Protocol URL action byte cap enforced by the host. */
const URL_ACTION_MAX_BYTES = 8192;
const SETUP_DOCS_URL = "https://docs.cloud.google.com/translate/docs/setup";
const CLOUD_LIBRARY_URL =
  "https://console.cloud.google.com/apis/library/translate.googleapis.com";
const CLOUD_BILLING_URL = "https://console.cloud.google.com/billing";
const CLOUD_CREDENTIALS_URL = "https://console.cloud.google.com/apis/credentials";

export interface TranslateOk {
  readonly kind: "ok";
  readonly sourceText: string;
  readonly text: string;
  readonly detectedCode: string;
  readonly targetCode: string;
  readonly pronunciation?: string;
  readonly correction?: string;
  readonly usedKey: boolean;
  readonly usedChars?: number;
  readonly freeFallbackCap: boolean;
  readonly inputSource?: "selection" | "clipboard";
  readonly notEditable: boolean;
  readonly fromInput: boolean;
}

export type TranslateResult =
  | TranslateOk
  | {
      readonly kind: "alreadyInTarget";
      readonly sourceText: string;
      readonly detectedCode: string;
      readonly targetName: string;
    }
  | {
      readonly kind: "refused";
      readonly sourceText: string;
      readonly fromCode: string;
      readonly toCode: string;
    }
  | {
      readonly kind: "freeTierStop";
      readonly sourceText: string;
      readonly fromCode: string;
      readonly toCode: string;
    }
  | { readonly kind: "keyRefused"; readonly why: KeyRefusalReason }
  | { readonly kind: "keyLimited" }
  | {
      readonly kind: "unavailable";
      readonly sourceText: string;
      readonly fromCode: string;
      readonly toCode: string;
    }
  | { readonly kind: "unreachable" }
  | { readonly kind: "timeout" }
  | {
      readonly kind: "tooLong";
      readonly sourceText: string;
      readonly toCode: string;
    };

export interface RowCapabilities {
  readonly views: readonly string[];
  readonly os?: Os;
}

/** Builds a `translate.google.com` link only when its UTF-8 length fits within 8 KiB. */
export function buildGoogleTranslateWebUrl(
  fromCode: string,
  toCode: string,
  text: string,
): string | undefined {
  const url = `https://translate.google.com/${queryString({
    sl: fromCode || "auto",
    tl: toCode,
    text,
    op: "translate",
  })}`;
  return utf8ByteLength(url) <= URL_ACTION_MAX_BYTES ? url : undefined;
}

function howToGetKeyAction(caps: RowCapabilities): Action {
  if (caps.views.includes("detail")) {
    return {
      kind: "push",
      title: "How to Get a Key",
      view: buildHowToGetKeyPage(caps.os),
    };
  }
  return {
    kind: "openUrl",
    title: "How to Get a Key",
    url: SETUP_DOCS_URL,
  };
}

function openInGoogleTranslateAction(
  fromCode: string,
  toCode: string,
  text: string,
): Action | undefined {
  const url = buildGoogleTranslateWebUrl(fromCode, toCode, text);
  if (url === undefined) {
    return undefined;
  }
  return { kind: "openUrl", title: "Open in Google Translate", url };
}

export function buildEmptyPromptRows(targetName: string, secondaryName: string): Row[] {
  const subtitle =
    secondaryName !== "None"
      ? `Into ${targetName} · ${secondaryName} when it is already ${targetName}`
      : `Into ${targetName}`;
  return [
    {
      id: "empty",
      title: "Type text to translate",
      subtitle,
      section: "Translation",
      icon: "globe",
      badges: [{ text: targetName.slice(0, 28), tone: "accent" }],
      detail: {
        markdown: `### Google Translate\n\nTranslates typed, selected, or clipboard text into **${targetName}**${secondaryName !== "None" ? ` (or **${secondaryName}** when already in ${targetName})` : ""}.`,
        metadata: [
          { label: "Target", text: targetName },
          ...(secondaryName !== "None" ? [{ label: "Secondary", text: secondaryName }] : []),
        ],
      },
      actions: [{ kind: "openSettings", title: "Choose Languages" }],
    },
  ];
}

function buildOkRows(outcome: TranslateOk, caps: RowCapabilities): Row[] {
  const fromName = languageNameForCode(outcome.detectedCode);
  const toName = languageNameForCode(outcome.targetCode);
  const parts: string[] = [`${fromName} → ${toName}`];
  if (outcome.usedKey) {
    parts.push("your key");
    if (outcome.usedChars !== undefined && outcome.usedChars >= FREE_CHARS_WARN) {
      parts.push(`${formatCount(outcome.usedChars)} of 500 000 free characters used`);
    }
  } else if (outcome.freeFallbackCap) {
    parts.push("free route, your key's free characters are used up");
  }
  if (outcome.inputSource === "clipboard") {
    parts.push("Clipboard text");
  }

  const actions = orderedTranslationActions(
    outcome.text,
    outcome.sourceText,
    outcome.notEditable,
  );
  // Insert Show Full Translation & Translate into... right after Paste/Copy and before Copy Original.
  const copyOriginal = actions.pop()!;
  if (caps.views.includes("detail")) {
    actions.push({
      kind: "push",
      title: "Show Full Translation",
      view: buildFullTranslationPage(outcome),
    });
  }
  if (caps.views.includes("list")) {
    actions.push({ kind: "run", id: "chooseLanguage", title: "Translate into…" });
  }
  const webAction = openInGoogleTranslateAction(
    outcome.detectedCode,
    outcome.targetCode,
    outcome.sourceText,
  );
  if (webAction !== undefined) {
    actions.push(webAction);
  }
  actions.push(copyOriginal);

  const detailMeta: MetadataEntry[] = [
    { label: "Detected", text: fromName },
    { label: "Target", text: toName },
    { label: "Route", text: outcome.usedKey ? "Google Cloud API Key" : "Free Route" },
    ...(outcome.pronunciation ? [{ label: "Pronunciation", text: outcome.pronunciation }] : []),
    ...(outcome.inputSource ? [{ label: "Input", text: outcome.inputSource }] : []),
    ...(outcome.usedChars !== undefined
      ? [{ label: "Monthly Chars", text: formatCount(outcome.usedChars) }]
      : []),
  ];
  const mdLines = [
    `# ${outcome.text}`,
    "",
    `> ${outcome.sourceText.slice(0, 800)}`,
  ];
  if (outcome.pronunciation) {
    mdLines.push("", `*Pronunciation:* \`${outcome.pronunciation}\``);
  }

  const rows: Row[] = [
    {
      id: "translation",
      title: outcome.text,
      subtitle: parts.join(" · "),
      section: "Translation",
      icon: "globe",
      badges: [
        { text: `${fromName} → ${toName}`.slice(0, 28), tone: "accent" },
        { text: outcome.usedKey ? "API Key" : "Free", tone: outcome.usedKey ? "success" : "neutral" },
      ],
      detail: {
        markdown: mdLines.join("\n"),
        metadata: detailMeta,
      },
      actions,
    },
  ];

  if (outcome.pronunciation !== undefined && outcome.pronunciation.length > 0) {
    rows.push({
      id: "pronunciation",
      title: outcome.pronunciation,
      subtitle: "Pronunciation",
      section: "Pronunciation",
      icon: "speaker",
      badges: [{ text: toName.slice(0, 28), tone: "neutral" }],
      detail: {
        markdown: `### Pronunciation\n\n\`${outcome.pronunciation}\``,
        metadata: [{ label: "Language", text: toName }],
      },
      actions: [
        { kind: "copyText", title: "Copy Pronunciation", text: outcome.pronunciation },
      ],
    });
  }

  if (!outcome.fromInput && outcome.correction !== undefined && outcome.correction.length > 0) {
    rows.push({
      id: "correction",
      title: `Did you mean “${outcome.correction}”?`,
      section: "Suggestion",
      icon: "sparkles",
      detail: {
        markdown: `### Suggested Spelling\n\nTranslate **${outcome.correction}** instead.`,
      },
      actions: [{ kind: "setQuery", title: "Translate It", text: outcome.correction }],
    });
  }

  return rows;
}

function keyRefusedRow(why: KeyRefusalReason, caps: RowCapabilities): Row {
  const retry: Action = { kind: "run", id: "retry", title: "Try Again" };
  switch (why) {
    case "invalid":
      return {
        id: "notice",
        title: "Google refused your API key",
        subtitle: "Check the key in settings",
        actions: [{ kind: "openSettings", title: "Open Settings" }, howToGetKeyAction(caps)],
      };
    case "apiDisabled":
      return {
        id: "notice",
        title: "Turn on the Cloud Translation API",
        subtitle: "Your Google Cloud project has it off",
        actions: [{ kind: "openUrl", title: "Open Google Cloud", url: CLOUD_LIBRARY_URL }, retry],
      };
    case "billingDisabled":
      return {
        id: "notice",
        title: "Turn on billing for your Google Cloud project",
        subtitle: "Google needs it even for the free characters",
        actions: [{ kind: "openUrl", title: "Open Billing", url: CLOUD_BILLING_URL }, retry],
      };
    case "forbidden":
      return {
        id: "notice",
        title: "Google refused this request",
        subtitle: "Check the key's restrictions in Google Cloud",
        actions: [
          { kind: "openUrl", title: "Open Google Cloud", url: CLOUD_CREDENTIALS_URL },
          retry,
        ],
      };
  }
}

export function buildResultRows(result: TranslateResult, caps: RowCapabilities): Row[] {
  const retry: Action = { kind: "run", id: "retry", title: "Try Again" };
  switch (result.kind) {
    case "ok":
      return buildOkRows(result, caps);
    case "alreadyInTarget": {
      const actions: Action[] = [{ kind: "openSettings", title: "Choose Languages" }];
      if (caps.views.includes("list")) {
        actions.push({ kind: "run", id: "chooseLanguage", title: "Translate into…" });
      }
      return [
        {
          id: "notice",
          title: `Already in ${result.targetName}`,
          subtitle: "Choose a second language in settings",
          actions,
        },
      ];
    }
    case "refused": {
      const actions: Action[] = [
        { kind: "openSettings", title: "Add Your Key" },
        howToGetKeyAction(caps),
        retry,
      ];
      const web = openInGoogleTranslateAction(result.fromCode, result.toCode, result.sourceText);
      if (web !== undefined) {
        actions.push(web);
      }
      return [
        {
          id: "notice",
          title: "Google limited free translation",
          subtitle: "Add your own Google Cloud key to keep translating",
          actions,
        },
      ];
    }
    case "freeTierStop": {
      const actions: Action[] = [{ kind: "openSettings", title: "Open Settings" }];
      const web = openInGoogleTranslateAction(result.fromCode, result.toCode, result.sourceText);
      if (web !== undefined) {
        actions.push(web);
      }
      return [
        {
          id: "notice",
          title: "500 000 free characters used this month",
          subtitle: "Allow paid translation in settings to go on",
          actions,
        },
      ];
    }
    case "keyRefused":
      return [keyRefusedRow(result.why, caps)];
    case "keyLimited":
      return [
        {
          id: "notice",
          title: "Your Google Cloud limit was reached",
          subtitle: "Try again later, or raise the quota in Google Cloud",
          actions: [
            retry,
            { kind: "openUrl", title: "Open Google Cloud", url: CLOUD_CREDENTIALS_URL },
          ],
        },
      ];
    case "unavailable": {
      const actions: Action[] = [retry];
      const web = openInGoogleTranslateAction(result.fromCode, result.toCode, result.sourceText);
      if (web !== undefined) {
        actions.push(web);
      }
      return [
        {
          id: "notice",
          title: "Google Translate is not answering",
          subtitle: "Try again in a moment",
          actions,
        },
      ];
    }
    case "unreachable":
      return [
        {
          id: "notice",
          title: "No connection to Google Translate",
          subtitle: "Check your connection",
          actions: [retry],
        },
      ];
    case "timeout":
      return [
        {
          id: "notice",
          title: "Google Translate took too long",
          subtitle: "Try again, or translate a shorter text",
          actions: [retry],
        },
      ];
    case "tooLong": {
      const web = openInGoogleTranslateAction("auto", result.toCode, result.sourceText);
      return [
        {
          id: "notice",
          title: "This text is too long to translate here",
          subtitle: "At most 15 000 characters",
          ...(web !== undefined ? { actions: [web] } : {}),
        },
      ];
    }
  }
}
