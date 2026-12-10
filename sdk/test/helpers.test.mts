import assert from "node:assert/strict";
import { mock, test } from "node:test";

import {
  credentialKind,
  currentCredentialEpoch,
  errorRow,
  failureOf,
  failureRow,
  fetchJson,
  fetchWithTimeout,
  foldForMatch,
  HttpError,
  isRetry,
  linkActions,
  LIST_MEMO_MS,
  markdownFromPlainText,
  memo,
  queryString,
  readSuggestions,
  RequestBudget,
  retryAfterMs,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  signedInFetch,
  type SignedInFetchResult,
  SignInRequiredError,
  SUGGEST_PAUSE_MS,
  SuggestionShapeError,
  TYPING_PAUSE_MS,
  waitForTypingPause,
  WRITE_TIMEOUT_MS,
} from "../types/helpers.mts";
import { fakeContext, stubFetch } from "../types/testing.mts";

test("fetchJson aborts on ctx.signal, times out via mock timers, clears timer, and throws HttpError", async () => {
  const originalFetch = globalThis.fetch;
  try {
    // 1. Aborts on ctx.signal
    globalThis.fetch = ((_url: string | URL, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        const sig = init?.signal;
        if (sig?.aborted) {
          reject(sig.reason);
          return;
        }
        sig?.addEventListener("abort", () => reject(sig.reason));
      })) as typeof fetch;

    const controller = new AbortController();
    const aborted = fetchJson("https://example.test/a", { signal: controller.signal });
    controller.abort(new DOMException("Cancelled", "AbortError"));
    await assert.rejects(aborted, (err: unknown) => err instanceof Error && err.name === "AbortError");

    // 2. Times out after 8000 ms with TimeoutError using mock timers
    mock.timers.enable({ apis: ["setTimeout", "Date"] });
    try {
      const timed = fetchJson("https://example.test/slow", { signal: new AbortController().signal });
      mock.timers.tick(8000);
      await assert.rejects(timed, (err: unknown) => err instanceof Error && err.name === "TimeoutError");

      // 3. Successful reply clears timer and returns JSON
      globalThis.fetch = (async () =>
        new Response(JSON.stringify({ ok: 42 }), {
          status: 200,
          headers: { "content-type": "application/json" },
        })) as typeof fetch;
      const value = await fetchJson<{ ok: number }>("https://example.test/ok", {
        signal: new AbortController().signal,
      });
      assert.deepEqual(value, { ok: 42 });
      mock.timers.tick(10_000);

      // 4. 404 throws HttpError with status 404
      globalThis.fetch = (async () => new Response("nope", { status: 404 })) as typeof fetch;
      await assert.rejects(
        fetchJson("https://example.test/missing", { signal: new AbortController().signal }),
        (err: unknown) => err instanceof HttpError && err.status === 404,
      );
    } finally {
      mock.timers.reset();
    }
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("errorRow builds exact row and isRetry identifies retry action", () => {
  const longMessage = "e".repeat(250);
  const row = errorRow(new Error(longMessage), "net-err");
  assert.deepEqual(row, {
    id: "net-err",
    title: "e".repeat(200),
    actions: [
      { kind: "run", id: "retry", title: "Retry" },
      { kind: "copyText", title: "Copy Error", text: "e".repeat(200) },
    ],
  });
  assert.equal(isRetry({ id: "retry" }), true);
  assert.equal(isRetry({ id: "other" }), false);
});

test("memo hits, expires, evicts oldest at 257 entries, and never caches failures", async () => {
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    let calls = 0;
    const load = memo(1000, async (key: string) => {
      calls += 1;
      if (key === "fail") {
        throw new Error("boom");
      }
      return `${key}:${calls}`;
    });

    assert.equal(await load("a"), "a:1");
    assert.equal(await load("a"), "a:1");
    assert.equal(calls, 1);

    // Expiry
    mock.timers.tick(1000);
    assert.equal(await load("a"), "a:2");
    assert.equal(calls, 2);

    // Failures are never cached
    await assert.rejects(() => load("fail"), /boom/);
    await assert.rejects(() => load("fail"), /boom/);
    assert.equal(calls, 4);

    // Eviction at 257 entries: oldest ("k0") is evicted
    let seq = 0;
    const bounded = memo(60_000, async (key: string) => {
      seq += 1;
      return `${key}#${seq}`;
    });
    for (let i = 0; i < 257; i += 1) {
      await bounded(`k${i}`);
    }
    assert.equal(seq, 257);
    // k1 is still cached
    assert.equal(await bounded("k1"), "k1#2");
    assert.equal(seq, 257);
    // k0 was evicted and reloads
    assert.equal(await bounded("k0"), "k0#258");
    assert.equal(seq, 258);

    // clear() drops cached entries in place
    bounded.clear();
    assert.equal(await bounded("k1"), "k1#259");
    assert.equal(seq, 259);
  } finally {
    mock.timers.reset();
  }
});

test("first-party defaults match expected millisecond and character thresholds", () => {
  assert.equal(TYPING_PAUSE_MS, 350);
  assert.equal(SUGGEST_PAUSE_MS, 150);
  assert.equal(SEARCH_MIN_CHARS, 2);
  assert.equal(SEARCH_MEMO_MS, 60_000);
  assert.equal(LIST_MEMO_MS, 60_000);
  assert.equal(WRITE_TIMEOUT_MS, 15_000);
});

test("waitForTypingPause resolves at ms, defaults to 350 ms, and rejects on abort with no leaked timer", async () => {
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    let resolved = false;
    const defaultPause = waitForTypingPause({ signal: new AbortController().signal }).then(() => {
      resolved = true;
    });
    mock.timers.tick(TYPING_PAUSE_MS - 1);
    await Promise.resolve();
    assert.equal(resolved, false);
    mock.timers.tick(1);
    await defaultPause;
    assert.equal(resolved, true);

    const ac = new AbortController();
    const aborted = waitForTypingPause({ signal: ac.signal }, 500);
    ac.abort(new DOMException("Newer keystroke", "AbortError"));
    await assert.rejects(aborted, (err: unknown) => err instanceof Error && err.name === "AbortError");
    mock.timers.tick(10_000);

    const preAborted = new AbortController();
    preAborted.abort();
    await assert.rejects(
      waitForTypingPause({ signal: preAborted.signal }),
      (err: unknown) => err instanceof Error && err.name === "AbortError",
    );
  } finally {
    mock.timers.reset();
  }
});

