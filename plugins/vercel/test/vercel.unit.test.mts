import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createVercelPlugin } from "../main.ts";

test("missing Vercel token returns setup row and emptyView without requests", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createVercelPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "setup:vercel-token");
    assert.equal(ans.emptyView?.title, "Vercel token required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("projects command lists projects, supports framework filter and deployments drill-down", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.vercel.com/v9/projects?limit=25&teamId=team_abc",
      status: 200,
      body: JSON.stringify({
        projects: [
          {
            id: "prj_1",
            name: "flash-web",
            framework: "nextjs",
            nodeVersion: "24.x",
            updatedAt: 1765324800000,
            targets: { production: { alias: ["flashlauncher.app"], readyState: "READY" } },
            link: { org: "acme", repo: "flash-web" },
          },
          {
            id: "prj_2",
            name: "marketing-static",
            framework: "vite",
            updatedAt: 1765238400000,
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://api.vercel.com/v6/deployments?limit=25&teamId=team_abc&projectId=prj_1",
      status: 200,
      body: JSON.stringify({
        deployments: [
          {
            uid: "dpl_101",
            name: "flash-web",
            url: "flash-web-abc.vercel.app",
            inspectorUrl: "https://vercel.com/acme/flash-web/dpl_101",
            readyState: "READY",
            target: "production",
            created: 1765324800000,
            meta: { githubCommitRef: "main", githubCommitMessage: "Ship v0.3.0" },
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createVercelPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ token: "vcl_secret", teamId: "team_abc" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "flash-web");
    assert.equal(ans.rows[0]?.subtitle, "flashlauncher.app · acme/flash-web");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "nextjs", tone: "accent" },
      { text: "READY", tone: "success" },
    ]);
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer vcl_secret");

    const nextCtx = Object.assign(fakeContext(), { filter: "nextjs", cache: ctx.cache });
    const filtered = await plugin.query("", nextCtx);
    assert.ok(!Array.isArray(filtered));
    assert.equal(filtered.rows.length, 1);

    const drill = await plugin.action?.(
      { id: "proj:prj_1" },
      { id: "projectDeployments", data: { projectId: "prj_1", projectName: "flash-web" } },
      ctx,
    );
    assert.equal(drill?.then?.kind, "push");
    if (drill?.then?.kind === "push" && drill.then.view.kind === "list") {
      assert.equal(drill.then.view.rows.length, 1);
      const depRow = drill.then.view.rows[0];
      assert.deepEqual(depRow?.badges, [
        { text: "READY", tone: "success" },
        { text: "Production", tone: "purple" },
      ]);
      assert.equal(depRow?.subtitle, "main · Ship v0.3.0");
      assert.equal(depRow?.accessory, "2025-12-10");
      assert.ok(depRow?.detail?.metadata?.some((m) => m.label === "Production URL" && m.url === "https://flash-web-abc.vercel.app"));
      assert.ok(depRow?.detail?.metadata?.some((m) => m.label === "Inspector" && m.url === "https://vercel.com/acme/flash-web/dpl_101"));
    }
  } finally {
    stub.restore();
  }
});

test("deployments command filters by readyState and handles HTTP 401 + retry", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.vercel.com/v6/deployments?limit=25",
      status: 200,
      body: JSON.stringify({
        deployments: [
          { uid: "d1", name: "app-a", url: "app-a.vercel.app", readyState: "READY", target: "production" },
          { uid: "d2", name: "app-b", url: "app-b.vercel.app", readyState: "ERROR", target: "preview" },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://api.vercel.com/v9/projects?limit=25&search=broken",
      status: 401,
      body: JSON.stringify({ error: { message: "Invalid token" } }),
    },
  ]);

  try {
    const plugin = createVercelPlugin();
    const depCtx = Object.assign(fakeContext(), { command: "deployments", filter: "ERROR" });
    await plugin.start?.({ token: "vcl_secret" }, depCtx);
    const ans = await plugin.query("", depCtx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.title, "app-b");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "ERROR", tone: "danger" },
      { text: "Preview", tone: "neutral" },
    ]);

    const projCtx = fakeContext();
    const pending = Promise.resolve(plugin.query("broken", projCtx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const errAns = await pending;
    assert.ok(!Array.isArray(errAns));
    assert.equal(errAns.rows[0]?.id, "error");
    assert.equal(errAns.rows[0]?.title, "Vercel refused the token");

    const retry = await plugin.action?.({ id: "error" }, { id: "retry" }, projCtx);
    assert.deepEqual(retry, { refresh: true });
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
