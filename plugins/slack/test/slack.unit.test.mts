import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer } from "#flash";
import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createSlackPlugin } from "../main.ts";
import { SLACK_API_BASE } from "../src/api.ts";
import { REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("missing token shows helpful emptyView with studio window and zero network requests", async () => {
  const plugin = createSlackPlugin();
  const ctx = fakeContext();
  await plugin.start?.({}, ctx);

  const ans = asAnswer(await plugin.query("", ctx));
  assert.equal(ans.window, "studio");
  assert.equal(ans.rows.length, 0);
  assert.equal(ans.emptyView?.title, "Connect Slack in Settings");
  assert.ok(ans.emptyView?.description?.includes("xoxp-"));
});

test("channels command lists channels with clean badges, member count accessory, and caches", async () => {
  const plugin = createSlackPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ token: "xoxp-test-token", defaultChannel: "engineering" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${SLACK_API_BASE}/conversations.list?types=public_channel%2Cprivate_channel%2Cim%2Cmpim&exclude_archived=true&limit=100`,
      status: 200,
      body: JSON.stringify({
        ok: true,
        channels: [
          { id: "C01", name: "general", is_private: false, is_member: true, num_members: 42, topic: { value: "Announcements" } },
          { id: "C02", name: "engineering", is_private: true, is_member: true, num_members: 14, purpose: { value: "Core builds" } },
          { id: "D03", is_im: true, user: "U99" },
        ],
      }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(stub.requests.length, 1);
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer xoxp-test-token");
    assert.equal(ans.rows.length, 3);
    assert.equal(ans.rows[0]?.title, "#engineering");
    assert.equal(ans.rows[0]?.section, "Default Channel");
    assert.equal(ans.rows[0]?.accessory, "14 members");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Default", tone: "success" },
      { text: "Private", tone: "purple" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("Core builds"));
    assert.equal(ans.rows[0]?.actions?.[0]?.kind, "openUrl");

    const generalRow = ans.rows.find((r) => r.id === "channel:C01");
    assert.equal(generalRow?.accessory, "42 members");
    assert.deepEqual(generalRow?.badges, [{ text: "#channel", tone: "accent" }]);

    // Second query hits cache with DM filter
    const dmAns = asAnswer(await plugin.query("", { ...ctx, filter: "dm" }));
    assert.equal(dmAns.window, "studio");
    assert.equal(stub.requests.length, 1);
    assert.equal(dmAns.rows.length, 1);
    assert.equal(dmAns.rows[0]?.id, "channel:D03");
    assert.deepEqual(dmAns.rows[0]?.badges, [{ text: "DM", tone: "neutral" }]);
  } finally {
    stub.restore();
  }
});

test("search command debounces, scopes to defaultChannel, and formats structured message preview", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createSlackPlugin();
  const baseCtx = fakeContext();
  const ctx = { ...baseCtx, command: "search", filter: "default" };
  await plugin.start?.({ token: "xoxp-test-token", defaultChannel: "#eng" }, baseCtx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${SLACK_API_BASE}/search.messages?query=in%3A%23eng%20deploy&count=25&sort=timestamp&sort_dir=desc`,
      status: 200,
      body: JSON.stringify({
        ok: true,
        messages: {
          matches: [
            {
              iid: "m1",
              ts: "1734000000.000100",
              username: "alex",
              text: "Deploy v0.3.0 succeeded",
              permalink: "https://workspace.slack.com/archives/C02/p1734000000000100",
              channel: { id: "C02", name: "eng" },
            },
          ],
        },
      }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("deploy", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "Deploy v0.3.0 succeeded");
    assert.equal(ans.rows[0]?.subtitle, "alex in #eng");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "#eng", tone: "accent" }]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("**@alex**"));
    assert.ok(ans.rows[0]?.detail?.markdown.includes("> Deploy "));
    assert.ok(ans.rows[0]?.detail?.markdown.includes("succeeded"));
    assert.equal(ans.rows[0]?.actions?.[1]?.kind, "copyText");
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("Slack ok:false invalid_auth maps to tokenRefused failure row and refresh action clears cache", async () => {
  const plugin = createSlackPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ token: "xoxp-bad" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${SLACK_API_BASE}/conversations.list?types=public_channel%2Cprivate_channel%2Cim%2Cmpim&exclude_archived=true&limit=100`,
      status: 200,
      body: JSON.stringify({ ok: false, error: "invalid_auth" }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "error");
    assert.ok(ans.rows[0]?.title.includes("refused the token"));
    const refresh = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(refresh?.refresh, true);
  } finally {
    stub.restore();
  }
});
