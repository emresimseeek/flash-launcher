//! Safe HTML-to-[`Document`] compiler for reading pages.
//!
//! No HTML ever reaches a web engine: everything is compiled into Flash's own document runs,
//! remote images become alt text and are never fetched, and scripts/styles/forms are dropped.

pub mod allow;
pub mod entities;
pub mod tokenize;

use std::collections::BTreeMap;

use flash_plugin_protocol::limits::{DOC_DEPTH, HTML_DEPTH};
use flash_plugin_protocol::pages::{AttachmentEntry, HeaderEntry};

use crate::html::allow::{attr, is_dropped_subtree, is_hidden_by_attrs, is_void_tag};
use crate::html::tokenize::{Token, tokenize};
use crate::model::{
    DOC_STYLE_CELL, DOC_STYLE_CODE, DOC_STYLE_EMPHASIS, DOC_STYLE_HEADER_CELL, DOC_STYLE_IMAGE,
    DOC_STYLE_LINE_BREAK, DOC_STYLE_LINK, DOC_STYLE_ORDERED, DOC_STYLE_STRIKE, DOC_STYLE_STRONG,
    DOC_STYLE_UNDERLINE, DocBlock, DocBuilder, DocRun, Document, allowed_image_ref,
    allowed_link_url, clean_doc_text, format_size_bytes,
};

#[derive(Debug, Clone)]
struct OpenElement {
    tag: String,
    ordered_next: Option<u32>,
    link: Option<String>,
    inline_style: u32,
}

struct HtmlCompiler<'a> {
    builder: DocBuilder,
    images: &'a BTreeMap<String, String>,
    is_box: bool,
    stack: Vec<OpenElement>,
    drop_depth: usize,
    drop_tag_stack: Vec<String>,
    block_kind: DocBlock,
    block_no: u32,
    block_level: u16,
    block_number: u32,
    block_style: u32,
    pending_break: bool,
    pending_cell: Option<bool>,
    table_depth: usize,
    pre_depth: usize,
}

/// Compiles an HTML reading page into a [`Document`].
#[must_use]
pub fn compile_html(
    html: &str,
    title: Option<&str>,
    headers: &[HeaderEntry],
    images: &BTreeMap<String, String>,
    attachments: &[AttachmentEntry],
    is_box: bool,
) -> Document {
    let mut compiler = HtmlCompiler {
        builder: DocBuilder::new(),
        images,
        is_box,
        stack: Vec::new(),
        drop_depth: 0,
        drop_tag_stack: Vec::new(),
        block_kind: DocBlock::Paragraph,
        block_no: 0,
        block_level: 0,
        block_number: 0,
        block_style: 0,
        pending_break: false,
        pending_cell: None,
        table_depth: 0,
        pre_depth: 0,
    };

    if let Some(t) = title {
        compiler.builder.push_title(t);
    }
    for h in headers {
        compiler.builder.push_meta(&h.label, &h.text, None);
    }

    for token in tokenize(html) {
        compiler.handle(token);
    }

    for (idx, att) in attachments.iter().enumerate() {
        let block_no = compiler.builder.next_block_no();
        let label = match att.size_bytes {
            Some(sz) => format!("{} ({})", att.name, format_size_bytes(sz)),
            None => att.name.clone(),
        };
        compiler.builder.push_run(DocRun {
            block: DocBlock::Attachment,
            level: 0,
            block_no,
            style: 0,
            number: u32::try_from(idx).unwrap_or(u32::MAX),
            text: clean_doc_text(&label),
            target: String::new(),
        });
    }

    compiler.builder.finish()
}

