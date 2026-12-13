import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer } from "#flash";
import { SUGGEST_PAUSE_MS, TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createYouTubePlugin } from "../main.ts";
import { formatIsoDuration, YOUTUBE_DATA_API_BASE, YOUTUBE_SUGGEST_BASE } from "../src/api.ts";
import { formatViewCount, REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("formatIsoDuration and formatViewCount produce concise tabular labels", () => {
  assert.equal(formatIsoDuration("PT12M05S"), "12:05");
  assert.equal(formatIsoDuration("PT1H02M09S"), "1:02:09");
  assert.equal(formatIsoDuration("PT45S"), "0:45");
  assert.equal(formatViewCount(124_500), "124.5K views");
  assert.equal(formatViewCount(2_000_000), "2M views");
});

test("empty query shows emptyView with keyless guidance and studio window", async () => {
  const plugin = createYouTubePlugin();
  const ctx = fakeContext();
  await plugin.start?.({}, ctx);

  const ans = asAnswer(await plugin.query("", ctx));
  assert.equal(ans.window, "studio");
  assert.equal(ans.rows.length, 0);
  assert.equal(ans.emptyView?.title, "Search YouTube");
  assert.ok(ans.emptyView?.description?.includes("keyless"));
});

test("keyless mode returns direct search row plus live YouTube suggestions", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createYouTubePlugin();
  const ctx = fakeContext();
  await plugin.start?.({}, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${YOUTUBE_SUGGEST_BASE}?client=firefox&ds=yt&q=rust%20async`,
      status: 200,
      body: JSON.stringify([
        "rust async",
        ["rust async", "rust async tutorial", "rust async tokio"],
      ]),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("rust async", ctx));
    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 3);
    assert.equal(ans.rows[0]?.id, "yt-direct");
    assert.equal(ans.rows[1]?.title, "rust async tutorial");
    assert.equal(ans.rows[1]?.accessory, "#1");
    assert.equal(ans.rows[2]?.title, "rust async tokio");
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("API key mode queries YouTube Data API v3, attaches thumbnail, duration, views, and channel metadata", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createYouTubePlugin();
  const baseCtx = fakeContext();
  const ctx = { ...baseCtx, filter: "video" };
  await plugin.start?.({ apiKey: "yt-key-secret" }, baseCtx);

  const thumbUrl = "https://i.ytimg.com/vi/vid123/hqdefault.jpg";
  const stub = stubFetch([
    {
      method: "GET",
      url: `${YOUTUBE_DATA_API_BASE}/search?part=snippet&q=wasm&type=video&maxResults=15`,
      status: 200,
      body: JSON.stringify({
        items: [
          {
            id: { kind: "youtube#video", videoId: "vid123" },
            snippet: {
              title: "WASM &amp; Rust Deep Dive",
              description: "Component model walkthrough",
              channelTitle: "Systems Lab",
              channelId: "UC999",
              publishedAt: "2026-11-20T12:00:00Z",
              liveBroadcastContent: "none",
              thumbnails: { high: { url: thumbUrl } },
            },
          },
        ],
      }),
    },
    {
      method: "GET",
      url: `${YOUTUBE_DATA_API_BASE}/videos?part=contentDetails%2Cstatistics&id=vid123`,
      status: 200,
      body: JSON.stringify({
        items: [
          {
            id: "vid123",
            contentDetails: { duration: "PT18M42S" },
            statistics: { viewCount: "84200" },
          },
        ],
      }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("wasm", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(stub.requests[0]?.headers["x-goog-api-key"], "yt-key-secret");
    assert.equal(stub.requests[0]?.url.includes("yt-key-secret"), false);
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "WASM & Rust Deep Dive");
    assert.equal(ans.rows[0]?.subtitle, "Systems Lab · 2026-11-20");
    assert.equal(ans.rows[0]?.accessory, "18:42 · 84.2K views");
    assert.equal(ans.rows[0]?.image, thumbUrl);
    assert.ok(ans.rows[0]?.detail?.metadata?.some((m) => m.label === "Channel" && m.url?.includes("UC999")));
    assert.equal(ans.rows[1]?.id, "yt-direct");
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("HTTP error in API mode returns failureRow alongside direct YouTube search fallback", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createYouTubePlugin();
  const ctx = fakeContext();
  await plugin.start?.({ apiKey: "yt-bad" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${YOUTUBE_DATA_API_BASE}/search?part=snippet&q=quota&type=video%2Cchannel%2Cplaylist&maxResults=15`,
      status: 429,
      body: JSON.stringify({ error: { code: 429 } }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("quota", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.id, "error");
    assert.equal(ans.rows[1]?.id, "yt-direct");

    const act = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(act?.refresh, true);
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
