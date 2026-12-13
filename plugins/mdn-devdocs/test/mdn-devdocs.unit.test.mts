import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createMdnDevDocsPlugin } from "../main.ts";

test("empty query returns curated quick references without network calls", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createMdnDevDocsPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.ok(ans.rows.length >= 5);
    assert.equal(ans.rows[0]?.id, "quick:fetch");
    assert.equal(ans.rows[0]?.accessory, "Web API");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "MDN", tone: "accent" }]);
    assert.ok(ans.emptyView?.description?.includes("fetch"));
    assert.ok(ans.emptyView?.description?.includes("grid"));
    assert.ok(ans.emptyView?.description?.includes("Array.prototype.map"));
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("all filter queries MDN and DevDocs in parallel and renders splitView rows", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://developer.mozilla.org/api/v1/search?q=promise&locale=en-US&size=12",
      status: 200,
      body: JSON.stringify({
        documents: [
          {
            mdn_url: "/en-US/docs/Web/JavaScript/Reference/Global_Objects/Promise",
            title: "Promise",
            summary: "Represents the eventual completion of an asynchronous operation.",
            slug: "Web/JavaScript/Reference/Global_Objects/Promise",
          },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://documents.devdocs.io/typescript/index.json",
      status: 200,
      body: JSON.stringify({
        entries: [
          { name: "Awaited<Type>", path: "utility-types#awaitedtype", type: "Utility Types" },
          { name: "PromiseLike", path: "reference#promiselike", type: "Interfaces" },
        ],
      }),
    },
  ]);

  try {
    const plugin = createMdnDevDocsPlugin();
    const ctx = fakeContext();
    await plugin.start?.({}, ctx);
    const pending = Promise.resolve(plugin.query("promise", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = await pending;
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "Promise");
    assert.equal(ans.rows[0]?.accessory, "JS");
    assert.deepEqual(ans.rows[0]?.badges, [{ text: "MDN", tone: "purple" }]);
    assert.equal(ans.rows[1]?.title, "PromiseLike");
    assert.equal(ans.rows[1]?.accessory, "TS");
    assert.equal(ans.rows[1]?.badges?.[0]?.tone, "accent");
    assert.ok(ans.rows[0]?.detail?.markdown.includes("https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Promise"));
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("rust filter searches cached DevDocs index and HTTP 503 returns unavailable failure row", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://documents.devdocs.io/rust/index.json",
      status: 200,
      body: JSON.stringify({
        entries: [
          { name: "std::vec::Vec", path: "std/vec/struct.vec", type: "std::vec" },
          { name: "std::option::Option", path: "std/option/enum.option", type: "std::option" },
        ],
      }),
    },
    {
      method: "GET",
      url: "https://developer.mozilla.org/api/v1/search?q=grid&locale=en-US&size=12",
      status: 503,
      body: "Service Unavailable",
    },
  ]);

  try {
    const plugin = createMdnDevDocsPlugin();
    const rustCtx = Object.assign(fakeContext(), { filter: "rust" });
    await plugin.start?.({}, rustCtx);
    const p1 = Promise.resolve(plugin.query("vec", rustCtx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans1 = await p1;
    assert.ok(!Array.isArray(ans1));
    assert.equal(ans1.rows.length, 1);
    assert.equal(ans1.rows[0]?.title, "std::vec::Vec");
    assert.equal(ans1.rows[0]?.accessory, "Rust");
    assert.equal(ans1.rows[0]?.badges?.[0]?.tone, "orange");

    const mdnCtx = Object.assign(fakeContext(), { filter: "mdn" });
    const p2 = Promise.resolve(plugin.query("grid", mdnCtx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans2 = await p2;
    assert.ok(!Array.isArray(ans2));
    assert.equal(ans2.rows[0]?.id, "error");
    assert.equal(ans2.rows[0]?.title, "MDN & DevDocs is not answering");

    const retry = await plugin.action?.({ id: "error" }, { id: "retry" }, mdnCtx);
    assert.deepEqual(retry, { refresh: true });
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
