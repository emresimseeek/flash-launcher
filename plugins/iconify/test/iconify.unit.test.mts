import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer } from "#flash";
import { SUGGEST_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createIconifyPlugin } from "../main.ts";
import { ICONIFY_API_BASE } from "../src/api.ts";
import { COPY_SVG_ACTION_ID, PASTE_SVG_ACTION_ID, REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("empty query shows curated starter topic rows with setQuery actions", async () => {
  const plugin = createIconifyPlugin();
  const ctx = fakeContext();

  const ans = asAnswer(await plugin.query("", ctx));
  assert.ok(ans.rows.length >= 6);
  assert.equal(ans.rows[0]?.actions?.[0]?.kind, "setQuery");
});

test("search queries api.iconify.design with collection prefix and renders metadata & SVG actions", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createIconifyPlugin();
  const baseCtx = fakeContext();
  const ctx = { ...baseCtx, filter: "lucide" };

  const svgMarkup = '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M3 10L12 3l9 7"/></svg>';
  const stub = stubFetch([
    {
      method: "GET",
      url: `${ICONIFY_API_BASE}/search?query=home&limit=36&prefix=lucide`,
      status: 200,
      body: JSON.stringify({
        total: 12,
        icons: ["lucide:home", "lucide:home-plus"],
        collections: {
          lucide: {
            name: "Lucide",
            height: 24,
            author: { name: "Lucide Contributors" },
            license: { spdx: "ISC" },
          },
        },
      }),
    },
    {
      method: "GET",
      url: `${ICONIFY_API_BASE}/lucide/home.svg`,
      status: 200,
      body: svgMarkup,
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("home", ctx));
    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "home");
    assert.equal(ans.rows[0]?.subtitle, "Lucide (lucide:home)");
    assert.ok(ans.rows[0]?.detail?.markdown.includes('<Icon icon="lucide:home" />'));

    // Copy raw SVG fetches once, then Paste raw SVG reuses ctx.cache
    const copyRes = await plugin.action?.(
      { id: "icon:lucide:home" },
      { id: COPY_SVG_ACTION_ID, data: { id: "lucide:home", prefix: "lucide", name: "home" } },
      ctx,
    );
    assert.equal(copyRes?.then?.kind, "copyText");
    if (copyRes?.then?.kind === "copyText") {
      assert.equal(copyRes.then.text, svgMarkup);
    }

    const pasteRes = await plugin.action?.(
      { id: "icon:lucide:home" },
      { id: PASTE_SVG_ACTION_ID, data: { id: "lucide:home", prefix: "lucide", name: "home" } },
      ctx,
    );
    assert.equal(stub.requests.length, 2);
    assert.equal(pasteRes?.then?.kind, "pasteText");
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("HTTP 500 returns failureRow and refresh clears cache", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createIconifyPlugin();
  const ctx = fakeContext();

  const stub = stubFetch([
    {
      method: "GET",
      url: `${ICONIFY_API_BASE}/search?query=broken&limit=36`,
      status: 500,
      body: "Internal Server Error",
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("broken", ctx));
    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "error");
    assert.ok(ans.rows[0]?.title.includes("Iconify is not answering"));

    const act = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(act?.refresh, true);
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});
