// Pure TypeScript color math, 11-step scale generator, color harmonies, OKLCH conversion, and WCAG 2.1 contrast engine.

export interface RgbColor {
  readonly r: number; // 0..255
  readonly g: number; // 0..255
  readonly b: number; // 0..255
}

export interface HslColor {
  readonly h: number; // 0..360
  readonly s: number; // 0..100
  readonly l: number; // 0..100
}

export interface OklchColor {
  readonly l: number; // 0..1
  readonly c: number; // 0..0.4
  readonly h: number; // 0..360
}

export type WcagGrade = "AAA" | "AA" | "AA Large" | "Fail";
export type HarmonyKind = "complementary" | "analogous" | "triadic" | "split" | "tetradic";

export interface HarmonyOption {
  readonly value: HarmonyKind;
  readonly title: string;
}

export const HARMONY_OPTIONS: readonly HarmonyOption[] = [
  { value: "complementary", title: "Complementary" },
  { value: "analogous", title: "Analogous" },
  { value: "triadic", title: "Triadic" },
  { value: "split", title: "Split-Complementary" },
  { value: "tetradic", title: "Tetradic" },
];

export interface ScalePresetOption {
  readonly value: string;
  readonly title: string;
  readonly hex: string;
}

export const SCALE_PRESET_OPTIONS: readonly ScalePresetOption[] = [
  { value: "cobalt", title: "Cobalt (#2563EB)", hex: "#2563EB" },
  { value: "champagne", title: "Champagne (#EED6A5)", hex: "#EED6A5" },
  { value: "emerald", title: "Emerald (#10B981)", hex: "#10B981" },
  { value: "coral", title: "Coral (#F87171)", hex: "#F87171" },
  { value: "violet", title: "Violet (#7C3AED)", hex: "#7C3AED" },
  { value: "amber", title: "Amber (#F59E0B)", hex: "#F59E0B" },
];

export const STUDIO_COLORS: Readonly<Record<string, string>> = {
  champagne: "#EED6A5",
  obsidian: "#111318",
  coral: "#F87171",
  emerald: "#10B981",
  cobalt: "#2563EB",
  amber: "#F59E0B",
  turquoise: "#2DD4BF",
  violet: "#7C3AED",
  rose: "#F43F5E",
  slate: "#64748B",
  indigo: "#4F46E5",
  teal: "#0D9488",
  crimson: "#DC2626",
  gold: "#D97706",
  cyan: "#06B6D4",
  white: "#FFFFFF",
  black: "#000000",
};

export const SCALE_STEPS = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950] as const;
const STEP_LIGHTNESS = [97, 93, 86, 76, 63, 50, 41, 33, 25, 18, 11] as const;
const STEP_SAT_MULT = [0.68, 0.78, 0.88, 0.94, 0.98, 1.0, 0.98, 0.94, 0.88, 0.82, 0.75] as const;

export const WHITE_RGB: RgbColor = { r: 255, g: 255, b: 255 };
export const BLACK_RGB: RgbColor = { r: 0, g: 0, b: 0 };
export const MAX_SAVED_PALETTES = 25;

export interface ScaleStepEntry {
  readonly step: number;
  readonly rgb: RgbColor;
  readonly hex: string;
  readonly hsl: HslColor;
  readonly oklch: OklchColor;
  readonly contrastWhite: number;
  readonly contrastBlack: number;
  readonly gradeWhite: WcagGrade;
  readonly gradeBlack: WcagGrade;
  readonly bestTextHex: "#000000" | "#FFFFFF";
}

export interface SwatchEntry {
  readonly label: string;
  readonly role: string;
  readonly rgb: RgbColor;
  readonly hex: string;
  readonly hsl: HslColor;
  readonly oklch: OklchColor;
  readonly contrastWhite: number;
  readonly contrastBlack: number;
}

