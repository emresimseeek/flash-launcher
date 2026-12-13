import assert from "node:assert/strict";
import { test } from "node:test";

import type { QueryAnswer } from "#flash";
import { fakeContext, stubFetch } from "#flash/testing";
import { createFigmaPlugin } from "../main.ts";
import { extractFigmaFileKey, FIGMA_API_BASE } from "../src/api.ts";
import { REFRESH_ACTION_ID } from "../src/rows.ts";

function asAnswer(res: QueryAnswer | unknown[]): QueryAnswer {
  return Array.isArray(res) ? { rows: res as QueryAnswer["rows"] } : (res as QueryAnswer);
}

test("missing accessToken and missing teamId show helpful emptyView states with studio window", async () => {
  const plugin = createFigmaPlugin();
  const ctx = fakeContext();
  await plugin.start?.({}, ctx);

  const ans1 = asAnswer(await plugin.query("", ctx));
  assert.equal(ans1.window, "studio");
  assert.equal(ans1.rows.length, 0);
  assert.equal(ans1.emptyView?.title, "Connect Figma in Settings");

  await plugin.settingsChanged?.({ accessToken: "figd_test" });
  const ans2 = asAnswer(await plugin.query("", ctx));
  assert.equal(ans2.window, "studio");
  assert.equal(ans2.rows.length, 0);
  assert.equal(ans2.emptyView?.title, "Set Your Figma Team ID");
});

test("extractFigmaFileKey parses design and file URLs", () => {
  assert.equal(
    extractFigmaFileKey("https://www.figma.com/design/AbCdEf1234567890/Flash-UI"),
    "AbCdEf1234567890",
  );
  assert.equal(extractFigmaFileKey("not a url"), undefined);
});

test("files and projects commands populate thumbnails, dedupe projectName, and render Figma/FigJam badges", async () => {
  const plugin = createFigmaPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ accessToken: "figd_secret", teamId: "999" }, ctx);

  const thumb1 = "https://alpha-sig.figma.com/thumbnails/file1.png";
  const thumb2 = "https://cdn.figma.com/thumbnails/file2.png";
  const stub = stubFetch([
    {
      method: "GET",
      url: `${FIGMA_API_BASE}/teams/999/projects`,
      status: 200,
      body: JSON.stringify({
        name: "Flash Design",
        projects: [
          { id: "p1", name: "Core UI" },
          { id: "p2", name: "Icons" },
        ],
      }),
    },
    {
      method: "GET",
      url: `${FIGMA_API_BASE}/projects/p1/files`,
      status: 200,
      body: JSON.stringify({
        files: [
          {
            key: "FILEKEY001",
            name: "Launcher Glass Tokens",
            last_modified: "2026-12-12T10:00:00Z",
            thumbnail_url: thumb1,
            editor_type: "figma",
          },
        ],
      }),
    },
    {
      method: "GET",
      url: `${FIGMA_API_BASE}/projects/p2/files`,
      status: 200,
      body: JSON.stringify({
        files: [
          {
            key: "FILEKEY002",
            name: "Architecture Jam",
            last_modified: "2026-12-13T09:00:00Z",
            thumbnail_url: thumb2,
            editor_type: "figjam",
          },
        ],
      }),
    },
    {
      method: "GET",
      url: `${FIGMA_API_BASE}/teams/999/projects`,
      status: 200,
      body: JSON.stringify({
        name: "Flash Design",
        projects: [{ id: "p1", name: "Core UI" }],
      }),
    },
  ]);

  try {
    const filesAns = asAnswer(await plugin.query("", ctx));
    assert.equal(filesAns.window, "studio");
    assert.equal(stub.requests[0]?.headers["x-figma-token"], "figd_secret");
    assert.equal(filesAns.rows.length, 2);
    // Most recently modified first
    assert.equal(filesAns.rows[0]?.title, "Architecture Jam");
    assert.equal(filesAns.rows[0]?.section, "Icons");
    assert.equal(filesAns.rows[0]?.subtitle, "Updated 2026-12-13");
    assert.equal(filesAns.rows[0]?.image, thumb2);
    assert.deepEqual(filesAns.rows[0]?.badges, [{ text: "FigJam", tone: "orange" }]);

    assert.equal(filesAns.rows[1]?.title, "Launcher Glass Tokens");
    assert.equal(filesAns.rows[1]?.section, "Core UI");
    assert.equal(filesAns.rows[1]?.subtitle, "Updated 2026-12-12");
    assert.equal(filesAns.rows[1]?.image, thumb1);
    assert.deepEqual(filesAns.rows[1]?.badges, [{ text: "Figma", tone: "purple" }]);
    assert.ok(filesAns.filter?.options.some((o) => o.value === "p1"));

    const projAns = asAnswer(await plugin.query("core", { ...ctx, command: "projects" }));
    assert.equal(projAns.window, "studio");
    assert.equal(projAns.rows.length, 1);
    assert.equal(projAns.rows[0]?.title, "Core UI");
    assert.equal(projAns.rows[0]?.subtitle, "Project ID p1");
    assert.equal(projAns.rows[0]?.actions?.[0]?.kind, "openUrl");
  } finally {
    stub.restore();
  }
});

test("HTTP 403 maps to noAccess failureRow and refresh action returns refresh:true", async () => {
  const plugin = createFigmaPlugin();
  const ctx = fakeContext();
  await plugin.start?.({ accessToken: "figd_denied", teamId: "403" }, ctx);

  const stub = stubFetch([
    {
      method: "GET",
      url: `${FIGMA_API_BASE}/teams/403/projects`,
      status: 403,
      body: JSON.stringify({ status: 403, err: "Forbidden" }),
    },
  ]);

  try {
    const ans = asAnswer(await plugin.query("", ctx));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows.length, 1);
    assert.equal(ans.rows[0]?.id, "error");
    assert.ok(ans.rows[0]?.title.includes("No access in Figma"));

    const res = await plugin.action?.({ id: "error" }, { id: REFRESH_ACTION_ID }, ctx);
    assert.equal(res?.refresh, true);
  } finally {
    stub.restore();
  }
});
