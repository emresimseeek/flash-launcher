// Color Palette Studio: offline 11-step color scales, harmonies, and WCAG 2.1 contrast checker (API 1.12).
import type {
  Action,
  ActionResult,
  FieldValue,
  MetadataEntry,
  Page,
  Plugin,
  QueryAnswer,
  Row,
  Storage,
  SubmitResult,
} from "#flash";
import {
  HARMONY_OPTIONS,
  MAX_SAVED_PALETTES,
  SCALE_PRESET_OPTIONS,
  STUDIO_COLORS,
  fileFollowUpPath,
  formatCssVariables,
  formatHsl,
  formatOklch,
  formatPaletteSvg,
  formatRgb,
  formatTailwindConfig,
  generateColorScale,
  generateHarmony,
  harmonyLabel,
  makePaletteId,
  normalizeHarmonyKind,
  parseColor,
  parseStoredPalettes,
  rgbToHex,
  rgbToHsl,
  rgbToOklch,
  safeExportFilename,
  slugTokenName,
} from "./src/color.ts";
import type {
  HarmonyKind,
  RgbColor,
  SavedPalette,
  ScaleStepEntry,
  SwatchEntry,
  WcagGrade,
} from "./src/color.ts";

const PALETTES_STORAGE_KEY = "color-palette:saved:v1";
const SAVE_PALETTE_FORM_ID = "color-palette-save";

async function loadSavedPalettes(storage: Storage): Promise<SavedPalette[]> {
  try {
    return parseStoredPalettes(await storage.get(PALETTES_STORAGE_KEY));
  } catch {
    return [];
  }
}

async function savePalettes(storage: Storage, list: readonly SavedPalette[]): Promise<void> {
  try {
    await storage.set(PALETTES_STORAGE_KEY, JSON.stringify(list));
  } catch {
    // Best-effort local storage persistence.
  }
}

function readStringField(values: Record<string, FieldValue>, key: string): string {
  const v = values[key];
  return typeof v === "string" ? v : "";
}

function gradeTone(grade: WcagGrade): "success" | "accent" | "warning" | "danger" {
  if (grade === "AAA") return "success";
  if (grade === "AA") return "accent";
  if (grade === "AA Large") return "warning";
  return "danger";
}

function buildSavePaletteForm(defaults?: { readonly baseHex?: string; readonly harmony?: HarmonyKind }): Page {
  return {
    kind: "form",
    id: SAVE_PALETTE_FORM_ID,
    title: "Save Custom Color Palette",
    submitTitle: "Save Palette",
    fields: [
      {
        kind: "text",
        id: "name",
        title: "Palette Name",
        placeholder: "e.g. Brand Accent, Studio Dark, Ocean UI",
        required: true,
        maxChars: 80,
      },
      {
        kind: "text",
        id: "color",
        title: "Base Color (#hex, rgb(), hsl(), or studio name)",
        placeholder: "#2563EB or champagne",
        required: true,
        maxChars: 48,
        ...(defaults?.baseHex ? { default: defaults.baseHex } : {}),
      },
      {
        kind: "choice",
        id: "harmony",
        title: "Harmony Type",
        required: true,
        default: defaults?.harmony ?? "complementary",
        choices: HARMONY_OPTIONS.map((o) => ({ value: o.value, title: o.title })),
      },
    ],
  };
}

