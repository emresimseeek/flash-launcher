import { concatBytes, encodeLatin1 } from "../src/bytes.ts";

/** An object body holding a stream with the given content and extra dictionary entries. */
export function streamBody(content: string | Uint8Array, extraEntries = ""): Uint8Array {
  const data = typeof content === "string" ? encodeLatin1(content) : content;
  return concatBytes([
    encodeLatin1(`<< /Length ${data.length}${extraEntries.length > 0 ? ` ${extraEntries}` : ""} >>\nstream\n`),
    data,
    encodeLatin1("\nendstream"),
  ]);
}

/**
 * Writes objects 1..n from `bodies` with a cross-reference section that lists them all: a classic table, or
 * an uncompressed cross-reference stream (object n+1) when `xrefStream` is set. `trailerEntries` goes into
 * the trailer dictionary, or the stream dictionary that plays its part.
 */
export function assemblePdf(
  bodies: ReadonlyArray<string | Uint8Array>,
  trailerEntries: string,
  xrefStream = false,
): Uint8Array {
  const chunks: Uint8Array[] = [encodeLatin1(`%PDF-${xrefStream ? "1.5" : "1.4"}\n%\xe2\xe3\xcf\xd3\n`)];
  let cursor = chunks[0]!.length;
  const offsets: number[] = [];
  bodies.forEach((body, i) => {
    offsets.push(cursor);
    const bytes = concatBytes([
      encodeLatin1(`${i + 1} 0 obj\n`),
      typeof body === "string" ? encodeLatin1(body) : body,
      encodeLatin1("\nendobj\n"),
    ]);
    chunks.push(bytes);
    cursor += bytes.length;
  });
  const xrefOffset = cursor;
  if (!xrefStream) {
    let table = `xref\n0 ${bodies.length + 1}\n0000000000 65535 f \n`;
    for (const off of offsets) table += `${String(off).padStart(10, "0")} 00000 n \n`;
    table += `trailer\n<< /Size ${bodies.length + 1} ${trailerEntries} >>\nstartxref\n${xrefOffset}\n%%EOF\n`;
    chunks.push(encodeLatin1(table));
    return concatBytes(chunks);
  }
  const selfNum = bodies.length + 1;
  const all = [...offsets, xrefOffset];
  const data = new Uint8Array((all.length + 1) * 7);
  data.set([0, 0, 0, 0, 0, 0xff, 0xff], 0);
  all.forEach((off, i) => {
    const at = (i + 1) * 7;
    data[at] = 1;
    data[at + 1] = (off >>> 24) & 0xff;
    data[at + 2] = (off >>> 16) & 0xff;
    data[at + 3] = (off >>> 8) & 0xff;
    data[at + 4] = off & 0xff;
  });
  const dict = `/Type /XRef /Size ${selfNum + 1} /W [1 4 2] ${trailerEntries}`;
  chunks.push(
    encodeLatin1(`${selfNum} 0 obj\n`),
    streamBody(data, dict),
    encodeLatin1(`\nendobj\nstartxref\n${xrefOffset}\n%%EOF\n`),
  );
  return concatBytes(chunks);
}

/**
 * A three-page PDF with an outline whose two items point at pages 1 and 2, an interactive form whose text
 * field hangs under a parent field and has its widget on page 1, page labels, a structure-tree key on page 1,
 * and (unless `withInfo` is false) an Info dictionary with a creation date and a custom key.
 */
export function buildStructuredPdf(options: { readonly xrefStream?: boolean; readonly withInfo?: boolean } = {}): Uint8Array {
  const content = (text: string): Uint8Array => streamBody(`BT /F1 12 Tf 72 700 Td (${text}) Tj ET`);
  const bodies: Array<string | Uint8Array> = [
    "<< /Type /Catalog /Pages 2 0 R /Outlines 9 0 R /AcroForm << /Fields [12 0 R] >> /PageLabels << /Nums [0 << /S /r >>] >> /PageMode /UseOutlines >>",
    "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] /MediaBox [0 0 612 792] /Resources << /Font << /F1 8 0 R >> >> >>",
    "<< /Type /Page /Parent 2 0 R /Contents 6 0 R /Annots [13 0 R] /StructParents 0 >>",
    "<< /Type /Page /Parent 2 0 R /Contents 7 0 R >>",
    "<< /Type /Page /Parent 2 0 R /Contents 14 0 R >>",
    content("Page one"),
    content("Page two"),
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    "<< /Type /Outlines /First 10 0 R /Last 11 0 R /Count 2 >>",
    "<< /Title (First) /Parent 9 0 R /Next 11 0 R /Dest [3 0 R /Fit] >>",
    "<< /Title (Second) /Parent 9 0 R /Prev 10 0 R /Dest [4 0 R /Fit] >>",
    "<< /T (person) /Kids [13 0 R] >>",
    "<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /Parent 12 0 R /Rect [72 600 272 620] /P 3 0 R >>",
    content("Page three"),
  ];
  let trailer = "/Root 1 0 R /ID [<00112233445566778899AABBCCDDEEFF> <00112233445566778899AABBCCDDEEFF>]";
  if (options.withInfo !== false) {
    bodies.push("<< /Title (Structured) /CreationDate (D:20200101000000Z) /Flavor (Vanilla) >>");
    trailer += ` /Info ${bodies.length} 0 R`;
  }
  return assemblePdf(bodies, trailer, options.xrefStream === true);
}

/** The offset the last `startxref` of `bytes` names. */
export function lastStartxref(bytes: Uint8Array): number {
  let text = "";
  for (let i = Math.max(0, bytes.length - 64); i < bytes.length; i += 1) text += String.fromCharCode(bytes[i]!);
  const match = /startxref\s+(\d+)\s+%%EOF\s*$/.exec(text);
  if (match === null) throw new Error("no startxref");
  return Number(match[1]);
}
