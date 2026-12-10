//! `Scope::MarkdownTools` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::formatter::{
    FormattedMarkdown, MarkdownMode, extract_links, format_table, generate_toc, parse_mode_and_body,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const RESULT_ID: &str = "md:result";
const LINE_PREFIX: &str = "md:line:";
const GUIDE_ID: &str = "md:guide";

const RESULT_ACTIONS: [RowAction; 2] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Formatted Markdown",
        "Copy Markdown",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Summary",
        "Copy Summary",
    ),
];

/// Built-in plugin exposing Pack-30 Offline Markdown Table, TOC & Link Formatter.
pub struct MarkdownToolsPlugin {
    enabled: bool,
    last_result: Arc<Mutex<Option<FormattedMarkdown>>>,
}

impl MarkdownToolsPlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_result: Arc::new(Mutex::new(None)),
        }
    }
}

impl Plugin for MarkdownToolsPlugin {
    fn id(&self) -> u16 {
        PluginId::MARKDOWN_TOOLS
    }

    fn name(&self) -> &'static str {
        "markdown_tools"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::MarkdownTools
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::MarkdownTools
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == RESULT_ID || stable_id.starts_with(LINE_PREFIX) {
            for action in &RESULT_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(MarkdownToolsView {
            last_result: Arc::clone(&self.last_result),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "markdown_tools",
            });
        }
        if stable_id == GUIDE_ID {
            return Ok(Action::CopyText(
                "Modes: table: a,b\\n1,2 | toc: # Title\\n## Sub | links: [Docs](https://example.com)"
                    .to_owned(),
            ));
        }
        let result = lock(&self.last_result).clone().ok_or(Error::NotFound {
            what: "markdown_result",
        })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(result.markdown)),
            Pick::Alternate => Ok(Action::CopyText(result.summary)),
            _ => Err(Error::InvalidArgument {
                what: "markdown_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedMdRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct MarkdownToolsView {
    last_result: Arc<Mutex<Option<FormattedMarkdown>>>,
    cached: Mutex<Option<(String, Vec<PreparedMdRow>)>>,
}

impl MarkdownToolsView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedMdRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = self.build_rows(raw);
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }

    fn build_rows(&self, raw: &str) -> Vec<PreparedMdRow> {
        let (mode, body) = parse_mode_and_body(raw);
        if body.is_empty() {
            return vec![PreparedMdRow {
                stable_id: GUIDE_ID.to_owned(),
                title: "Markdown Table, TOC & Link Formatter".to_owned(),
                subtitle: "Paste CSV/TSV/pipe table, or prefix with toc: or links:".to_owned(),
                accessory: "Guide".to_owned(),
            }];
        }

        let formatted = match mode {
            MarkdownMode::Table => format_table(&body),
            MarkdownMode::Toc => generate_toc(&body),
            MarkdownMode::Links => extract_links(&body).1,
        };
        *lock(&self.last_result) = Some(formatted.clone());

        let mut rows = vec![PreparedMdRow {
            stable_id: RESULT_ID.to_owned(),
            title: formatted.summary.clone(),
            subtitle: "Enter to copy formatted Markdown".to_owned(),
            accessory: formatted.mode.label().to_owned(),
        }];

        for (idx, line) in formatted.markdown.lines().take(20).enumerate() {
            rows.push(PreparedMdRow {
                stable_id: format!("{LINE_PREFIX}{idx}"),
                title: line.to_owned(),
                subtitle: format!("Line {}", idx + 1),
                accessory: formatted.mode.label().to_owned(),
            });
        }
        rows
    }
}

impl PluginView for MarkdownToolsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::MARKDOWN_TOOLS,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if idx == 0 {
                    Tier::Exact
                } else {
                    Tier::Substring
                },
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let rows = self.rows_for_query(input.raw);
        let item = rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "dev.markdown_tools".clone_into(&mut scratch.icon_key);
        scratch.stable_id.clone_from(&item.stable_id);

        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}
