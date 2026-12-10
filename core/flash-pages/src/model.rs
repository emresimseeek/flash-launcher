//! One compiled document model shared by detail pages, reading pages, list page titles, and help.

use flash_plugin_protocol::limits::{DOC_IMAGES, DOC_RUNS, DOC_TEXT_BYTES, URL_BYTES};
use flash_plugin_protocol::row::image_ref_ok;

/// Block kind of a compiled document run. Values match `FlashDocBlock`.
#[repr(u16)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocBlock {
    /// Page title.
    Title = 1,
    /// Metadata or message header pair.
    Meta = 2,
    /// Body paragraph.
    #[default]
    Paragraph = 3,
    /// Heading (level 1-6).
    Heading = 4,
    /// Block quote (level = depth 1-16).
    Quote = 5,
    /// List item (level = depth 1-16, optional `number` for ordered lists).
    ListItem = 6,
    /// Preformatted / fenced code block.
    Code = 7,
    /// Horizontal divider.
    Rule = 8,
    /// Table row (each cell starts with `DOC_STYLE_CELL` or `DOC_STYLE_HEADER_CELL`).
    TableRow = 9,
    /// Standalone image block.
    Image = 10,
    /// Reading-page attachment entry.
    Attachment = 11,
}

/// Style bit: bold / strong emphasis.
pub const DOC_STYLE_STRONG: u32 = 1;
/// Style bit: italic / emphasis.
pub const DOC_STYLE_EMPHASIS: u32 = 2;
/// Style bit: underline.
pub const DOC_STYLE_UNDERLINE: u32 = 4;
/// Style bit: strikethrough.
pub const DOC_STYLE_STRIKE: u32 = 8;
/// Style bit: inline code span.
pub const DOC_STYLE_CODE: u32 = 16;
/// Style bit: clickable link (`target` holds the URL).
pub const DOC_STYLE_LINK: u32 = 32;
/// Style bit: inline or block image (`text` is alt text, `target` is image ref).
pub const DOC_STYLE_IMAGE: u32 = 64;
/// Style bit: first run of a table cell.
pub const DOC_STYLE_CELL: u32 = 128;
/// Style bit: first run of a table header cell.
pub const DOC_STYLE_HEADER_CELL: u32 = 256;
/// Style bit: label run of a `Meta` block.
pub const DOC_STYLE_META_LABEL: u32 = 512;
/// Style bit: hard line break before this run.
pub const DOC_STYLE_LINE_BREAK: u32 = 1024;
/// Style bit: `ListItem` belongs to an ordered list (`number` is its 1-based index).
pub const DOC_STYLE_ORDERED: u32 = 2048;
/// Style bit: unchecked task list item.
pub const DOC_STYLE_TASK_OPEN: u32 = 4096;
/// Style bit: checked task list item.
pub const DOC_STYLE_TASK_DONE: u32 = 8192;

/// One styled run inside a compiled [`Document`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocRun {
    /// Block kind.
    pub block: DocBlock,
    /// Heading level (1-6) or nesting depth (1-16), else 0.
    pub level: u16,
    /// Monotonic block number; consecutive runs with the same `block_no` form one block.
    pub block_no: u32,
    /// Bitmask of `DOC_STYLE_*`.
    pub style: u32,
    /// Ordered list item number or attachment index, else 0.
    pub number: u32,
    /// Run text (or alt text for an image).
    pub text: String,
    /// Link URL or image reference, else empty.
    pub target: String,
}

/// One compiled document ready to cross the bridge as `FLASH_LIST_KIND_PAGE_DOCUMENT`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    /// Runs in display order.
    pub runs: Vec<DocRun>,
    /// True when the document hit `DOC_RUNS` or `DOC_TEXT_BYTES` and was truncated.
    pub truncated: bool,
    /// Approximate memory footprint in bytes (for the page stack byte budget).
    pub approx_bytes: usize,
}

impl Document {
    /// Builds a single-run title-only document (used for list pages).
    #[must_use]
    pub fn title_only(title: &str) -> Self {
        let mut builder = DocBuilder::new();
        builder.push_title(title);
        builder.finish()
    }
}

