import type {
  ActionContext,
  AttachmentRef,
  FieldValue,
  Page,
  Plugin,
  QueryAnswer,
  QueryContext,
  Row,
  SubmitResult,
} from "#flash";

import {
  encodeUtf8,
  formatByteSize,
  readAttachmentBytes,
  sanitizeOutputName,
  writePluginFile,
} from "./src/bytes.ts";
import {
  extractPdfText,
  inspectPdf,
  mergePdfs,
  PageSpecError,
  rotatePdf,
  splitPdfEach,
  splitPdfRange,
  updatePdfMetadata,
} from "./src/pdf-ops.ts";
import { stampPdf, StampTextError } from "./src/pdf-stamp.ts";

interface ToolSpec {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string;
  readonly accessory: string;
  readonly keywords: readonly string[];
  readonly buildForm: () => Page;
}

function inspectFormPage(): Page {
  return {
    kind: "form",
    id: "form-inspect",
    title: "Inspect PDF",
    submitTitle: "Inspect",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      {
        kind: "description",
        id: "hint",
        text: "Reads page count, dimensions, rotation, and metadata completely offline.",
      },
    ],
  };
}

function mergeFormPage(): Page {
  return {
    kind: "form",
    id: "form-merge",
    title: "Merge PDFs",
    submitTitle: "Merge",
    fields: [
      { kind: "attachments", id: "files", title: "PDF Files (2–10)", maxCount: 10, required: true },
      {
        kind: "text",
        id: "filename",
        title: "Output File Name",
        default: "merged.pdf",
        placeholder: "merged.pdf",
      },
    ],
  };
}

function splitFormPage(): Page {
  return {
    kind: "form",
    id: "form-split",
    title: "Split / Extract Pages",
    submitTitle: "Split",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      {
        kind: "choice",
        id: "mode",
        title: "Mode",
        required: true,
        default: "range",
        choices: [
          { value: "range", title: "Extract Page Range into One PDF" },
          { value: "each", title: "Split into Individual Page PDFs" },
        ],
      },
      {
        kind: "text",
        id: "pages",
        title: "Pages (Range Mode)",
        placeholder: "e.g. 1-3, 5, odd, even, reverse",
        default: "1",
      },
      {
        kind: "text",
        id: "filename",
        title: "Output File Name (Range Mode)",
        default: "extracted.pdf",
        placeholder: "extracted.pdf",
      },
    ],
  };
}

function rotateFormPage(): Page {
  return {
    kind: "form",
    id: "form-rotate",
    title: "Rotate Pages",
    submitTitle: "Rotate",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      {
        kind: "choice",
        id: "angle",
        title: "Clockwise Rotation",
        required: true,
        default: "90",
        choices: [
          { value: "90", title: "90° Clockwise" },
          { value: "180", title: "180°" },
          { value: "270", title: "270° Clockwise (90° Counter-Clockwise)" },
        ],
      },
      {
        kind: "text",
        id: "pages",
        title: "Pages (optional, blank = all)",
        placeholder: "e.g. 1-2, 4 or leave blank for all pages",
      },
      {
        kind: "text",
        id: "filename",
        title: "Output File Name",
        default: "rotated.pdf",
        placeholder: "rotated.pdf",
      },
    ],
  };
}

function extractTextFormPage(): Page {
  return {
    kind: "form",
    id: "form-text",
    title: "Extract PDF Text",
    submitTitle: "Extract Text",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      {
        kind: "text",
        id: "pages",
        title: "Pages (optional, blank = all)",
        placeholder: "e.g. 1-5 or leave blank for all pages",
      },
    ],
  };
}

function metadataFormPage(): Page {
  return {
    kind: "form",
    id: "form-metadata",
    title: "Edit PDF Metadata",
    submitTitle: "Update Metadata",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      { kind: "text", id: "title", title: "Title", placeholder: "Document title (blank keeps existing)" },
      { kind: "text", id: "author", title: "Author", placeholder: "Author name (blank keeps existing)" },
      { kind: "text", id: "subject", title: "Subject", placeholder: "Subject (blank keeps existing)" },
      { kind: "text", id: "keywords", title: "Keywords", placeholder: "Comma-separated keywords" },
      {
        kind: "text",
        id: "filename",
        title: "Output File Name",
        default: "updated.pdf",
        placeholder: "updated.pdf",
      },
    ],
  };
}

