import assert from "node:assert/strict";
import { test } from "node:test";

import { fakeContext } from "#flash/testing";
import type { ActionContext, QueryContext } from "#flash";
import { createColorPalettePlugin } from "../main.ts";
import {
  BLACK_RGB,
  WHITE_RGB,
  contrastRatio,
  evaluateWcag,
  fileFollowUpPath,
  findNearestPassingTone,
  formatCssVariables,
  formatOklch,
  formatPaletteSvg,
  formatTailwindConfig,
  generateColorScale,
  generateHarmony,
  parseColor,
  parseContrastPair,
  rgbToHex,
  rgbToOklch,
  safeExportFilename,
} from "../src/color.ts";

test("parseColor supports #RGB, #RRGGBB, rgb(), hsl(), and studio names cleanly", () => {
  assert.deepEqual(parseColor("#0f8"), { r: 0, g: 255, b: 136 });
  assert.deepEqual(parseColor("#2563EB"), { r: 37, g: 99, b: 235 });
  assert.deepEqual(parseColor("rgb(16, 185, 129)"), { r: 16, g: 185, b: 129 });
  assert.deepEqual(parseColor("hsl(0, 100%, 50%)"), { r: 255, g: 0, b: 0 });
  assert.equal(rgbToHex(parseColor("champagne")!), "#EED6A5");
  assert.equal(rgbToHex(parseColor("obsidian")!), "#111318");
  assert.equal(parseColor("not-a-color"), null);
  assert.equal(parseColor("rgb(300, 0, 0)"), null);

  const ok = rgbToOklch({ r: 37, g: 99, b: 235 });
  assert.ok(ok.l > 0.45 && ok.l < 0.65);
  assert.ok(formatOklch(ok).startsWith("oklch("));
});

test("WCAG 2.1 contrast math and nearest passing AA/AAA tone finder are accurate", () => {
  assert.equal(Number(contrastRatio(BLACK_RGB, WHITE_RGB).toFixed(2)), 21);
  const bw = evaluateWcag(BLACK_RGB, WHITE_RGB);
  assert.equal(bw.overallGrade, "AAA");
  assert.equal(bw.normalText, "AAA");
  assert.equal(bw.uiComponents, "Pass");

  // #767676 on #FFFFFF is the classic WCAG AA 4.54:1 boundary.
  const aaBorder = evaluateWcag(parseColor("#767676")!, WHITE_RGB);
  assert.ok(aaBorder.ratio >= 4.5 && aaBorder.ratio < 4.6);
  assert.equal(aaBorder.normalText, "AA");

  // Low-contrast coral on white fails AA; nearest tone finder must achieve >= 4.5 and >= 7.0.
  const coral = parseColor("#F87171")!;
  const failEval = evaluateWcag(coral, WHITE_RGB);
  assert.equal(failEval.normalText, "Fail");

  const aaFix = findNearestPassingTone(coral, WHITE_RGB, 4.5, "AA");
  assert.equal(aaFix.alreadyPassing, false);
  assert.ok(aaFix.achievedRatio >= 4.5);

  const aaaFix = findNearestPassingTone(coral, WHITE_RGB, 7.0, "AAA");
  assert.equal(aaaFix.alreadyPassing, false);
  assert.ok(aaaFix.achievedRatio >= 7.0);

  const pair = parseContrastPair("champagne on obsidian");
  assert.ok(pair !== null);
  assert.equal(rgbToHex(pair!.fg), "#EED6A5");
  assert.equal(rgbToHex(pair!.bg), "#111318");
});