export interface WcagEvaluation {
  readonly fg: RgbColor;
  readonly bg: RgbColor;
  readonly fgHex: string;
  readonly bgHex: string;
  readonly ratio: number;
  readonly ratioText: string;
  readonly normalText: "AAA" | "AA" | "Fail";
  readonly largeText: "AAA" | "AA" | "Fail";
  readonly uiComponents: "Pass" | "Fail";
  readonly overallGrade: WcagGrade;
}

export interface SuggestedTone {
  readonly targetLabel: string;
  readonly targetRatio: number;
  readonly rgb: RgbColor;
  readonly hex: string;
  readonly achievedRatio: number;
  readonly alreadyPassing: boolean;
}

export interface SavedPalette {
  readonly id: string;
  readonly name: string;
  readonly baseHex: string;
  readonly harmony: HarmonyKind;
  readonly colors: readonly string[];
  readonly updatedMs: number;
}

function clamp(v: number, lo: number, hi: number): number {
  return v < lo ? lo : v > hi ? hi : v;
}

function hexDigitVal(code: number): number {
  if (code >= 48 && code <= 57) return code - 48;
  if (code >= 65 && code <= 70) return code - 55;
  if (code >= 97 && code <= 102) return code - 87;
  return -1;
}

function toHex2(n: number): string {
  const c = clamp(Math.round(n), 0, 255);
  return (c < 16 ? "0" : "") + c.toString(16).toUpperCase();
}

export function rgbToHex(rgb: RgbColor): string {
  return `#${toHex2(rgb.r)}${toHex2(rgb.g)}${toHex2(rgb.b)}`;
}

export function formatRgb(rgb: RgbColor): string {
  return `rgb(${Math.round(rgb.r)}, ${Math.round(rgb.g)}, ${Math.round(rgb.b)})`;
}