function stampFormPage(): Page {
  return {
    kind: "form",
    id: "form-stamp",
    title: "Stamp / Watermark PDF",
    submitTitle: "Stamp",
    fields: [
      { kind: "attachments", id: "file", title: "PDF File", maxCount: 1, required: true },
      {
        kind: "text",
        id: "text",
        title: "Stamp Text",
        default: "CONFIDENTIAL",
        placeholder: "e.g. CONFIDENTIAL, DRAFT, COPY",
        required: true,
      },
      {
        kind: "text",
        id: "pages",
        title: "Pages (optional, blank = all)",
        placeholder: "e.g. 1-2, 4 or leave blank for all pages",
      },
      {
        kind: "text",
        id: "filename",
        title: "Output File Name",
        default: "stamped.pdf",
        placeholder: "stamped.pdf",
      },
    ],
  };
}

const TOOLS: readonly ToolSpec[] = [
  {
    id: "pdf-inspect",
    title: "Inspect PDF",
    subtitle: "View page count, version, page dimensions, rotation, and metadata",
    accessory: "Info",
    keywords: ["inspect", "info", "pages", "size", "metadata", "dimensions"],
    buildForm: inspectFormPage,
  },
  {
    id: "pdf-merge",
    title: "Merge PDFs",
    subtitle: "Combine 2 to 10 attached PDFs in order into a single document",
    accessory: "Combine",
    keywords: ["merge", "combine", "join", "concat", "append"],
    buildForm: mergeFormPage,
  },
  {
    id: "pdf-split",
    title: "Split / Extract Pages",
    subtitle: "Extract a page range (1-3, 5, odd, even) or split into individual PDFs",
    accessory: "Split",
    keywords: ["split", "extract", "slice", "pages", "range", "separate"],
    buildForm: splitFormPage,
  },
  {
    id: "pdf-rotate",
    title: "Rotate Pages",
    subtitle: "Rotate all or selected pages by 90°, 180°, or 270° clockwise",
    accessory: "Rotate",
    keywords: ["rotate", "turn", "orientation", "landscape", "portrait"],
    buildForm: rotateFormPage,
  },
  {
    id: "pdf-text",
    title: "Extract PDF Text",
    subtitle: "Read text from PDF pages offline and copy or save as .txt",
    accessory: "Text",
    keywords: ["text", "extract", "copy", "read", "strings"],
    buildForm: extractTextFormPage,
  },
  {
    id: "pdf-metadata",
    title: "Edit PDF Metadata",
    subtitle: "Update Title, Author, Subject, and Keywords in the PDF Info dictionary",
    accessory: "Metadata",
    keywords: ["metadata", "meta", "title", "author", "subject", "keywords", "info"],
    buildForm: metadataFormPage,
  },
  {
    id: "pdf-stamp",
    title: "Stamp / Watermark PDF",
    subtitle: "Draw a text stamp such as CONFIDENTIAL across all or selected pages",
    accessory: "Stamp",
    keywords: ["stamp", "watermark", "confidential", "draft", "mark", "label"],
    buildForm: stampFormPage,
  },
];

function asAttachments(value: FieldValue | undefined): AttachmentRef[] {
  if (!Array.isArray(value)) return [];
  const out: AttachmentRef[] = [];
  for (const item of value) {
    if (
      item &&
      typeof item === "object" &&
      "ref" in item &&
      typeof item.ref === "string" &&
      "name" in item &&
      typeof item.name === "string" &&
      "sizeBytes" in item &&
      typeof item.sizeBytes === "number"
    ) {
      out.push(item as AttachmentRef);
    }
  }
  return out;
}

function asString(value: FieldValue | undefined): string {
  return typeof value === "string" ? value : "";
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

async function handleInspect(values: Record<string, FieldValue>, ctx: ActionContext): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    const info = inspectPdf(bytes, att.name);
    return {
      message: `${info.pageCount} ${info.pageCount === 1 ? "page" : "pages"} · ${info.byteSizeLabel}`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-inspect-result",
          title: info.fileName,
          metadata: [
            { label: "Version", text: `PDF ${info.version}` },
            { label: "Pages", text: String(info.pageCount) },
            { label: "Size", text: info.byteSizeLabel },
            ...(info.metadata.title ? [{ label: "Title", text: info.metadata.title }] : []),
            ...(info.metadata.author ? [{ label: "Author", text: info.metadata.author }] : []),
          ],
          markdown: info.markdown,
          actions: [{ kind: "copyText", title: "Copy Summary", text: info.summaryText }],
        },
      },
    };
  } catch (err) {
    return { errors: { file: errorMessage(err) } };
  }
}

