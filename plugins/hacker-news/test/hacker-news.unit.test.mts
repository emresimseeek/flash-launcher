import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer } from "#flash";
import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createHackerNewsPlugin } from "../main.ts";
import { HN_ALGOLIA_BASE, HN_FIREBASE_BASE } from "../src/api.ts";
import { REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("top command renders studio window, emoji-free accessory, and deduped Show/Ask/Trending badges", async () => {
  const plugin = createHackerNewsPlugin();
  const ctx = fakeContext();

  const stub = stubFetch([
    {
      method: "GET",
      url: `${HN_FIREBASE_BASE}/topstories.json`,
      status: 200,
      body: JSON.stringify([1001, 1002]),
    },
    {
      method: "GET",
      url: `${HN_FIREBASE_BASE}/item/1001.json`,
      status: 200,
      body: JSON.stringify({
        id: 1001,
        title: "Show HN: Flash Native Launcher",
        url: "https://flashlauncher.app/",
        score: 245,
        descendants: 91,
        by: "builder",
        time: 1734000000,
      }),
    },
    {
      method: "GET",
      url: `${HN_FIREBASE_BASE}/item/1002.json`,
      status: 200,
      body: JSON.stringify({
        id: 1002,
        title: "Ask HN: Best WASM runtimes?",
        score: 88,
        descendants: 44,
        by: "curious",
        time: 1734000500,
        text: "Looking for <p>fast sandboxes.",
      }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(stub.requests.length, 3);
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "Show HN: Flash Native Launcher");
    assert.equal(ans.rows[0]?.accessory, "245 pts · 91 cmt");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Show HN", tone: "success" },
      { text: "Trending", tone: "orange" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("[Open Article](https://flashlauncher.app/)"));

    assert.equal(ans.rows[1]?.accessory, "88 pts · 44 cmt");
    assert.deepEqual(ans.rows[1]?.badges, [{ text: "Ask HN", tone: "purple" }]);

    // Local filter reuses cached feed with zero additional fetches
    const filtered = asAnswer(await plugin.query("wasm", ctx));
    assert.equal(filtered.window, "studio");
    assert.equal(stub.requests.length, 3);
    assert.equal(filtered.rows.length, 1);
    assert.equal(filtered.rows[0]?.id, "hn:1002");
  } finally {
    stub.restore();
  }
});

test("search command queries Algolia after typing pause with Trending badge and clean accessory", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createHackerNewsPlugin();
  const ctx = { ...fakeContext(), command: "search" };

  const stub = stubFetch([
    {
      method: "GET",
      url: `${HN_ALGOLIA_BASE}/search?tags=story&hitsPerPage=20&query=sqlite`,
      status: 200,
      body: JSON.stringify({
        hits: [
          {
            objectID: "42001",
            title: "SQLite Performance Guide",
            url: "https://example.org/sqlite",
            points: 312,
            num_comments: 118,
            author: "dbdev",
            created_at_i: 1734001000,
          },
        ],
      }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("sqlite", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "SQLite Performance Guide");
    assert.equal(ans.rows[0]?.subtitle, "example.org · by dbdev");
    assert.equal(ans.rows[0]?.accessory, "312 pts · 118 cmt");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "Trending", tone: "orange" }]);
    assert.ok(ans.rows[0]?.actions?.some((a) => a.kind === "openUrl" && a.url === "https://news.ycombinator.com/item?id=42001"));
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("HTTP 503 returns unavailable failureRow and refresh clears cache", async () => {
  const plugin = createHackerNewsPlugin();
  const ctx = fakeContext();

  const stub = stubFetch([
    {
      method: "GET",
      url: `${HN_FIREBASE_BASE}/topstories.json`,
      status: 503,
      body: "Service Unavailable",
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "error");
    assert.ok(ans.rows[0]?.title.includes("not answering"));

    const res = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(res?.refresh, true);
  } finally {
    stub.restore();
  }
});