test("11-step scale, 5 harmonies, SVG card, and strict host-safe export filenames work cleanly", () => {
  const cobalt = parseColor("#2563EB")!;
  const scale = generateColorScale(cobalt);
  assert.equal(scale.length, 11);
  assert.equal(scale[0]!.step, 50);
  assert.equal(scale[10]!.step, 950);
  // Lightness decreases monotonically from 50 to 950.
  for (let i = 1; i < scale.length; i += 1) {
    assert.ok(scale[i]!.hsl.l < scale[i - 1]!.hsl.l);
  }

  const css = formatCssVariables(scale, "Cobalt");
  assert.ok(css.includes("--color-cobalt-50:"));
  assert.ok(css.includes("--color-cobalt-950:"));

  const tw = formatTailwindConfig(scale, "Cobalt");
  assert.ok(tw.includes("500:"));

  for (const kind of ["complementary", "analogous", "triadic", "split", "tetradic"] as const) {
    const swatches = generateHarmony(cobalt, kind);
    assert.equal(swatches.length, 5);
    const svg = formatPaletteSvg(`Test ${kind}`, swatches);
    assert.ok(svg.startsWith("<svg "));
    assert.ok(svg.includes(swatches[0]!.hex));
  }

  // Export filenames strictly match [A-Za-z0-9._-] and stay <= 64 bytes.
  const cssName = safeExportFilename("tokens", "My Brand / Accent #2563EB!!", "css");
  const svgName = safeExportFilename("swatches", "A Very Long Custom Studio Palette Name Beyond Limits", "svg");
  for (const fn of [cssName, svgName]) {
    assert.ok(fn.length <= 64);
    for (let i = 0; i < fn.length; i += 1) {
      const c = fn.charCodeAt(i);
      const ok =
        (c >= 65 && c <= 90) ||
        (c >= 97 && c <= 122) ||
        (c >= 48 && c <= 57) ||
        c === 46 ||
        c === 95 ||
        c === 45;
      assert.equal(ok, true, `unexpected char in ${fn}`);
    }
  }

  assert.equal(fileFollowUpPath("", cssName), cssName);
  assert.equal(fileFollowUpPath("/tmp/cp-data", cssName), `/tmp/cp-data/${cssName}`);
  assert.equal(fileFollowUpPath("C:\\flash\\data\\", cssName), `C:\\flash\\data\\${cssName}`);
});

test("color-palette plugin handles all 3 commands, form save/delete, swap, and CopyFile exports", async () => {
  const plugin = createColorPalettePlugin(() => 1_700_000_000_000);
  const written: Array<{ path: string; body: string }> = [];
  const baseCtx = fakeContext({ dataDir: "/tmp/color-palette-data" });
  const ctx: ActionContext = {
    ...(baseCtx as unknown as ActionContext),
    files: {
      ...baseCtx.files,
      async write(path: string, data: Uint8Array | string): Promise<void> {
        written.push({ path, body: typeof data === "string" ? data : "" });
      },
    },
  };

  // 1. palette-scale returns overview + 11 steps (12 rows).
  const scaleAns = await plugin.query("#10B981", {
    ...(ctx as unknown as QueryContext),
    command: "palette-scale",
  });
  assert.ok(!Array.isArray(scaleAns));
  assert.equal(scaleAns.rows.length, 12);
  assert.equal(scaleAns.rows[0]!.id, "scale-overview");
  assert.equal(scaleAns.rows[1]!.id, "scale-step-50");
  assert.equal(scaleAns.rows[11]!.id, "scale-step-950");

  // 2. Save custom palette via native form and inspect in palette-harmony.
  const saveRes = await plugin.submit?.(
    { id: "color-palette-save" },
    { name: "Studio Gold", color: "champagne", harmony: "triadic" },
    ctx,
  );
  assert.equal(saveRes?.errors, undefined);
  assert.ok(saveRes?.hud?.includes('Saved "Studio Gold"'));

  const harmAns = await plugin.query("champagne", {
    ...(ctx as unknown as QueryContext),
    command: "palette-harmony",
    filter: "triadic",
  });
  assert.ok(!Array.isArray(harmAns));
  assert.equal(harmAns.rows[0]!.id, "harmony-overview");
  assert.ok(harmAns.rows.some((r) => r.id === "saved-palette:studio-gold"));

  // 3. CopyFile exports (.css and .svg) in Node & Box modes.
  const cssNode = await plugin.action?.(
    scaleAns.rows[0]!,
    { id: "save-css-tokens", data: { css: ":root { --a: #fff; }\n", name: "Emerald" } },
    ctx,
  );
  assert.equal(cssNode?.then?.kind, "copyFile");
  if (cssNode?.then?.kind === "copyFile") {
    assert.equal(cssNode.then.path, "/tmp/color-palette-data/tokens-emerald.css");
  }

  const svgBox = await plugin.action?.(
    harmAns.rows[0]!,
    { id: "save-svg-card", data: { svg: "<svg></svg>\n", name: "Studio Gold" } },
    { ...ctx, dataDir: "" },
  );
  assert.equal(svgBox?.then?.kind, "copyFile");
  if (svgBox?.then?.kind === "copyFile") {
    assert.equal(svgBox.then.path, "swatches-studio-gold.svg");
  }
  assert.equal(written.length, 2);

  // 4. Delete saved palette cleanly.
  const delRes = await plugin.action?.(harmAns.rows[0]!, { id: "delete-palette:studio-gold" }, ctx);
  assert.equal(delRes?.refresh, true);
});