test("fetchWithTimeout returns non-2xx responses and times out with TimeoutError", async () => {
  const stub = stubFetch([
    { method: "GET", url: "https://example.test/missing", status: 404, body: "nope" },
    { method: "GET", url: "https://example.test/slow", status: 200, body: "late", delayMs: 2000 },
  ]);
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    const res = await fetchWithTimeout(
      "https://example.test/missing",
      {},
      { signal: new AbortController().signal },
      500,
    );
    assert.equal(res.status, 404);
    assert.equal(await res.text(), "nope");

    const slow = fetchWithTimeout(
      "https://example.test/slow",
      {},
      { signal: new AbortController().signal },
      500,
    );
    mock.timers.tick(500);
    await assert.rejects(slow, (err: unknown) => err instanceof Error && err.name === "TimeoutError");
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("markdownFromPlainText escapes ASCII punctuation and turns intra-paragraph newlines into hard breaks", () => {
  assert.equal(
    markdownFromPlainText("*a* _b_ [c](d) # e"),
    "\\*a\\* \\_b\\_ \\[c\\]\\(d\\) \\# e",
  );
  assert.equal(markdownFromPlainText("1. f"), "1\\. f");
  assert.equal(markdownFromPlainText("line 1\nline 2\nline 3"), "line 1\\\nline 2\\\nline 3");
  assert.equal(markdownFromPlainText("para 1\n\npara 2"), "para 1\n\npara 2");
  assert.equal(markdownFromPlainText("tail\\"), "tail\\\\");
  assert.equal(markdownFromPlainText("a\\\nb"), "a\\\\\\\nb");
  assert.equal(markdownFromPlainText("    *hello*"), "\u00A0\u00A0\u00A0\u00A0\\*hello\\*");
  assert.equal(markdownFromPlainText("\t*hello*"), "\u00A0\\*hello\\*");
  assert.equal(markdownFromPlainText("hello\n   "), "hello\n");
  assert.equal(markdownFromPlainText("hello\n   \nworld"), "hello\n\nworld");
});

test("retryAfterMs reads delta-seconds and HTTP-dates and ignores garbage", () => {
  const nowMs = Date.UTC(2026, 10, 29, 12, 0, 0);
  const secsRes = new Response("", { headers: { "retry-after": "42" } });
  assert.equal(retryAfterMs(secsRes, nowMs), 42_000);

  const zeroRes = new Response("", { headers: { "retry-after": "0" } });
  assert.equal(retryAfterMs(zeroRes, nowMs), 0);

  const futureDate = new Date(nowMs + 15_000).toUTCString();
  const dateRes = new Response("", { headers: { "retry-after": futureDate } });
  assert.equal(retryAfterMs(dateRes, nowMs), 15_000);

  const pastDate = new Date(nowMs - 5_000).toUTCString();
  assert.equal(retryAfterMs(new Response("", { headers: { "retry-after": pastDate } }), nowMs), 0);

  for (const garbage of ["", "-5", "1.5", "not-a-date", "later", "1e308", "9".repeat(308)]) {
    const badRes = new Response("", { headers: { "retry-after": garbage } });
    assert.equal(retryAfterMs(badRes, nowMs), undefined);
  }
  assert.equal(retryAfterMs(new Response("")), undefined);
});

test("RequestBudget enforces rolling window, refuses 31st call, and frees after window", () => {
  const budgetA = RequestBudget(30, 60_000);
  const budgetB = new RequestBudget(2, 1_000);
  for (let i = 0; i < 30; i += 1) {
    assert.deepEqual(budgetA.take(1_000 + i * 100), { ok: true });
  }
  assert.deepEqual(budgetA.take(5_000), { ok: false, readyAtMs: 61_000 });
  assert.deepEqual(budgetA.take(60_999), { ok: false, readyAtMs: 61_000 });
  assert.deepEqual(budgetA.take(61_000), { ok: true });

  assert.deepEqual(budgetB.take(100), { ok: true });
  assert.deepEqual(budgetB.take(200), { ok: true });
  assert.deepEqual(budgetB.take(500), { ok: false, readyAtMs: 1100 });
  assert.deepEqual(budgetB.take(1100), { ok: true });
});

test("queryString preserves key order, skips undefined, repeats arrays, and encodes reserved chars", () => {
  assert.equal(queryString({ a: undefined, b: undefined }), "");
  assert.equal(
    queryString({
      client: "dict-chrome-ex",
      dt: ["t", "ld", "rm"],
      skip: undefined,
      q: "çay & ünlü?",
      page: 2,
    }),
    "?client=dict-chrome-ex&dt=t&dt=ld&dt=rm&q=%C3%A7ay%20%26%20%C3%BCnl%C3%BC%3F&page=2",
  );
});

test("failureOf maps status classes, TimeoutError, and network errors", () => {
  const nowMs = 1_000_000;
  assert.deepEqual(failureOf(new Response("", { status: 401 }), nowMs), { kind: "tokenRefused" });
  assert.deepEqual(failureOf(new Response("", { status: 403 }), nowMs), { kind: "noAccess" });
  assert.deepEqual(failureOf(new Response("", { status: 404 }), nowMs), { kind: "notFound" });
  assert.deepEqual(
    failureOf(new Response("", { status: 429, headers: { "retry-after": "12" } }), nowMs),
    { kind: "rateLimited", readyAtMs: nowMs + 12_000 },
  );
  assert.deepEqual(failureOf(new Response("", { status: 422 }), nowMs), { kind: "refused" });
  assert.deepEqual(failureOf(new Response("", { status: 503 }), nowMs), { kind: "unavailable" });
  assert.deepEqual(failureOf(new HttpError(502), nowMs), { kind: "unavailable" });
  assert.deepEqual(failureOf(new DOMException("Timed out", "TimeoutError"), nowMs), {
    kind: "unavailable",
  });
  assert.deepEqual(failureOf(new TypeError("fetch failed"), nowMs), { kind: "offline" });
});

test("failureRow builds exact rows for every failure kind", () => {
  const nowMs = 10_000;
  assert.deepEqual(failureRow("Linear", { kind: "tokenRefused" }, nowMs), {
    id: "error",
    title: "Linear refused the token",
    subtitle: "Paste a new token in settings",
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "run", id: "retry", title: "Retry" },
    ],
  });
  assert.deepEqual(
    failureRow("GitHub", { kind: "noAccess", detail: "The token can't read this repository" }, nowMs),
    {
      id: "error",
      title: "No access in GitHub",
      subtitle: "The token can't read this repository",
      actions: [
        { kind: "openSettings", title: "Open Settings" },
        { kind: "run", id: "retry", title: "Retry" },
      ],
    },
  );
  assert.deepEqual(failureRow("GitHub", { kind: "rateLimited", readyAtMs: nowMs + 39_100 }, nowMs), {
    id: "error",
    title: "GitHub asks to wait",
    subtitle: "Ready in 40 s",
    actions: [{ kind: "run", id: "retry", title: "Retry" }],
  });
  assert.deepEqual(failureRow("Notion", { kind: "unavailable" }, nowMs), {
    id: "error",
    title: "Notion is not answering",
    subtitle: "Try again in a moment",
    actions: [{ kind: "run", id: "retry", title: "Retry" }],
  });
  assert.deepEqual(failureRow("Todoist", { kind: "offline" }, nowMs), {
    id: "error",
    title: "Can't reach Todoist",
    subtitle: "Check your connection",
    actions: [{ kind: "run", id: "retry", title: "Retry" }],
  });
  assert.deepEqual(failureRow("Linear", { kind: "notFound" }, nowMs), {
    id: "error",
    title: "Not found in Linear",
    subtitle: "It may have been deleted or moved",
    actions: [{ kind: "run", id: "retry", title: "Retry" }],
  });
  assert.deepEqual(failureRow("Todoist", { kind: "refused" }, nowMs), {
    id: "error",
    title: "Todoist did not accept this",
    subtitle: "Open it in Todoist to see why",
    actions: [{ kind: "run", id: "retry", title: "Retry" }],
  });
});

