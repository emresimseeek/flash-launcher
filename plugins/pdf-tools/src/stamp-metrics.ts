/** Font metrics for the stamp: WinAnsiEncoding glyph names and Helvetica-Bold advance widths (Box-safe). */

/**
 * Glyph name of each WinAnsiEncoding code from 0x20 to 0xFF, per the Latin-text encodings annex of ISO 32000-1;
 * an empty name marks a code the encoding leaves unassigned. 0xA0 is the non-breaking space and 0xAD the soft
 * hyphen, which the encoding draws with the `space` and `hyphen` glyphs.
 */
export const WIN_ANSI_GLYPHS: readonly string[] = [
  "space", "exclam", "quotedbl", "numbersign", "dollar", "percent", "ampersand", "quotesingle", // 0x20
  "parenleft", "parenright", "asterisk", "plus", "comma", "hyphen", "period", "slash", // 0x28
  "zero", "one", "two", "three", "four", "five", "six", "seven", // 0x30
  "eight", "nine", "colon", "semicolon", "less", "equal", "greater", "question", // 0x38
  "at", "A", "B", "C", "D", "E", "F", "G", // 0x40
  "H", "I", "J", "K", "L", "M", "N", "O", // 0x48
  "P", "Q", "R", "S", "T", "U", "V", "W", // 0x50
  "X", "Y", "Z", "bracketleft", "backslash", "bracketright", "asciicircum", "underscore", // 0x58
  "grave", "a", "b", "c", "d", "e", "f", "g", // 0x60
  "h", "i", "j", "k", "l", "m", "n", "o", // 0x68
  "p", "q", "r", "s", "t", "u", "v", "w", // 0x70
  "x", "y", "z", "braceleft", "bar", "braceright", "asciitilde", "", // 0x78
  "Euro", "", "quotesinglbase", "florin", "quotedblbase", "ellipsis", "dagger", "daggerdbl", // 0x80
  "circumflex", "perthousand", "Scaron", "guilsinglleft", "OE", "", "Zcaron", "", // 0x88
  "", "quoteleft", "quoteright", "quotedblleft", "quotedblright", "bullet", "endash", "emdash", // 0x90
  "tilde", "trademark", "scaron", "guilsinglright", "oe", "", "zcaron", "Ydieresis", // 0x98
  "space", "exclamdown", "cent", "sterling", "currency", "yen", "brokenbar", "section", // 0xA0
  "dieresis", "copyright", "ordfeminine", "guillemotleft", "logicalnot", "hyphen", "registered", "macron", // 0xA8
  "degree", "plusminus", "twosuperior", "threesuperior", "acute", "mu", "paragraph", "periodcentered", // 0xB0
  "cedilla", "onesuperior", "ordmasculine", "guillemotright", "onequarter", "onehalf", "threequarters", "questiondown", // 0xB8
  "Agrave", "Aacute", "Acircumflex", "Atilde", "Adieresis", "Aring", "AE", "Ccedilla", // 0xC0
  "Egrave", "Eacute", "Ecircumflex", "Edieresis", "Igrave", "Iacute", "Icircumflex", "Idieresis", // 0xC8
  "Eth", "Ntilde", "Ograve", "Oacute", "Ocircumflex", "Otilde", "Odieresis", "multiply", // 0xD0
  "Oslash", "Ugrave", "Uacute", "Ucircumflex", "Udieresis", "Yacute", "Thorn", "germandbls", // 0xD8
  "agrave", "aacute", "acircumflex", "atilde", "adieresis", "aring", "ae", "ccedilla", // 0xE0
  "egrave", "eacute", "ecircumflex", "edieresis", "igrave", "iacute", "icircumflex", "idieresis", // 0xE8
  "eth", "ntilde", "ograve", "oacute", "ocircumflex", "otilde", "odieresis", "divide", // 0xF0
  "oslash", "ugrave", "uacute", "ucircumflex", "udieresis", "yacute", "thorn", "ydieresis", // 0xF8
];

/**
 * Advance widths in 1/1000 em of the standard Helvetica-Bold font, from Adobe's Core 14 AFM file
 * (Helvetica-Bold.afm, as shipped by Apache PDFBox:
 * https://raw.githubusercontent.com/apache/pdfbox/trunk/pdfbox/src/main/resources/org/apache/pdfbox/resources/afm/Helvetica-Bold.afm).
 */
