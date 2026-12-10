/** Barrel module re-exporting pure-JS PDF types, parser, writer, and text extractor (Box-safe). */

export { canUpdateIncrementally, IncrementalUpdate } from "./pdf-incremental.ts";
export { PdfDocument } from "./pdf-parser.ts";
export { extractPageText, extractTextOperators, type FontDecoderLookup } from "./pdf-text.ts";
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
  type OverlayResource,
  type PageOverlay,
  type PageWriteSpec,
  type PdfArray,
  type PdfDict,
  type PdfMetadata,
  type PdfRef,
  type PdfStream,
  type PdfValue,
  type ResolvedPage,
} from "./pdf-types.ts";
export { buildMinimalPdf, serializePdfValue, withOverlay, writePdfFromPages } from "./pdf-writer.ts";