export function rgbToHsl(rgb: RgbColor): HslColor {
  const r = clamp(rgb.r, 0, 255) / 255;
  const g = clamp(rgb.g, 0, 255) / 255;
  const b = clamp(rgb.b, 0, 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;

  if (d !== 0) {
    s = d / (1 - Math.abs(2 * l - 1));
    if (max === r) {
      h = ((g - b) / d) % 6;
    } else if (max === g) {
      h = (b - r) / d + 2;
    } else {
      h = (r - g) / d + 4;
    }
    h *= 60;
    if (h < 0) h += 360;
  }

  return {
    h: Math.round(h * 10) / 10,
    s: Math.round(s * 1000) / 10,
    l: Math.round(l * 1000) / 10,
  };
}

export function hslToRgb(hsl: HslColor): RgbColor {
  const h = ((hsl.h % 360) + 360) % 360;
  const s = clamp(hsl.s, 0, 100) / 100;
  const l = clamp(hsl.l, 0, 100) / 100;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  let r1 = 0;
  let g1 = 0;
  let b1 = 0;

  if (h < 60) {
    r1 = c;
    g1 = x;
  } else if (h < 120) {
    r1 = x;
    g1 = c;
  } else if (h < 180) {
    g1 = c;
    b1 = x;
  } else if (h < 240) {
    g1 = x;
    b1 = c;
  } else if (h < 300) {
    r1 = x;
    b1 = c;
  } else {
    r1 = c;
    b1 = x;
  }

  return {
    r: clamp(Math.round((r1 + m) * 255), 0, 255),
    g: clamp(Math.round((g1 + m) * 255), 0, 255),
    b: clamp(Math.round((b1 + m) * 255), 0, 255),
  };
}

export function formatHsl(hsl: HslColor): string {
  return `hsl(${Math.round(hsl.h)}, ${Math.round(hsl.s)}%, ${Math.round(hsl.l)}%)`;
}

/** W3C WCAG 2.1 exact sRGB transfer linearization. */
export function srgbChannelToLinear(channel255: number): number {
  const s = clamp(channel255, 0, 255) / 255;
  return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

/** Converts sRGB to OKLCH via linear sRGB -> LMS -> OKLab -> polar OKLCH. */
export function rgbToOklch(rgb: RgbColor): OklchColor {
  const lr = srgbChannelToLinear(rgb.r);
  const lg = srgbChannelToLinear(rgb.g);
  const lb = srgbChannelToLinear(rgb.b);

  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);

  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;

  const C = Math.hypot(a, b);
  let H = (Math.atan2(b, a) * 180) / Math.PI;
  if (H < 0) H += 360;
  if (C < 0.0005) H = 0;

  return {
    l: Math.round(clamp(L, 0, 1) * 1000) / 1000,
    c: Math.round(Math.max(0, C) * 1000) / 1000,
    h: Math.round(H * 10) / 10,
  };
}

export function formatOklch(ok: OklchColor): string {
  return `oklch(${(ok.l * 100).toFixed(1)}% ${ok.c.toFixed(3)} ${Math.round(ok.h)})`;
}

// --- Pure Character-Scanner Color Parser ---

function splitNumericArgs(inner: string): string[] {
  const parts: string[] = [];
  let cur = "";
  for (let i = 0; i < inner.length; i += 1) {
    const ch = inner[i]!;
    if (ch === "," || ch === " " || ch === "\t" || ch === "/") {
      if (cur.length > 0) {
        parts.push(cur);
        cur = "";
      }
    } else {
      cur += ch;
    }
  }
  if (cur.length > 0) parts.push(cur);
  return parts;
}

function parseHexStrict(rawHex: string): RgbColor | null {
  const s = rawHex.startsWith("#") ? rawHex.slice(1) : rawHex;
  if (s.length !== 3 && s.length !== 6) return null;
  for (let i = 0; i < s.length; i += 1) {
    if (hexDigitVal(s.charCodeAt(i)) < 0) return null;
  }
  if (s.length === 3) {
    const r = hexDigitVal(s.charCodeAt(0)) * 17;
    const g = hexDigitVal(s.charCodeAt(1)) * 17;
    const b = hexDigitVal(s.charCodeAt(2)) * 17;
    return { r, g, b };
  }
  const r = hexDigitVal(s.charCodeAt(0)) * 16 + hexDigitVal(s.charCodeAt(1));
  const g = hexDigitVal(s.charCodeAt(2)) * 16 + hexDigitVal(s.charCodeAt(3));
  const b = hexDigitVal(s.charCodeAt(4)) * 16 + hexDigitVal(s.charCodeAt(5));
  return { r, g, b };
}

/** Parses `#RGB`, `#RRGGBB`, `rgb(r,g,b)`, `hsl(h,s%,l%)`, or a built-in studio color name. */
export function parseColor(raw: string): RgbColor | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const lower = trimmed.toLowerCase();

  const named = STUDIO_COLORS[lower];
  if (named) {
    return parseHexStrict(named);
  }

  if (trimmed.startsWith("#")) {
    return parseHexStrict(trimmed);
  }

  // rgb(...) or rgba(...)
  if ((lower.startsWith("rgb(") || lower.startsWith("rgba(")) && trimmed.endsWith(")")) {
    const open = trimmed.indexOf("(");
    const args = splitNumericArgs(trimmed.slice(open + 1, -1));
    if (args.length < 3) return null;
    const r = Number(args[0]);
    const g = Number(args[1]);
    const b = Number(args[2]);
    if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) return null;
    if (r < 0 || r > 255 || g < 0 || g > 255 || b < 0 || b > 255) return null;
    return { r: Math.round(r), g: Math.round(g), b: Math.round(b) };
  }

  // hsl(...) or hsla(...)
  if ((lower.startsWith("hsl(") || lower.startsWith("hsla(")) && trimmed.endsWith(")")) {
    const open = trimmed.indexOf("(");
    const args = splitNumericArgs(trimmed.slice(open + 1, -1));
    if (args.length < 3) return null;
    const stripSuffix = (s: string): string => {
      if (s.endsWith("%")) return s.slice(0, -1);
      if (s.toLowerCase().endsWith("deg")) return s.slice(0, -3);
      return s;
    };
    const h = Number(stripSuffix(args[0]!));
    const s = Number(stripSuffix(args[1]!));
    const l = Number(stripSuffix(args[2]!));
    if (!Number.isFinite(h) || !Number.isFinite(s) || !Number.isFinite(l)) return null;
    if (s < 0 || s > 100 || l < 0 || l > 100) return null;
    return hslToRgb({ h, s, l });
  }

  // Bare 3- or 6-digit hex (e.g. "2563EB")
  return parseHexStrict(trimmed);
}