/// Strips control characters other than LF and TAB, normalising CRLF and bare CR to LF.
#[must_use]
pub fn clean_doc_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Checks whether `url` has an allowed document link scheme (`http`, `https`, `mailto`)
/// within the URL byte cap and without control characters.
#[must_use]
pub fn allowed_link_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > URL_BYTES || trimmed.chars().any(char::is_control) {
        return None;
    }
    let (scheme, rest) = trimmed.split_once(':')?;
    let scheme_ok = ["http", "https", "mailto"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s));
    (scheme_ok && !rest.is_empty()).then(|| trimmed.to_owned())
}

/// Checks whether `reference` is an allowed image reference for a document.
#[must_use]
pub fn allowed_image_ref(reference: &str, is_box: bool) -> bool {
    image_ref_ok(reference, is_box)
}

/// Formats a byte size in human-readable core words (e.g. `"2.1 MB"`).
#[must_use]
pub fn format_size_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    #[expect(
        clippy::cast_precision_loss,
        reason = "display size formatting needs at most 1 decimal digit"
    )]
    let b = bytes as f64;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", b / GIB)
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", b / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Enforces `DOC_RUNS`, `DOC_TEXT_BYTES`, and `DOC_IMAGES` while building a [`Document`].
#[derive(Debug, Default)]
pub struct DocBuilder {
    runs: Vec<DocRun>,
    next_block: u32,
    text_bytes: usize,
    image_count: usize,
    truncated: bool,
}

impl DocBuilder {
    /// Creates an empty document builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Allocates a new block number.
    pub fn next_block_no(&mut self) -> u32 {
        self.next_block = self.next_block.saturating_add(1);
        self.next_block
    }

    /// Appends a `Title` block when `title` is non-empty.
    pub fn push_title(&mut self, title: &str) {
        let clean = clean_doc_text(title);
        if clean.is_empty() {
            return;
        }
        let block_no = self.next_block_no();
        self.push_run(DocRun {
            block: DocBlock::Title,
            level: 0,
            block_no,
            style: 0,
            number: 0,
            text: clean,
            target: String::new(),
        });
    }

    /// Appends a `Meta` pair block (label run + value run, optionally linked).
    pub fn push_meta(&mut self, label: &str, text: &str, url: Option<&str>) {
        let block_no = self.next_block_no();
        self.push_run(DocRun {
            block: DocBlock::Meta,
            level: 0,
            block_no,
            style: DOC_STYLE_META_LABEL,
            number: 0,
            text: clean_doc_text(label),
            target: String::new(),
        });
        let link = url.and_then(allowed_link_url);
        let style = if link.is_some() { DOC_STYLE_LINK } else { 0 };
        self.push_run(DocRun {
            block: DocBlock::Meta,
            level: 0,
            block_no,
            style,
            number: 0,
            text: clean_doc_text(text),
            target: link.unwrap_or_default(),
        });
    }

    /// Claims one image slot if below `DOC_IMAGES`.
    pub fn claim_image_slot(&mut self) -> bool {
        if self.image_count >= DOC_IMAGES {
            return false;
        }
        self.image_count += 1;
        true
    }

    /// Appends a run, enforcing `DOC_RUNS` and `DOC_TEXT_BYTES`.
    pub fn push_run(&mut self, mut run: DocRun) {
        if self.truncated {
            return;
        }
        if self.runs.len() + 1 >= DOC_RUNS {
            self.truncate_with_ellipsis(run.block_no);
            return;
        }
        let remaining = DOC_TEXT_BYTES.saturating_sub(self.text_bytes);
        if run.text.len() > remaining {
            let cut_at = floor_char_boundary(&run.text, remaining);
            run.text.truncate(cut_at);
            self.text_bytes += run.text.len();
            if !run.text.is_empty() {
                self.runs.push(run);
            }
            self.truncated = true;
            return;
        }
        self.text_bytes += run.text.len();
        self.runs.push(run);
    }

    fn truncate_with_ellipsis(&mut self, block_no: u32) {
        self.truncated = true;
        self.runs.push(DocRun {
            block: DocBlock::Paragraph,
            level: 0,
            block_no: block_no.max(self.next_block + 1),
            style: 0,
            number: 0,
            text: "\u{2026}".to_owned(),
            target: String::new(),
        });
    }

    /// Finalizes the [`Document`].
    #[must_use]
    pub fn finish(self) -> Document {
        let approx_bytes = self
            .runs
            .iter()
            .map(|r| 32 + r.text.len() + r.target.len())
            .sum();
        Document {
            runs: self.runs,
            truncated: self.truncated,
            approx_bytes,
        }
    }
}

fn floor_char_boundary(text: &str, max: usize) -> usize {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}
