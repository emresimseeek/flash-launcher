import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { mock, test } from "node:test";

import type { QueryAnswer, Row } from "#flash";
import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";

import { createGoogleTranslatePlugin as createRawGoogleTranslatePlugin } from "../main.ts";

function unwrapRows(ans: QueryAnswer): Row[] {
  return Array.isArray(ans) ? ans : ans.rows;
}

function createGoogleTranslatePlugin() {
  const raw = createRawGoogleTranslatePlugin();
  return {
    ...raw,
    async query(text: string, ctx: Parameters<typeof raw.query>[1]): Promise<Row[]> {
      return unwrapRows(await raw.query(text, ctx));
    },
  };
}
import {
  codePointLength,
  joinTranslatedChunks,
  splitIntoChunks,
  TEXT_MAX_CHARS,
  utf8ByteLength,
} from "../src/chunks.ts";
import { createKeyedRoute } from "../src/keyed.ts";
import {
  createKeylessRoute,
  decodeBasicEntities,
  KEYLESS_GET_URL_BYTES,
  parseKeylessBody,
} from "../src/keyless.ts";
import { LANGUAGES, languageByName, sameLanguage } from "../src/languages.ts";
import { buildHowToGetKeyPage } from "../src/pages.ts";
import { buildGoogleTranslateWebUrl, buildResultRows } from "../src/rows.ts";
import { KEYLESS_REST_MS, TranslatorState } from "../src/translate.ts";
import { monthStorageKey, readMonthlyUsage } from "../src/usage.ts";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const KEYLESS_PREFIX =
  "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=auto&tl=en&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8";
const KEYED_URL = "https://translation.googleapis.com/language/translate/v2";

test("keyless_parses_the_recorded_get_answer and joins segments keeping line breaks and pronunciation", async () => {
  const getBody = [
    [["good morning, how are you", "günaydın, nasılsın", null, null, 10]],
    null,
    "tr",
    null,
    null,
    null,
    null,
    [],
  ];
  const postBody = [
    [
      ["First line.\n", "First\n", null, null, 10],
      ["Second line.", "Second", null, null, 10],
      [null, null, "pronun-2", "pronun-3"],
    ],
    null,
    "ja",
    null,
    null,
    null,
    null,
    ["Did you mean: <b><i>helo world</i></b>", "helo world"],
  ];

  const stub = stubFetch([
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=g%C3%BCnayd%C4%B1n`,
      status: 200,
      headers: { "content-type": "application/json; charset=utf-8" },
      body: JSON.stringify(getBody),
    },
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=multi`,
      status: 200,
      headers: { "content-type": "application/json; charset=utf-8" },
      body: JSON.stringify(postBody),
    },
  ]);

  const route = createKeylessRoute();
  const ctx = fakeContext();
  try {
    const r1 = await route.translate("günaydın", "auto", "en", ctx, 8500);
    assert.deepEqual(r1, {
      kind: "ok",
      translation: { text: "good morning, how are you", detected: "tr" },
    });

    const r2 = await route.translate("multi", "auto", "en", ctx, 8500);
    assert.deepEqual(r2, {
      kind: "ok",
      translation: {
        text: "First line.\nSecond line.",
        detected: "ja",
        pronunciation: "pronun-2",
        correction: "helo world",
      },
    });
  } finally {
    stub.restore();
  }
});

test("keyless_post_above_2048_url_bytes sends POST without q in URL", async () => {
  const longText = "word ".repeat(500).trim();
  assert.ok(`${KEYLESS_PREFIX}&q=${encodeURIComponent(longText)}`.length > KEYLESS_GET_URL_BYTES);

  const stub = stubFetch([
    {
      method: "POST",
      url: KEYLESS_PREFIX,
      status: 200,
      body: JSON.stringify([[["translated", longText]], null, "es"]),
    },
  ]);

  const route = createKeylessRoute();
  const ctx = fakeContext();
  try {
    const res = await route.translate(longText, "auto", "en", ctx, 8500);
    assert.equal(res.kind, "ok");
    assert.equal(stub.requests.length, 1);
    assert.equal(stub.requests[0]!.method, "POST");
    assert.equal(stub.requests[0]!.url, KEYLESS_PREFIX);
    assert.equal(
      stub.requests[0]!.headers["content-type"],
      "application/x-www-form-urlencoded;charset=UTF-8",
    );
    assert.equal(stub.requests[0]!.body, `q=${encodeURIComponent(longText)}`);
  } finally {
    stub.restore();
  }
});