test("readSuggestions parses OpenSearch 1.1 tuples, trims, drops empty, caps at 10, and throws on bad shape", () => {
  const google = [
    "flash",
    [
      " flash ",
      "",
      "   ",
      "flashcards",
      "flash launcher",
      "four",
      "five",
      "six",
      "seven",
      "eight",
      "nine",
      "ten",
      "eleven",
      "twelve",
    ],
    [],
    { "google:suggestsubtypes": [[512]] },
  ];
  assert.deepEqual(readSuggestions(google), [
    "flash",
    "flashcards",
    "flash launcher",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
  ]);
  const ddg = ["tea", ["tea tree oil", "teapot"], ["desc"], ["https://duckduckgo.com/?q=tea"]];
  assert.deepEqual(readSuggestions(ddg), ["tea tree oil", "teapot"]);

  for (const invalid of [{}, ["a"], ["a", "b"], ["a", [1]], [null, ["x"]]]) {
    assert.throws(() => readSuggestions(invalid), (err: unknown) => err instanceof SuggestionShapeError);
  }
});

test("linkActions returns primary target, alternate target, and Copy URL in order", () => {
  assert.deepEqual(linkActions("https://example.com/q", "Search Google", "Flash"), [
    { kind: "openUrl", title: "Search Google", url: "https://example.com/q", target: "panel" },
    { kind: "openUrl", title: "Open in Browser", url: "https://example.com/q", target: "browser" },
    { kind: "copyText", title: "Copy URL", text: "https://example.com/q" },
  ]);
  assert.deepEqual(linkActions("https://example.com/q", undefined, "Browser"), [
    { kind: "openUrl", title: "Open in Browser", url: "https://example.com/q", target: "browser" },
    { kind: "openUrl", title: "Open in Flash", url: "https://example.com/q", target: "panel" },
    { kind: "copyText", title: "Copy URL", text: "https://example.com/q" },
  ]);
});