impl HtmlCompiler<'_> {
    fn handle(&mut self, token: Token) {
        match token {
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => self.on_start(&name, &attrs, self_closing),
            Token::EndTag(name) => self.on_end(&name),
            Token::Text(text) => self.on_text(&text),
        }
    }

    fn on_start(&mut self, name: &str, attrs: &[(String, String)], self_closing: bool) {
        if self.drop_depth > 0 {
            if !self_closing && !is_void_tag(name) {
                self.drop_depth += 1;
                self.drop_tag_stack.push(name.to_owned());
            }
            return;
        }
        if is_dropped_subtree(name) || is_hidden_by_attrs(attrs) {
            if !self_closing && !is_void_tag(name) {
                self.drop_depth = 1;
                self.drop_tag_stack.push(name.to_owned());
            }
            return;
        }

        match name {
            "br" => {
                self.pending_break = true;
                return;
            }
            "hr" => {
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
                self.block_no = 0;
                return;
            }
            "img" => {
                self.handle_img(attrs);
                return;
            }
            _ => {}
        }

        if self.stack.len() >= HTML_DEPTH {
            return;
        }

        self.apply_implicit_closes(name);

        let elem = self.open_element(name, attrs);
        if !self_closing && !is_void_tag(name) {
            self.stack.push(elem);
        }
    }

    fn open_element(&mut self, name: &str, attrs: &[(String, String)]) -> OpenElement {
        let mut elem = OpenElement {
            tag: name.to_owned(),
            ordered_next: None,
            link: None,
            inline_style: 0,
        };
        match name {
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "center"
            | "address" | "figure" | "figcaption" | "dl" => {
                if self.table_depth == 0 {
                    self.block_no = 0;
                }
            }
            "dt" => {
                elem.inline_style = DOC_STYLE_STRONG;
                self.block_no = 0;
            }
            "dd" => self.begin_block(DocBlock::Quote, 1, 0, 0),
            "blockquote" => {
                let depth = self.quote_depth().saturating_add(1).min(max_doc_depth());
                self.begin_block(DocBlock::Quote, depth, 0, 0);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = u16::from(name.as_bytes()[1] - b'0');
                self.begin_block(DocBlock::Heading, level, 0, 0);
            }
            "ul" => self.block_no = 0,
            "ol" => {
                let start = attr(attrs, "start")
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    .filter(|n| *n > 0)
                    .unwrap_or(1);
                elem.ordered_next = Some(start);
                self.block_no = 0;
            }
            "li" => {
                let depth = self.list_depth().max(1).min(max_doc_depth());
                let (style, number) = self.next_list_number();
                self.begin_block(DocBlock::ListItem, depth, number, style);
            }
            "pre" => {
                self.pre_depth += 1;
                self.begin_block(DocBlock::Code, 0, 0, 0);
            }
            "table" => {
                self.table_depth += 1;
                if self.table_depth == 1 {
                    self.block_no = 0;
                }
            }
            "tr" if self.table_depth == 1 => self.begin_block(DocBlock::TableRow, 0, 0, 0),
            "td" | "th" if self.table_depth == 1 => {
                if self.block_no == 0 || self.block_kind != DocBlock::TableRow {
                    self.begin_block(DocBlock::TableRow, 0, 0, 0);
                }
                self.pending_cell = Some(name == "th");
            }
            "a" => elem.link = attr(attrs, "href").and_then(allowed_link_url),
            "b" | "strong" => elem.inline_style = DOC_STYLE_STRONG,
            "i" | "em" | "cite" | "var" => elem.inline_style = DOC_STYLE_EMPHASIS,
            "u" | "ins" => elem.inline_style = DOC_STYLE_UNDERLINE,
            "s" | "strike" | "del" => elem.inline_style = DOC_STYLE_STRIKE,
            "code" | "kbd" | "samp" | "tt" => elem.inline_style = DOC_STYLE_CODE,
            _ => {}
        }
        elem
    }

    fn on_end(&mut self, name: &str) {
        if self.drop_depth > 0 {
            if let Some(pos) = self.drop_tag_stack.iter().rposition(|t| t == name) {
                self.drop_tag_stack.truncate(pos);
                self.drop_depth = self.drop_tag_stack.len();
            }
            return;
        }
        let Some(pos) = self.stack.iter().rposition(|e| e.tag == name) else {
            return;
        };
        let popped = self.stack.split_off(pos);
        for elem in popped.into_iter().rev() {
            match elem.tag.as_str() {
                "pre" => {
                    self.pre_depth = self.pre_depth.saturating_sub(1);
                    self.block_no = 0;
                }
                "table" => {
                    self.table_depth = self.table_depth.saturating_sub(1);
                    if self.table_depth == 0 {
                        self.block_no = 0;
                    }
                }
                "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "center"
                | "address" | "figure" | "figcaption" | "blockquote" | "h1" | "h2" | "h3"
                | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "tr" | "dt" | "dd"
                    if self.table_depth == 0 || elem.tag == "tr" =>
                {
                    self.block_no = 0;
                }
                _ => {}
            }
        }
    }

    fn on_text(&mut self, raw: &str) {
        if self.drop_depth > 0 {
            return;
        }
        let text = if self.pre_depth > 0 {
            clean_doc_text(raw)
        } else {
            collapse_whitespace(&clean_doc_text(raw))
        };
        if text.is_empty() || (text == " " && self.block_no == 0) {
            return;
        }
        if self.block_no == 0 {
            self.start_implicit_block();
        }
        let mut style = self.block_style | self.current_inline_style();
        if self.pending_break {
            style |= DOC_STYLE_LINE_BREAK;
            self.pending_break = false;
        }
        if let Some(is_header) = self.pending_cell.take() {
            style |= if is_header {
                DOC_STYLE_HEADER_CELL
            } else {
                DOC_STYLE_CELL
            };
        }
        let link = self.current_link();
        if link.is_some() {
            style |= DOC_STYLE_LINK;
        }
        self.builder.push_run(DocRun {
            block: self.block_kind,
            level: self.block_level,
            block_no: self.block_no,
            style,
            number: self.block_number,
            text,
            target: link.unwrap_or_default(),
        });
    }

    fn handle_img(&mut self, attrs: &[(String, String)]) {
        let src = attr(attrs, "src").unwrap_or("").trim();
        let alt = clean_doc_text(attr(attrs, "alt").unwrap_or("").trim());
        let cid = src
            .as_bytes()
            .get(..4)
            .filter(|b| b.eq_ignore_ascii_case(b"cid:"))
            .map(|_| &src[4..]);
        if let Some(cid) = cid
            && let Some(image_ref) = self.images.get(cid)
            && !image_ref
                .as_bytes()
                .get(..8)
                .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
            && allowed_image_ref(image_ref, self.is_box)
            && self.builder.claim_image_slot()
        {
            if self.block_no == 0 {
                self.begin_block(DocBlock::Image, 0, 0, 0);
            }
            self.builder.push_run(DocRun {
                block: self.block_kind,
                level: self.block_level,
                block_no: self.block_no,
                style: DOC_STYLE_IMAGE,
                number: 0,
                text: alt,
                target: image_ref.clone(),
            });
            return;
        }
        // Remote or unresolved image: never loaded; show alt text in brackets.
        let placeholder = if alt.is_empty() {
            "[image]".to_owned()
        } else {
            format!("[image: {alt}]")
        };
        if self.block_no == 0 {
            self.start_implicit_block();
        }
        self.builder.push_run(DocRun {
            block: self.block_kind,
            level: self.block_level,
            block_no: self.block_no,
            style: self.block_style | self.current_inline_style(),
            number: self.block_number,
            text: placeholder,
            target: String::new(),
        });
    }

    fn apply_implicit_closes(&mut self, next_tag: &str) {
        if matches!(
            next_tag,
            "p" | "div"
                | "blockquote"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "ul"
                | "ol"
                | "pre"
                | "table"
                | "hr"
        ) && self.stack.last().is_some_and(|e| e.tag == "p")
        {
            self.stack.pop();
            self.block_no = 0;
        }
        if next_tag == "li" && self.stack.last().is_some_and(|e| e.tag == "li") {
            self.stack.pop();
            self.block_no = 0;
        }
        if matches!(next_tag, "td" | "th")
            && self
                .stack
                .last()
                .is_some_and(|e| e.tag == "td" || e.tag == "th")
        {
            self.stack.pop();
        }
        if next_tag == "tr" {
            while self
                .stack
                .last()
                .is_some_and(|e| matches!(e.tag.as_str(), "td" | "th" | "tr"))
            {
                self.stack.pop();
            }
            self.block_no = 0;
        }
    }

    fn begin_block(&mut self, kind: DocBlock, level: u16, number: u32, style: u32) {
        self.block_kind = kind;
        self.block_no = self.builder.next_block_no();
        self.block_level = level;
        self.block_number = number;
        self.block_style = style;
        self.pending_break = false;
    }

    fn start_implicit_block(&mut self) {
        let q = self.quote_depth();
        if q > 0 {
            self.begin_block(DocBlock::Quote, q.min(max_doc_depth()), 0, 0);
        } else {
            self.begin_block(DocBlock::Paragraph, 0, 0, 0);
        }
    }

    fn quote_depth(&self) -> u16 {
        u16::try_from(self.stack.iter().filter(|e| e.tag == "blockquote").count())
            .unwrap_or(u16::MAX)
    }

    fn list_depth(&self) -> u16 {
        u16::try_from(
            self.stack
                .iter()
                .filter(|e| e.tag == "ul" || e.tag == "ol")
                .count(),
        )
        .unwrap_or(u16::MAX)
    }

    fn next_list_number(&mut self) -> (u32, u32) {
        for elem in self.stack.iter_mut().rev() {
            if elem.tag == "ol" {
                let n = elem.ordered_next.unwrap_or(1);
                elem.ordered_next = Some(n.saturating_add(1));
                return (DOC_STYLE_ORDERED, n);
            }
            if elem.tag == "ul" {
                return (0, 0);
            }
        }
        (0, 0)
    }

    fn current_inline_style(&self) -> u32 {
        self.stack
            .iter()
            .fold(0u32, |acc, elem| acc | elem.inline_style)
    }

    fn current_link(&self) -> Option<String> {
        self.stack.iter().rev().find_map(|e| e.link.clone())
    }
}

fn max_doc_depth() -> u16 {
    u16::try_from(DOC_DEPTH).unwrap_or(16)
}

fn collapse_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_ws = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}
