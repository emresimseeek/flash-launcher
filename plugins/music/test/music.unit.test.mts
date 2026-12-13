import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer } from "#flash";
import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createMusicPlugin } from "../main.ts";
import { ITUNES_API_BASE, SPOTIFY_API_BASE } from "../src/api.ts";
import { formatDuration, REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("formatDuration formats milliseconds to mm:ss", () => {
  assert.equal(formatDuration(215_000), "3:35");
  assert.equal(formatDuration(62_000), "1:02");
  assert.equal(formatDuration(undefined), "");
});

test("selecting Spotify tab without spotifyToken shows helpful emptyView with studio window", async () => {
  const plugin = createMusicPlugin();
  const baseCtx = fakeContext();
  await plugin.start?.({}, baseCtx);

  const ans = asAnswer(await plugin.query("daft punk", { ...baseCtx, filter: "spotify" }));
  assert.equal(ans.window, "studio");
  assert.equal(ans.rows.length, 0);
  assert.equal(ans.emptyView?.title, "Connect Spotify in Settings");
});

test("keyless default search queries Apple Music iTunes catalog with artwork, clean badge, and duration", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createMusicPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ country: "gb" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${ITUNES_API_BASE}/search?term=daft%20punk&country=GB&media=music&entity=song%2Calbum%2CmusicArtist&limit=20`,
      status: 200,
      body: JSON.stringify({
        results: [
          {
            wrapperType: "track",
            kind: "song",
            trackId: 101,
            trackName: "Around the World",
            artistName: "Daft Punk",
            collectionName: "Homework",
            artworkUrl100: "https://is1-ssl.mzstatic.com/image/thumb/Music/100x100bb.jpg",
            trackViewUrl: "https://music.apple.com/gb/album/around-the-world/101",
            previewUrl: "https://audio-ssl.itunes.apple.com/preview.m4a",
            trackTimeMillis: 429000,
            primaryGenreName: "Electronic",
            releaseDate: "1997-01-20T08:00:00Z",
          },
        ],
      }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("daft punk", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "Around the World");
    assert.equal(ans.rows[0]?.subtitle, "Daft Punk · Homework");
    assert.equal(ans.rows[0]?.accessory, "7:09");
    assert.equal(ans.rows[0]?.section, "Tracks");
    assert.equal(ans.rows[0]?.image, "https://is1-ssl.mzstatic.com/image/thumb/Music/300x300bb.jpg");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "Apple Music", tone: "danger" }]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("Daft Punk"));
    assert.ok(ans.rows[0]?.actions?.some((a) => a.title === "Open Audio Preview"));
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("configured spotifyToken queries Spotify Web API with album art and handles HTTP 401 cleanly", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createMusicPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ spotifyToken: "sp-token-123", country: "US" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${SPOTIFY_API_BASE}/search?q=miles&type=track%2Calbum%2Cartist&market=US&limit=8`,
      status: 200,
      body: JSON.stringify({
        tracks: {
          items: [
            {
              id: "t1",
              name: "So What",
              uri: "spotify:track:t1",
              duration_ms: 562000,
              artists: [{ name: "Miles Davis" }],
              album: {
                name: "Kind of Blue",
                release_date: "1959-08-17",
                images: [{ url: "https://i.scdn.co/image/cover300", width: 300 }],
              },
              external_urls: { spotify: "https://open.spotify.com/track/t1" },
            },
          ],
        },
      }),
    },
    {
      method: "GET",
      url: `${SPOTIFY_API_BASE}/search?q=expired&type=track%2Calbum%2Cartist&market=US&limit=8`,
      status: 401,
      body: JSON.stringify({ error: { status: 401, message: "The access token expired" } }),
    },
  ]);

  try {
    const p1 = Promise.resolve(plugin.query("miles", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans1 = asAnswer(await p1);
    assert.equal(ans1.window, "studio");
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer sp-token-123");
    assert.equal(ans1.rows.length, 1);
    assert.equal(ans1.rows[0]?.title, "So What");
    assert.equal(ans1.rows[0]?.subtitle, "Miles Davis · Kind of Blue");
    assert.equal(ans1.rows[0]?.image, "https://i.scdn.co/image/cover300");
    assert.deepEqual(ans1.rows[0]?.badges, [{ text: "Spotify", tone: "success" }]);
    assert.ok(ans1.rows[0]?.actions?.some((a) => a.kind === "copyText" && a.text === "spotify:track:t1"));

    const p2 = Promise.resolve(plugin.query("expired", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans2 = asAnswer(await p2);
    assert.equal(ans2.window, "studio");
    assert.equal(ans2.rows[0]?.id, "error");
    assert.ok(ans2.rows[0]?.title.includes("Spotify refused the token"));

    const act = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(act?.refresh, true);
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