test("stubFetch matches method+url, records headers and body, throws on unmatched; fakeContext isolates state", async () => {
  const stub = stubFetch([
    {
      method: "POST",
      url: "https://api.example.test/v1",
      status: 201,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ created: true }),
    },
  ]);
  try {
    const res = await fetch("https://api.example.test/v1", {
      method: "POST",
      headers: { "X-Api-Key": "test-key-not-real", "Content-Type": "application/json" },
      body: "{\"hello\":\"world\"}",
    });
    assert.equal(res.status, 201);
    assert.deepEqual(await res.json(), { created: true });
    assert.equal(stub.requests.length, 1);
    assert.equal(stub.requests[0]!.headers["x-api-key"], "test-key-not-real");
    assert.equal(stub.requests[0]!.body, "{\"hello\":\"world\"}");
    await assert.rejects(() => fetch("https://api.example.test/v1", { method: "POST" }), /unexpected/);
  } finally {
    stub.restore();
  }

  const ctx = fakeContext({
    views: ["list"],
    actions: ["openUrl"],
    settings: { target: "Turkish" },
    os: "windows",
  });
  assert.equal(ctx.os, "windows");
  assert.deepEqual(ctx.views, ["list"]);
  await ctx.storage.set("k", "v");
  assert.equal(await ctx.storage.get("k"), "v");
  assert.deepEqual(await ctx.storage.keys(), ["k"]);
  ctx.log("info", "ok");
  ctx.update([{ id: "r", title: "T" }]);
  assert.equal(ctx.logs.length, 1);
  assert.equal(ctx.updates.length, 1);
  ctx.abort();
  assert.equal(ctx.signal.aborted, true);
});

test("fetchWithTimeout and waitForTypingPause fall back cleanly when globalThis.DOMException is undefined", async () => {
  const g = globalThis as { DOMException?: unknown };
  const originalDomException = g.DOMException;
  const originalFetch = globalThis.fetch;
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    g.DOMException = undefined;
    globalThis.fetch = ((_url: string | URL, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => reject(init.signal?.reason));
      })) as typeof fetch;

    const timed = fetchWithTimeout("https://example.test/slow", {}, { signal: new AbortController().signal }, 100);
    mock.timers.tick(100);
    await assert.rejects(
      timed,
      (err: unknown) => err instanceof Error && err.name === "TimeoutError",
    );

    const ac = new AbortController();
    const paused = waitForTypingPause({ signal: ac.signal }, 350);
    ac.abort();
    await assert.rejects(
      paused,
      (err: unknown) => err instanceof Error && err.name === "AbortError",
    );
  } finally {
    mock.timers.reset();
    globalThis.fetch = originalFetch;
    g.DOMException = originalDomException;
  }
});