async function handleMerge(values: Record<string, FieldValue>, ctx: ActionContext): Promise<SubmitResult> {
  const atts = asAttachments(values["files"]);
  if (atts.length < 2) {
    return { errors: { files: "Attach at least 2 PDF files to merge" } };
  }
  const outputName = sanitizeOutputName(values["filename"], "merged.pdf", ".pdf");
  try {
    const inputs: Array<{ name: string; bytes: Uint8Array }> = [];
    for (const att of atts) {
      inputs.push({ name: att.name, bytes: await readAttachmentBytes(ctx.files, att) });
    }
    const merged = mergePdfs(inputs);
    await writePluginFile(ctx.files, outputName, merged.bytes);
    return {
      message: `Merged ${atts.length} PDFs (${merged.totalPages} pages)`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-merge-result",
          title: outputName,
          metadata: [
            { label: "Input Files", text: String(atts.length) },
            { label: "Total Pages", text: String(merged.totalPages) },
            { label: "Output Size", text: formatByteSize(merged.bytes.length) },
          ],
          markdown: [
            `# Ready to Save: ${outputName}`,
            "",
            `Combined **${atts.length} PDF files** into **${merged.totalPages} pages** (${formatByteSize(merged.bytes.length)}).`,
            "",
            "## Source Order",
            "",
            ...atts.map((a, idx) => `${idx + 1}. ${a.name} (${formatByteSize(a.sizeBytes)})`),
          ].join("\n"),
          actions: [
            { kind: "saveFile", title: `Save ${outputName}…`, name: outputName, path: outputName },
          ],
        },
      },
    };
  } catch (err) {
    return { errors: { files: errorMessage(err) } };
  }
}

async function handleSplit(values: Record<string, FieldValue>, ctx: ActionContext): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  const mode = asString(values["mode"]) || "range";
  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    if (mode === "each") {
      const splitPages = splitPdfEach(bytes, att.name);
      for (const page of splitPages) {
        await writePluginFile(ctx.files, page.fileName, page.bytes);
      }
      const rows: Row[] = splitPages.map((page) => ({
        id: `split-page-${page.pageNumber}`,
        title: `Page ${page.pageNumber}: ${page.fileName}`,
        subtitle: formatByteSize(page.bytes.length),
        accessory: `p.${page.pageNumber}`,
        actions: [
          {
            kind: "saveFile",
            title: `Save ${page.fileName}…`,
            name: page.fileName,
            path: page.fileName,
          },
        ],
      }));
      return {
        message: `Split into ${splitPages.length} PDF files`,
        then: {
          kind: "push",
          view: {
            kind: "list",
            id: "pdf-split-each-result",
            title: `Split Pages (${splitPages.length})`,
            rows,
          },
        },
      };
    }

    const spec = asString(values["pages"]);
    const outputName = sanitizeOutputName(values["filename"], "extracted.pdf", ".pdf");
    const result = splitPdfRange(bytes, spec);
    await writePluginFile(ctx.files, outputName, result.bytes);
    return {
      message: `Extracted ${result.selectedPages.length} of ${result.totalPages} pages`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-split-range-result",
          title: outputName,
          metadata: [
            { label: "Extracted Pages", text: result.selectedPages.join(", ") },
            { label: "Source Pages", text: String(result.totalPages) },
            { label: "Output Size", text: formatByteSize(result.bytes.length) },
          ],
          markdown: [
            `# Ready to Save: ${outputName}`,
            "",
            `Extracted **${result.selectedPages.length}** page(s) (${result.selectedPages.join(", ")}) from **${att.name}** (${result.totalPages} total pages).`,
          ].join("\n"),
          actions: [
            { kind: "saveFile", title: `Save ${outputName}…`, name: outputName, path: outputName },
          ],
        },
      },
    };
  } catch (err) {
    const field = err instanceof PageSpecError ? "pages" : "file";
    return { errors: { [field]: errorMessage(err) } };
  }
}

