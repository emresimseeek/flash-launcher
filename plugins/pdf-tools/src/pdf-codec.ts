/** Barrel module re-exporting pure-JS PDF types, parser, writer, and text extractor (Box-safe). */

export { PdfDocument } from "./pdf-parser.ts";
export { extractPageText, extractTextOperators } from "./pdf-text.ts";
export {
  dictGet,
  dictWith,
  MAX_PDF_DEPTH,
  pdfArray,
  pdfDict,
  pdfName,
  pdfRef,
  pdfString,
  pdfTextString,
  type PageWriteSpec,
  type PdfArray,
  type PdfDict,
  type PdfMetadata,
  type PdfRef,
  type PdfStream,
  type PdfValue,
  type ResolvedPage,
} from "./pdf-types.ts";
export { buildMinimalPdf, serializePdfValue, writePdfFromPages } from "./pdf-writer.ts";
