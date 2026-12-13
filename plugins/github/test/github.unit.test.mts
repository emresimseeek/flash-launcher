import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createGitHubPlugin } from "../main.ts";

test("missing token shows setup row and emptyView guidance without network calls", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createGitHubPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "setup:github-token");
    assert.equal(ans.rows[0]?.actions?.[0]?.kind, "openSettings");
    assert.equal(ans.emptyView?.title, "GitHub token required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("repos command lists user repositories with splitView detail and filters", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.github.com/user/repos?sort=updated&per_page=25&affiliation=owner%2Ccollaborator%2Corganization_member",
      status: 200,
      body: JSON.stringify([
        {
          id: 101,
          name: "flash",
          full_name: "acme/flash",
          description: "Fast desktop launcher",
          html_url: "https://github.com/acme/flash",
          clone_url: "https://github.com/acme/flash.git",
          ssh_url: "git@github.com:acme/flash.git",
          private: false,
          fork: false,
          language: "Rust",
          stargazers_count: 2450,
          forks_count: 140,
          open_issues_count: 12,
          default_branch: "main",
          updated_at: "2026-12-01T10:00:00Z",
          topics: ["launcher", "rust"],
        },
        {
          id: 102,
          name: "internal-ops",
          full_name: "acme/internal-ops",
          description: "Private automation",
          html_url: "https://github.com/acme/internal-ops",
          private: true,
          fork: false,
          language: "TypeScript",
          stargazers_count: 3,
          forks_count: 0,
        },
      ]),
    },
  ]);

  try {
    const plugin = createGitHubPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ token: "ghp_test_token" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "acme/flash");
    assert.equal(ans.rows[0]?.accessory, "★ 2.5k");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "Rust", tone: "accent" }]);
    assert.deepEqual(ans.rows[1]?.badges, [
      { text: "TypeScript", tone: "accent" },
      { text: "Private", tone: "purple" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("git clone https://github.com/acme/flash.git"));
    assert.ok(ans.rows[0]?.detail?.metadata?.some((m) => m.label === "Visibility" && m.text === "Public"));
    assert.equal(stub.requests[0]?.headers["authorization"], "Bearer ghp_test_token");

    // Cached second call filtered to private hits cache with zero extra requests
    const privateCtx = Object.assign(fakeContext(), { filter: "private", cache: ctx.cache });
    const filtered = await plugin.query("", privateCtx);
    assert.ok(!Array.isArray(filtered));
    assert.equal(filtered.rows.length, 1);
    assert.equal(filtered.rows[0]?.title, "acme/internal-ops");
    assert.equal(stub.requests.length, 1);
  } finally {
    stub.restore();
  }
});

test("prs command searches pull requests with org scoping after typing pause", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.github.com/search/issues?q=is%3Apr%20is%3Aopen%20user%3Aacme%20auth&sort=updated&per_page=25",
      status: 200,
      body: JSON.stringify({
        items: [
          {
            id: 500,
            number: 42,
            title: "Add token refresh flow",
            state: "open",
            draft: false,
            html_url: "https://github.com/acme/api/pull/42",
            repository_url: "https://api.github.com/repos/acme/api",
            body: "Implements safe token refresh.",
            comments: 4,
            updated_at: "2026-12-10T08:00:00Z",
            user: { login: "ada" },
            labels: [{ name: "security" }, { name: "extra-label" }],
          },
          {
            id: 501,
            number: 43,
            title: "Merged release prep",
            state: "closed",
            draft: false,
            html_url: "https://github.com/acme/api/pull/43",
            repository_url: "https://api.github.com/repos/acme/api",
            pull_request: { merged_at: "2026-12-09T08:00:00Z" },
            user: { login: "linus" },
          },
          {
            id: 502,
            number: 44,
            title: "WIP refactor",
            state: "open",
            draft: true,
            html_url: "https://github.com/acme/api/pull/44",
            repository_url: "https://api.github.com/repos/acme/api",
            user: { login: "grace" },
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createGitHubPlugin();
    const ctx = Object.assign(fakeContext(), { command: "prs", filter: "open" });
    await plugin.start?.({ token: "ghp_test", defaultOrg: "acme" }, ctx);
    const pending = Promise.resolve(plugin.query("auth", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = await pending;
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 3);
    assert.equal(ans.rows[0]?.title, "Add token refresh flow");
    assert.equal(ans.rows[0]?.subtitle, "acme/api · #42 · @ada");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "Open", tone: "success" },
      { text: "security", tone: "neutral" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("gh pr checkout 42"));
    assert.equal(ans.rows[0]?.actions?.[1]?.title, "Copy Checkout Command");
    assert.deepEqual(ans.rows[1]?.badges, [{ text: "Merged", tone: "purple" }]);
    assert.deepEqual(ans.rows[2]?.badges, [{ text: "Draft", tone: "neutral" }]);
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("HTTP 401 returns token refused failure row and retry clears cache", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.github.com/search/issues?q=is%3Aissue%20is%3Aopen%20involves%3A%40me&sort=updated&per_page=25",
      status: 401,
      body: JSON.stringify({ message: "Bad credentials" }),
    },
  ]);

  try {
    const plugin = createGitHubPlugin();
    const ctx = Object.assign(fakeContext(), { command: "issues" });
    await plugin.start?.({ token: "bad_token" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "error");
    assert.equal(ans.rows[0]?.title, "GitHub refused the token");

    const actRes = await plugin.action?.({ id: "error" }, { id: "retry" }, ctx);
    assert.deepEqual(actRes, { refresh: true });
  } finally {
    stub.restore();
  }
});
