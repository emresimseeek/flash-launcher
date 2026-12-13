import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createLinearPlugin } from "../main.ts";
import { CREATE_FORM_ID } from "../src/pages.ts";

test("missing Linear API key returns setup row and emptyView without requests", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createLinearPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "setup:linear-key");
    assert.equal(ans.emptyView?.title, "Linear API key required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("issues command lists and filters Linear issues with splitView detail", async () => {
  const stub = stubFetch([
    {
      method: "POST",
      url: "https://api.linear.app/graphql",
      status: 200,
      body: JSON.stringify({
        data: {
          issues: {
            nodes: [
              {
                id: "iss-1",
                identifier: "ENG-101",
                title: "Ship plugin API 1.0",
                description: "Finalize schemas and native views.",
                url: "https://linear.app/acme/issue/ENG-101",
                branchName: "eng-101-ship-plugin-api",
                priority: 1,
                updatedAt: "2026-12-10T12:00:00Z",
                state: { name: "In Progress", type: "started" },
                team: { id: "team-1", key: "ENG", name: "Engineering" },
                assignee: { displayName: "Ada" },
                labels: { nodes: [{ name: "platform" }] },
              },
              {
                id: "iss-2",
                identifier: "ENG-99",
                title: "Legacy cleanup",
                url: "https://linear.app/acme/issue/ENG-99",
                priority: 4,
                state: { name: "Done", type: "completed" },
                team: { id: "team-1", key: "ENG", name: "Engineering" },
              },
            ],
          },
        },
      }),
    },
  ]);

  try {
    const plugin = createLinearPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiKey: "lin_api_secret", teamKey: "eng" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    // Active filter excludes completed ENG-99; includes ENG-101 + create row
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "Ship plugin API 1.0");
    assert.equal(ans.rows[0]?.subtitle, "Ada · Engineering");
    assert.equal(ans.rows[0]?.accessory, "2026-12-10");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "ENG-101", tone: "purple" },
      { text: "In Progress", tone: "accent" },
      { text: "Urgent", tone: "danger" },
    ]);
    assert.equal(ans.rows[0]?.actions?.[1]?.title, "Copy Git Branch");
    assert.ok(ans.rows[0]?.detail?.markdown.includes("git checkout -b eng-101-ship-plugin-api"));
    assert.ok(ans.rows[0]?.detail?.metadata?.some((m) => m.label === "Git Branch" && m.text === "eng-101-ship-plugin-api"));
    assert.equal(stub.requests[0]?.headers["authorization"], "lin_api_secret");

    const completedCtx = Object.assign(fakeContext(), { filter: "completed", cache: ctx.cache });
    const completed = await plugin.query("", completedCtx);
    assert.ok(!Array.isArray(completed));
    assert.equal(completed.rows[0]?.title, "Legacy cleanup");
    assert.equal(stub.requests.length, 1);
  } finally {
    stub.restore();
  }
});

test("create command opens form and submit creates issue returning detail page", async () => {
  const stub = stubFetch([
    {
      method: "POST",
      url: "https://api.linear.app/graphql",
      status: 200,
      body: JSON.stringify({
        data: { teams: { nodes: [{ id: "team-eng", key: "ENG", name: "Engineering" }] } },
      }),
    },
    {
      method: "POST",
      url: "https://api.linear.app/graphql",
      status: 200,
      body: JSON.stringify({
        data: {
          issueCreate: {
            success: true,
            issue: {
              id: "iss-202",
              identifier: "ENG-202",
              title: "Fix sidebar focus ring",
              description: "Repro on macOS",
              url: "https://linear.app/acme/issue/ENG-202",
              branchName: "eng-202-fix-sidebar-focus-ring",
              priority: 2,
              state: { name: "Todo", type: "unstarted" },
              team: { id: "team-eng", key: "ENG", name: "Engineering" },
            },
          },
        },
      }),
    },
  ]);

  try {
    const plugin = createLinearPlugin();
    const ctx = Object.assign(fakeContext(), { command: "create" });
    await plugin.start?.({ apiKey: "lin_api_secret", teamKey: "ENG" }, ctx);

    const ans = await plugin.query("Fix sidebar focus ring", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "cmd:create-issue");

    const opened = await plugin.action?.(
      { id: "cmd:create-issue" },
      { id: "openCreateForm", data: { title: "Fix sidebar focus ring" } },
      ctx,
    );
    assert.equal(opened?.then?.kind, "push");
    if (opened?.then?.kind === "push") {
      assert.equal(opened.then.view.kind, "form");
      assert.equal(opened.then.view.id, CREATE_FORM_ID);
    }

    // Validation failure on empty title
    const invalid = await plugin.submit?.(
      { id: CREATE_FORM_ID },
      { title: "   ", teamKey: "ENG", priority: "2", description: "" },
      ctx,
    );
    assert.ok(invalid?.errors?.["title"]);

    // Valid submit
    const submitted = await plugin.submit?.(
      { id: CREATE_FORM_ID },
      { title: "Fix sidebar focus ring", teamKey: "ENG", priority: "2", description: "Repro on macOS" },
      ctx,
    );
    assert.equal(submitted?.message, "Created ENG-202");
    assert.equal(submitted?.then?.kind, "replace");
    assert.ok(submitted?.then?.kind === "replace" && submitted.then.view.kind === "detail");
    if (submitted?.then?.kind === "replace" && submitted.then.view.kind === "detail") {
      assert.ok(submitted.then.view.markdown.includes("ENG-202"));
    }
  } finally {
    stub.restore();
  }
});

test("search handles HTTP 401 cleanly after debounce", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "POST",
      url: "https://api.linear.app/graphql",
      status: 401,
      body: JSON.stringify({ errors: [{ message: "Authentication required" }] }),
    },
  ]);

  try {
    const plugin = createLinearPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiKey: "bad_key" }, ctx);
    const pending = Promise.resolve(plugin.query("crash", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = await pending;
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "error");
    assert.equal(ans.rows[0]?.title, "Linear refused the token");
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
