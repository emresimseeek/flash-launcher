// Detail and list page builders for Google Translate.

import type { Action, Os, Page } from "#flash";
import { markdownFromPlainText } from "#flash/helpers";

import { codePointLength } from "./chunks.ts";
import { LANGUAGES, languageNameForCode, sameLanguage } from "./languages.ts";
import type { TranslateOk } from "./rows.ts";

export function orderedTranslationActions(
  translatedText: string,
  sourceText: string,
  notEditable: boolean,
): Action[] {
  const paste: Action = { kind: "pasteText", title: "Paste Translation", text: translatedText };
  const copy: Action = { kind: "copyText", title: "Copy Translation", text: translatedText };
  const primary = notEditable ? [copy, paste] : [paste, copy];
  return [...primary, { kind: "copyText", title: "Copy Original", text: sourceText }];
}

/** Detail page showing the complete translated text escaped into safe CommonMark. */
export function buildFullTranslationPage(
  outcome: TranslateOk,
): Extract<Page, { kind: "detail" }> {
  return {
    id: "full-translation",
    kind: "detail",
    title: "Translation",
    markdown: markdownFromPlainText(outcome.text),
    metadata: [
      { label: "From", text: languageNameForCode(outcome.detectedCode) },
      { label: "To", text: languageNameForCode(outcome.targetCode) },
      { label: "Characters", text: String(codePointLength(outcome.sourceText)) },
    ],
    actions: orderedTranslationActions(
      outcome.text,
      outcome.sourceText,
      outcome.notEditable,
    ),
  };
}

/** Dynamic searchable language picker page pushed by "Translate into...". */
export function buildChooseLanguagePage(detectedCode: string): Extract<Page, { kind: "list" }> {
  const rows = LANGUAGES.filter((lang) => !sameLanguage(lang.code, detectedCode)).map((lang) => ({
    id: `lang:${lang.code}`,
    title: lang.name,
    actions: [
      {
        kind: "run" as const,
        id: "to",
        title: "Translate",
        data: { code: lang.code },
      },
    ],
  }));
  return {
    id: "choose-language",
    kind: "list",
    title: "Translate into",
    filter: true,
    rows,
  };
}

/** Five-step setup instructions for obtaining a Google Cloud Translation v2 API key. */
export function buildHowToGetKeyPage(os: Os = "macos"): Extract<Page, { kind: "detail" }> {
  const vaultWord = os === "windows" ? "Credential Manager" : "keychain";
  const markdown = [
    "1. [Open Google Cloud](https://console.cloud.google.com/projectcreate) and create a project.",
    "2. Turn on [billing](https://console.cloud.google.com/billing) for it. Google asks for a payment card even for free use: the first 500 000 characters each month are free, and Google charges $20 per million characters after that.",
    "3. Turn on the [Cloud Translation API](https://console.cloud.google.com/apis/library/translate.googleapis.com).",
    "4. [Create an API key](https://console.cloud.google.com/apis/credentials) and restrict it to the Cloud Translation API.",
    `5. Paste the key into Google Translate's settings in Flash. Flash keeps it in your ${vaultWord} and sends it only to translation.googleapis.com.`,
    "",
    "Flash counts characters on this device only. Another app using the same key or Google's billing cycle boundary can differ; check Google Cloud's billing page for the official count.",
  ].join("\n\n");

  return {
    id: "how-to-get-key",
    kind: "detail",
    title: "How to Get a Key",
    markdown,
    actions: [{ kind: "openSettings", title: "Open Settings" }],
  };
}

/** Recovery list page shown when a page action runs after the plugin idle-stopped. */
export function buildStalePage(): Extract<Page, { kind: "list" }> {
  return {
    id: "stale",
    kind: "list",
    title: "Google Translate",
    rows: [
      {
        id: "stale",
        title: "Translate this text again",
        subtitle: "Google Translate was stopped in the meantime",
        actions: [{ kind: "run", id: "backToRoot", title: "Back to Translation" }],
      },
    ],
  };
}