test("signedInFetch sends Bearer token, retries once on 401, and maps repeated 401 to SignInRequiredError", async () => {
  const ctxOk = fakeContext({
    auth: [
      { accessToken: "test-token-not-real-1", scopes: ["read"] },
      { accessToken: "test-token-not-real-2", scopes: ["read"] },
    ],
  });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.example.test/me",
      status: 401,
      body: "expired",
    },
    {
      method: "GET",
      url: "https://api.example.test/me",
      status: 200,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: "u1" }),
    },
  ]);
  try {
    const res = await signedInFetch(ctxOk, "https://api.example.test/me", {
      headers: { "X-Trace": "1", Authorization: "Bearer stale-caller" },
    });
    assert.equal(res.status, 200);
    assert.deepEqual(await res.json(), { id: "u1" });
    assert.deepEqual(ctxOk.authCalls, [{ refresh: false }, { refresh: true }]);
    assert.equal(stub.requests.length, 2);
    assert.equal(stub.requests[0]!.headers["authorization"], "Bearer test-token-not-real-1");
    assert.equal(stub.requests[0]!.headers["x-trace"], "1");
    assert.equal(stub.requests[1]!.headers["authorization"], "Bearer test-token-not-real-2");
  } finally {
    stub.restore();
  }

  const ctxDouble401 = fakeContext({
    auth: [
      { accessToken: "test-token-not-real-1" },
      { accessToken: "test-token-not-real-2" },
    ],
  });
  const doubleFail = stubFetch([
    { method: "GET", url: "https://api.example.test/me", status: 401 },
    { method: "GET", url: "https://api.example.test/me", status: 401 },
  ]);
  try {
    await assert.rejects(
      () => signedInFetch(ctxDouble401, "https://api.example.test/me"),
      (err: unknown) => err instanceof SignInRequiredError && err.code === -32007,
    );
    assert.deepEqual(ctxDouble401.authCalls, [{ refresh: false }, { refresh: true }]);
    assert.equal(doubleFail.requests.length, 2);
  } finally {
    doubleFail.restore();
  }
});

test("signedInFetch respects retryOnAuthFailure, skips non-auth errors, and handles custom Slack body checks", async () => {
  const ctxNoRetry = fakeContext({ auth: { accessToken: "test-token-not-real-1" } });
  const stubNoRetry = stubFetch([
    { method: "POST", url: "https://api.example.test/post", status: 401 },
  ]);
  try {
    await assert.rejects(
      () =>
        signedInFetch(
          ctxNoRetry,
          "https://api.example.test/post",
          { method: "POST" },
          { retryOnAuthFailure: false },
        ),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    assert.deepEqual(ctxNoRetry.authCalls, [{ refresh: false }]);
    assert.equal(stubNoRetry.requests.length, 1);
  } finally {
    stubNoRetry.restore();
  }

  const ctxRateLimit = fakeContext({ auth: { accessToken: "test-token-not-real-1" } });
  const stubRateLimit = stubFetch([
    { method: "GET", url: "https://api.example.test/items", status: 429 },
  ]);
  try {
    const res = await signedInFetch(ctxRateLimit, "https://api.example.test/items");
    assert.equal(res.status, 429);
    assert.deepEqual(ctxRateLimit.authCalls, [{ refresh: false }]);
  } finally {
    stubRateLimit.restore();
  }

  const ctxMissing = fakeContext({ auth: "signInRequired" });
  const stubMissing = stubFetch([]);
  try {
    await assert.rejects(
      () => signedInFetch(ctxMissing, "https://api.example.test/items"),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    assert.deepEqual(ctxMissing.authCalls, [{ refresh: false }]);
    assert.equal(stubMissing.requests.length, 0);
  } finally {
    stubMissing.restore();
  }

  const ctxSlack = fakeContext({
    auth: [
      { accessToken: "test-token-not-real-slack-1" },
      { accessToken: "test-token-not-real-slack-2" },
    ],
  });
  const stubSlack = stubFetch([
    {
      method: "POST",
      url: "https://slack.com/api/search.messages",
      status: 200,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ ok: false, error: "invalid_auth" }),
    },
    {
      method: "POST",
      url: "https://slack.com/api/search.messages",
      status: 200,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ ok: true, messages: { matches: [] } }),
    },
  ]);
  const isSlackAuthFailure = (_res: Response, bodyText: string): boolean => {
    try {
      const parsed = JSON.parse(bodyText) as { ok?: unknown; error?: unknown };
      return parsed.ok === false && parsed.error === "invalid_auth";
    } catch {
      return false;
    }
  };
  try {
    const res = await signedInFetch(
      ctxSlack,
      "https://slack.com/api/search.messages",
      { method: "POST" },
      { isAuthFailure: isSlackAuthFailure },
    );
    assert.equal(res.status, 200);
    assert.deepEqual(await res.json(), { ok: true, messages: { matches: [] } });
    assert.deepEqual(ctxSlack.authCalls, [{ refresh: false }, { refresh: true }]);
  } finally {
    stubSlack.restore();
  }
});

