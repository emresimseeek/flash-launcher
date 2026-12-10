import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { Plugin } from "#flash";
import { SUGGEST_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import rawPlugin from "../main.ts";
import { filterSuggestions, resolveEngine } from "../src/engines.ts";

const plugin: Plugin = rawPlugin;

test("queryString builds RFC 3986 safe search URLs for non-ASCII text", () => {
  const google = resolveEngine("Google");
  assert.equal(
    google.searchUrl("çay & ünlü"),
    "https://www.google.com/search?q=%C3%A7ay%20%26%20%C3%BCnl%C3%BC",
  );
  const ddg = resolveEngine("DuckDuckGo");
  assert.equal(
    ddg.suggestUrl("çay & ünlü"),
    "https://duckduckgo.com/ac/?q=%C3%A7ay%20%26%20%C3%BCnl%C3%BC&type=list",
  );
});

test("filterSuggestions drops duplicate query string and caps at 8", () => {
  const result = filterSuggestions("Rust", [
    "rust",
    "rust lang",
    "  ",
    "Rust Book",
    "rust book",
    "cargo",
    "crates",
    "tokio",
    "serde",
    "clippy",
    "rustfmt",
    "miri",
  ]);
  assert.equal(result.length, 8);
  assert.deepEqual(result, [
    "rust lang",
    "Rust Book",
    "cargo",
    "crates",
    "tokio",
    "serde",
    "clippy",
    "rustfmt",
  ]);
});

test("query returns direct row plus capped suggestions after debounce", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://suggestqueries.google.com/complete/search?client=firefox&q=weather",
      status: 200,
      body: JSON.stringify([
        "weather",
        ["weather", "weather istanbul", "weather forecast"],
      ]),
    },
  ]);

  try {
    const ctx = fakeContext();
    await plugin.start?.({ engine: "Google", suggestions: true, opensIn: "Flash" }, ctx);
    const pending = Promise.resolve(plugin.query("weather", ctx));

    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const rowsAns = await pending;
    const rows = Array.isArray(rowsAns) ? rowsAns : rowsAns.rows;
    assert.equal(rows.length, 3);
    assert.equal(rows[0]?.id, "web-direct");
    assert.equal(rows[1]?.title, "weather istanbul");
    assert.equal(rows[2]?.title, "weather forecast");
    assert.equal(ctx.logs.length, 0);
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("aborting during typing pause makes zero network requests", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const calls: string[] = [];
  const originalFetch = globalThis.fetch;
  globalThis.fetch = (async (input: string | URL) => {
    calls.push(String(input));
    throw new Error("unexpected network call");
  }) as typeof fetch;

  try {
    const ctx = fakeContext();
    await plugin.start?.({ engine: "Google", suggestions: true, opensIn: "Flash" }, ctx);
    const pending = Promise.resolve(plugin.query("abortme", ctx));
    await Promise.resolve();
    ctx.abort();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const rowsAns = await pending;
    const rows = Array.isArray(rowsAns) ? rowsAns : rowsAns.rows;
    assert.ok(rows.length >= 1);
    assert.equal(calls.length, 0);
  } finally {
    globalThis.fetch = originalFetch;
    mock.timers.reset();
  }
});

test("disabling suggestions keeps row 0 without network calls", async () => {
  const originalFetch = globalThis.fetch;
  globalThis.fetch = (async () => {
    throw new Error("unexpected fetch when suggestions disabled");
  }) as typeof fetch;

  try {
    const ctx = fakeContext();
    await plugin.start?.({ engine: "DuckDuckGo", suggestions: false, opensIn: "Browser" }, ctx);
    const rowsAns = await plugin.query("rustacean", ctx);
    const rows = Array.isArray(rowsAns) ? rowsAns : rowsAns.rows;
    assert.equal(rows.length, 1);
    assert.equal(rows[0]?.subtitle, "Search DuckDuckGo");
    const primary = rows[0]?.actions?.[0];
    assert.equal(primary?.kind, "openUrl");
    if (primary?.kind === "openUrl") {
      assert.equal(primary.target, "browser");
    }
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("malformed suggest shape returns row 0 plus shape failure row", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://suggestqueries.google.com/complete/search?client=firefox&q=broken",
      status: 200,
      body: JSON.stringify({ bad: "shape" }),
    },
  ]);

  try {
    const ctx = fakeContext();
    await plugin.start?.({ engine: "Google", suggestions: true, opensIn: "Flash" }, ctx);
    const pending = Promise.resolve(plugin.query("broken", ctx));
    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const rowsAns = await pending;
    const rows = Array.isArray(rowsAns) ? rowsAns : rowsAns.rows;
    assert.equal(rows.length, 2);
    assert.equal(rows[0]?.id, "web-direct");
    assert.ok(rows[1]?.actions?.some((act) => act.kind === "run" && act.id === "retry"));
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