function buildScaleView(base: RgbColor, label: string, tokenName: string): Row[] {
  const hex = rgbToHex(base);
  const hsl = rgbToHsl(base);
  const oklch = rgbToOklch(base);
  const scale = generateColorScale(base);
  const cssVars = formatCssVariables(scale, tokenName);
  const tailwindCfg = formatTailwindConfig(scale, tokenName);
  const svgSwatches: SwatchEntry[] = scale
    .filter((s) => s.step === 100 || s.step === 300 || s.step === 500 || s.step === 700 || s.step === 900)
    .map((s) => ({
      label: `${tokenName}-${s.step}`,
      role: `Step ${s.step}`,
      rgb: s.rgb,
      hex: s.hex,
      hsl: s.hsl,
      oklch: s.oklch,
      contrastWhite: s.contrastWhite,
      contrastBlack: s.contrastBlack,
    }));
  const svgCard = formatPaletteSvg(`${label} (${hex})`, svgSwatches);

  const tableLines = scale.map(
    (s: ScaleStepEntry) =>
      `| **${s.step}** | \`${s.hex}\` | \`${formatOklch(s.oklch)}\` | ${s.contrastWhite.toFixed(2)}:1 (${s.gradeWhite}) | ${s.contrastBlack.toFixed(2)}:1 (${s.gradeBlack}) |`,
  );

  const overviewMd = [
    `# Color Scale: ${label} (${hex})`,
    "",
    `- **Hex:** \`${hex}\` | **RGB:** \`${formatRgb(base)}\` | **HSL:** \`${formatHsl(hsl)}\` | **OKLCH:** \`${formatOklch(oklch)}\``,
    "",
    "## 11-Step Scale (50 to 950)",
    "",
    "| Step | Hex | OKLCH | On #FFFFFF | On #000000 |",
    "| --- | --- | --- | --- | --- |",
    ...tableLines,
    "",
    "## CSS Custom Properties",
    "",
    "```css",
    cssVars.trimEnd(),
    "```",
  ].join("\n");

  const rows: Row[] = [
    {
      id: "scale-overview",
      title: `${label} (${hex})`,
      subtitle: `${formatRgb(base)} · ${formatHsl(hsl)} · ${formatOklch(oklch)}`,
      accessory: hex,
      section: "Color Scale",
      icon: "sparkles",
      color: hex,
      badges: [
        { text: "Base", tone: "accent" },
        { text: "OKLCH", tone: "success" },
      ],
      detail: {
        markdown: overviewMd,
        metadata: [
          { label: "Base Hex", text: hex },
          { label: "RGB", text: formatRgb(base) },
          { label: "HSL", text: formatHsl(hsl) },
          { label: "OKLCH", text: formatOklch(oklch) },
          { label: "Token Prefix", text: `--color-${slugTokenName(tokenName)}-` },
        ],
      },
      actions: [
        {
          kind: "copyText",
          title: "Copy CSS Variables",
          text: cssVars,
          icon: "copy",
        },
        {
          kind: "copyText",
          title: "Copy Tailwind Config",
          text: tailwindCfg,
          icon: "code",
          shortcut: "cmd+shift+t",
        },
        {
          kind: "run",
          id: "save-css-tokens",
          title: "Save .css Tokens",
          icon: "doc",
          shortcut: "cmd+shift+e",
          data: { css: cssVars, name: tokenName },
        },
        {
          kind: "run",
          id: "save-svg-card",
          title: "Save Swatch Card .svg",
          icon: "image",
          data: { svg: svgCard, name: `${tokenName}-scale` },
        },
        {
          kind: "push",
          title: "Save Custom Palette",
          icon: "plus",
          shortcut: "cmd+n",
          view: buildSavePaletteForm({ baseHex: hex, harmony: "complementary" }),
        },
      ],
    },
  ];

  for (const s of scale) {
    const varName = `--color-${slugTokenName(tokenName)}-${s.step}`;
    const bestOnWhite = s.gradeWhite !== "Fail";
    const bestOnBlack = s.gradeBlack !== "Fail";
    const bestGrade = s.contrastWhite >= s.contrastBlack ? s.gradeWhite : s.gradeBlack;
    rows.push({
      id: `scale-step-${s.step}`,
      title: `${s.step}`,
      subtitle: `${formatOklch(s.oklch)} · #FFF ${s.contrastWhite.toFixed(1)}:1 (${s.gradeWhite}) · #000 ${s.contrastBlack.toFixed(1)}:1 (${s.gradeBlack})`,
      accessory: `Text ${s.bestTextHex}`,
      section: "Scale Steps",
      icon: "circle",
      color: s.hex,
      badges: [
        { text: bestGrade, tone: gradeTone(bestGrade) },
        { text: `#FFF ${s.gradeWhite}`, tone: bestOnWhite ? gradeTone(s.gradeWhite) : "neutral" },
        { text: `#000 ${s.gradeBlack}`, tone: bestOnBlack ? gradeTone(s.gradeBlack) : "neutral" },
      ],
      detail: {
        markdown: [
          `# Step ${s.step}: \`${s.hex}\``,
          "",
          `- **CSS Variable:** \`${varName}: ${s.hex};\``,
          `- **RGB:** \`${formatRgb(s.rgb)}\``,
          `- **HSL:** \`${formatHsl(s.hsl)}\``,
          `- **OKLCH:** \`${formatOklch(s.oklch)}\``,
          `- **Contrast on #FFFFFF:** ${s.contrastWhite.toFixed(2)}:1 (**${s.gradeWhite}**)`,
          `- **Contrast on #000000:** ${s.contrastBlack.toFixed(2)}:1 (**${s.gradeBlack}**)`,
          `- **Recommended Foreground Text:** \`${s.bestTextHex}\``,
        ].join("\n"),
      },
      actions: [
        { kind: "copyText", title: "Copy Hex", text: s.hex, icon: "copy" },
        { kind: "copyText", title: "Copy CSS Variable", text: `${varName}: ${s.hex};`, icon: "code" },
        { kind: "copyText", title: "Copy OKLCH", text: formatOklch(s.oklch), icon: "code" },
        { kind: "copyText", title: "Copy HSL", text: formatHsl(s.hsl), icon: "code" },
      ],
    });
  }

  return rows;
}