/** Splits a foreground/background query like `#EED6A5 #111318`, `champagne on obsidian`, or `rgb(0,0,0) / #fff`. */
export function parseContrastPair(raw: string): { readonly fg: RgbColor; readonly bg: RgbColor } | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // Tokenize keeping parenthesized expressions intact (e.g. "rgb(10, 20, 30) #ffffff")
  const tokens: string[] = [];
  let cur = "";
  let depth = 0;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i]!;
    if (ch === "(") {
      depth += 1;
      cur += ch;
    } else if (ch === ")") {
      depth = Math.max(0, depth - 1);
      cur += ch;
    } else if (depth === 0 && (ch === " " || ch === "\t" || ch === "/" || ch === "|")) {
      if (cur.length > 0) {
        tokens.push(cur);
        cur = "";
      }
    } else {
      cur += ch;
    }
  }
  if (cur.length > 0) tokens.push(cur);

  const filtered = tokens.filter((t) => {
    const l = t.toLowerCase();
    return l !== "on" && l !== "vs" && l !== "over" && l !== ",";
  });

  if (filtered.length >= 2) {
    const fg = parseColor(filtered[0]!);
    const bg = parseColor(filtered[1]!);
    if (fg && bg) return { fg, bg };
  }
  if (filtered.length === 1) {
    const single = parseColor(filtered[0]!);
    if (single) {
      // Pair single input against the higher-contrast neutral (Obsidian or White)
      const darkBg: RgbColor = { r: 17, g: 19, b: 24 };
      const cDark = contrastRatio(single, darkBg);
      const cWhite = contrastRatio(single, WHITE_RGB);
      return { fg: single, bg: cDark >= cWhite ? darkBg : WHITE_RGB };
    }
  }
  return null;
}

// --- WCAG 2.1 Luminance, Contrast Ratio & Nearest Passing Tone ---

