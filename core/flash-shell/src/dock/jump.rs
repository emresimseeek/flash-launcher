//! Jump list entries as the dock menu shows them: which app id a dock item reads them by, the
//! frequent and recent lists merged without repeats and cut to a few each, and a small cache so a
//! menu opens at once while a fresh read runs in the background. Pure; the reading itself is
//! Windows glue (`crate::jumplist`). Entry names and targets stay inside the helper.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Which list an entry came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Opened often.
    Frequent,
    /// Opened lately.
    Recent,
}

/// One entry the menu can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What the menu row says.
    pub label: String,
    /// What opening it starts (a path or a shell parsing name).
    pub target: String,
    /// Its list.
    pub group: Group,
}

/// Rows per list in the menu.
pub const PER_GROUP: usize = 5;
/// The longest row text, in characters, before it ends in an ellipsis.
pub const MAX_LABEL: usize = 48;
/// How long a read stays fresh.
pub const FRESH: Duration = Duration::from_secs(20);
/// How many apps the cache remembers.
pub const CAPACITY: usize = 32;

/// The explicit app id (AUMID) a dock item's jump lists are kept under: a packaged or registered
/// app id from its `shell:AppsFolder\` target, else the id one of its windows carries. Desktop
/// apps without an explicit id have none (the shell keeps theirs under an id it derives itself).
#[must_use]
pub fn app_id<'a>(
    target: &str,
    window_ids: impl IntoIterator<Item = Option<&'a str>>,
) -> Option<String> {
    let usable = |id: &str| {
        let id = id.trim();
        (!id.is_empty() && !id.starts_with('{') && !id.contains(['\\', '/'])).then(|| id.to_owned())
    };
    let prefix = "shell:appsfolder\\";
    if target.len() > prefix.len()
        && target.is_char_boundary(prefix.len())
        && target[..prefix.len()].eq_ignore_ascii_case(prefix)
        && let Some(id) = usable(&target[prefix.len()..])
    {
        return Some(id);
    }
    window_ids.into_iter().flatten().find_map(usable)
}

/// A row text: trimmed, one line, cut to [`MAX_LABEL`] characters.
#[must_use]
pub fn label(text: &str) -> String {
    let one: String = text
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if one.chars().count() <= MAX_LABEL {
        return one;
    }
    let mut cut: String = one.chars().take(MAX_LABEL - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('\u{2026}');
    cut
}

/// The menu's entries from raw `(name, target)` reads: frequent first, then recent ones not
/// already listed, at most `per_group` each; entries without a name or target are dropped.
#[must_use]
pub fn merge(
    frequent: &[(String, String)],
    recent: &[(String, String)],
    per_group: usize,
) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (group, list) in [(Group::Frequent, frequent), (Group::Recent, recent)] {
        let mut taken = 0;
        for (name, target) in list {
            if taken == per_group {
                break;
            }
            let (name, target) = (name.trim(), target.trim());
            if name.is_empty() || target.is_empty() {
                continue;
            }
            if out.iter().any(|e| e.target.eq_ignore_ascii_case(target)) {
                continue;
            }
            out.push(Entry {
                label: label(name),
                target: target.to_owned(),
                group,
            });
            taken += 1;
        }
    }
    out
}

/// Recent reads per app id.
#[derive(Debug, Default)]
pub struct Cache {
    reads: HashMap<String, (Instant, Vec<Entry>)>,
    asked: HashMap<String, Instant>,
}

impl Cache {
    /// The last read for `app`, fresh or not.
    #[must_use]
    pub fn get(&self, app: &str) -> Option<&[Entry]> {
        self.reads.get(app).map(|(_, e)| e.as_slice())
    }