test("keyless refusal, unavailable, unreachable, and timeout error classes", async () => {
  const route = createKeylessRoute();
  const url = `${KEYLESS_PREFIX}&q=probe`;

  for (const [label, entry] of [
    ["refused_on_429", { method: "GET", url, status: 429, body: "rate limit" }],
    ["refused_on_403", { method: "GET", url, status: 403, body: "forbidden" }],
    ["refused_on_html_200", { method: "GET", url, status: 200, body: "<html>sorry</html>" }],
    ["refused_on_unknown_shape", { method: "GET", url, status: 200, body: "{\"unexpected\":true}" }],
    [
      "refused_on_denied_redirect",
      {
        method: "GET",
        url,
        status: 200,
        responseUrl: "https://sorry.google.com/block",
        body: JSON.stringify([[["ok", "probe"]], null, "tr"]),
      },
    ],
  ] as const) {
    const stub = stubFetch([entry]);
    try {
      const res = await route.translate("probe", "auto", "en", fakeContext(), 8500);
      assert.equal(res.kind, "refused", label);
    } finally {
      stub.restore();
    }
  }

  const stub503 = stubFetch([{ method: "GET", url, status: 503, body: "down" }]);
  try {
    const res = await route.translate("probe", "auto", "en", fakeContext(), 8500);
    assert.equal(res.kind, "unavailable");
  } finally {
    stub503.restore();
  }

  const origFetch = globalThis.fetch;
  globalThis.fetch = (async () => {
    throw new TypeError("network down");
  }) as typeof fetch;
  try {
    const netRes = await route.translate("probe", "auto", "en", fakeContext(), 8500);
    assert.equal(netRes.kind, "unreachable");
  } finally {
    globalThis.fetch = origFetch;
  }

  const slowStub = stubFetch([{ method: "GET", url, status: 200, delayMs: 5000, body: "[]" }]);
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    const pending = route.translate("probe", "auto", "en", fakeContext(), 200);
    mock.timers.tick(200);
    const timeoutRes = await pending;
    assert.equal(timeoutRes.kind, "timeout");
  } finally {
    mock.timers.reset();
    slowStub.restore();
  }
});

