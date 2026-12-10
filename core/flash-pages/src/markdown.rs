//! `CommonMark` (+ tables, strikethrough, task lists) compiler backed by `pulldown-cmark`.

use flash_plugin_protocol::limits::DOC_DEPTH;
use flash_plugin_protocol::pages::MetadataEntry;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::model::{
    DOC_STYLE_CELL, DOC_STYLE_CODE, DOC_STYLE_EMPHASIS, DOC_STYLE_HEADER_CELL, DOC_STYLE_IMAGE,
    DOC_STYLE_LINE_BREAK, DOC_STYLE_LINK, DOC_STYLE_ORDERED, DOC_STYLE_STRIKE, DOC_STYLE_STRONG,
    DOC_STYLE_TASK_DONE, DOC_STYLE_TASK_OPEN, DocBlock, DocBuilder, DocRun, Document,
    allowed_image_ref, allowed_link_url, clean_doc_text,
};

#[derive(Debug, Clone)]
struct ListState {
    ordered: bool,
    next_number: u64,
}

#[derive(Debug, Default)]
struct CompilerFlags {
    pending_break: bool,
    in_table_head: bool,
    pending_cell_start: bool,
}

#[derive(Debug, Default)]
struct CompilerState {
    builder: DocBuilder,
    block_kind: DocBlock,
    block_no: u32,
    block_level: u16,
    block_number: u32,
    block_style: u32,
    inline_style: u32,
    flags: CompilerFlags,
    link_stack: Vec<Option<String>>,
    quote_depth: u16,
    lists: Vec<ListState>,
    in_code_block: bool,
    code_buf: String,
    image_dest: Option<String>,
    image_alt: String,
    allow_images: bool,
    is_box: bool,
}

/// Compiles Markdown into a [`Document`].
///
/// Raw HTML blocks and inline HTML are dropped completely. When `allow_images` is false
/// (for example `help.md` in plugin settings), images render as their alt text only.
#[must_use]
pub fn compile_markdown(
    markdown: &str,
    title: Option<&str>,
    metadata: &[MetadataEntry],
    allow_images: bool,
    is_box: bool,
) -> Document {
    let mut state = CompilerState {
        allow_images,
        is_box,
        ..CompilerState::default()
    };
    if let Some(t) = title {
        state.builder.push_title(t);
    }
    for entry in metadata {
        let value_text = entry
            .text
            .as_deref()
            .or(entry.url.as_deref())
            .unwrap_or_default();
        state
            .builder
            .push_meta(&entry.label, value_text, entry.url.as_deref());
    }

    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(markdown, options);
    for event in parser {
        state.handle(event);
    }
    state.builder.finish()
}

