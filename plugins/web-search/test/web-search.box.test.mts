import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = new URL("..", import.meta.url);
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(fileURLToPath(new URL("plugin.wasm", PLUGIN_DIR)));
const SUGGEST_FIXTURE = fileURLToPath(new URL("./fixtures/suggest.json", import.meta.url));
const SLOW_FIXTURE = fileURLToPath(new URL("./fixtures/slow.json", import.meta.url));

test("web-search shows Google direct + capped suggestions and opens in panel", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: SUGGEST_FIXTURE,
    settings: { engine: "Google", suggestions: true, opensIn: "Flash" },
  });
  after(() => session.close());

  const reply = await session.query("weather");
  assert.equal(reply.state, "ready");
  // Row 0 direct + 8 deduped suggestions = 9 rows total
  assert.equal(reply.rows.length, 9);
  assert.equal(reply.rows[0]?.id, "web-direct");
  assert.equal(reply.rows[0]?.title, "weather");
  assert.equal(reply.rows[1]?.title, "weather istanbul");

  const openPrimary = await session.run(reply.rows[0]!, 0);
  assert.equal(openPrimary.then?.kind, "openUrl");
  if (openPrimary.then?.kind === "openUrl") {
    assert.equal(openPrimary.then.target, "panel");
    assert.equal(openPrimary.then.url, "https://www.google.com/search?q=weather");
  }

  const openAlt = await session.run(reply.rows[1]!, 1);
  assert.equal(openAlt.then?.kind, "openUrl");
  if (openAlt.then?.kind === "openUrl") {
    assert.equal(openAlt.then.target ?? "browser", "browser");
    assert.equal(openAlt.then.url, "https://www.google.com/search?q=weather%20istanbul");
  }

  const nonAscii = await session.query("çay & ünlü");
  assert.equal(nonAscii.state, "ready");
  const openTurkish = await session.run(nonAscii.rows[0]!, 0);
  assert.equal(openTurkish.then?.kind, "openUrl");
  if (openTurkish.then?.kind === "openUrl") {
    assert.equal(
      openTurkish.then.url,
      "https://www.google.com/search?q=%C3%A7ay%20%26%20%C3%BCnl%C3%BC",
    );
  }

  const logs = await session.log();
  assert.equal(logs.length, 0);

  const reqs = session.requests();
  assert.ok(reqs.length >= 1);
  for (const req of reqs) {
    assert.ok(!req.urlWithoutQuery.includes("?"));
    assert.ok(!req.urlWithoutQuery.includes("weather"));
  }
});

test("web-search works with DuckDuckGo and handles unavailable suggest endpoint", async () => {
  const ddgSession = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: SUGGEST_FIXTURE,
    settings: { engine: "DuckDuckGo", suggestions: true, opensIn: "Browser" },
  });
  after(() => ddgSession.close());

  const ddgReply = await ddgSession.query("rust");
  assert.equal(ddgReply.state, "ready");
  assert.equal(ddgReply.rows[0]?.subtitle, "Search DuckDuckGo");
  const openDdg = await ddgSession.run(ddgReply.rows[0]!, 0);
  assert.equal(openDdg.then?.kind, "openUrl");
  if (openDdg.then?.kind === "openUrl") {
    assert.equal(openDdg.then.target ?? "browser", "browser");
    assert.equal(openDdg.then.url, "https://duckduckgo.com/?q=rust");
  }

  const errSession = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: SLOW_FIXTURE,
    settings: { engine: "Google", suggestions: true, opensIn: "Flash" },
  });
  after(() => errSession.close());

  const errReply = await errSession.query("slow");
  assert.equal(errReply.state, "ready");
  assert.equal(errReply.rows[0]?.id, "web-direct");
  assert.ok(errReply.rows[1]?.actions?.some((act) => act.kind === "run" && act.id === "retry"));
});