test("failureOf and failureRow support SignInRequiredError and signIn credential phrasing", () => {
  const nowMs = 10_000;
  assert.deepEqual(failureOf(new SignInRequiredError(), nowMs), { kind: "signInRequired" });
  const capErr = Object.assign(new Error("sign in needed"), { code: "SIGN_IN_REQUIRED" });
  assert.deepEqual(failureOf(capErr, nowMs), { kind: "signInRequired" });

  assert.deepEqual(failureRow("Spotify", { kind: "signInRequired" }, nowMs, "signIn"), {
    id: "error",
    title: "Sign in to Spotify again",
    subtitle: "Your sign-in ended or was revoked",
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "run", id: "retry", title: "Retry" },
    ],
  });
  assert.deepEqual(failureRow("Slack", { kind: "tokenRefused" }, nowMs, "signIn"), {
    id: "error",
    title: "Sign in to Slack again",
    subtitle: "Your sign-in ended or was revoked",
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "run", id: "retry", title: "Retry" },
    ],
  });
  assert.equal(
    failureRow("Spotify", { kind: "noAccess" }, nowMs, "signIn").subtitle,
    "Check what your sign-in can access",
  );
  assert.deepEqual(failureRow("Notion", { kind: "signInRequired" }, nowMs, "none"), {
    id: "error",
    title: "Sign in to Notion",
    subtitle: "Open settings to sign in",
    actions: [{ kind: "openSettings", title: "Open Settings" }],
  });
  assert.deepEqual(
    failureRow("Linear", { kind: "signInRequired", detail: "Or paste an API key in settings" }, nowMs, "none"),
    {
      id: "error",
      title: "Sign in to Linear",
      subtitle: "Or paste an API key in settings",
      actions: [{ kind: "openSettings", title: "Open Settings" }],
    },
  );
  assert.deepEqual(failureRow("GitHub", { kind: "tokenRefused" }, nowMs, "none"), {
    id: "error",
    title: "Sign in to GitHub",
    subtitle: "Open settings to sign in",
    actions: [{ kind: "openSettings", title: "Open Settings" }],
  });
});