async function handleRotate(values: Record<string, FieldValue>, ctx: ActionContext): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  const angle = Number(asString(values["angle"]) || "90");
  const pagesSpec = asString(values["pages"]);
  const outputName = sanitizeOutputName(values["filename"], "rotated.pdf", ".pdf");

  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    const result = rotatePdf(bytes, angle, pagesSpec);
    await writePluginFile(ctx.files, outputName, result.bytes);
    return {
      message: `Rotated ${result.rotatedPages.length} page(s) by ${angle}°`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-rotate-result",
          title: outputName,
          metadata: [
            { label: "Rotation", text: `+${angle}° clockwise` },
            { label: "Rotated Pages", text: `${result.rotatedPages.length} of ${result.totalPages}` },
            { label: "Output Size", text: formatByteSize(result.bytes.length) },
          ],
          markdown: [
            `# Ready to Save: ${outputName}`,
            "",
            `Rotated **${result.rotatedPages.length}** of **${result.totalPages}** pages by **${angle}°** clockwise.`,
          ].join("\n"),
          actions: [
            { kind: "saveFile", title: `Save ${outputName}…`, name: outputName, path: outputName },
          ],
        },
      },
    };
  } catch (err) {
    const field = err instanceof PageSpecError ? "pages" : "file";
    return { errors: { [field]: errorMessage(err) } };
  }
}

async function handleExtractText(
  values: Record<string, FieldValue>,
  ctx: ActionContext,
): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  const pagesSpec = asString(values["pages"]);

  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    const result = extractPdfText(bytes, pagesSpec);
    const txtName = sanitizeOutputName(att.name.replace(/\.pdf$/i, ""), "extracted", ".txt");
    await writePluginFile(ctx.files, txtName, encodeUtf8(result.text));

    return {
      message: `Extracted text from ${result.selectedPages.length} page(s)`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-text-result",
          title: `Text: ${att.name}`,
          metadata: [
            { label: "Pages Read", text: `${result.selectedPages.length} of ${result.pageCount}` },
            { label: "Characters", text: String(result.text.length) },
          ],
          markdown:
            result.text.length > 0
              ? result.markdown
              : "_No extractable text operators found in the selected pages (the PDF may contain scanned images or custom font encodings)._",
          actions: [
            { kind: "copyText", title: "Copy Extracted Text", text: result.text.slice(0, 200_000) },
            { kind: "saveFile", title: `Save ${txtName}…`, name: txtName, path: txtName },
          ],
        },
      },
    };
  } catch (err) {
    const field = err instanceof PageSpecError ? "pages" : "file";
    return { errors: { [field]: errorMessage(err) } };
  }
}

async function handleMetadata(
  values: Record<string, FieldValue>,
  ctx: ActionContext,
): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  const outputName = sanitizeOutputName(values["filename"], "updated.pdf", ".pdf");

  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    const result = updatePdfMetadata(bytes, {
      title: asString(values["title"]),
      author: asString(values["author"]),
      subject: asString(values["subject"]),
      keywords: asString(values["keywords"]),
    });
    await writePluginFile(ctx.files, outputName, result.bytes);

    return {
      message: `Updated metadata (${result.pageCount} pages)`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-metadata-result",
          title: outputName,
          metadata: [
            { label: "Pages", text: String(result.pageCount) },
            ...(result.metadata.title ? [{ label: "Title", text: result.metadata.title }] : []),
            ...(result.metadata.author ? [{ label: "Author", text: result.metadata.author }] : []),
            ...(result.metadata.subject ? [{ label: "Subject", text: result.metadata.subject }] : []),
            ...(result.metadata.keywords ? [{ label: "Keywords", text: result.metadata.keywords }] : []),
          ],
          markdown: [
            `# Ready to Save: ${outputName}`,
            "",
            `Updated PDF metadata across **${result.pageCount}** pages (${formatByteSize(result.bytes.length)}).`,
          ].join("\n"),
          actions: [
            { kind: "saveFile", title: `Save ${outputName}…`, name: outputName, path: outputName },
          ],
        },
      },
    };
  } catch (err) {
    return { errors: { file: errorMessage(err) } };
  }
}

