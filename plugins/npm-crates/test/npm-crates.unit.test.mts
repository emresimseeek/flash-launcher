import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createNpmCratesPlugin } from "../main.ts";

test("empty query shows popular suggestions without network requests", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createNpmCratesPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.ok(ans.rows.length >= 6);
    assert.equal(ans.rows[0]?.actions?.[0]?.kind, "setQuery");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "npm", tone: "danger" }]);
    assert.equal(ans.emptyView?.title, "Search npm & crates.io");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("search command queries npm and crates.io in parallel with install snippets", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://registry.npmjs.org/-/v1/search?text=serde&size=8",
      status: 200,
      body: JSON.stringify({
        objects: [
          {
            package: {
              name: "serde-js",
              version: "1.4.2",
              description: "Typed serialization utilities",
              date: "2026-10-01T00:00:00Z",
              keywords: ["json", "ts"],
              publisher: { username: "dev" },
              links: { npm: "https://www.npmjs.com/package/serde-js", repository: "https://github.com/acme/serde-js" },
            },
            downloads: { weekly: 12500 },
            score: { final: 0.88 },
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://crates.io/api/v1/crates?q=serde&per_page=8",
      status: 200,
      body: JSON.stringify({
        crates: [
          {
            id: "serde",
            name: "serde",
            max_stable_version: "1.0.217",
            description: "A generic serialization/deserialization framework",
            downloads: 450_000_000,
            recent_downloads: 32_000_000,
            updated_at: "2026-12-01T00:00:00Z",
            documentation: "https://docs.rs/serde",
            repository: "https://github.com/serde-rs/serde",
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createNpmCratesPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const pending = Promise.resolve(plugin.query("serde", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = await pending;
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.emptyView?.title, "No matching packages");
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "serde-js");
    assert.equal(ans.rows[0]?.accessory, "12.5k dl");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "npm", tone: "danger" },
      { text: "v1.4.2", tone: "accent" },
    ]);
    assert.ok(ans.rows[0]?.detail?.markdown.includes("npm i serde-js"));
    assert.equal(ans.rows[1]?.title, "serde");
    assert.equal(ans.rows[1]?.accessory, "450.0M dl");
    assert.deepEqual(ans.rows[1]?.badges, [
      { text: "crates.io", tone: "orange" },
      { text: "v1.0.217", tone: "accent" },
    ]);
    assert.ok(ans.rows[1]?.detail?.markdown.includes("cargo add serde"));
    assert.ok(ans.rows[1]?.detail?.markdown.includes('serde = "1.0.217"'));
    assert.ok(stub.requests[1]?.headers["user-agent"]?.includes("Flash-Launcher-Plugin"));
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("npm and crates subcommands target single registries and handle HTTP 500 + retry", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://crates.io/api/v1/crates?q=tokio&per_page=15",
      status: 200,
      body: JSON.stringify({
        crates: [
          {
            id: "tokio",
            name: "tokio",
            max_stable_version: "1.42.0",
            description: "Async runtime for Rust",
            downloads: 210_000_000,
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://registry.npmjs.org/-/v1/search?text=broken&size=15",
      status: 500,
      body: "Internal Server Error",
    },
  ]);

  try {
    const plugin = createNpmCratesPlugin();
    const cratesCtx = Object.assign(fakeContext(), { command: "crates" });
    await plugin.start?.({}, cratesCtx);
    const p1 = Promise.resolve(plugin.query("tokio", cratesCtx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans1 = await p1;
    assert.ok(!Array.isArray(ans1));
    assert.equal(ans1.rows.length, 1);
    assert.equal(ans1.rows[0]?.title, "tokio");

    const npmCtx = Object.assign(fakeContext(), { command: "npm" });
    const p2 = Promise.resolve(plugin.query("broken", npmCtx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans2 = await p2;
    assert.ok(!Array.isArray(ans2));
    assert.equal(ans2.rows[0]?.id, "error");
    assert.equal(ans2.rows[0]?.title, "Package Registry is not answering");

    const retry = await plugin.action?.({ id: "error" }, { id: "retry" }, npmCtx);
    assert.deepEqual(retry, { refresh: true });
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
