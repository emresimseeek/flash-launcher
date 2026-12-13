import assert from "node:assert/strict";
import { test } from "node:test";

import type { QueryAnswer } from "#flash";
import { fakeContext, stubFetch } from "#flash/testing";
import { createTailscalePlugin } from "../main.ts";
import { TAILSCALE_API_BASE } from "../src/api.ts";
import { REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("missing apiKey shows helpful emptyView with studio window and zero network calls", async () => {
  const plugin = createTailscalePlugin();
  const ctx = fakeContext();
  await plugin.start?.({}, ctx);

  const ans = asAnswer(await plugin.query("", ctx));
  assert.equal(ans.window, "studio");
  assert.equal(ans.rows.length, 0);
  assert.equal(ans.emptyView?.title, "Connect Tailscale in Settings");
  assert.ok(ans.emptyView?.description?.includes("tskey-api-"));
});

test("devices command caps badges at 3, formats fenced SSH/CLI block, and surfaces exit-node command", async () => {
  const plugin = createTailscalePlugin();
  const ctx = fakeContext();
  await plugin.start?.({ apiKey: "tskey-api-secret", tailnet: "corp.example" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${TAILSCALE_API_BASE}/tailnet/corp.example/devices?fields=all`,
      status: 200,
      body: JSON.stringify({
        devices: [
          {
            id: "dev-2",
            hostname: "workstation",
            name: "workstation.tailnet.ts.net.",
            os: "macOS",
            addresses: ["100.64.0.2", "fd7a:115c:a1e0::2"],
            connectedToControl: false,
            lastSeen: "2026-01-01T10:00:00Z",
          },
          {
            id: "dev-1",
            hostname: "fra-exit",
            name: "fra-exit.tailnet.ts.net.",
            os: "linux",
            addresses: ["100.64.0.10"],
            connectedToControl: true,
            updateAvailable: true,
            enabledRoutes: ["0.0.0.0/0", "::/0"],
            advertisedRoutes: ["0.0.0.0/0", "::/0"],
            tags: ["tag:exit"],
            clientVersion: "1.78.0",
          },
        ],
      }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(stub.requests.length, 1);
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer tskey-api-secret");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "fra-exit");
    assert.equal(ans.rows[0]?.subtitle, "100.64.0.10 · fra-exit.tailnet.ts.net");
    assert.equal(ans.rows[0]?.accessory, "linux");
    assert.equal(ans.rows[0]?.section, "Online Devices");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Online", tone: "success" },
      { text: "Exit Node", tone: "accent" },
      { text: "Update", tone: "orange" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("```bash"));
    assert.ok(ans.rows[0]?.detail?.markdown.includes("ssh fra-exit.tailnet.ts.net"));
    assert.ok(ans.rows[0]?.detail?.markdown.includes("tailscale set --exit-node=100.64.0.10"));

    // Exit nodes command uses cached devices and surfaces CLI command first
    const exitAns = asAnswer(await plugin.query("", { ...ctx, command: "exit-nodes" }));
    assert.equal(exitAns.window, "studio");
    assert.equal(stub.requests.length, 1);
    assert.equal(exitAns.rows.length, 1);
    assert.equal(exitAns.rows[0]?.title, "fra-exit");
    const primary = exitAns.rows[0]?.actions?.[0];
    assert.equal(primary?.kind, "copyText");
    if (primary?.kind === "copyText") {
      assert.equal(primary.text, "tailscale set --exit-node=100.64.0.10");
    }
  } finally {
    stub.restore();
  }
});

test("HTTP 401 returns tokenRefused failure row and refresh action returns refresh:true", async () => {
  const plugin = createTailscalePlugin();
  const ctx = fakeContext();
  await plugin.start?.({ apiKey: "tskey-api-bad" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${TAILSCALE_API_BASE}/tailnet/-/devices?fields=all`,
      status: 401,
      body: JSON.stringify({ message: "unauthorized" }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "error");
    assert.ok(ans.rows[0]?.title.includes("Tailscale refused the token"));

    const res = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(res?.refresh, true);
  } finally {
    stub.restore();
  }
});
