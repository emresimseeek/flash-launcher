import assert from "node:assert/strict";
import { test } from "node:test";

import { fakeContext, stubFetch } from "#flash/testing";
import { createSupabasePlugin } from "../main.ts";

test("missing Supabase token shows setup row and emptyView without network calls", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createSupabasePlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "setup:supabase-token");
    assert.equal(ans.emptyView?.title, "Supabase access token required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("projects command lists projects, filters by status, and pushes Edge Functions page", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.supabase.com/v1/projects",
      status: 200,
      body: JSON.stringify([
        {
          id: "abc123xyz",
          organization_id: "org_acme",
          name: "flash-prod",
          region: "eu-central-1",
          status: "ACTIVE_HEALTHY",
          created_at: "2026-05-01T10:00:00Z",
          database: { version: "15.8.1", host: "db.abc123xyz.supabase.co" },
        },
        {
          id: "paused99",
          name: "flash-staging",
          region: "us-east-1",
          status: "INACTIVE",
        },
      ]),
    },
    {
      method: "GET",
      url: "https://api.supabase.com/v1/projects/abc123xyz/functions",
      status: 200,
      body: JSON.stringify([
        {
          id: "fn-1",
          slug: "stripe-webhook",
          name: "stripe-webhook",
          status: "ACTIVE",
          version: 7,
          verify_jwt: false,
          updated_at: 1765324800000,
        },
      ]),
    },
  ]);

  try {
    const plugin = createSupabasePlugin();
    const ctx = fakeContext();
    await plugin.start?.({ accessToken: "sbp_secret" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "flash-prod");
    assert.equal(ans.rows[0]?.subtitle, "eu-central-1 · org_acme");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Healthy", tone: "success" },
      { text: "PG 15", tone: "accent" },
    ]);
    assert.ok(ans.rows[0]?.detail?.metadata?.some((m) => m.label === "REST Endpoint" && m.url === "https://abc123xyz.supabase.co/rest/v1"));
    assert.ok(ans.rows[0]?.detail?.metadata?.some((m) => m.label === "Postgres Host" && m.text === "db.abc123xyz.supabase.co"));
    assert.ok(ans.rows[0]?.actions?.some((a) => a.title === "Copy Project Ref"));
    assert.ok(ans.rows[0]?.actions?.some((a) => a.title === "Copy URL"));
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer sbp_secret");

    const pausedCtx = Object.assign(fakeContext(), { filter: "paused", cache: ctx.cache });
    const paused = await plugin.query("", pausedCtx);
    assert.ok(!Array.isArray(paused));
    assert.equal(paused.rows.length, 1);
    assert.equal(paused.rows[0]?.title, "flash-staging");
    assert.deepEqual(paused.rows[0]?.badges, [{ text: "Paused", tone: "warning" }]);

    const pushed = await plugin.action?.(
      { id: "proj:abc123xyz" },
      { id: "inspectFunctions", data: { projectRef: "abc123xyz", projectName: "flash-prod" } },
      ctx,
    );
    assert.equal(pushed?.then?.kind, "push");
    if (pushed?.then?.kind === "push" && pushed.then.view.kind === "list") {
      assert.equal(pushed.then.view.rows.length, 1);
      assert.ok(pushed.then.view.rows[0]?.detail?.markdown.includes("https://abc123xyz.supabase.co/functions/v1/stripe-webhook"));
    }
  } finally {
    stub.restore();
  }
});

test("functions command aggregates active project functions and handles HTTP 401", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.supabase.com/v1/projects",
      status: 200,
      body: JSON.stringify([{ id: "proj-1", name: "Core API", status: "ACTIVE_HEALTHY" }]),
    },
    {
      method: "GET",
      url: "https://api.supabase.com/v1/projects/proj-1/functions",
      status: 200,
      body: JSON.stringify([
        { id: "f1", slug: "auth-sync", name: "auth-sync", status: "ACTIVE", version: 3, verify_jwt: true },
        { id: "f2", slug: "public-ping", name: "public-ping", status: "ACTIVE", version: 1, verify_jwt: false },
      ]),
    },
    {
      method: "GET",
      url: "https://api.supabase.com/v1/projects",
      status: 401,
      body: JSON.stringify({ message: "Unauthorized" }),
    },
  ]);

  try {
    const plugin = createSupabasePlugin();
    const fnCtx = Object.assign(fakeContext(), { command: "functions", filter: "jwt" });
    await plugin.start?.({ accessToken: "sbp_secret" }, fnCtx);
    const ans = await plugin.query("", fnCtx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "auth-sync");

    const retry = await plugin.action?.({ id: "error" }, { id: "retry" }, fnCtx);
    assert.deepEqual(retry, { refresh: true });

    const errAns = await plugin.query("", fakeContext());
    assert.ok(!Array.isArray(errAns));
    assert.equal(errAns.rows[0]?.id, "error");
    assert.equal(errAns.rows[0]?.title, "Supabase refused the token");
  } finally {
    stub.restore();
  }
});
