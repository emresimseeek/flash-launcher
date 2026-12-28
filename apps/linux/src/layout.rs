//! Maps result blocks into display lines (section headers, rows, cold-start hint),
//! matching `apps/mac/Flash/Sources/FlashKit/Launcher/HomeLayout.swift`.

use flash_core::{BlockSections, HomeSections};

/// One visual line in the launcher results list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayLine {
    /// A non-selectable section header (`Pinned`, `Recent`, `Suggested`, `Commands`, ...).
    Header(String),
    /// Row index inside the held `ResultBlock`.
    Row(usize),
    /// Quiet cold-start hint (`Pin anything with Super+K`); never selected.
    Hint(String),
}

pub const COLD_START_HINT: &str = "Pin anything with Super+K";
pub const HEADER_QUERY_LIMIT: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListLayout {
    pub lines: Vec<DisplayLine>,
    pub home_sections: Option<HomeSections>,
}

impl ListLayout {
    pub fn empty() -> Self {
        Self {
            lines: Vec::new(),
            home_sections: None,
        }
    }

    /// Empty-window layout built from `HomeSections`.
    pub fn from_home(row_count: usize, sections: HomeSections) -> Self {
        let mut lines = Vec::new();
        let mut next = 0usize;

        push_section_rows(sections.notices, &mut next, &mut lines, row_count);
        push_section_rows(sections.flash_rows, &mut next, &mut lines, row_count);
        if sections.upcoming > 0 && next < row_count {
            lines.push(DisplayLine::Header("Up Next".to_owned()));
            push_section_rows(sections.upcoming, &mut next, &mut lines, row_count);
        }
        if sections.pinned > 0 && next < row_count {
            lines.push(DisplayLine::Header("Pinned".to_owned()));
            push_section_rows(sections.pinned, &mut next, &mut lines, row_count);
        }
        if sections.recent > 0 && next < row_count {
            lines.push(DisplayLine::Header("Recent".to_owned()));
            push_section_rows(sections.recent, &mut next, &mut lines, row_count);
        }
        if sections.suggested > 0 && next < row_count {
            lines.push(DisplayLine::Header("Suggested".to_owned()));
            push_section_rows(sections.suggested, &mut next, &mut lines, row_count);
        }
        if sections.pinned == 0
            && sections.recent == 0
            && sections.suggested == 0
            && sections.flash_rows > 0
        {
            lines.push(DisplayLine::Hint(COLD_START_HINT.to_owned()));
        }
        if sections.commands > 0 && next < row_count {
            lines.push(DisplayLine::Header("Commands".to_owned()));
            push_section_rows(sections.commands, &mut next, &mut lines, row_count);
        }
        // Any remaining rows beyond reported sections stay visible.
        for i in next..row_count {
            lines.push(DisplayLine::Row(i));
        }

        Self {
            lines,
            home_sections: Some(sections),
        }
    }

    /// Root search block split into `Results`, `Files`, and `Use “<query>” with…`.
    pub fn from_search(row_count: usize, sections: BlockSections, query: &str) -> Self {
        let mut lines = Vec::new();
        let mut next = 0usize;
        let parts = [
            (sections.results as usize, "Results".to_owned()),
            (sections.files as usize, "Files".to_owned()),
            (sections.fallbacks as usize, fallback_header(query)),
        ];
        for (count, title) in parts {
            if count > 0 && next < row_count {
                lines.push(DisplayLine::Header(title));
                let end = next.saturating_add(count).min(row_count);
                for i in next..end {
                    lines.push(DisplayLine::Row(i));
                }
                next = end;
            }
        }
        if lines.is_empty() && row_count > 0 {
            lines.push(DisplayLine::Header("Results".to_owned()));
            for i in 0..row_count {
                lines.push(DisplayLine::Row(i));
            }
        }
        Self {
            lines,
            home_sections: None,
        }
    }

    /// Single-header scope list (`Clipboard History`, `Files`, ...).
    pub fn from_scope(row_count: usize, header: &str) -> Self {
        let mut lines = Vec::new();
        if row_count > 0 {
            lines.push(DisplayLine::Header(header.to_owned()));
            for i in 0..row_count {
                lines.push(DisplayLine::Row(i));
            }
        }
        Self {
            lines,
            home_sections: None,
        }
    }

    /// Clipboard scope list with optional leading `Pinned` section.
    pub fn from_clipboard(row_count: usize, pinned: u32) -> Self {
        if row_count == 0 {
            return Self::empty();
        }
        let pinned = (pinned as usize).min(row_count);
        let mut lines = Vec::new();
        if pinned > 0 {
            lines.push(DisplayLine::Header("Pinned".to_owned()));
            for i in 0..pinned {
                lines.push(DisplayLine::Row(i));
            }
        }
        if pinned < row_count {
            lines.push(DisplayLine::Header("Clipboard History".to_owned()));
            for i in pinned..row_count {
                lines.push(DisplayLine::Row(i));
            }
        }
        Self {
            lines,
            home_sections: None,
        }
    }

    pub fn row_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| matches!(line, DisplayLine::Row(_)))
            .count()
    }
}

fn push_section_rows(count: u32, next: &mut usize, lines: &mut Vec<DisplayLine>, row_count: usize) {
    let end = next.saturating_add(count as usize).min(row_count);
    for i in *next..end {
        lines.push(DisplayLine::Row(i));
    }
    *next = end.max(*next);
}

/// Formats `Use “<query>” with…`, cutting after 40 Unicode scalar values.
pub fn fallback_header(query: &str) -> String {
    let trimmed_start = query.trim_start_matches([' ', '\t']);
    let mut kept = Vec::with_capacity(HEADER_QUERY_LIMIT);
    let mut overflow = false;
    for ch in trimmed_start.chars() {
        if kept.len() == HEADER_QUERY_LIMIT {
            overflow = true;
            break;
        }
        kept.push(ch);
    }
    let cut: String = if overflow {
        let mut s: String = kept.into_iter().collect();
        s.push('\u{2026}');
        s
    } else {
        while matches!(kept.last(), Some(' ' | '\t')) {
            kept.pop();
        }
        kept.into_iter().collect()
    };
    format!("Use \u{201C}{cut}\u{201D} with\u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_header_truncates_at_40_chars() {
        let long = "a".repeat(50);
        let expected = format!(
            "Use \u{201C}{}\u{2026}\u{201D} with\u{2026}",
            "a".repeat(40)
        );
        assert_eq!(fallback_header(&long), expected);
        assert_eq!(
            fallback_header("  hello  "),
            "Use \u{201C}hello\u{201D} with\u{2026}"
        );
    }

    #[test]
    fn cold_start_home_shows_hint_between_flash_rows_and_commands() {
        let sections = HomeSections {
            flash_rows: 1,
            commands: 2,
            ..Default::default()
        };
        let layout = ListLayout::from_home(3, sections);
        assert_eq!(
            layout.lines,
            vec![
                DisplayLine::Row(0),
                DisplayLine::Hint(COLD_START_HINT.to_owned()),
                DisplayLine::Header("Commands".to_owned()),
                DisplayLine::Row(1),
                DisplayLine::Row(2),
            ]
        );
    }
}
