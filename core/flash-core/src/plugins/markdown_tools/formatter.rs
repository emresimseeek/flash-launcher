//! Pure-Rust offline Markdown table aligner, GitHub-compatible TOC generator, and link extractor.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// Active formatting mode selected by query prefix or auto-detection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkdownMode {
    /// Align delimited rows into a GitHub Flavored Markdown table.
    Table,
    /// Generate a GitHub-compatible Table of Contents from Markdown headings.
    Toc,
    /// Extract Markdown and bare links, flagging duplicates and unsafe schemes.
    Links,
}

impl MarkdownMode {
    /// Short human-readable mode label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Toc => "TOC",
            Self::Links => "Links",
        }
    }
}

/// Output of running any Markdown formatter mode.
#[derive(Clone, Debug)]
pub struct FormattedMarkdown {
    /// Mode used.
    pub mode: MarkdownMode,
    /// Ready-to-paste Markdown output.
    pub markdown: String,
    /// Concise summary line.
    pub summary: String,
    /// Item count (rows for table, headings for TOC, links for link extractor).
    pub item_count: usize,
    /// Warning count (e.g. duplicate or unsafe links).
    pub warning_count: usize,
}

/// One extracted link with duplicate and safety flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedLink {
    /// Optional link label (empty for bare URLs).
    pub label: String,
    /// Raw URL or URI target.
    pub url: String,
    /// True when this URL appeared earlier in the document.
    pub is_duplicate: bool,
    /// True when the scheme is unsafe or invalid (e.g. `javascript:`, `data:`, `vbscript:`).
    pub is_unsafe: bool,
}

/// Parses an optional `table:`, `toc:`, or `links:` prefix and returns `(mode, body)`.
/// Also expands literal `\n` and `\t` sequences when typed on a single launcher line.
#[must_use]
pub fn parse_mode_and_body(raw: &str) -> (MarkdownMode, String) {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let (mode, rest) = if let Some(body) = strip_prefix_ci(trimmed, &lower, "table:") {
        (MarkdownMode::Table, body)
    } else if let Some(body) = strip_prefix_ci(trimmed, &lower, "toc:") {
        (MarkdownMode::Toc, body)
    } else if let Some(body) = strip_prefix_ci(trimmed, &lower, "links:") {
        (MarkdownMode::Links, body)
    } else {
        (MarkdownMode::Table, trimmed)
    };
    let expanded = if rest.contains('\n') {
        rest.replace("\r\n", "\n")
    } else {
        rest.replace("\\n", "\n").replace("\\t", "\t")
    };
    (mode, expanded.trim().to_owned())
}

fn strip_prefix_ci<'a>(orig: &'a str, lower: &str, prefix: &str) -> Option<&'a str> {
    if lower.starts_with(prefix) {
        Some(&orig[prefix.len()..])
    } else {
        None
    }
}

/// Formats delimited text (comma, tab, or pipe) into an aligned GitHub Flavored Markdown table
/// with right-aligned (`---:`) numeric columns.
#[must_use]
pub fn format_table(input: &str) -> FormattedMarkdown {
    let lines: Vec<&str> = input
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return FormattedMarkdown {
            mode: MarkdownMode::Table,
            markdown: String::new(),
            summary: "Markdown Table: empty input".to_owned(),
            item_count: 0,
            warning_count: 0,
        };
    }

    let delimiter = detect_delimiter(&lines);
    let mut rows: Vec<Vec<String>> = lines
        .iter()
        .filter(|line| !is_markdown_separator_row(line))
        .map(|line| split_row(line, delimiter))
        .filter(|r| !r.is_empty())
        .collect();

    if rows.is_empty() {
        return FormattedMarkdown {
            mode: MarkdownMode::Table,
            markdown: String::new(),
            summary: "Markdown Table: no data rows".to_owned(),
            item_count: 0,
            warning_count: 0,
        };
    }

    let col_count = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    for row in &mut rows {
        while row.len() < col_count {
            row.push(String::new());
        }
    }

    let mut widths = vec![3usize; col_count];
    for row in &rows {
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(cell.chars().count());
        }
    }

    let mut numeric_cols = vec![false; col_count];
    if rows.len() > 1 {
        for (c, is_num) in numeric_cols.iter_mut().enumerate() {
            let mut saw_value = false;
            let mut all_numeric = true;
            for row in rows.iter().skip(1) {
                let cell = row[c].trim();
                if cell.is_empty() {
                    continue;
                }
                saw_value = true;
                if !is_numeric_cell(cell) {
                    all_numeric = false;
                    break;
                }
            }
            *is_num = saw_value && all_numeric;
        }
    }

    let mut out = String::new();
    write_padded_row(&mut out, &rows[0], &widths, &numeric_cols);
    write_separator_row(&mut out, &widths, &numeric_cols);
    for row in rows.iter().skip(1) {
        write_padded_row(&mut out, row, &widths, &numeric_cols);
    }

    let data_rows = rows.len().saturating_sub(1);
    let right_aligned = numeric_cols.iter().filter(|&&b| b).count();
    FormattedMarkdown {
        mode: MarkdownMode::Table,
        markdown: out.trim_end().to_owned(),
        summary: format!(
            "Markdown Table: {col_count} cols, {data_rows} data rows ({right_aligned} numeric right-aligned)"
        ),
        item_count: rows.len(),
        warning_count: 0,
    }
}