test("keyed_request_shape, response parsing, and AIP-193 error classifications", async () => {
  const apiKey = "test-key-not-real";
  const route = createKeyedRoute(apiKey);

  const stub = stubFetch([
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({
        data: { translations: [{ translatedText: "merhaba", detectedSourceLanguage: "en" }] },
      }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 400,
      body: JSON.stringify({
        error: {
          code: 400,
          status: "INVALID_ARGUMENT",
          details: [
            {
              "@type": "type.googleapis.com/google.rpc.ErrorInfo",
              reason: "API_KEY_INVALID",
              domain: "googleapis.com",
            },
          ],
        },
      }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 403,
      body: JSON.stringify({
        error: {
          code: 403,
          status: "PERMISSION_DENIED",
          details: [
            {
              "@type": "type.googleapis.com/google.rpc.ErrorInfo",
              reason: "SERVICE_DISABLED",
              domain: "googleapis.com",
            },
          ],
        },
      }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 403,
      body: JSON.stringify({
        error: {
          code: 403,
          status: "PERMISSION_DENIED",
          details: [
            {
              "@type": "type.googleapis.com/google.rpc.ErrorInfo",
              reason: "BILLING_DISABLED",
              domain: "googleapis.com",
            },
          ],
        },
      }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 429,
      body: JSON.stringify({
        error: { code: 429, status: "RESOURCE_EXHAUSTED" },
      }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 403,
      body: JSON.stringify({
        error: { code: 403, status: "PERMISSION_DENIED" },
      }),
    },
  ]);

  try {
    const ok = await route.translate("hello", "auto", "tr", fakeContext(), 8500);
    assert.deepEqual(ok, {
      kind: "ok",
      translation: { text: "merhaba", detected: "en" },
    });
    const req = stub.requests[0]!;
    assert.equal(req.method, "POST");
    assert.equal(req.url, KEYED_URL);
    assert.equal(req.headers["x-goog-api-key"], apiKey);
    assert.equal(req.url.includes("key="), false);
    const bodyObj = JSON.parse(req.body) as Record<string, unknown>;
    assert.deepEqual(bodyObj, { q: "hello", target: "tr", format: "text" });
    assert.equal("model" in bodyObj, false);

    assert.deepEqual(await route.translate("x", "auto", "tr", fakeContext(), 8500), {
      kind: "keyRefused",
      why: "invalid",
    });
    assert.deepEqual(await route.translate("x", "auto", "tr", fakeContext(), 8500), {
      kind: "keyRefused",
      why: "apiDisabled",
    });
    assert.deepEqual(await route.translate("x", "auto", "tr", fakeContext(), 8500), {
      kind: "keyRefused",
      why: "billingDisabled",
    });
    assert.deepEqual(await route.translate("x", "auto", "tr", fakeContext(), 8500), {
      kind: "keyLimited",
    });
    assert.deepEqual(await route.translate("x", "auto", "tr", fakeContext(), 8500), {
      kind: "keyRefused",
      why: "forbidden",
    });
  } finally {
    stub.restore();
  }
});

test("route choice, 15m rest marker, try again, and key clearing marker", async () => {
  let clockMs = Date.UTC(2026, 10, 29, 12, 0, 0);
  const now = () => clockMs;
  const ctx = fakeContext();
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "None" });

  const stub = stubFetch([
    { method: "GET", url: `${KEYLESS_PREFIX}&q=hello`, status: 429, body: "limit" },
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=after15`,
      status: 200,
      body: JSON.stringify([[["hi", "after15"]], null, "tr"]),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({
        data: { translations: [{ translatedText: "via key", detectedSourceLanguage: "tr" }] },
      }),
    },
  ]);

  try {
    const refused = await state.translateQuery("hello", ctx, false, now);
    assert.equal(refused.kind, "refused");
    assert.equal(ctx.storageMap.get("keylessRefusedAt"), String(clockMs));

    // Rest marker prevents any network call for another text.
    const resting = await state.translateQuery("second", ctx, false, () => clockMs + 60_000);
    assert.equal(resting.kind, "refused");
    assert.equal(stub.requests.length, 1);

    // Marker expires after 15 minutes.
    clockMs += KEYLESS_REST_MS;
    const recovered = await state.translateQuery("after15", ctx, false, now);
    assert.equal(recovered.kind, "ok");
    assert.equal(stub.requests.length, 2);

    // Setting an API key routes strictly to keyed endpoint.
    state.setSettings({ target: "English", secondary: "None", apiKey: "test-key-not-real" });
    const keyed = await state.translateQuery("selam", ctx, false, now);
    assert.equal(keyed.kind, "ok");
    if (keyed.kind === "ok") {
      assert.equal(keyed.usedKey, true);
    }
    assert.equal(stub.requests.length, 3);
    assert.equal(stub.requests[2]!.url, KEYED_URL);
  } finally {
    stub.restore();
  }

  // Try Again clears the rest marker cleanly via plugin action.
  const plugin = createGoogleTranslatePlugin();
  const pCtx = fakeContext();
  await plugin.start!({ target: "English", secondary: "None", paidUse: false }, pCtx);
  await pCtx.storage.set("keylessRefusedAt", String(Date.now()));
  const retryReply = await plugin.action!({ id: "notice" }, { id: "retry" }, pCtx);
  assert.deepEqual(retryReply, { refresh: true });
  assert.equal(await pCtx.storage.get("keylessRefusedAt"), undefined);
});

test("swap rule and same_language_compares_base_codes", async () => {
  assert.equal(sameLanguage("en", "en-GB"), true);
  assert.equal(sameLanguage("zh-CN", "zh-TW"), true);
  assert.equal(sameLanguage("he", "iw"), true);
  assert.equal(sameLanguage("tr", "en"), false);

  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "None" });

  const stub = stubFetch([
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=hi`,
      status: 200,
      body: JSON.stringify([[["hi", "hi"]], null, "en-GB"]),
    },
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=hello`,
      status: 200,
      body: JSON.stringify([[["hello", "hello"]], null, "en"]),
    },
    {
      method: "GET",
      url: "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=en&tl=tr&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8&q=hello",
      status: 200,
      body: JSON.stringify([[["merhaba", "hello"]], null, "en"]),
    },
  ]);

  try {
    const noSecondary = await state.translateQuery("hi", fakeContext(), false);
    assert.equal(noSecondary.kind, "alreadyInTarget");
    assert.equal(stub.requests.length, 1);

    state.setSettings({ target: "English", secondary: "Turkish" });
    const swapped = await state.translateQuery("hello", fakeContext(), false);
    assert.equal(swapped.kind, "ok");
    if (swapped.kind === "ok") {
      assert.equal(swapped.text, "merhaba");
      assert.equal(swapped.targetCode, "tr");
    }
    assert.equal(stub.requests.length, 3);
  } finally {
    stub.restore();
  }
});

test("pause, cancel, memo, input precedence, and editable Copy/Paste order", async () => {
  const plugin = createGoogleTranslatePlugin();
  const stub = stubFetch([
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=typed`,
      status: 200,
      body: JSON.stringify([[["yazılan", "typed"]], null, "es"]),
    },
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=clip`,
      status: 200,
      body: JSON.stringify([[["pano", "clip"]], null, "es"]),
    },
  ]);

  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    const startCtx = fakeContext({ settings: { target: "English", secondary: "Turkish" } });
    await plugin.start!({ target: "English", secondary: "Turkish", paidUse: false }, startCtx);

    // Empty query sends nothing
    const emptyRows = await plugin.query("   ", fakeContext());
    assert.equal(emptyRows[0]!.id, "empty");
    assert.equal(emptyRows[0]!.title, "Type text to translate");
    assert.equal(stub.requests.length, 0);

    // Aborted keystroke cancels before timer fires (0 fetch calls)
    const cancelCtx = fakeContext();
    const cancelled = plugin.query("cancelled", cancelCtx);
    cancelCtx.abort();
    await assert.rejects(cancelled, (e: unknown) => e instanceof Error && e.name === "AbortError");
    assert.equal(stub.requests.length, 0);

    // Typed text waits 350 ms; repeat is served from RAM memo
    const typedCtx = fakeContext({
      input: { source: "selection", text: "ignored-selection", editable: false },
    });
    const pendingTyped = plugin.query("typed", typedCtx);
    mock.timers.tick(TYPING_PAUSE_MS - 1);
    assert.equal(stub.requests.length, 0);
    mock.timers.tick(1);
    const typedRows = await pendingTyped;
    assert.equal(typedRows[0]!.title, "yazılan");
    // Because typed text won over non-editable selection, Paste Translation is first!
    assert.equal(typedRows[0]!.actions?.[0]?.kind, "pasteText");
    assert.equal(stub.requests.length, 1);

    const repeatPending = plugin.query("typed", fakeContext());
    mock.timers.tick(TYPING_PAUSE_MS);
    await repeatPending;
    assert.equal(stub.requests.length, 1);

    // Non-editable clipboard input runs without pause, copies first, and tags subtitle
    const clipCtx = fakeContext({
      input: { source: "clipboard", text: "clip", editable: false },
    });
    const clipRows = await plugin.query("", clipCtx);
    assert.equal(clipRows[0]!.title, "pano");
    assert.ok(clipRows[0]!.subtitle?.includes("Clipboard text"));
    assert.equal(clipRows[0]!.actions?.[0]?.kind, "copyText");
    assert.equal(clipRows[0]!.actions?.[1]?.kind, "pasteText");
    assert.equal(stub.requests.length, 2);
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("long text splitting at paragraph, sentence, space, refusals, and budget sharing", async () => {
  const p1 = `${"a ".repeat(2400).trim()}`;
  const p2 = `${"b ".repeat(2400).trim()}`;
  const paraSplit = splitIntoChunks(`${p1}\n\n${p2}`);
  assert.equal(paraSplit.ok, true);
  if (paraSplit.ok) {
    assert.equal(paraSplit.chunks.length, 2);
    assert.equal(paraSplit.chunks[0]!.separatorAfter, "\n\n");
    assert.equal(joinTranslatedChunks([p1, p2], paraSplit.chunks), `${p1}\n\n${p2}`);
  }

  const s1 = `${"c ".repeat(2400).trim()}.`;
  const s2 = `${"d ".repeat(2400).trim()}.`;
  const sentSplit = splitIntoChunks(`${s1} ${s2}`);
  assert.equal(sentSplit.ok, true);
  if (sentSplit.ok) {
    assert.equal(sentSplit.chunks.length, 2);
    assert.equal(sentSplit.chunks[0]!.text, s1);
    assert.equal(sentSplit.chunks[0]!.separatorAfter, " ");
  }

  const w1 = "e".repeat(4000);
  const w2 = "f".repeat(4000);
  const spaceSplit = splitIntoChunks(`${w1} ${w2}`);
  assert.equal(spaceSplit.ok, true);
  if (spaceSplit.ok) {
    assert.equal(spaceSplit.chunks.length, 2);
    assert.equal(spaceSplit.chunks[0]!.text, w1);
  }

  assert.equal(splitIntoChunks("x".repeat(5001)).ok, false);
  assert.equal(splitIntoChunks("y ".repeat(Math.ceil((TEXT_MAX_CHARS + 1) / 2)).slice(0, 15001)).ok, false);
  assert.equal(codePointLength("😀😀"), 2);

  // Three chunks share the 8500 ms budget: chunk 1 consumes 6000 ms, chunk 2 consumes 3000 ms -> chunk 3 times out at budget
  const threeText = `${"g ".repeat(2400).trim()}\n\n${"h ".repeat(2400).trim()}\n\n${"i ".repeat(1000).trim()}`;
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "None", apiKey: "test-key-not-real" });
  let clock = 1_000_000;
  let call = 0;
  const origFetch = globalThis.fetch;
  globalThis.fetch = (async () => {
    call += 1;
    clock += call === 1 ? 6000 : 3000;
    return new Response(
      JSON.stringify({ data: { translations: [{ translatedText: "ok", detectedSourceLanguage: "fr" }] } }),
      { status: 200 },
    );
  }) as typeof fetch;
  try {
    const res = await state.translateQuery(threeText, fakeContext(), false, () => clock);
    assert.equal(res.kind, "timeout");
    assert.equal(call, 2);
  } finally {
    globalThis.fetch = origFetch;
  }
});

test("monthly usage tracks code points, warns at 450000, stops at 500000, falls back to free route, and resets on new month", async () => {
  const jan = Date.UTC(2026, 0, 15, 12, 0, 0);
  const feb = Date.UTC(2026, 1, 1, 0, 1, 0);
  const ctx = fakeContext();
  await ctx.storage.set(monthStorageKey(jan), "451990");

  const state = new TranslatorState();
  state.setSettings({
    target: "English",
    secondary: "Turkish",
    apiKey: "test-key-not-real",
    paidUse: false,
  });

  const tenChars = "1234567890";
  const stub = stubFetch([
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({ data: { translations: [{ translatedText: "t1", detectedSourceLanguage: "es" }] } }),
    },
    // Swap double-counts request 1 + request 2 (10 + 10 = 20 chars -> 452010)
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({ data: { translations: [{ translatedText: "t2", detectedSourceLanguage: "en" }] } }),
    },
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({ data: { translations: [{ translatedText: "t3", detectedSourceLanguage: "en" }] } }),
    },
    // Near cap -> fallback to keyless succeeds, then refused shows freeTierStop
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=capped`,
      status: 200,
      body: JSON.stringify([[["free fallback ok", "capped"]], null, "tr"]),
    },
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=blocked`,
      status: 429,
      body: "rate limited",
    },
    // paidUse = true sends on keyed past 500000
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({ data: { translations: [{ translatedText: "paid ok", detectedSourceLanguage: "tr" }] } }),
    },
    // New month resets to 0 and drops old key
    {
      method: "POST",
      url: KEYED_URL,
      status: 200,
      body: JSON.stringify({ data: { translations: [{ translatedText: "feb ok", detectedSourceLanguage: "tr" }] } }),
    },
  ]);

  try {
    const warnRes = await state.translateQuery(tenChars, ctx, false, () => jan);
    assert.equal(warnRes.kind, "ok");
    const warnRows = buildResultRows(warnRes, { views: ["detail", "list"] });
    assert.ok(warnRows[0]!.subtitle?.includes("452 000 of 500 000 free characters used"));

    const swapRes = await state.translateQuery("ten charss", ctx, false, () => jan);
    assert.equal(swapRes.kind, "ok");
    assert.equal(await readMonthlyUsage(ctx.storage, jan), 452_020);

    await ctx.storage.set(monthStorageKey(jan), "499998");
    const fallbackRes = await state.translateQuery("capped", ctx, false, () => jan);
    assert.equal(fallbackRes.kind, "ok");
    const fallbackRows = buildResultRows(fallbackRes, { views: ["detail", "list"] });
    assert.ok(
      fallbackRows[0]!.subtitle?.includes("free route, your key's free characters are used up"),
    );

    const stopRes = await state.translateQuery("blocked", ctx, false, () => jan);
    assert.equal(stopRes.kind, "freeTierStop");
    const stopRows = buildResultRows(stopRes, { views: ["detail", "list"] });
    assert.equal(stopRows[0]!.title, "500 000 free characters used this month");
    assert.equal(stopRows[0]!.subtitle, "Allow paid translation in settings to go on");

    state.setSettings({
      target: "English",
      secondary: "Turkish",
      apiKey: "test-key-not-real",
      paidUse: true,
    });
    const paidRes = await state.translateQuery("paid text", ctx, false, () => jan);
    assert.equal(paidRes.kind, "ok");

    const febRes = await state.translateQuery("new month", ctx, false, () => feb);
    assert.equal(febRes.kind, "ok");
    assert.equal(await readMonthlyUsage(ctx.storage, feb), 9);
    assert.equal(ctx.storageMap.has(monthStorageKey(jan)), false);
  } finally {
    stub.restore();
  }
});

test("rows-only fallback, 8 KiB URL limit, OS vault wording, language choices match table, and secret leak checks", () => {
  const noViewsRows = buildResultRows(
    {
      kind: "refused",
      sourceText: "hello",
      fromCode: "auto",
      toCode: "en",
    },
    { views: [] },
  );
  const keyAction = noViewsRows[0]!.actions?.[1];
  assert.equal(keyAction?.kind, "openUrl");
  assert.equal(buildHowToGetKeyPage("windows").markdown.includes("Credential Manager"), true);
  assert.equal(buildHowToGetKeyPage("macos").markdown.includes("keychain"), true);

  const okLong = buildResultRows(
    {
      kind: "ok",
      sourceText: "w".repeat(9000),
      text: "translated",
      detectedCode: "es",
      targetCode: "en",
      usedKey: false,
      freeFallbackCap: false,
      notEditable: false,
      fromInput: false,
    },
    { views: ["detail", "list"] },
  );
  assert.equal(
    okLong[0]!.actions?.some((a) => a.title === "Open in Google Translate"),
    false,
  );
  assert.equal(buildGoogleTranslateWebUrl("auto", "en", "a".repeat(9000)), undefined);

  const manifest = JSON.parse(readFileSync(join(PLUGIN_DIR, "plugin.json"), "utf8")) as {
    settings: Array<{ key: string; choices?: string[] }>;
  };
  const targetChoices = manifest.settings.find((s) => s.key === "target")!.choices!;
  const secondaryChoices = manifest.settings.find((s) => s.key === "secondary")!.choices!;
  assert.deepEqual(
    targetChoices,
    LANGUAGES.map((l) => l.name),
  );
  assert.deepEqual(secondaryChoices, ["None", ...targetChoices]);
  assert.equal(languageByName("Turkish")?.code, "tr");
  assert.equal(languageByName("English")?.code, "en");
  assert.equal(languageByName("Hebrew")?.code, "he");
  assert.equal(languageByName("Chinese (Simplified)")?.code, "zh-CN");
  assert.equal(languageByName("Chinese (Traditional)")?.code, "zh-TW");
});

test("the_key_appears_in_no_row_page_url_or_storage", async () => {
  const secretKey = "test-key-not-real-sentinel";
  const plugin = createGoogleTranslatePlugin();
  const ctx = fakeContext({ settings: { target: "English", apiKey: secretKey } });
  const stub = stubFetch([
    {
      method: "POST",
      url: KEYED_URL,
      status: 400,
      body: JSON.stringify({
        error: {
          code: 400,
          message: `Key ${secretKey} is invalid`,
          details: [
            {
              "@type": "type.googleapis.com/google.rpc.ErrorInfo",
              reason: "API_KEY_INVALID",
              domain: "googleapis.com",
            },
          ],
        },
      }),
    },
  ]);

  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    await plugin.start!({ target: "English", secondary: "None", apiKey: secretKey, paidUse: false }, ctx);
    const pending = plugin.query("secret-probe", ctx);
    mock.timers.tick(TYPING_PAUSE_MS);
    const rows = await pending;
    const serialized = JSON.stringify({ rows, logs: ctx.logs, storage: [...ctx.storageMap.entries()] });
    assert.equal(serialized.includes(secretKey), false);
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("chooseLanguage pushes filtered list, to replaces with detail page without saving settings, stale pops to root", async () => {
  const plugin = createGoogleTranslatePlugin();
  const stub = stubFetch([
    {
      method: "GET",
      url: `${KEYLESS_PREFIX}&q=merhaba`,
      status: 200,
      body: JSON.stringify([[["hello", "merhaba"]], null, "tr"]),
    },
    {
      method: "GET",
      url: "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=auto&tl=fr&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8&q=merhaba",
      status: 200,
      body: JSON.stringify([[["bonjour", "merhaba"]], null, "tr"]),
    },
  ]);

  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    // Before any query in a fresh process, chooseLanguage shows stale recovery page.
    const staleOutcome = await plugin.action!(
      { id: "translation" },
      { id: "chooseLanguage" },
      fakeContext(),
    );
    assert.equal(staleOutcome?.then?.kind, "replace");
    if (staleOutcome?.then?.kind === "replace" && staleOutcome.then.view.kind === "list") {
      assert.equal(staleOutcome.then.view.rows[0]!.title, "Translate this text again");
      assert.equal(staleOutcome.then.view.rows[0]!.subtitle, "Google Translate was stopped in the meantime");
    }
    const backOutcome = await plugin.action!({ id: "stale" }, { id: "backToRoot" }, fakeContext());
    assert.deepEqual(backOutcome, { then: { kind: "popToRoot" } });

    await plugin.start!({ target: "English", secondary: "None", paidUse: false }, fakeContext());
    const pending = plugin.query("merhaba", fakeContext());
    mock.timers.tick(TYPING_PAUSE_MS);
    await pending;

    const pushOutcome = await plugin.action!(
      { id: "translation" },
      { id: "chooseLanguage" },
      fakeContext(),
    );
    assert.equal(pushOutcome?.then?.kind, "push");
    if (pushOutcome?.then?.kind === "push" && pushOutcome.then.view.kind === "list") {
      assert.equal(pushOutcome.then.view.title, "Translate into");
      assert.equal(pushOutcome.then.view.filter, true);
      assert.equal(
        pushOutcome.then.view.rows.some((r) => r.id === "lang:tr"),
        false,
      );
      assert.ok(pushOutcome.then.view.rows.some((r) => r.id === "lang:fr"));
    }

    const toOutcome = await plugin.action!(
      { id: "lang:fr", view: "choose-language" },
      { id: "to", data: { code: "fr" } },
      fakeContext(),
    );
    assert.equal(toOutcome?.then?.kind, "replace");
    if (toOutcome?.then?.kind === "replace" && toOutcome.then.view.kind === "detail") {
      assert.equal(toOutcome.then.view.title, "Translation");
      assert.equal(toOutcome.then.view.markdown, "bonjour");
    }

    // Target setting stays English (chooseLanguage does not save settings).
    const afterEmpty = await plugin.query("", fakeContext());
    assert.equal(afterEmpty[0]!.subtitle, "Into English");
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("utf8ByteLength matches TextEncoder and keyless/rows work when TextEncoder is undefined", async () => {
  const realEnc = new TextEncoder();
  for (const s of ["ascii", "çay & ünlü", "日本語€", "😀🚀", "\ud800"]) {
    assert.equal(utf8ByteLength(s), realEnc.encode(s).length);
  }
  const g = globalThis as { TextEncoder?: unknown };
  const saved = g.TextEncoder;
  const stub = stubFetch([
    { method: "GET", url: `${KEYLESS_PREFIX}&q=hi`, status: 200, body: JSON.stringify([[["selam", "hi"]], null, "en"]) },
  ]);
  try {
    g.TextEncoder = undefined;
    const res = await createKeylessRoute().translate("hi", "auto", "en", fakeContext(), 8500);
    assert.equal(res.kind, "ok");
    assert.ok(buildGoogleTranslateWebUrl("en", "tr", "hello")?.includes("text=hello"));
    assert.equal(buildGoogleTranslateWebUrl("en", "tr", "a".repeat(9000)), undefined);
  } finally {
    g.TextEncoder = saved;
    stub.restore();
  }
});

test("decodeBasicEntities performs single-pass unescaping without double-decoding", () => {
  assert.equal(decodeBasicEntities("&amp;lt;script&amp;gt; &quot;&#39;"), "&lt;script&gt; \"'");
  const parsed = parseKeylessBody([[["ok", "src"]], null, "en", null, null, null, null, ["<b>&amp;lt;</b>", "&amp;lt;"]]);
  assert.equal(parsed?.correction, "&lt;");
});

test("target equal to secondary returns alreadyInTarget immediately without a second call", async () => {
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "English" });
  const stub = stubFetch([
    { method: "GET", url: `${KEYLESS_PREFIX}&q=hello`, status: 200, body: JSON.stringify([[["hello", "hello"]], null, "en"]) },
  ]);
  try {
    const res = await state.translateQuery("hello", fakeContext(), false);
    assert.equal(res.kind, "alreadyInTarget");
    assert.equal(stub.requests.length, 1);
  } finally {
    stub.restore();
  }
});

test("swap crossing 500k falls back to keyless when not resting and stops when resting or refused", async () => {
  const jan = Date.UTC(2026, 0, 15, 12, 0, 0);
  const ctx = fakeContext();
  await ctx.storage.set(monthStorageKey(jan), "499993");
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "Turkish", apiKey: "test-key-not-real", paidUse: false });

  const trUrl = "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=en&tl=tr&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8&q=hello";
  const stub = stubFetch([
    { method: "POST", url: KEYED_URL, status: 200, body: JSON.stringify({ data: { translations: [{ translatedText: "hello", detectedSourceLanguage: "en" }] } }) },
    { method: "GET", url: trUrl, status: 200, body: JSON.stringify([[["merhaba", "hello"]], null, "en"]) },
    { method: "POST", url: KEYED_URL, status: 200, body: JSON.stringify({ data: { translations: [{ translatedText: "hi", detectedSourceLanguage: "en" }] } }) },
    { method: "GET", url: trUrl.replace("q=hello", "q=hi"), status: 429, body: "limit" },
    { method: "POST", url: KEYED_URL, status: 200, body: JSON.stringify({ data: { translations: [{ translatedText: "a", detectedSourceLanguage: "en" }] } }) },
  ]);
  try {
    const ok = await state.translateQuery("hello", ctx, false, () => jan);
    assert.equal(ok.kind, "ok");
    if (ok.kind === "ok") {
      assert.equal(ok.usedKey, false);
      assert.equal(ok.freeFallbackCap, true);
      assert.equal(ok.text, "merhaba");
    }
    assert.equal(await readMonthlyUsage(ctx.storage, jan), 499_998);

    // 499_998 + 2 = 500_000 on primary (keyed), then swap crosses 500k and gets 429 on keyless.
    const stop = await state.translateQuery("hi", ctx, false, () => jan);
    assert.equal(stop.kind, "freeTierStop");

    // Resting skips keyless network call on swap fallback too (499_999 + 1 = 500_000 on primary).
    await ctx.storage.set(monthStorageKey(jan), "499999");
    const restStop = await state.translateQuery("a", ctx, false, () => jan + 1000);
    assert.equal(restStop.kind, "freeTierStop");
    assert.equal(stub.requests.length, 5);
  } finally {
    stub.restore();
  }
});

test("swap shares remaining 8500 ms budget with primary call", async () => {
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "Turkish" });
  const trUrl = "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=en&tl=tr&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8&q=slow";
  const stub = stubFetch([
    { method: "GET", url: `${KEYLESS_PREFIX}&q=slow`, status: 200, delayMs: 6000, body: JSON.stringify([[["slow", "slow"]], null, "en"]) },
    { method: "GET", url: trUrl, status: 200, delayMs: 4000, body: JSON.stringify([[["yavas", "slow"]], null, "en"]) },
  ]);
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    const pending = state.translateQuery("slow", fakeContext(), false);
    await Promise.resolve();
    mock.timers.tick(6000);
    for (let i = 0; i < 6; i += 1) await Promise.resolve();
    mock.timers.tick(2500);
    const res = await pending;
    assert.equal(res.kind, "timeout");
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("partial chunk usage records code points of completed chunks even when a later chunk fails", async () => {
  const jan = Date.UTC(2026, 0, 20, 12, 0, 0);
  const chunk1 = `${"😀".repeat(4500)}.`;
  const chunk2 = "b".repeat(1000);
  const ctx = fakeContext();
  const state = new TranslatorState();
  state.setSettings({ target: "English", secondary: "None", apiKey: "test-key-not-real", paidUse: false });
  const stub = stubFetch([
    { method: "POST", url: KEYED_URL, status: 200, body: JSON.stringify({ data: { translations: [{ translatedText: "t1", detectedSourceLanguage: "fr" }] } }) },
    { method: "POST", url: KEYED_URL, status: 503, body: "down" },
  ]);
  try {
    const res = await state.translateQuery(`${chunk1}\n\n${chunk2}`, ctx, false, () => jan);
    assert.equal(res.kind, "unavailable");
    assert.equal(await readMonthlyUsage(ctx.storage, jan), 4501);
  } finally {
    stub.restore();
  }
});

test("to action falls back to list view when ctx.views lacks detail", async () => {
  const plugin = createGoogleTranslatePlugin();
  const stub = stubFetch([
    { method: "GET", url: `${KEYLESS_PREFIX}&q=selam`, status: 200, body: JSON.stringify([[["hi", "selam"]], null, "tr"]) },
    { method: "GET", url: "https://translate.google.com/translate_a/single?client=dict-chrome-ex&sl=auto&tl=fr&hl=en&dt=t&dt=ld&dt=qca&dt=rm&ie=UTF-8&oe=UTF-8&q=selam", status: 200, body: JSON.stringify([[["salut", "selam"]], null, "tr"]) },
  ]);
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    await plugin.start!({ target: "English", secondary: "None", paidUse: false }, fakeContext({ views: ["list"] }));
    const p = plugin.query("selam", fakeContext({ views: ["list"] }));
    mock.timers.tick(TYPING_PAUSE_MS);
    await p;
    const outcome = await plugin.action!({ id: "lang:fr", view: "choose-language" }, { id: "to", data: { code: "fr" } }, fakeContext({ views: ["list"] }));
    assert.equal(outcome?.then?.kind, "replace");
    if (outcome?.then?.kind === "replace") {
      assert.equal(outcome.then.view.kind, "list");
      assert.equal(outcome.then.view.title, "Translation");
      if (outcome.then.view.kind === "list") {
        assert.equal(outcome.then.view.rows[0]!.title, "salut");
      }
    }
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});