function buildHarmonyView(
  base: RgbColor,
  harmony: HarmonyKind,
  saved: readonly SavedPalette[],
  baseLabel: string,
): Row[] {
  const hex = rgbToHex(base);
  const swatches = generateHarmony(base, harmony);
  const hTitle = harmonyLabel(harmony);
  const cssVars = [
    `:root {`,
    ...swatches.map((s, idx) => `  --harmony-${harmony}-${idx + 1}: ${s.hex}; /* ${s.label} */`),
    `}`,
  ].join("\n") + "\n";
  const svgCard = formatPaletteSvg(`${hTitle}: ${baseLabel} (${hex})`, swatches);

  const md = [
    `# ${hTitle} Harmony (${hex})`,
    "",
    "| Swatch | Role | Hex | HSL | OKLCH |",
    "| --- | --- | --- | --- | --- |",
    ...swatches.map(
      (s) => `| ${s.label} | ${s.role} | \`${s.hex}\` | \`${formatHsl(s.hsl)}\` | \`${formatOklch(s.oklch)}\` |`,
    ),
    "",
    "```css",
    cssVars.trimEnd(),
    "```",
  ].join("\n");

  const rows: Row[] = [
    {
      id: "harmony-overview",
      title: `${hTitle} Palette (${hex})`,
      subtitle: swatches.map((s) => s.hex).join(" · "),
      accessory: `${swatches.length} colors`,
      section: "Color Harmony",
      icon: "sparkles",
      color: hex,
      badges: [
        { text: hTitle, tone: "accent" },
        { text: hex, tone: "success" },
      ],
      detail: {
        markdown: md,
        metadata: [
          { label: "Harmony", text: hTitle },
          { label: "Base Color", text: hex },
          { label: "Swatches", text: `${swatches.length}` },
        ],
      },
      actions: [
        { kind: "copyText", title: "Copy Harmony Hex List", text: swatches.map((s) => s.hex).join(", "), icon: "copy" },
        { kind: "copyText", title: "Copy CSS Variables", text: cssVars, icon: "code" },
        {
          kind: "run",
          id: "save-svg-card",
          title: "Save Swatch Card .svg",
          icon: "image",
          shortcut: "cmd+shift+e",
          data: { svg: svgCard, name: `${harmony}-${hex.slice(1)}` },
        },
        {
          kind: "run",
          id: "save-css-tokens",
          title: "Save .css Tokens",
          icon: "doc",
          data: { css: cssVars, name: `${harmony}-${hex.slice(1)}` },
        },
        {
          kind: "push",
          title: "Save to My Palettes",
          icon: "plus",
          shortcut: "cmd+n",
          view: buildSavePaletteForm({ baseHex: hex, harmony }),
        },
      ],
    },
  ];

  swatches.forEach((s, idx) => {
    rows.push({
      id: `harmony-swatch-${idx}`,
      title: `${s.label}: ${s.hex}`,
      subtitle: `${s.role} · ${formatHsl(s.hsl)} · ${formatOklch(s.oklch)}`,
      accessory: s.hex,
      section: `${hTitle} Swatches`,
      icon: "circle",
      color: s.hex,
      detail: {
        markdown: [
          `# ${s.label} (\`${s.hex}\`)`,
          "",
          `- **Role:** ${s.role}`,
          `- **RGB:** \`${formatRgb(s.rgb)}\``,
          `- **HSL:** \`${formatHsl(s.hsl)}\``,
          `- **OKLCH:** \`${formatOklch(s.oklch)}\``,
          `- **On #FFFFFF:** ${s.contrastWhite.toFixed(2)}:1 | **On #000000:** ${s.contrastBlack.toFixed(2)}:1`,
        ].join("\n"),
      },
      actions: [
        { kind: "copyText", title: "Copy Hex", text: s.hex, icon: "copy" },
        { kind: "copyText", title: "Copy OKLCH", text: formatOklch(s.oklch), icon: "code" },
        { kind: "copyText", title: "Copy RGB", text: formatRgb(s.rgb), icon: "code" },
      ],
    });
  });

  for (const p of saved) {
    const pRgb = parseColor(p.baseHex);
    const pSwatches = pRgb ? generateHarmony(pRgb, p.harmony) : [];
    const pSvg = formatPaletteSvg(`${p.name} (${p.baseHex})`, pSwatches);
    rows.push({
      id: `saved-palette:${p.id}`,
      title: p.name,
      subtitle: `${harmonyLabel(p.harmony)} · ${p.colors.join(" ")}`,
      accessory: p.baseHex,
      section: "Saved Palettes",
      icon: "doc",
      color: p.baseHex,
      badges: [{ text: harmonyLabel(p.harmony), tone: "neutral" }],
      detail: {
        markdown: [
          `# ${p.name}`,
          "",
          `- **Base:** \`${p.baseHex}\` | **Harmony:** ${harmonyLabel(p.harmony)}`,
          `- **Colors:** ${p.colors.map((c) => `\`${c}\``).join(", ")}`,
        ].join("\n"),
      },
      actions: [
        { kind: "copyText", title: "Copy Palette Hex List", text: p.colors.join(", "), icon: "copy" },
        {
          kind: "run",
          id: "save-svg-card",
          title: "Save Swatch Card .svg",
          icon: "image",
          data: { svg: pSvg, name: p.name },
        },
        {
          kind: "run",
          id: `delete-palette:${p.id}`,
          title: "Delete Saved Palette",
          icon: "trash",
          section: "Manage",
          destructive: true,
          confirm: {
            title: `Delete "${p.name}"?`,
            message: "This permanently removes the saved palette from local plugin storage.",
            primary: "Delete",
          },
        },
      ],
    });
  }

  return rows;
}

export function createColorPalettePlugin(nowFn: () => number = () => Date.now()): Plugin {
  return {
    async query(text, ctx): Promise<QueryAnswer> {
      const command = ctx.command ?? "palette-scale";
      const trimmed = text.trim();

      if (command === "palette-harmony") {
        const harmony = normalizeHarmonyKind(ctx.filter);
        const saved = await loadSavedPalettes(ctx.storage);
        const parsed = parseColor(trimmed);
        const base = parsed ?? parseColor("#2563EB")!;
        const baseLabel = parsed && trimmed ? trimmed : "Cobalt";
        return {
          rows: buildHarmonyView(base, harmony, saved, baseLabel),
          layout: ctx.views.includes("grid")
            ? { kind: "grid", columns: 5, aspect: "4/3", cellStyle: "swatch" }
            : { kind: "list", splitView: true },
          window: "studio",
          filter: {
            style: "tabs",
            options: HARMONY_OPTIONS.map((o) => ({ value: o.value, title: o.title })),
            selected: harmony,
          },
        };
      }

      // Default: palette-scale
      const presetKey = ctx.filter || "cobalt";
      const preset = SCALE_PRESET_OPTIONS.find((p) => p.value === presetKey) ?? SCALE_PRESET_OPTIONS[0]!;
      const parsedInput = parseColor(trimmed);
      const base = parsedInput ?? parseColor(preset.hex)!;
      const label = parsedInput ? trimmed : preset.title.split(" ")[0]!;
      const tokenName = parsedInput ? (STUDIO_COLORS[trimmed.toLowerCase()] ? trimmed : `c-${rgbToHex(base).slice(1)}`) : preset.value;

      return {
        rows: buildScaleView(base, label, tokenName),
        layout: ctx.views.includes("grid")
          ? { kind: "grid", columns: 6, aspect: "4/3", cellStyle: "swatch" }
          : { kind: "list", splitView: true },
        window: "studio",
        filter: {
          style: "tabs",
          options: SCALE_PRESET_OPTIONS.map((o) => ({ value: o.value, title: o.title.split(" ")[0]! })),
          selected: preset.value,
        },
      };
    },

    async action(_row, act, ctx): Promise<ActionResult | void> {
      if (act.id === "save-css-tokens") {
        const data = (act.data && typeof act.data === "object"
          ? (act.data as Record<string, unknown>)
          : {}) as Record<string, unknown>;
        const css = typeof data["css"] === "string" ? data["css"] : "";
        const name = typeof data["name"] === "string" ? data["name"] : "palette";
        if (!css.trim()) return { hud: "Nothing to export" };
        const fileName = safeExportFilename("tokens", name, "css");
        await ctx.files.write(fileName, css);
        const path = fileFollowUpPath(ctx.dataDir, fileName);
        const hudText = `Saved ${fileName}`;
        ctx.toast?.({ id: "color-palette-css", style: "success", title: hudText });
        ctx.hud?.(hudText, "doc");
        return {
          then: { kind: "copyFile", path },
          hud: hudText,
          message: hudText,
        };
      }

      if (act.id === "save-svg-card") {
        const data = (act.data && typeof act.data === "object"
          ? (act.data as Record<string, unknown>)
          : {}) as Record<string, unknown>;
        const svg = typeof data["svg"] === "string" ? data["svg"] : "";
        const name = typeof data["name"] === "string" ? data["name"] : "palette";
        if (!svg.trim()) return { hud: "Nothing to export" };
        const fileName = safeExportFilename("swatches", name, "svg");
        await ctx.files.write(fileName, svg);
        const path = fileFollowUpPath(ctx.dataDir, fileName);
        const hudText = `Saved ${fileName}`;
        ctx.toast?.({ id: "color-palette-svg", style: "success", title: hudText });
        ctx.hud?.(hudText, "image");
        return {
          then: { kind: "copyFile", path },
          hud: hudText,
          message: hudText,
        };
      }

      if (act.id.startsWith("delete-palette:")) {
        const id = act.id.slice("delete-palette:".length);
        const saved = await loadSavedPalettes(ctx.storage);
        const target = saved.find((p) => p.id === id);
        if (!target) return { hud: "Saved palette not found" };
        const next = saved.filter((p) => p.id !== id);
        await savePalettes(ctx.storage, next);
        const msg = `Deleted "${target.name}"`;
        ctx.toast?.({ id: "color-palette-delete", style: "success", title: msg });
        return { refresh: true, hud: msg };
      }
    },

    async submit(form, values, ctx): Promise<SubmitResult> {
      if (form.id !== SAVE_PALETTE_FORM_ID) {
        return { message: "Unknown form" };
      }
      const name = readStringField(values, "name").trim().slice(0, 80);
      const colorRaw = readStringField(values, "color").trim();
      const harmony = normalizeHarmonyKind(readStringField(values, "harmony"));

      const errors: Record<string, string> = {};
      if (!name) errors["name"] = "Enter a palette name.";
      const parsed = parseColor(colorRaw);
      if (!parsed) {
        errors["color"] = "Enter a valid #hex, rgb(r,g,b), hsl(h,s%,l%), or studio color name.";
      }
      if (Object.keys(errors).length > 0 || !parsed) {
        return { errors };
      }

      const saved = await loadSavedPalettes(ctx.storage);
      const existingIds = new Set(saved.map((p) => p.id));
      const baseHex = rgbToHex(parsed);
      const swatches = generateHarmony(parsed, harmony);
      const created: SavedPalette = {
        id: makePaletteId(name, existingIds),
        name,
        baseHex,
        harmony,
        colors: swatches.map((s) => s.hex),
        updatedMs: nowFn(),
      };
      const next = [created, ...saved].slice(0, MAX_SAVED_PALETTES);
      await savePalettes(ctx.storage, next);

      const msg = `Saved "${created.name}" (${baseHex})`;
      ctx.toast?.({ id: "color-palette-save", style: "success", title: msg });
      ctx.hud?.(msg, "sparkles");
      return { hud: msg, message: msg };
    },
  };
}

export default createColorPalettePlugin();
