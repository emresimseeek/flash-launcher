import assert from "node:assert/strict";
import { test } from "node:test";

import { fakeContext, stubFetch } from "#flash/testing";
import { createCloudflarePlugin } from "../main.ts";

test("missing Cloudflare token returns setup row and emptyView without requests", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createCloudflarePlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "setup:cf-token");
    assert.equal(ans.emptyView?.title, "Cloudflare API token required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("workers command auto-detects accountId when omitted and caches list", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/accounts?per_page=5",
      status: 200,
      body: JSON.stringify({ success: true, result: [{ id: "acc-01", name: "Acme Edge" }] }),
    },
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/accounts/acc-01/workers/scripts",
      status: 200,
      body: JSON.stringify({
        success: true,
        result: [
          {
            id: "api-gateway",
            handlers: ["fetch"],
            usage_model: "standard",
            compatibility_date: "2026-09-01",
            modified_on: "2026-12-08T00:00:00Z",
          },
          {
            id: "legacy-router",
            script_format: "sw",
            handlers: ["fetch"],
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createCloudflarePlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiToken: "cf_secret" }, ctx);
    const ans = await plugin.query("gateway", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "api-gateway");
    assert.equal(ans.rows[0]?.subtitle, "handlers: fetch · compat 2026-09-01");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "ES Module", tone: "accent" },
      { text: "standard", tone: "neutral" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("npx wrangler tail api-gateway"));
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer cf_secret");
  } finally {
    stub.restore();
  }
});

test("dns command lists zones and inspectDns pushes DNS records list page", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/zones?per_page=25",
      status: 200,
      body: JSON.stringify({
        success: true,
        result: [
          {
            id: "zone-1",
            name: "flashlauncher.app",
            status: "active",
            paused: false,
            plan: { name: "Pro" },
            name_servers: ["ns1.cloudflare.com", "ns2.cloudflare.com"],
            account: { id: "acc-01", name: "Acme" },
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/zones/zone-1/dns_records?per_page=50",
      status: 200,
      body: JSON.stringify({
        success: true,
        result: [
          {
            id: "rec-1",
            type: "A",
            name: "flashlauncher.app",
            content: "198.51.100.10",
            proxied: true,
            ttl: 1,
          },
          {
            id: "rec-2",
            type: "TXT",
            name: "_dmarc.flashlauncher.app",
            content: "v=DMARC1; p=reject",
            proxied: false,
            ttl: 3600,
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createCloudflarePlugin();
    const ctx = Object.assign(fakeContext(), { command: "dns" });
    await plugin.start?.({ apiToken: "cf_secret", accountId: "acc-01" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "flashlauncher.app");
    assert.equal(ans.rows[0]?.subtitle, "Acme · 2 nameservers");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Active", tone: "success" },
      { text: "Pro", tone: "neutral" },
    ]);

    const pushed = await plugin.action?.(
      { id: "zone:zone-1" },
      {
        id: "inspectDns",
        data: { zoneId: "zone-1", zoneName: "flashlauncher.app", dashUrl: "https://dash.cloudflare.com" },
      },
      ctx,
    );
    assert.equal(pushed?.then?.kind, "push");
    if (pushed?.then?.kind === "push" && pushed.then.view.kind === "list") {
      assert.equal(pushed.then.view.rows.length, 2);
      assert.equal(pushed.then.view.rows[0]?.subtitle, "198.51.100.10");
      assert.deepEqual(pushed.then.view.rows[0]?.badges, [
        { text: "A", tone: "accent" },
        { text: "Proxied", tone: "orange" },
      ]);
      assert.deepEqual(pushed.then.view.rows[1]?.badges, [
        { text: "TXT", tone: "accent" },
        { text: "DNS Only", tone: "neutral" },
      ]);
      assert.ok(pushed.then.view.rows[0]?.detail?.metadata?.some((m) => m.label === "Zone" && m.url === "https://dash.cloudflare.com"));
    }
  } finally {
    stub.restore();
  }
});

test("pages command lists projects and HTTP 401 surfaces token failure", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/accounts/acc-99/pages/projects",
      status: 200,
      body: JSON.stringify({
        success: true,
        result: [
          {
            id: "pg-1",
            name: "flash-docs",
            subdomain: "flash-docs.pages.dev",
            domains: ["developers.flashlauncher.app"],
            production_branch: "main",
            latest_deployment: {
              latest_stage: { name: "deploy", status: "success" },
              created_on: "2026-12-10T10:00:00Z",
              deployment_trigger: { metadata: { branch: "main", commit_message: "Update API docs" } },
            },
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://api.cloudflare.com/client/v4/zones?per_page=25",
      status: 401,
      body: JSON.stringify({ success: false, errors: [{ message: "Invalid token" }] }),
    },
  ]);

  try {
    const plugin = createCloudflarePlugin();
    const pagesCtx = Object.assign(fakeContext(), { command: "pages" });
    await plugin.start?.({ apiToken: "cf_secret", accountId: "acc-99" }, pagesCtx);
    const ans = await plugin.query("", pagesCtx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "flash-docs");
    assert.equal(ans.rows[0]?.subtitle, "developers.flashlauncher.app · Update API docs");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Ready", tone: "success" },
      { text: "main", tone: "purple" },
    ]);

    const dnsCtx = Object.assign(fakeContext(), { command: "dns" });
    const errAns = await plugin.query("", dnsCtx);
    assert.ok(!Array.isArray(errAns));
    assert.equal(errAns.rows[0]?.id, "error");
    assert.equal(errAns.rows[0]?.title, "Cloudflare refused the token");
  } finally {
    stub.restore();
  }
});
