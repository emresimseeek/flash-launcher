//! Recent root search queries kept in RAM for query recall.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::sync::lock;

/// Most recent root queries kept for recall: enough to step back through a session without
/// unbounded growth.
pub const MAX_QUERY_HISTORY: usize = 20;

/// Longest trimmed root query kept in UTF-8 bytes: a pasted paragraph is not a search to recall.
pub const MAX_RECALLED_QUERY_BYTES: usize = 256;

/// Thread-safe, RAM-only ring of the most recent root searches that ended in an activation.
#[derive(Debug, Default)]
pub(crate) struct QueryHistory {
    entries: Mutex<VecDeque<String>>,
}

impl QueryHistory {
    /// Records `raw_query` (trimmed at both ends) at the front, deduplicating any earlier copy and
    /// dropping entries past [`MAX_QUERY_HISTORY`]. Empty queries and queries longer than
    /// [`MAX_RECALLED_QUERY_BYTES`] are skipped.
    pub(crate) fn record(&self, raw_query: &str) {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_RECALLED_QUERY_BYTES {
            return;
        }
        let mut entries = lock(&self.entries);
        if let Some(pos) = entries.iter().position(|existing| existing == trimmed) {
            entries.remove(pos);
        }
        entries.push_front(trimmed.to_owned());
        entries.truncate(MAX_QUERY_HISTORY);
    }

    /// Returns the stored queries, newest first.
    pub(crate) fn list(&self) -> Vec<String> {
        lock(&self.entries).iter().cloned().collect()
    }

    /// Empties the stored queries.
    pub(crate) fn clear(&self) {
        lock(&self.entries).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_QUERY_HISTORY, MAX_RECALLED_QUERY_BYTES, QueryHistory};

    #[test]
    fn keeps_twenty_unique_entries_newest_first() {
        let history = QueryHistory::default();
        for i in 1..=25 {
            history.record(&format!("query-{i}"));
        }
        let list = history.list();
        assert_eq!(list.len(), MAX_QUERY_HISTORY);
        assert_eq!(list[0], "query-25");
        assert_eq!(list[19], "query-6");

        history.record("  query-10  ");
        let list = history.list();
        assert_eq!(list.len(), MAX_QUERY_HISTORY);
        assert_eq!(list[0], "query-10");
        assert_eq!(list.iter().filter(|s| s.as_str() == "query-10").count(), 1);
    }

    #[test]
    fn skips_empty_and_overlong_queries() {
        let history = QueryHistory::default();
        history.record("");
        history.record("   \t\n  ");
        history.record(&"a".repeat(MAX_RECALLED_QUERY_BYTES + 1));
        assert_eq!(history.list(), Vec::<String>::new());

        let exact = "b".repeat(MAX_RECALLED_QUERY_BYTES);
        history.record(&exact);
        assert_eq!(history.list(), vec![exact]);
    }

    #[test]
    fn clear_empties_entries() {
        let history = QueryHistory::default();
        history.record("safari");
        history.clear();
        assert_eq!(history.list(), Vec::<String>::new());
    }
}
