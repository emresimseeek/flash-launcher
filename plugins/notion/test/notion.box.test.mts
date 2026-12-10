import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const FIXTURE = fileURLToPath(new URL("./fixtures/notion.json", import.meta.url));
const OAUTH_FIXTURE = fileURLToPath(new URL("./fixtures/notion-oauth.json", import.meta.url));
const SLOW_FIXTURE = fileURLToPath(new URL("./fixtures/slow.json", import.meta.url));
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));
const TEST_TOKEN = "test-token-not-real";

test("notion shows sign-in setup row and sends zero requests when neither sign-in nor token exists", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: FIXTURE,
  });
  try {
    const state = await session.state();
    assert.equal(state.state, "ready");
    for (const q of ["", "a", "roadmap"]) {
      const res = await session.query(q);
      assert.equal(res.state, "ready");
      assert.deepEqual(res.rows, [
        {
          id: "error",
          title: "Sign in to Notion",
          subtitle: "Or paste a token in settings",
          actions: [{ kind: "openSettings", title: "Open Settings" }],
        },
      ]);
    }
    assert.equal(session.requests().length, 0);
  } finally {
    await session.close();
  }
});

test("notion end-to-end recent, preview, search, quick capture setQuery empty, failures, and privacy", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: FIXTURE,
    settings: { token: TEST_TOKEN },
  });
  try {
    const empty = await session.query("");
    assert.equal(empty.state, "ready");
    assert.equal(empty.rows[0]!.title, "New Page…");
    assert.equal(empty.rows[1]!.title, "📝 Meeting Notes");

    const preview = await session.run(empty.rows[1]!, 2);
    assert.equal(preview.then?.kind, "push");
    if (preview.then?.kind === "push" && preview.then.view.kind === "detail") {
      assert.ok(preview.then.view.markdown.includes("[Spec](https://app.notion.com/p/123)"));
      assert.ok(preview.then.view.markdown.includes("Keep in mind"));
      assert.equal(preview.then.view.markdown.includes("<mention"), false);
      assert.equal(preview.then.view.markdown.includes("<callout"), false);
    }

    const searched = await session.query("privacyprobe-query-marker");
    assert.equal(searched.rows[0]!.title, "privacyprobe-page-title");
    assert.equal(searched.rows[1]!.title, "New Page “privacyprobe-query-marker”");

    const captured = await session.run(searched.rows[1]!, 0);
    assert.deepEqual(captured.then, { kind: "setQuery", text: "" });

    await session.setSettings({ token: "test-token-not-real-bad" });
    const refused = await session.query("");
    assert.equal(refused.rows[1]!.title, "Notion refused the token");
    assert.equal(refused.rows[1]!.actions?.[0]?.kind, "openSettings");

    await session.setSettings({ token: "test-token-not-real-limited" });
    const limited = await session.query("");
    assert.equal(limited.rows[1]!.title, "Notion asks to wait");
    assert.equal(limited.rows[1]!.subtitle, "Ready in 7 s");

    const logs = await session.log();
    for (const line of logs) {
      assert.equal(line.includes(TEST_TOKEN), false);
      assert.equal(line.includes("privacyprobe-page-title"), false);
      assert.equal(line.includes("privacyprobe-query-marker"), false);
    }

    const reqs = session.requests();
    assert.equal(reqs.length, 7);
    assert.equal(reqs.every((r) => !r.denied), true);
    assert.equal(reqs.every((r) => r.headerNames.includes("notion-version")), true);
  } finally {
    await session.close();
  }
});

test("notion stays READY across a 2000 ms slow-server fixture", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: SLOW_FIXTURE,
    settings: { token: TEST_TOKEN },
  });
  try {
    const res = await session.query("slow notion");
    assert.equal(res.state, "ready");
    assert.equal(res.failed, undefined);
    assert.equal(res.rows[0]!.title, "Slow Page Hit");
  } finally {
    await session.close();
  }
});

test("notion signs in, refreshes once on 401, skips users/me on capture, and names shared pages", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    token: "test-token-not-real-notion-stale",
    tokenOnRefresh: "test-token-not-real-notion-fresh",
    netFixture: OAUTH_FIXTURE,
  });
  try {
    const empty = await session.query("");
    assert.equal(empty.state, "ready");
    assert.equal(empty.rows[0]!.title, "New Page…");
    assert.equal(empty.rows[1]!.id, "empty");
    assert.equal(empty.rows[1]!.title, "No pages found");
    assert.equal(
      empty.rows[1]!.subtitle,
      "Flash sees only the pages you shared when you signed in",
    );

    const searched = await session.query("Shared Capture");
    assert.equal(searched.rows[0]!.id, "empty");
    assert.equal(searched.rows[1]!.title, "New Page “Shared Capture”");

    const captured = await session.run(searched.rows[1]!, 0);
    assert.deepEqual(captured.then, { kind: "setQuery", text: "" });

    const createdList = await session.query("");
    assert.equal(createdList.rows[1]!.title, "Shared Capture");

    // 403 surfaces sign-in phrasing instead of token phrasing.
    const forbidden = await session.query("forbidden check");
    assert.equal(forbidden.rows[0]!.title, "No access in Notion");
    assert.equal(forbidden.rows[0]!.subtitle, "Check which pages are shared with Flash");

    const reqs = session.requests();
    assert.equal(reqs.length, 6);
    assert.equal(reqs[0]!.status, 401);
    assert.equal(reqs[1]!.status, 200);
    assert.equal(reqs.some((r) => r.urlWithoutQuery.includes("/users/me")), false);
  } finally {
    await session.close();
  }
});

test("notion falls back to pasted token when sign-in expires without refresh", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    token: "test-token-not-real-notion-stale",
    netFixture: OAUTH_FIXTURE,
    settings: { token: TEST_TOKEN },
  });
  try {
    const empty = await session.query("");
    assert.equal(empty.state, "ready");
    assert.equal(empty.rows[0]!.title, "New Page…");
    const reqs = session.requests();
    assert.equal(reqs.length, 2);
    assert.equal(reqs[0]!.status, 401);
    assert.equal(reqs[1]!.status, 200);
  } finally {
    await session.close();
  }
});