test("signedInFetch with pasted option uses signIn first, falls back on SignInRequiredError, respects retryOnAuthFailure, and preserves overload", async () => {
  // 1. Sign-in wins over pasted token; without pasted returns Response, with pasted returns { response, credential }.
  const ctxSignIn = fakeContext({ auth: { accessToken: "test-token-not-real-oauth" } });
  const stubSignIn = stubFetch([
    { method: "GET", url: "https://api.example.test/v1", status: 200, body: "one" },
    { method: "GET", url: "https://api.example.test/v2", status: 200, body: "two" },
  ]);
  try {
    const plainRes: Response = await signedInFetch(ctxSignIn, "https://api.example.test/v1");
    assert.equal(plainRes.status, 200);
    assert.equal(await plainRes.text(), "one");

    const wrappedRes: SignedInFetchResult = await signedInFetch(
      ctxSignIn,
      "https://api.example.test/v2",
      {},
      { pasted: { token: "test-token-not-real-pasted", header: (t) => `Token ${t}` } },
    );
    assert.equal(wrappedRes.credential, "signIn");
    assert.equal(wrappedRes.response.status, 200);
    assert.equal(await wrappedRes.response.text(), "two");
    assert.equal(stubSignIn.requests[1]!.headers["authorization"], "Bearer test-token-not-real-oauth");
  } finally {
    stubSignIn.restore();
  }

  // 2. Initial SignInRequiredError falls back to pasted header; 401 on pasted is returned as token credential.
  const ctxSignedOut = fakeContext({ auth: "signInRequired" });
  const stubPasted = stubFetch([
    { method: "GET", url: "https://api.example.test/data", status: 200, body: "ok" },
    { method: "GET", url: "https://api.example.test/bad", status: 401, body: "bad" },
  ]);
  try {
    const okRes = await signedInFetch(
      ctxSignedOut,
      "https://api.example.test/data",
      {},
      { pasted: { token: "test-token-not-real-key", header: (t) => t } },
    );
    assert.equal(okRes.credential, "token");
    assert.equal(stubPasted.requests[0]!.headers["authorization"], "test-token-not-real-key");

    const refusedRes = await signedInFetch(
      ctxSignedOut,
      "https://api.example.test/bad",
      {},
      { pasted: { token: "test-token-not-real-key", header: (t) => t } },
    );
    assert.equal(refusedRes.credential, "token");
    assert.equal(refusedRes.response.status, 401);
  } finally {
    stubPasted.restore();
  }

  // 3. 401 on sign-in -> forced refresh returns SignInRequiredError -> read retries once with pasted token.
  const ctxExpiredRefresh = fakeContext({
    auth: [{ accessToken: "test-token-not-real-stale" }, "signInRequired"],
  });
  const stubRefreshFallback = stubFetch([
    { method: "GET", url: "https://api.example.test/read", status: 401 },
    { method: "GET", url: "https://api.example.test/read", status: 200, body: "fallback" },
  ]);
  try {
    const res = await signedInFetch(
      ctxExpiredRefresh,
      "https://api.example.test/read",
      {},
      { pasted: { token: "test-token-not-real-pasted", header: (t) => `Bearer ${t}` } },
    );
    assert.equal(res.credential, "token");
    assert.equal(await res.response.text(), "fallback");
    assert.deepEqual(ctxExpiredRefresh.authCalls, [{ refresh: false }, { refresh: true }]);
    assert.equal(stubRefreshFallback.requests.length, 2);
    assert.equal(stubRefreshFallback.requests[0]!.headers["authorization"], "Bearer test-token-not-real-stale");
    assert.equal(stubRefreshFallback.requests[1]!.headers["authorization"], "Bearer test-token-not-real-pasted");
  } finally {
    stubRefreshFallback.restore();
  }

  // 4. Write with retryOnAuthFailure: false does NOT retry with forced refresh or pasted token.
  const ctxNoRetryWrite = fakeContext({
    auth: [{ accessToken: "test-token-not-real-stale" }, "signInRequired"],
  });
  const stubNoRetryWrite = stubFetch([
    { method: "POST", url: "https://api.example.test/create", status: 401 },
  ]);
  try {
    await assert.rejects(
      () =>
        signedInFetch(
          ctxNoRetryWrite,
          "https://api.example.test/create",
          { method: "POST" },
          {
            retryOnAuthFailure: false,
            pasted: { token: "test-token-not-real-pasted", header: (t) => `Bearer ${t}` },
          },
        ),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    assert.deepEqual(ctxNoRetryWrite.authCalls, [{ refresh: false }]);
    assert.equal(stubNoRetryWrite.requests.length, 1);
  } finally {
    stubNoRetryWrite.restore();
  }

  // 5. Neither credential sends nothing and throws SignInRequiredError.
  const ctxNone = fakeContext({ auth: "signInRequired" });
  const stubNone = stubFetch([]);
  try {
    await assert.rejects(
      () =>
        signedInFetch(
          ctxNone,
          "https://api.example.test/items",
          {},
          { pasted: { token: "", header: (t) => `Bearer ${t}` } },
        ),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    assert.equal(stubNone.requests.length, 0);
  } finally {
    stubNone.restore();
  }

  // 6. NETWORK/BUSY error from ctx.auth.token() is thrown and never falls back to pasted token.
  const stubNet = stubFetch([]);
  const netCtx = fakeContext();
  netCtx.auth.token = async () => {
    throw Object.assign(new Error("offline"), { code: "NETWORK" });
  };
  try {
    await assert.rejects(
      () =>
        signedInFetch(
          netCtx,
          "https://api.example.test/items",
          {},
          { pasted: { token: "test-token-not-real-pasted", header: (t) => `Bearer ${t}` } },
        ),
      (err: unknown) => (err as { code?: unknown }).code === "NETWORK",
    );
    assert.equal(stubNet.requests.length, 0);
  } finally {
    stubNet.restore();
  }
});

test("credentialKind tracks kind, scopes without token leaks, and monotonic credentialEpoch across transitions", async () => {
  const ctxFirst = fakeContext({
    auth: { accessToken: "test-token-not-real-a", scopes: ["repo", "notifications"] },
  });
  const first = await credentialKind(ctxFirst, "test-token-not-real-pasted");
  assert.equal(first.kind, "signIn");
  assert.deepEqual(first.scopes, ["repo", "notifications"]);
  assert.equal(JSON.stringify(first).includes("test-token-not-real-a"), false);

  // Repeating identical credential keeps the same epoch.
  const same = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-a", scopes: ["repo", "notifications"] } }),
    "test-token-not-real-pasted",
  );
  assert.equal(same.epoch, first.epoch);

  // Switching to another OAuth account advances epoch.
  const switched = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-b", scopes: ["repo"] } }),
    "test-token-not-real-pasted",
  );
  assert.equal(switched.kind, "signIn");
  assert.deepEqual(switched.scopes, ["repo"]);
  assert.ok(switched.epoch > first.epoch);

  // Signing out falls back to pasted token and advances epoch.
  const signedOut = await credentialKind(
    fakeContext({ auth: "signInRequired" }),
    "test-token-not-real-pasted",
  );
  assert.equal(signedOut.kind, "token");
  assert.equal(signedOut.scopes, undefined);
  assert.ok(signedOut.epoch > switched.epoch);

  // Changing pasted token advances epoch.
  const nextPasted = await credentialKind(
    fakeContext({ auth: "signInRequired" }),
    "test-token-not-real-pasted-2",
  );
  assert.equal(nextPasted.kind, "token");
  assert.ok(nextPasted.epoch > signedOut.epoch);

  // Clearing pasted token yields "none" and advances epoch without any fetch.
  const stub = stubFetch([]);
  try {
    const none = await credentialKind(fakeContext({ auth: "signInRequired" }), "   ");
    assert.equal(none.kind, "none");
    assert.ok(none.epoch > nextPasted.epoch);
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }

  // 401 refresh inside signedInFetch advances the sign-in epoch so rotated tokens or changed
  // scopes never stay hidden under a stale marker.
  const beforeRefresh = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-stale", scopes: ["repo"] } }),
  );
  const refreshCtx = fakeContext({
    auth: [
      { accessToken: "test-token-not-real-stale", scopes: ["repo"] },
      { accessToken: "test-token-not-real-fresh", scopes: ["repo"] },
    ],
  });
  const refreshStub = stubFetch([
    { method: "GET", url: "https://api.example.test/refresh-epoch", status: 401 },
    { method: "GET", url: "https://api.example.test/refresh-epoch", status: 200, body: "ok" },
  ]);
  try {
    await signedInFetch(refreshCtx, "https://api.example.test/refresh-epoch");
    const afterRefresh = await credentialKind(
      fakeContext({ auth: { accessToken: "test-token-not-real-fresh", scopes: ["repo"] } }),
    );
    assert.equal(afterRefresh.epoch, beforeRefresh.epoch + 1);
  } finally {
    refreshStub.restore();
  }
});