const HELVETICA_BOLD_WIDTHS: Readonly<Record<string, number>> = {
  A: 722, AE: 1000, Aacute: 722, Acircumflex: 722, Adieresis: 722, Agrave: 722, Aring: 722, Atilde: 722,
  B: 722, C: 722, Ccedilla: 722, D: 722, E: 667, Eacute: 667, Ecircumflex: 667, Edieresis: 667, Egrave: 667,
  Eth: 722, Euro: 556, F: 611, G: 778, H: 722, I: 278, Iacute: 278, Icircumflex: 278, Idieresis: 278,
  Igrave: 278, J: 556, K: 722, L: 611, M: 833, N: 722, Ntilde: 722, O: 778, OE: 1000, Oacute: 778,
  Ocircumflex: 778, Odieresis: 778, Ograve: 778, Oslash: 778, Otilde: 778, P: 667, Q: 778, R: 722, S: 667,
  Scaron: 667, T: 611, Thorn: 667, U: 722, Uacute: 722, Ucircumflex: 722, Udieresis: 722, Ugrave: 722,
  V: 667, W: 944, X: 667, Y: 667, Yacute: 667, Ydieresis: 667, Z: 611, Zcaron: 611, a: 556, aacute: 556,
  acircumflex: 556, acute: 333, adieresis: 556, ae: 889, agrave: 556, ampersand: 722, aring: 556,
  asciicircum: 584, asciitilde: 584, asterisk: 389, at: 975, atilde: 556, b: 611, backslash: 278, bar: 280,
  braceleft: 389, braceright: 389, bracketleft: 333, bracketright: 333, brokenbar: 280, bullet: 350, c: 556,
  ccedilla: 556, cedilla: 333, cent: 556, circumflex: 333, colon: 333, comma: 278, copyright: 737,
  currency: 556, d: 611, dagger: 556, daggerdbl: 556, degree: 400, dieresis: 333, divide: 584, dollar: 556,
  e: 556, eacute: 556, ecircumflex: 556, edieresis: 556, egrave: 556, eight: 556, ellipsis: 1000,
  emdash: 1000, endash: 556, equal: 584, eth: 611, exclam: 333, exclamdown: 333, f: 333, five: 556,
  florin: 556, four: 556, g: 611, germandbls: 611, grave: 333, greater: 584, guillemotleft: 556,
  guillemotright: 556, guilsinglleft: 333, guilsinglright: 333, h: 611, hyphen: 333, i: 278, iacute: 278,
  icircumflex: 278, idieresis: 278, igrave: 278, j: 278, k: 556, l: 278, less: 584, logicalnot: 584, m: 889,
  macron: 333, mu: 611, multiply: 584, n: 611, nine: 556, ntilde: 611, numbersign: 556, o: 611, oacute: 611,
  ocircumflex: 611, odieresis: 611, oe: 944, ograve: 611, one: 556, onehalf: 834, onequarter: 834,
  onesuperior: 333, ordfeminine: 370, ordmasculine: 365, oslash: 611, otilde: 611, p: 611, paragraph: 556,
  parenleft: 333, parenright: 333, percent: 889, period: 278, periodcentered: 278, perthousand: 1000,
  plus: 584, plusminus: 584, q: 611, question: 611, questiondown: 611, quotedbl: 474, quotedblbase: 500,
  quotedblleft: 500, quotedblright: 500, quoteleft: 278, quoteright: 278, quotesinglbase: 278,
  quotesingle: 238, r: 389, registered: 737, s: 556, scaron: 556, section: 556, semicolon: 333, seven: 556,
  six: 556, slash: 278, space: 278, sterling: 556, t: 333, thorn: 611, three: 556, threequarters: 834,
  threesuperior: 333, tilde: 333, trademark: 1000, two: 556, twosuperior: 333, u: 611, uacute: 611,
  ucircumflex: 611, udieresis: 611, ugrave: 611, underscore: 556, v: 556, w: 778, x: 556, y: 556,
  yacute: 556, ydieresis: 556, yen: 556, z: 500, zcaron: 500, zero: 556,
};

const FIRST_CODE = 0x20;

/** Advance width in 1/1000 em of WinAnsi code `code`, or undefined when the code has no glyph. */
export function helveticaBoldWidth(code: number): number | undefined {
  const name = WIN_ANSI_GLYPHS[code - FIRST_CODE];
  return name === undefined || name.length === 0 ? undefined : HELVETICA_BOLD_WIDTHS[name];
}

// WinAnsiEncoding matches Unicode for 0x20..0x7E and 0xA0..0xFF; between them it holds these characters.
const WIN_ANSI_HIGH = new Map<number, number>([
  [0x20ac, 0x80], [0x201a, 0x82], [0x0192, 0x83], [0x201e, 0x84], [0x2026, 0x85], [0x2020, 0x86],
  [0x2021, 0x87], [0x02c6, 0x88], [0x2030, 0x89], [0x0160, 0x8a], [0x2039, 0x8b], [0x0152, 0x8c],
  [0x017d, 0x8e], [0x2018, 0x91], [0x2019, 0x92], [0x201c, 0x93], [0x201d, 0x94], [0x2022, 0x95],
  [0x2013, 0x96], [0x2014, 0x97], [0x02dc, 0x98], [0x2122, 0x99], [0x0161, 0x9a], [0x203a, 0x9b],
  [0x0153, 0x9c], [0x017e, 0x9e], [0x0178, 0x9f],
]);

/** WinAnsiEncoding byte for Unicode code point `codePoint`, or undefined when the encoding cannot show it. */
export function winAnsiCode(codePoint: number): number | undefined {
  if ((codePoint >= 0x20 && codePoint <= 0x7e) || (codePoint >= 0xa0 && codePoint <= 0xff)) return codePoint;
  return WIN_ANSI_HIGH.get(codePoint);
}