    /// Whether `app` needs a read at `now`: never read, or stale and not asked for lately.
    #[must_use]
    pub fn wants(&self, app: &str, now: Instant) -> bool {
        let stale = self
            .reads
            .get(app)
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= FRESH);
        let pending = self
            .asked
            .get(app)
            .is_some_and(|at| now.saturating_duration_since(*at) < FRESH);
        stale && !pending
    }

    /// Notes that a read of `app` was asked for at `now`.
    pub fn asked(&mut self, app: &str, now: Instant) {
        self.asked.insert(app.to_owned(), now);
    }

    /// Keeps a read; the oldest app is forgotten past [`CAPACITY`].
    pub fn put(&mut self, app: &str, entries: Vec<Entry>, now: Instant) {
        self.asked.remove(app);
        self.reads.insert(app.to_owned(), (now, entries));
        while self.reads.len() > CAPACITY {
            let oldest = self
                .reads
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.reads.remove(&k);
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(n: &str, t: &str) -> (String, String) {
        (n.to_owned(), t.to_owned())
    }

    #[test]
    fn app_ids_from_targets_and_windows() {
        assert_eq!(
            app_id(
                "shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
                []
            ),
            Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".to_owned())
        );
        assert_eq!(
            app_id("SHELL:APPSFOLDER\\Chrome", []),
            Some("Chrome".to_owned())
        );
        // A derived id (known folder + path) is not an explicit id.
        assert_eq!(
            app_id(
                "shell:AppsFolder\\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe",
                [None]
            ),
            None
        );
        assert_eq!(
            app_id(
                "C:\\Apps\\code.exe",
                [None, Some(" "), Some("Microsoft.VisualStudioCode")]
            ),
            Some("Microsoft.VisualStudioCode".to_owned())
        );
        assert_eq!(app_id("C:\\Apps\\tool.exe", [None]), None);
    }

    // A fixture shaped like a real read: a frequent list, a recent list overlapping it, blanks.
    #[test]
    fn merge_fixture() {
        let frequent = vec![
            pair("Report.docx", "C:\\Docs\\Report.docx"),
            pair("Budget.xlsx", "C:\\Docs\\Budget.xlsx"),
            pair("", "C:\\Docs\\Nameless.txt"),
        ];
        let recent = vec![
            pair("report.docx", "c:\\docs\\REPORT.docx"),
            pair("Notes.txt", "C:\\Docs\\Notes.txt"),
            pair("Plan.md", " "),
            pair("Draft.md", "C:\\Docs\\Draft.md"),
        ];
        let m = merge(&frequent, &recent, 5);
        let got: Vec<(&str, Group)> = m.iter().map(|e| (e.label.as_str(), e.group)).collect();
        assert_eq!(
            got,
            vec![
                ("Report.docx", Group::Frequent),
                ("Budget.xlsx", Group::Frequent),
                ("Notes.txt", Group::Recent),
                ("Draft.md", Group::Recent),
            ]
        );
        assert_eq!(merge(&frequent, &recent, 1).len(), 2);
        assert_eq!(merge(&[], &[], 5), Vec::new());
    }

    #[test]
    fn labels_are_one_short_line() {
        assert_eq!(label("  a\tb\n "), "a b");
        let long = "x".repeat(80);
        let cut = label(&long);
        assert_eq!(cut.chars().count(), MAX_LABEL);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(label("ğüş"), "ğüş");
    }

    #[test]
    fn cache_freshness_and_capacity() {
        let t0 = Instant::now();
        let mut c = Cache::default();
        assert!(c.wants("a", t0));
        c.asked("a", t0);
        assert!(
            !c.wants("a", t0 + Duration::from_secs(1)),
            "a read is pending"
        );
        c.put("a", vec![], t0);
        assert_eq!(c.get("a"), Some(&[][..]));
        assert!(!c.wants("a", t0 + Duration::from_secs(5)));
        assert!(c.wants("a", t0 + FRESH));
        for i in 0..(CAPACITY + 3) {
            let at = t0 + Duration::from_millis(u64::try_from(i).unwrap_or(0) + 1);
            c.put(&format!("app{i}"), vec![], at);
        }
        assert_eq!(c.reads.len(), CAPACITY);
        assert!(c.get("a").is_none(), "the oldest went first");
    }
}