impl CompilerState {
    fn handle(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start_tag(tag),
            Event::End(tag) => self.end_tag(tag),
            Event::Text(text) => self.push_text(&text),
            Event::Code(code) => self.push_inline_code(&code),
            Event::SoftBreak => {
                if self.in_code_block {
                    self.code_buf.push('\n');
                } else if self.image_dest.is_some() {
                    self.image_alt.push(' ');
                } else {
                    self.emit_run(" ", 0, String::new());
                }
            }
            Event::HardBreak => {
                if self.in_code_block {
                    self.code_buf.push('\n');
                } else if self.image_dest.is_some() {
                    self.image_alt.push(' ');
                } else {
                    self.flags.pending_break = true;
                }
            }
            Event::Rule => {
                let block_no = self.builder.next_block_no();
                self.builder.push_run(DocRun {
                    block: DocBlock::Rule,
                    level: 0,
                    block_no,
                    style: 0,
                    number: 0,
                    text: String::new(),
                    target: String::new(),
                });
            }
            Event::TaskListMarker(checked) => {
                self.block_style |= if checked {
                    DOC_STYLE_TASK_DONE
                } else {
                    DOC_STYLE_TASK_OPEN
                };
            }
            Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {}
        }
    }

    fn start_tag(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {
                if self.lists.is_empty() && self.quote_depth == 0 {
                    self.begin_block(DocBlock::Paragraph, 0, 0, 0);
                } else if self.block_no == 0 {
                    self.begin_container_block();
                }
            }
            Tag::Heading { level, .. } => {
                self.begin_block(DocBlock::Heading, heading_num(level), 0, 0);
            }
            Tag::BlockQuote(_) => {
                self.quote_depth = self.quote_depth.saturating_add(1);
                let depth = self.quote_depth.min(u16::try_from(DOC_DEPTH).unwrap_or(16));
                self.begin_block(DocBlock::Quote, depth, 0, 0);
            }
            Tag::CodeBlock(_) => {
                self.in_code_block = true;
                self.code_buf.clear();
            }
            Tag::List(start) => {
                self.lists.push(ListState {
                    ordered: start.is_some(),
                    next_number: start.unwrap_or(1),
                });
            }
            Tag::Item => {
                let depth = u16::try_from(self.lists.len().min(DOC_DEPTH)).unwrap_or(16);
                let (style, number) = match self.lists.last_mut() {
                    Some(list) if list.ordered => {
                        let n = u32::try_from(list.next_number).unwrap_or(u32::MAX);
                        list.next_number = list.next_number.saturating_add(1);
                        (DOC_STYLE_ORDERED, n)
                    }
                    _ => (0, 0),
                };
                self.begin_block(DocBlock::ListItem, depth, number, style);
            }
            Tag::TableHead => {
                self.flags.in_table_head = true;
                self.begin_block(DocBlock::TableRow, 0, 0, 0);
            }
            Tag::TableRow => {
                self.flags.in_table_head = false;
                self.begin_block(DocBlock::TableRow, 0, 0, 0);
            }
            Tag::TableCell => {
                self.flags.pending_cell_start = true;
            }
            Tag::Strong => self.inline_style |= DOC_STYLE_STRONG,
            Tag::Emphasis => self.inline_style |= DOC_STYLE_EMPHASIS,
            Tag::Strikethrough => self.inline_style |= DOC_STYLE_STRIKE,
            Tag::Link { dest_url, .. } => {
                self.link_stack.push(allowed_link_url(&dest_url));
            }
            Tag::Image { dest_url, .. } => {
                self.image_dest = Some(dest_url.into_string());
                self.image_alt.clear();
            }
            _ => {}
        }
    }

    fn end_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableHead | TagEnd::TableRow => {
                self.block_no = 0;
                self.flags.in_table_head = false;
            }
            TagEnd::BlockQuote(_) => {
                self.quote_depth = self.quote_depth.saturating_sub(1);
                self.block_no = 0;
            }
            TagEnd::CodeBlock => {
                self.in_code_block = false;
                let block_no = self.builder.next_block_no();
                let mut code = clean_doc_text(&self.code_buf);
                if code.ends_with('\n') {
                    code.pop();
                }
                self.builder.push_run(DocRun {
                    block: DocBlock::Code,
                    level: 0,
                    block_no,
                    style: 0,
                    number: 0,
                    text: code,
                    target: String::new(),
                });
                self.code_buf.clear();
                self.block_no = 0;
            }
            TagEnd::List(_) => {
                self.lists.pop();
                self.block_no = 0;
            }
            TagEnd::Item => {
                self.block_no = 0;
            }
            TagEnd::TableCell => {
                if self.flags.pending_cell_start {
                    self.emit_run("", 0, String::new());
                }
            }
            TagEnd::Strong => self.inline_style &= !DOC_STYLE_STRONG,
            TagEnd::Emphasis => self.inline_style &= !DOC_STYLE_EMPHASIS,
            TagEnd::Strikethrough => self.inline_style &= !DOC_STYLE_STRIKE,
            TagEnd::Link => {
                self.link_stack.pop();
            }
            TagEnd::Image => {
                if let Some(dest) = self.image_dest.take() {
                    let alt = clean_doc_text(&self.image_alt);
                    self.image_alt.clear();
                    if self.allow_images
                        && allowed_image_ref(&dest, self.is_box)
                        && self.builder.claim_image_slot()
                    {
                        self.emit_run(&alt, DOC_STYLE_IMAGE, dest);
                    } else if !alt.is_empty() {
                        self.emit_run(&alt, 0, String::new());
                    }
                }
            }
            _ => {}
        }
    }

    fn begin_block(&mut self, kind: DocBlock, level: u16, number: u32, style: u32) {
        self.block_kind = kind;
        self.block_no = self.builder.next_block_no();
        self.block_level = level;
        self.block_number = number;
        self.block_style = style;
        self.flags.pending_break = false;
    }

    fn begin_container_block(&mut self) {
        if !self.lists.is_empty() {
            let depth = u16::try_from(self.lists.len().min(DOC_DEPTH)).unwrap_or(16);
            self.begin_block(DocBlock::ListItem, depth, 0, 0);
        } else if self.quote_depth > 0 {
            let depth = self.quote_depth.min(u16::try_from(DOC_DEPTH).unwrap_or(16));
            self.begin_block(DocBlock::Quote, depth, 0, 0);
        } else {
            self.begin_block(DocBlock::Paragraph, 0, 0, 0);
        }
    }

    fn push_text(&mut self, text: &str) {
        if self.in_code_block {
            self.code_buf.push_str(text);
            return;
        }
        if self.image_dest.is_some() {
            self.image_alt.push_str(text);
            return;
        }
        self.emit_run(text, 0, String::new());
    }

    fn push_inline_code(&mut self, code: &str) {
        if self.image_dest.is_some() {
            self.image_alt.push_str(code);
            return;
        }
        self.emit_run(code, DOC_STYLE_CODE, String::new());
    }

    fn emit_run(&mut self, text: &str, extra_style: u32, target: String) {
        if self.block_no == 0 {
            self.begin_container_block();
        }
        let mut style = self.block_style | self.inline_style | extra_style;
        if self.flags.pending_break {
            style |= DOC_STYLE_LINE_BREAK;
            self.flags.pending_break = false;
        }
        if self.flags.pending_cell_start {
            style |= if self.flags.in_table_head {
                DOC_STYLE_HEADER_CELL
            } else {
                DOC_STYLE_CELL
            };
            self.flags.pending_cell_start = false;
        }
        let mut resolved_target = target;
        if resolved_target.is_empty()
            && let Some(Some(url)) = self.link_stack.last()
        {
            style |= DOC_STYLE_LINK;
            resolved_target.clone_from(url);
        }
        self.builder.push_run(DocRun {
            block: self.block_kind,
            level: self.block_level,
            block_no: self.block_no,
            style,
            number: self.block_number,
            text: clean_doc_text(text),
            target: resolved_target,
        });
    }
}

fn heading_num(level: HeadingLevel) -> u16 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}