async function handleStamp(values: Record<string, FieldValue>, ctx: ActionContext): Promise<SubmitResult> {
  const atts = asAttachments(values["file"]);
  const att = atts[0];
  if (!att) {
    return { errors: { file: "Attach a PDF file" } };
  }
  const outputName = sanitizeOutputName(values["filename"], "stamped.pdf", ".pdf");

  try {
    const bytes = await readAttachmentBytes(ctx.files, att);
    const result = stampPdf(bytes, asString(values["text"]), asString(values["pages"]));
    await writePluginFile(ctx.files, outputName, result.bytes);
    return {
      message: `Stamped ${result.stampedPages.length} of ${result.totalPages} page(s)`,
      then: {
        kind: "push",
        view: {
          kind: "detail",
          id: "pdf-stamp-result",
          title: outputName,
          metadata: [
            { label: "Stamped Pages", text: `${result.stampedPages.length} of ${result.totalPages}` },
            { label: "Output Size", text: formatByteSize(result.bytes.length) },
          ],
          markdown: [
            `# Ready to Save: ${outputName}`,
            "",
            `Stamped **${result.stampedPages.length}** of **${result.totalPages}** pages.`,
          ].join("\n"),
          actions: [
            { kind: "saveFile", title: `Save ${outputName}…`, name: outputName, path: outputName },
          ],
        },
      },
    };
  } catch (err) {
    const field = err instanceof PageSpecError ? "pages" : err instanceof StampTextError ? "text" : "file";
    return { errors: { [field]: errorMessage(err) } };
  }
}

export default {
  query(text, ctx: QueryContext): QueryAnswer {
    const trimmed = text.trim();
    const rawNeedle = trimmed.toLowerCase();
    const isDirectPdfPath =
      rawNeedle.endsWith(".pdf") && (trimmed.startsWith("/") || trimmed.startsWith("~/") || trimmed.includes("\\"));
    const studioPath = isDirectPdfPath ? trimmed : "studio://open";
    const studioVisual = {
      kind: "documentPage" as const,
      path: studioPath,
      page: 1,
      totalPages: 1,
      caption: trimmed.length > 0 ? trimmed : "PDF Studio",
    };

    const needle =
      rawNeedle.length > 0
        ? rawNeedle
        : ctx.command === "merge"
          ? "merge"
          : ctx.command === "split"
            ? "split"
            : "";
    const canForm = ctx.views.includes("form");
    const matching = TOOLS.filter((tool) => {
      if (needle.length === 0) return true;
      return (
        tool.title.toLowerCase().includes(needle) ||
        tool.subtitle.toLowerCase().includes(needle) ||
        tool.keywords.some((kw) => kw.includes(needle))
      );
    });
    // A command (merge, split) only puts its tool first: the studio runs every edit through these rows, so
    // they must all stay reachable in a command's scope. Typed text still narrows the list.
    const isCommandDefault = rawNeedle.length === 0 && needle.length > 0;
    const rowsToReturn =
      matching.length === 0
        ? TOOLS
        : isCommandDefault
          ? [...matching, ...TOOLS.filter((tool) => !matching.includes(tool))]
          : matching;

    return {
      rows: rowsToReturn.map((tool, index) => ({
        id: tool.id,
        title: tool.title,
        subtitle: canForm ? tool.subtitle : "Requires Flash form views to attach PDF files",
        accessory: tool.accessory,
        section: "PDF Studio",
        icon: "file",
        ...(index === 0 ? { visual: studioVisual } : {}),
        badges: [
          { text: tool.accessory, tone: "accent" },
          { text: "Offline", tone: "neutral" },
        ],
        detail: {
          markdown: `### ${tool.title}\n\n${tool.subtitle}\n\n**Keywords:** ${tool.keywords.join(", ")}`,
          metadata: [
            { label: "Operation", text: tool.accessory },
            { label: "Privacy", text: "100% Offline" },
          ],
        },
        actions: canForm
          ? [{ kind: "push", title: `Open ${tool.title}`, view: tool.buildForm() }]
          : undefined,
      })),
      window: "browser",
      layout: { kind: "list" },
    };
  },

  async submit(page, values, ctx): Promise<SubmitResult> {
    if (page.id === "form-inspect") return handleInspect(values, ctx);
    if (page.id === "form-merge") return handleMerge(values, ctx);
    if (page.id === "form-split") return handleSplit(values, ctx);
    if (page.id === "form-rotate") return handleRotate(values, ctx);
    if (page.id === "form-text") return handleExtractText(values, ctx);
    if (page.id === "form-metadata") return handleMetadata(values, ctx);
    if (page.id === "form-stamp") return handleStamp(values, ctx);
    return { message: `Unknown PDF form: ${page.id}` };
  },
} satisfies Plugin;