export function relativeLuminance(rgb: RgbColor): number {
  const r = srgbChannelToLinear(rgb.r);
  const g = srgbChannelToLinear(rgb.g);
  const b = srgbChannelToLinear(rgb.b);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrastRatio(a: RgbColor, b: RgbColor): number {
  const l1 = relativeLuminance(a);
  const l2 = relativeLuminance(b);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

export function wcagGrade(ratio: number): WcagGrade {
  if (ratio >= 7.0) return "AAA";
  if (ratio >= 4.5) return "AA";
  if (ratio >= 3.0) return "AA Large";
  return "Fail";
}

export function evaluateWcag(fg: RgbColor, bg: RgbColor): WcagEvaluation {
  const ratio = contrastRatio(fg, bg);
  return {
    fg,
    bg,
    fgHex: rgbToHex(fg),
    bgHex: rgbToHex(bg),
    ratio,
    ratioText: `${ratio.toFixed(2)}:1`,
    normalText: ratio >= 7.0 ? "AAA" : ratio >= 4.5 ? "AA" : "Fail",
    largeText: ratio >= 4.5 ? "AAA" : ratio >= 3.0 ? "AA" : "Fail",
    uiComponents: ratio >= 3.0 ? "Pass" : "Fail",
    overallGrade: wcagGrade(ratio),
  };
}

/**
 * Finds the closest lightness adjustment of `fg` (preserving hue and saturation) that meets `targetRatio` against `bg`.
 */
export function findNearestPassingTone(
  fg: RgbColor,
  bg: RgbColor,
  targetRatio: number,
  targetLabel: string,
): SuggestedTone {
  const currentRatio = contrastRatio(fg, bg);
  if (currentRatio >= targetRatio) {
    return {
      targetLabel,
      targetRatio,
      rgb: fg,
      hex: rgbToHex(fg),
      achievedRatio: currentRatio,
      alreadyPassing: true,
    };
  }

  const baseHsl = rgbToHsl(fg);
  let bestRgb: RgbColor | null = null;
  let bestDist = Number.POSITIVE_INFINITY;
  let bestRatio = 0;

  for (let step = 0; step <= 200; step += 1) {
    const l = step * 0.5;
    const candidate = hslToRgb({ h: baseHsl.h, s: baseHsl.s, l });
    const r = contrastRatio(candidate, bg);
    if (r >= targetRatio) {
      const dist = Math.abs(l - baseHsl.l);
      if (dist < bestDist) {
        bestDist = dist;
        bestRgb = candidate;
        bestRatio = r;
      }
    }
  }

  // Fallback to pure white or pure black if hue-locked candidate cannot reach AAA (e.g. mid-gray bg)
  if (!bestRgb) {
    const rWhite = contrastRatio(WHITE_RGB, bg);
    const rBlack = contrastRatio(BLACK_RGB, bg);
    bestRgb = rWhite >= rBlack ? WHITE_RGB : BLACK_RGB;
    bestRatio = Math.max(rWhite, rBlack);
  }

  return {
    targetLabel,
    targetRatio,
    rgb: bestRgb,
    hex: rgbToHex(bestRgb),
    achievedRatio: bestRatio,
    alreadyPassing: false,
  };
}

// --- 11-Step Color Scale & Exports ---

export function generateColorScale(base: RgbColor): readonly ScaleStepEntry[] {
  const baseHsl = rgbToHsl(base);
  return SCALE_STEPS.map((step, idx) => {
    const targetL = STEP_LIGHTNESS[idx]!;
    const targetS = clamp(baseHsl.s * STEP_SAT_MULT[idx]!, 0, 100);
    const rgb = hslToRgb({ h: baseHsl.h, s: targetS, l: targetL });
    const cW = contrastRatio(rgb, WHITE_RGB);
    const cB = contrastRatio(rgb, BLACK_RGB);
    return {
      step,
      rgb,
      hex: rgbToHex(rgb),
      hsl: rgbToHsl(rgb),
      oklch: rgbToOklch(rgb),
      contrastWhite: cW,
      contrastBlack: cB,
      gradeWhite: wcagGrade(cW),
      gradeBlack: wcagGrade(cB),
      bestTextHex: cB >= cW ? "#000000" : "#FFFFFF",
    };
  });
}

export function slugTokenName(raw: string): string {
  const out: string[] = [];
  let prevDash = false;
  for (const ch of raw.trim().toLowerCase()) {
    const code = ch.charCodeAt(0);
    const isAlnum = (code >= 97 && code <= 122) || (code >= 48 && code <= 57);
    if (isAlnum) {
      out.push(ch);
      prevDash = false;
    } else if (!prevDash && out.length > 0) {
      out.push("-");
      prevDash = true;
    }
    if (out.length >= 24) break;
  }
  const s = out.join("").replace(/-+$/, "");
  return s || "brand";
}

export function formatCssVariables(
  scale: readonly ScaleStepEntry[],
  tokenName: string,
): string {
  const slug = slugTokenName(tokenName);
  const lines = [
    `:root {`,
    ...scale.map((s) => `  --color-${slug}-${s.step}: ${s.hex}; /* ${formatOklch(s.oklch)} */`),
    `}`,
  ];
  return `${lines.join("\n")}\n`;
}

export function formatTailwindConfig(
  scale: readonly ScaleStepEntry[],
  tokenName: string,
): string {
  const slug = slugTokenName(tokenName);
  const lines = [
    `// Tailwind theme.extend.colors.${slug}`,
    `export const ${slug.replace(/-/g, "_")} = {`,
    ...scale.map((s) => `  ${s.step}: "${s.hex}",`),
    `} as const;`,
  ];
  return `${lines.join("\n")}\n`;
}

// --- 5 Color Harmonies & SVG Swatch Card Export ---

export function normalizeHarmonyKind(raw: string | undefined): HarmonyKind {
  if (raw === "analogous" || raw === "triadic" || raw === "split" || raw === "tetradic") {
    return raw;
  }
  return "complementary";
}

export function harmonyLabel(kind: HarmonyKind): string {
  if (kind === "analogous") return "Analogous";
  if (kind === "triadic") return "Triadic";
  if (kind === "split") return "Split-Complementary";
  if (kind === "tetradic") return "Tetradic";
  return "Complementary";
}

function makeSwatch(label: string, role: string, rgb: RgbColor): SwatchEntry {
  return {
    label,
    role,
    rgb,
    hex: rgbToHex(rgb),
    hsl: rgbToHsl(rgb),
    oklch: rgbToOklch(rgb),
    contrastWhite: contrastRatio(rgb, WHITE_RGB),
    contrastBlack: contrastRatio(rgb, BLACK_RGB),
  };
}

export function generateHarmony(base: RgbColor, kind: HarmonyKind): readonly SwatchEntry[] {
  const hsl = rgbToHsl(base);
  const shift = (deg: number, lDelta = 0, sDelta = 0): RgbColor =>
    hslToRgb({
      h: (hsl.h + deg + 360) % 360,
      s: clamp(hsl.s + sDelta, 5, 100),
      l: clamp(hsl.l + lDelta, 10, 94),
    });

  if (kind === "complementary") {
    return [
      makeSwatch("Base Tint", "+18% L", shift(0, 18, -6)),
      makeSwatch("Primary Base", "0 deg", base),
      makeSwatch("Base Shade", "-16% L", shift(0, -16, 4)),
      makeSwatch("Complement", "+180 deg", shift(180)),
      makeSwatch("Complement Soft", "+180 deg tint", shift(180, 18, -8)),
    ];
  }
  if (kind === "analogous") {
    return [
      makeSwatch("Analogous -30", "-30 deg", shift(-30)),
      makeSwatch("Analogous -15", "-15 deg", shift(-15)),
      makeSwatch("Primary Base", "0 deg", base),
      makeSwatch("Analogous +15", "+15 deg", shift(15)),
      makeSwatch("Analogous +30", "+30 deg", shift(30)),
    ];
  }
  if (kind === "triadic") {
    return [
      makeSwatch("Primary Base", "0 deg", base),
      makeSwatch("Triad +120", "+120 deg", shift(120)),
      makeSwatch("Triad +240", "+240 deg", shift(240)),
      makeSwatch("Base Light", "+24% L", shift(0, 24, -10)),
      makeSwatch("Base Deep", "-22% L", shift(0, -22, 4)),
    ];
  }
  if (kind === "split") {
    return [
      makeSwatch("Primary Base", "0 deg", base),
      makeSwatch("Split +150", "+150 deg", shift(150)),
      makeSwatch("Split +210", "+210 deg", shift(210)),
      makeSwatch("Split +150 Light", "+150 deg tint", shift(150, 20, -8)),
      makeSwatch("Split +210 Deep", "+210 deg shade", shift(210, -18, 4)),
    ];
  }
  // tetradic
  return [
    makeSwatch("Primary Base", "0 deg", base),
    makeSwatch("Tetrad +90", "+90 deg", shift(90)),
    makeSwatch("Tetrad +180", "+180 deg", shift(180)),
    makeSwatch("Tetrad +270", "+270 deg", shift(270)),
    makeSwatch("Neutral Anchor", "Muted base", hslToRgb({ h: hsl.h, s: 12, l: 16 })),
  ];
}

function escapeXml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/** Generates a self-contained SVG swatch card for CopyFile export. */
export function formatPaletteSvg(title: string, swatches: readonly SwatchEntry[]): string {
  const width = 960;
  const height = 300;
  const pad = 28;
  const gap = 16;
  const count = Math.max(1, swatches.length);
  const chipW = Math.floor((width - pad * 2 - gap * (count - 1)) / count);

  const chips = swatches.map((s, idx) => {
    const x = pad + idx * (chipW + gap);
    const labelColor = s.contrastBlack >= s.contrastWhite ? "#111318" : "#FFFFFF";
    const bestRatio = Math.max(s.contrastBlack, s.contrastWhite).toFixed(1);
    return [
      `  <g transform="translate(${x}, 76)">`,
      `    <rect width="${chipW}" height="156" rx="14" fill="${s.hex}" />`,
      `    <text x="14" y="138" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="13" font-weight="600" fill="${labelColor}">${escapeXml(s.hex)} (${bestRatio}:1)</text>`,
      `    <text x="4" y="180" font-family="-apple-system, BlinkMacSystemFont, sans-serif" font-size="13" font-weight="600" fill="#F8FAFC">${escapeXml(s.label)}</text>`,
      `    <text x="4" y="200" font-family="ui-monospace, SFMono-Regular, Menlo, monospace" font-size="11" fill="#94A3B8">${escapeXml(s.role)}</text>`,
      `  </g>`,
    ].join("\n");
  });

  return [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">`,
    `  <rect width="${width}" height="${height}" rx="20" fill="#111318" />`,
    `  <text x="${pad}" y="46" font-family="-apple-system, BlinkMacSystemFont, sans-serif" font-size="20" font-weight="700" fill="#F8FAFC">${escapeXml(title)}</text>`,
    ...chips,
    `</svg>`,
    "",
  ].join("\n");
}

// --- Host-Safe Export Filenames ([A-Za-z0-9._-] <= 64 B), CopyFile Paths, and Storage ---

export function safeExportFilename(prefix: string, name: string, ext: "css" | "svg"): string {
  const slug = slugTokenName(name);
  const full = `${prefix}-${slug}.${ext}`;
  return full.length <= 60 ? full : `${prefix}-${slug.slice(0, 60 - prefix.length - ext.length - 2)}.${ext}`;
}

export function fileFollowUpPath(dataDir: string, fileName: string): string {
  const dir = dataDir.trim();
  if (!dir) return fileName;
  const sep = dir.includes("\\") ? "\\" : "/";
  const trimmed = dir.endsWith("/") || dir.endsWith("\\") ? dir.slice(0, -1) : dir;
  return `${trimmed}${sep}${fileName}`;
}

export function makePaletteId(name: string, existingIds: ReadonlySet<string>): string {
  const base = slugTokenName(name);
  if (!existingIds.has(base)) return base;
  for (let i = 2; i < 1000; i += 1) {
    const candidate = `${base}-${i}`;
    if (!existingIds.has(candidate)) return candidate;
  }
  return `${base}-${Date.now()}`;
}

export function parseStoredPalettes(raw: string | undefined): SavedPalette[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const out: SavedPalette[] = [];
    const seen = new Set<string>();
    for (const item of parsed) {
      if (!item || typeof item !== "object") continue;
      const rec = item as Record<string, unknown>;
      const id = typeof rec["id"] === "string" ? rec["id"].trim() : "";
      const name = typeof rec["name"] === "string" ? rec["name"].trim() : "";
      const baseHex = typeof rec["baseHex"] === "string" ? rec["baseHex"].trim() : "";
      const harmony = normalizeHarmonyKind(typeof rec["harmony"] === "string" ? rec["harmony"] : undefined);
      const colors = Array.isArray(rec["colors"])
        ? rec["colors"].filter((c): c is string => typeof c === "string")
        : [];
      const updatedMs = typeof rec["updatedMs"] === "number" ? rec["updatedMs"] : 0;
      if (!id || !name || !parseColor(baseHex) || seen.has(id)) continue;
      seen.add(id);
      out.push({ id, name: name.slice(0, 80), baseHex: baseHex.toUpperCase(), harmony, colors, updatedMs });
      if (out.length >= MAX_SAVED_PALETTES) break;
    }
    return out;
  } catch {
    return [];
  }
}