test("signedInFetch 401 refresh advances credentialEpoch on scope changes and sign-in-only sign-out clears marker", async () => {
  // 1. 401 refresh returning changed scopes advances credentialEpoch immediately.
  const beforeScopeRefresh = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-scope-a", scopes: ["repo"] } }),
  );
  const scopeRefreshCtx = fakeContext({
    auth: [
      { accessToken: "test-token-not-real-scope-a", scopes: ["repo"] },
      { accessToken: "test-token-not-real-scope-b", scopes: ["repo", "notifications"] },
    ],
  });
  const scopeStub = stubFetch([
    { method: "GET", url: "https://api.example.test/scope-refresh", status: 401 },
    { method: "GET", url: "https://api.example.test/scope-refresh", status: 200, body: "ok" },
  ]);
  try {
    await signedInFetch(scopeRefreshCtx, "https://api.example.test/scope-refresh");
    assert.equal(currentCredentialEpoch(), beforeScopeRefresh.epoch + 1);
    const afterScopeRefresh = await credentialKind(
      fakeContext({
        auth: { accessToken: "test-token-not-real-scope-b", scopes: ["repo", "notifications"] },
      }),
    );
    assert.equal(afterScopeRefresh.epoch, beforeScopeRefresh.epoch + 1);
    assert.deepEqual(afterScopeRefresh.scopes, ["repo", "notifications"]);

    // Returning to Account A after refresh still advances epoch instead of staying masked.
    const backToA = await credentialKind(
      fakeContext({ auth: { accessToken: "test-token-not-real-scope-a", scopes: ["repo"] } }),
    );
    assert.equal(backToA.epoch, afterScopeRefresh.epoch + 1);
  } finally {
    scopeStub.restore();
  }

  // 2. Sign-in-only caller (no pasted) hitting initial SignInRequiredError clears old token marker and advances epoch.
  const signedInOne = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-only-1", scopes: ["read"] } }),
  );
  const noFetchStub = stubFetch([]);
  try {
    await assert.rejects(
      () => signedInFetch(fakeContext({ auth: "signInRequired" }), "https://api.example.test/me"),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    assert.equal(currentCredentialEpoch(), signedInOne.epoch + 1);
    const noneInfo = await credentialKind(fakeContext({ auth: "signInRequired" }));
    assert.equal(noneInfo.kind, "none");
    assert.equal(noneInfo.epoch, signedInOne.epoch + 1);

    // Re-presenting the old token sees the cleared marker and advances epoch again.
    const reSignedOne = await credentialKind(
      fakeContext({ auth: { accessToken: "test-token-not-real-only-1", scopes: ["read"] } }),
    );
    assert.equal(reSignedOne.epoch, noneInfo.epoch + 1);
  } finally {
    noFetchStub.restore();
  }

  // 3. Sign-in-only caller hitting SignInRequiredError during 401 refresh clears old token marker and advances epoch.
  const signedInTwo = await credentialKind(
    fakeContext({ auth: { accessToken: "test-token-not-real-only-2", scopes: ["read"] } }),
  );
  const refreshSignOutStub = stubFetch([
    { method: "GET", url: "https://api.example.test/me", status: 401 },
  ]);
  try {
    await assert.rejects(
      () =>
        signedInFetch(
          fakeContext({
            auth: [{ accessToken: "test-token-not-real-only-2", scopes: ["read"] }, "signInRequired"],
          }),
          "https://api.example.test/me",
        ),
      (err: unknown) => err instanceof SignInRequiredError,
    );
    const noneAfterRefresh = await credentialKind(fakeContext({ auth: "signInRequired" }));
    assert.equal(noneAfterRefresh.kind, "none");
    assert.equal(noneAfterRefresh.epoch, signedInTwo.epoch + 1);

    const reSignedTwo = await credentialKind(
      fakeContext({ auth: { accessToken: "test-token-not-real-only-2", scopes: ["read"] } }),
    );
    assert.equal(reSignedTwo.epoch, noneAfterRefresh.epoch + 1);
  } finally {
    refreshSignOutStub.restore();
  }
});

test("foldForMatch folds Turkish I/i, accents, and case with and without String.prototype.normalize", () => {
  assert.equal(foldForMatch("İstanbul"), "istanbul");
  assert.equal(foldForMatch("istanbul"), "istanbul");
  assert.equal(foldForMatch("ISTANBUL"), "istanbul");
  assert.equal(foldForMatch("Çağrı Işık"), "cagri isik");
  assert.equal(foldForMatch("Straße Naïve"), "strasse naive");

  const proto = String.prototype as { normalize?: unknown };
  const originalNormalize = proto.normalize;
  try {
    proto.normalize = undefined;
    assert.equal(foldForMatch("İstanbul"), "istanbul");
    assert.equal(foldForMatch("Çağrı Işık"), "cagri isik");
    assert.equal(foldForMatch("Café Naïve"), "cafe naive");
  } finally {
    proto.normalize = originalNormalize;
  }
});