fn detect_delimiter(lines: &[&str]) -> char {
    let tab_hits: usize = lines.iter().map(|l| l.matches('\t').count()).sum();
    let pipe_hits: usize = lines.iter().map(|l| l.matches('|').count()).sum();
    let comma_hits: usize = lines.iter().map(|l| l.matches(',').count()).sum();
    if pipe_hits > 0 && pipe_hits >= tab_hits && pipe_hits >= comma_hits {
        '|'
    } else if tab_hits > 0 && tab_hits >= comma_hits {
        '\t'
    } else {
        ','
    }
}

fn is_markdown_separator_row(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('|').trim();
    if trimmed.is_empty() || !trimmed.contains('-') {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c == '-' || c == ':' || c == '|' || c.is_whitespace())
}

fn split_row(line: &str, delimiter: char) -> Vec<String> {
    let body = if delimiter == '|' {
        line.trim().trim_matches('|')
    } else {
        line
    };
    body.split(delimiter)
        .map(|cell| cell.trim().replace('|', "\\|"))
        .collect()
}

fn is_numeric_cell(cell: &str) -> bool {
    let cleaned = cell
        .trim()
        .trim_start_matches(['$', '+', '-'])
        .trim_end_matches('%')
        .replace([',', '_'], "");
    !cleaned.is_empty() && cleaned.parse::<f64>().is_ok()
}

