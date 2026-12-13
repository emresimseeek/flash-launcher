//! The crate's shared test support: block reading, event sinks, waits, core starters, records and
//! test doubles. Test files hold cases; what more than one of them needs lives here.

pub(crate) mod block;
pub(crate) mod events;
pub(crate) mod fakes;
pub(crate) mod fallbacks;
pub(crate) mod http;
pub(crate) mod load_hold;
pub(crate) mod query;
pub(crate) mod records;
pub(crate) mod row_actions;
pub(crate) mod start;
pub(crate) mod wait;

use block::{Block, Row};

use crate::search::TIER_STRIDE;

impl Row {
    /// The ranking tier the score carries.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a record score is a non-negative tier * 65536 + a u16 score"
    )]
    pub(crate) fn tier(&self) -> u32 {
        (self.score / TIER_STRIDE).floor() as u32
    }
}

impl Block {
    /// The rows' titles, in order.
    pub(crate) fn titles(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.title.clone()).collect()
    }
}

#[cfg(test)]
mod block_reader_tests {
    use crate::abi::{PluginId, RecordKind};
    use crate::test_support::block::read_block;
    use crate::test_support::events::Got;
    use crate::test_support::query::req;
    use crate::test_support::start::apps_core;
    use crate::test_support::wait::wait_for;

    #[test]
    fn block_reader_decodes_header_and_numbers() {
        let (core, rx, _clock, _dir) = apps_core("reader-header");
        let n = core.search(&req("saf")).unwrap();
        let Got::Results {
            query_no,
            block_no,
            rows,
            ..
        } = wait_for(
            &rx,
            |g| matches!(g, Got::Results { query_no, .. } if *query_no == n),
        )
        else {
            unreachable!()
        };
        assert_eq!(query_no, n);
        assert!(block_no > 0);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn block_reader_decodes_row_fields_and_matches() {
        let (core, rx, _clock, _dir) = apps_core("reader-fields");
        let n = core.search(&req("saf")).unwrap();
        let Got::Results { rows, .. } = wait_for(
            &rx,
            |g| matches!(g, Got::Results { query_no, .. } if *query_no == n),
        ) else {
            unreachable!()
        };
        let row = &rows[0];
        assert_eq!(row.plugin, PluginId::APPS);
        assert_eq!(row.kind, RecordKind::App as u16);
        assert_eq!(row.title, "Safari");
        assert_eq!(row.subtitle, "");
        assert_eq!(row.icon_key, "");
        assert_eq!(row.matches, vec![(0, 3)]);
        assert_eq!(row.accessory, "");
        assert!(row.score > 0.0);
    }

    #[test]
    fn block_reader_decodes_dummy_block_directly() {
        let (core, _rx, _clock, _dir) = apps_core("reader-dummy");
        let raw = core.test_dummy_block().unwrap();
        let block = read_block(&raw);
        assert_eq!(block.query_no, 42);
        assert_eq!(block.block_no, 0);
        assert_eq!(block.rows.len(), 3);
        assert_eq!(block.titles(), vec!["Safari", "Slack", "Şeker notları.txt"]);
    }
}
