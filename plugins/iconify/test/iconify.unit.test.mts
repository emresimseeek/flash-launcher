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

test("empty query shows curated starter cards in native grid layout with collection tabs", async () => {
  const plugin = createIconifyPlugin();
  const ctx = { ...fakeContext(), views: ["list", "grid"] };

  const ans = asAnswer(await plugin.query("", ctx));
  assert.equal(ans.window, "studio");
  assert.deepEqual(ans.layout, { kind: "grid", columns: 6, aspect: "1", cellStyle: "glyph" });
  assert.ok(ans.rows.length >= 6);
  assert.ok(ans.rows[0]?.glyph);
  assert.equal(ans.rows[0]?.actions?.[0]?.kind, "setQuery");
  assert.deepEqual(
    ans.filter?.options.map((o) => o.title),
    ["All", "Lucide", "Heroicons", "Tabler", "Phosphor", "Simple Icons"],
  );
});

test("search queries api.iconify.design, attaches inline SVG previews, and supports instant Copy/Paste SVG", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = createIconifyPlugin();
  const baseCtx = fakeContext();
  const ctx = { ...baseCtx, filter: "lucide", views: ["list", "grid"] };

  const pathBody = '<path d="M3 10L12 3l9 7"/>';
  const expectedBatchSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">${pathBody}</svg>`;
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
      url: `${ICONIFY_API_BASE}/lucide.json?icons=home%2Chome-plus`,
      status: 200,
      body: JSON.stringify({
        width: 24,
        height: 24,
        icons: {
          home: { body: pathBody },
          "home-plus": { body: pathBody },
        },
      }),
    },
  ]);

  try {
    const pending = Promise.resolve(plugin.query("home", ctx));
    await Promise.resolve();
    mock.timers.tick(SUGGEST_PAUSE_MS);
    const ans = asAnswer(await pending);
    assert.equal(ans.window, "studio");
    assert.deepEqual(ans.layout, { kind: "grid", columns: 6, aspect: "1", cellStyle: "glyph" });
    assert.equal(ans.rows.length, 2);
    assert.equal(ans.rows[0]?.title, "home");
    assert.equal(ans.rows[0]?.subtitle, "Lucide");
    assert.equal(ans.rows[0]?.glyph, "⌂");
    assert.deepEqual(ans.rows[0]?.visual, {
      kind: "image",
      src: expectedBatchSvg,
      checkerboard: true,
      caption: "lucide:home",
    });
    assert.equal(ans.rows[0]?.actions?.[0]?.title, "Copy SVG");
    assert.equal(ans.rows[0]?.actions?.[1]?.title, "Copy Icon Name");
    assert.equal(ans.rows[0]?.actions?.[2]?.title, "Paste SVG");
    assert.ok(ans.rows[0]?.detail?.markdown.includes('<Icon icon="lucide:home" />'));

    // Copy SVG and Paste SVG reuse cached inline SVG from batch with zero extra network calls
    const copyRes = await plugin.action?.(
      { id: "icon:lucide:home" },
      { id: COPY_SVG_ACTION_ID, data: { id: "lucide:home", prefix: "lucide", name: "home" } },
      ctx,
    );
    assert.equal(copyRes?.then?.kind, "copyText");
    if (copyRes?.then?.kind === "copyText") {
      assert.equal(copyRes.then.text, expectedBatchSvg);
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
    assert.equal(ans.window, "studio");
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
