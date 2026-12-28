//! Pure model logic for the floating Notes & Tasks window: filtering, task ordering,
//! Markdown preview block parsing, inline Pango markup rendering, and word/char counts.

use flash_core::notes::{FlashNote, FlashTask, TaskPriority};

/// Active tab inside the floating Notes & Tasks window (`NotesWindowTab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotesTab {
    #[default]
    Notes,
    Tasks,
}

impl NotesTab {
    pub const ALL: &[Self] = &[Self::Notes, Self::Tasks];

    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tasks" | "task" | "todo" => Self::Tasks,
            _ => Self::Notes,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Notes => "Notes",
            Self::Tasks => "Tasks",
        }
    }
}

/// Filter tabs for local Flash Tasks (`FlashTaskFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskFilter {
    Today,
    Upcoming,
    #[default]
    All,
    Completed,
}

impl TaskFilter {
    pub const ALL: &[Self] = &[Self::Today, Self::Upcoming, Self::All, Self::Completed];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Upcoming => "Upcoming",
            Self::All => "All",
            Self::Completed => "Completed",
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        let next = (idx + delta).rem_euclid(len) as usize;
        Self::ALL[next]
    }
}

/// Edit vs rendered preview mode for the Markdown note editor (`NoteEditorMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorMode {
    #[default]
    Edit,
    Preview,
}

/// Parsed Markdown block for native GTK preview rendering (`MarkdownPreviewBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewBlock {
    Heading1(String),
    Heading2(String),
    Heading3(String),
    Bullet(String),
    Quote(String),
    Code { language: String, text: String },
    Paragraph(String),
}

/// Parses a Markdown document into block elements matching `NotesWindowModel.parseMarkdownBlocks`.
pub fn parse_markdown_blocks(source: &str) -> Vec<PreviewBlock> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();

    for raw in source.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();
        if let Some(after_fence) = trimmed.strip_prefix("```") {
            if in_code {
                blocks.push(PreviewBlock::Code {
                    language: std::mem::take(&mut code_lang),
                    text: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code = false;
            } else {
                in_code = true;
                code_lang = after_fence.trim().to_owned();
            }
            continue;
        }
        if in_code {
            code_lines.push(line);
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(PreviewBlock::Heading3(rest.to_owned()));
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(PreviewBlock::Heading2(rest.to_owned()));
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(PreviewBlock::Heading1(rest.to_owned()));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(PreviewBlock::Bullet(rest.to_owned()));
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(PreviewBlock::Quote(rest.to_owned()));
        } else {
            blocks.push(PreviewBlock::Paragraph(line.to_owned()));
        }
    }

    if in_code {
        blocks.push(PreviewBlock::Code {
            language: code_lang,
            text: code_lines.join("\n"),
        });
    }
    blocks
}

/// Converts inline Markdown (`**bold**`, `*italic*`, `` `code` ``) into escaped Pango markup.
pub fn inline_pango_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`'
            && let Some(rel_end) = text[i + 1..].find('`')
            && rel_end > 0
        {
            let inner = &text[i + 1..i + 1 + rel_end];
            out.push_str("<tt>");
            push_escaped(&mut out, inner);
            out.push_str("</tt>");
            i += rel_end + 2;
            continue;
        }
        if text[i..].starts_with("**")
            && let Some(rel_end) = text[i + 2..].find("**")
            && rel_end > 0
        {
            let inner = &text[i + 2..i + 2 + rel_end];
            out.push_str("<b>");
            push_escaped(&mut out, inner);
            out.push_str("</b>");
            i += rel_end + 4;
            continue;
        }
        if bytes[i] == b'*'
            && let Some(rel_end) = text[i + 1..].find('*')
            && rel_end > 0
        {
            let inner = &text[i + 1..i + 1 + rel_end];
            out.push_str("<i>");
            push_escaped(&mut out, inner);
            out.push_str("</i>");
            i += rel_end + 2;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        push_escaped_char(&mut out, ch);
        i += ch.len_utf8();
    }
    out
}

fn push_escaped(out: &mut String, s: &str) {
    for ch in s.chars() {
        push_escaped_char(out, ch);
    }
}

fn push_escaped_char(out: &mut String, ch: char) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        other => out.push(other),
    }
}

/// Filters notes case-insensitively across title and body.
pub fn filter_notes<'a>(notes: &'a [FlashNote], query: &str) -> Vec<&'a FlashNote> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return notes.iter().collect();
    }
    notes
        .iter()
        .filter(|n| {
            n.title.to_ascii_lowercase().contains(&needle)
                || n.body.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

/// First non-empty trimmed line of a note body for the sidebar preview row.
pub fn first_body_line(body: &str) -> Option<&str> {
    body.lines().map(str::trim).find(|line| !line.is_empty())
}

/// Word count matching `NotesWindowModel.draftWordCount`.
pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// Character count matching `NotesWindowModel.draftCharCount`.
pub fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// Orders and filters tasks matching `NotesWindowModel.filteredTasks` and `orderedForAll`.
pub fn filter_tasks<'a>(
    tasks: &'a [FlashTask],
    filter: TaskFilter,
    today: &str,
    move_checked_down: bool,
) -> Vec<&'a FlashTask> {
    match filter {
        TaskFilter::Today => tasks
            .iter()
            .filter(|t| !t.completed && !t.due_date.is_empty() && t.due_date.as_str() <= today)
            .collect(),
        TaskFilter::Upcoming => tasks
            .iter()
            .filter(|t| !t.completed && !t.due_date.is_empty() && t.due_date.as_str() > today)
            .collect(),
        TaskFilter::All => {
            let mut out: Vec<&FlashTask> = tasks.iter().filter(|t| !t.completed).collect();
            if move_checked_down {
                out.extend(tasks.iter().filter(|t| t.completed));
            }
            out
        }
        TaskFilter::Completed => tasks.iter().filter(|t| t.completed).collect(),
    }
}