fn write_padded_row(out: &mut String, row: &[String], widths: &[usize], numeric_cols: &[bool]) {
    out.push('|');
    for (idx, cell) in row.iter().enumerate() {
        let pad = widths[idx].saturating_sub(cell.chars().count());
        out.push(' ');
        if numeric_cols[idx] {
            for _ in 0..pad {
                out.push(' ');
            }
            out.push_str(cell);
        } else {
            out.push_str(cell);
            for _ in 0..pad {
                out.push(' ');
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}

fn write_separator_row(out: &mut String, widths: &[usize], numeric_cols: &[bool]) {
    out.push('|');
    for (idx, &w) in widths.iter().enumerate() {
        out.push(' ');
        if numeric_cols[idx] {
            let dashes = w.saturating_sub(1).max(3);
            for _ in 0..dashes {
                out.push('-');
            }
            out.push(':');
        } else {
            for _ in 0..w.max(3) {
                out.push('-');
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}

/// Generates a GitHub-compatible Table of Contents, skipping fenced code blocks and suffixing
/// duplicate slugs with `-1`, `-2`, etc.
#[must_use]
pub fn generate_toc(input: &str) -> FormattedMarkdown {
    let mut out = String::new();
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let mut in_fence = false;
    let mut headings = Vec::new();

    for raw_line in input.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let title = trimmed[hashes..].trim().trim_end_matches('#').trim();
            if !title.is_empty() {
                headings.push((hashes, title.to_owned()));
            }
        }
    }

    let min_level = headings.iter().map(|(lvl, _)| *lvl).min().unwrap_or(1);
    for (level, title) in &headings {
        let base_slug = github_slug(title);
        let count = slug_counts.entry(base_slug.clone()).or_insert(0);
        let slug = if *count == 0 {
            base_slug
        } else {
            format!("{base_slug}-{count}")
        };
        *count += 1;

        let indent = level.saturating_sub(min_level) * 2;
        for _ in 0..indent {
            out.push(' ');
        }
        let _ = writeln!(out, "- [{title}](#{slug})");
    }

    FormattedMarkdown {
        mode: MarkdownMode::Toc,
        markdown: out.trim_end().to_owned(),
        summary: format!("Markdown TOC: {} headings", headings.len()),
        item_count: headings.len(),
        warning_count: 0,
    }
}

/// Converts a heading title into a GitHub-compatible anchor slug.
#[must_use]
pub fn github_slug(title: &str) -> String {
    let mut slug = String::with_capacity(title.len());
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
        } else if ch == ' ' || ch == '-' || ch == '_' {
            slug.push('-');
        }
    }
    slug
}

/// Extracts `[label](url)` Markdown links and bare `http://` / `https://` URLs, marking
/// duplicate URLs and unsafe schemes (`javascript:`, `data:`, `vbscript:`, `file:`).
#[must_use]
pub fn extract_links(input: &str) -> (Vec<ExtractedLink>, FormattedMarkdown) {
    let mut links = Vec::new();
    let mut seen = HashSet::new();
    let mut md_ranges = Vec::new();

    // 1. Extract Markdown `[label](url)` links.
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(close_bracket) = input[i + 1..].find(']').map(|p| i + 1 + p)
            && bytes.get(close_bracket + 1) == Some(&b'(')
            && let Some(close_paren) = input[close_bracket + 2..]
                .find(')')
                .map(|p| close_bracket + 2 + p)
        {
            let label = input[i + 1..close_bracket].trim().to_owned();
            let raw_target = input[close_bracket + 2..close_paren].trim();
            let url = raw_target
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['<', '>'])
                .to_owned();
            if !url.is_empty() {
                let is_duplicate = !seen.insert(url.clone());
                let is_unsafe = is_unsafe_scheme(&url);
                links.push(ExtractedLink {
                    label,
                    url,
                    is_duplicate,
                    is_unsafe,
                });
                md_ranges.push((i, close_paren + 1));
                i = close_paren + 1;
                continue;
            }
        }
        i += 1;
    }

    // 2. Extract bare `https://` and `http://` URLs outside Markdown link ranges.
    for prefix in ["https://", "http://"] {
        let mut offset = 0;
        while let Some(rel) = input[offset..].find(prefix) {
            let start = offset + rel;
            let end = start
                + input[start..]
                    .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\''))
                    .unwrap_or(input.len() - start);
            let inside_md = md_ranges.iter().any(|&(s, e)| start >= s && start < e);
            if !inside_md {
                let url = input[start..end]
                    .trim_end_matches(['.', ',', ';'])
                    .to_owned();
                if url.len() > prefix.len() {
                    let is_duplicate = !seen.insert(url.clone());
                    links.push(ExtractedLink {
                        label: String::new(),
                        url,
                        is_duplicate,
                        is_unsafe: false,
                    });
                }
            }
            offset = end.max(start + prefix.len());
        }
    }

    let dup_count = links.iter().filter(|l| l.is_duplicate).count();
    let unsafe_count = links.iter().filter(|l| l.is_unsafe).count();
    let mut out = String::new();
    for link in &links {
        let mut flags = Vec::new();
        if link.is_unsafe {
            flags.push("UNSAFE");
        }
        if link.is_duplicate {
            flags.push("DUPLICATE");
        }
        let tag = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join(", "))
        };
        if link.label.is_empty() {
            let _ = writeln!(out, "- <{}>{tag}", link.url);
        } else {
            let _ = writeln!(out, "- [{}]({}){tag}", link.label, link.url);
        }
    }

    let formatted = FormattedMarkdown {
        mode: MarkdownMode::Links,
        markdown: out.trim_end().to_owned(),
        summary: format!(
            "Markdown Links: {} found ({dup_count} duplicates, {unsafe_count} unsafe)",
            links.len(),
        ),
        item_count: links.len(),
        warning_count: dup_count + unsafe_count,
    };
    (links, formatted)
}

fn is_unsafe_scheme(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return true;
    }
    if let Some((scheme, _)) = lower.split_once(':') {
        return !matches!(scheme, "http" | "https" | "mailto");
    }
    false
}