/// Badge count matching `NotesWindowModel.taskCount(for:)`.
pub fn task_count(tasks: &[FlashTask], filter: TaskFilter, today: &str) -> usize {
    match filter {
        TaskFilter::Today => tasks
            .iter()
            .filter(|t| !t.completed && !t.due_date.is_empty() && t.due_date.as_str() <= today)
            .count(),
        TaskFilter::Upcoming => tasks
            .iter()
            .filter(|t| !t.completed && !t.due_date.is_empty() && t.due_date.as_str() > today)
            .count(),
        TaskFilter::All => tasks.iter().filter(|t| !t.completed).count(),
        TaskFilter::Completed => tasks.iter().filter(|t| t.completed).count(),
    }
}

/// Suggested `.md` filename for exporting a note.
pub fn suggested_export_filename(title: &str) -> String {
    let trimmed = title.trim();
    let base = if trimmed.is_empty() { "note" } else { trimmed };
    let sanitized: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = sanitized.trim().trim_matches('-');
    if clean.is_empty() {
        "note.md".to_owned()
    } else {
        format!("{clean}.md")
    }
}

/// Short priority badge label for task rows.
pub const fn priority_label(p: TaskPriority) -> &'static str {
    p.label()
}

/// Returns today and tomorrow as `YYYY-MM-DD` strings in local time via `jiff`-free core helper.
pub fn today_and_tomorrow_iso() -> (String, String) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let today = flash_core::notes::civil_date_from_unix_ms(now_ms);
    let tomorrow = flash_core::notes::civil_date_from_unix_ms(now_ms + 86_400_000);
    (
        format!("{:04}-{:02}-{:02}", today.year, today.month, today.day),
        format!(
            "{:04}-{:02}-{:02}",
            tomorrow.year, tomorrow.month, tomorrow.day
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_note(id: &str, title: &str, body: &str, pinned: bool) -> FlashNote {
        FlashNote {
            id: id.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            pinned,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn mk_task(id: &str, title: &str, due: &str, completed: bool) -> FlashTask {
        FlashTask {
            id: id.to_owned(),
            title: title.to_owned(),
            notes: String::new(),
            priority: TaskPriority::None,
            due_date: due.to_owned(),
            completed,
            completed_at: 0,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn parses_markdown_blocks_and_escapes_inline_markup() {
        let src = "# Title\n## Sub\n### H3\n- item *em*\n> quote **bold**\n```rs\nlet x = a < b;\n```\nplain `code` & <tag>";
        let blocks = parse_markdown_blocks(src);
        assert_eq!(blocks.len(), 7);
        assert_eq!(blocks[0], PreviewBlock::Heading1("Title".to_owned()));
        assert_eq!(blocks[1], PreviewBlock::Heading2("Sub".to_owned()));
        assert_eq!(blocks[2], PreviewBlock::Heading3("H3".to_owned()));
        assert_eq!(blocks[3], PreviewBlock::Bullet("item *em*".to_owned()));
        assert_eq!(blocks[4], PreviewBlock::Quote("quote **bold**".to_owned()));
        assert_eq!(
            blocks[5],
            PreviewBlock::Code {
                language: "rs".to_owned(),
                text: "let x = a < b;".to_owned()
            }
        );
        assert_eq!(
            inline_pango_markup("plain `code` & <tag> **b** *i*"),
            "plain <tt>code</tt> &amp; &lt;tag&gt; <b>b</b> <i>i</i>"
        );
    }

    #[test]
    fn filters_notes_and_orders_checked_tasks_down() {
        let notes = vec![
            mk_note("1", "Weekly Plan", "Review roadmap", true),
            mk_note("2", "Grocery List", "Milk and eggs", false),
        ];
        assert_eq!(filter_notes(&notes, "road").len(), 1);
        assert_eq!(filter_notes(&notes, "GROC")[0].id, "2");
        assert_eq!(filter_notes(&notes, "").len(), 2);

        let tasks = vec![
            mk_task("1", "Overdue", "2026-12-27", false),
            mk_task("2", "Done", "2026-12-28", true),
            mk_task("3", "Future", "2026-12-30", false),
        ];
        let today = "2026-12-28";
        assert_eq!(task_count(&tasks, TaskFilter::Today, today), 1);
        assert_eq!(task_count(&tasks, TaskFilter::Upcoming, today), 1);
        assert_eq!(task_count(&tasks, TaskFilter::All, today), 2);
        assert_eq!(task_count(&tasks, TaskFilter::Completed, today), 1);

        let open_only = filter_tasks(&tasks, TaskFilter::All, today, false);
        assert_eq!(open_only.len(), 2);
        let with_done = filter_tasks(&tasks, TaskFilter::All, today, true);
        assert_eq!(
            with_done.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "3", "2"]
        );
    }
}
