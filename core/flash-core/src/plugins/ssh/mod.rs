//! SSH Connections plugin (`Scope::SshHosts`, `PluginId::SSH_HOSTS`, `RecordKind::SshHost`).
//!
//! Reads `~/.ssh/config` (or `--integration-home/.ssh/config` in tests) with bounded reads and no
//! private key access.

pub mod parser;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_source};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::terminals::TerminalResolver;
use crate::programs::default_shell_program;
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace};
use crate::sync::lock;

use self::parser::{SshHostEntry, is_valid_ssh_alias, load_ssh_hosts};

const COPY_ALIAS: RowAction = RowAction::other(RowActionKind::CopyName, None, "Copy Alias");
const SSH_ACTIONS: [RowAction; 5] = [
    RowAction::activate(Pick::Primary, ENTER, "Open SSH Session", "Open SSH Session"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy SSH Command",
        "Copy SSH Command",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Hostname", "Copy Hostname"),
    RowAction::activate_unkeyed(Pick::Action4, "Reveal SSH Config", "Reveal SSH Config"),
    COPY_ALIAS,
];

/// Launcher plugin listing hosts configured in `~/.ssh/config`.
pub struct SshHostsPlugin {
    enabled: bool,
    home_dir: Option<PathBuf>,
    home_override: Mutex<Option<PathBuf>>,
    terminals: Arc<TerminalResolver>,
    cache: Mutex<Option<Arc<SshHostsView>>>,
}

impl std::fmt::Debug for SshHostsPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshHostsPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl SshHostsPlugin {
    /// Creates an SSH host launcher plugin.
    pub fn new(enabled: bool, home_dir: Option<PathBuf>, terminals: Arc<TerminalResolver>) -> Self {
        Self {
            enabled,
            home_dir,
            home_override: Mutex::new(None),
            terminals,
            cache: Mutex::new(None),
        }
    }

    /// Test hook: redirects `~/.ssh/config` reads to `<home>/.ssh/config`.
    pub fn set_home_override(&self, home: PathBuf) {
        *lock(&self.home_override) = Some(home);
        *lock(&self.cache) = None;
    }

    /// Clears the cached host snapshot on scope exit so disk edits take effect next open.
    pub fn leave_scope(&self) {
        *lock(&self.cache) = None;
    }

    fn effective_home(&self) -> Option<PathBuf> {
        let override_dir = lock(&self.home_override).clone();
        override_dir.or_else(|| self.home_dir.clone())
    }

    fn load_view(&self) -> Arc<SshHostsView> {
        if !self.enabled {
            return Arc::new(SshHostsView::empty());
        }
        let home = self.effective_home();
        let (config_path, entries) = load_ssh_hosts(home.as_deref());
        let view = Arc::new(SshHostsView::build(config_path, entries));
        *lock(&self.cache) = Some(Arc::clone(&view));
        view
    }
}

struct SshHostsView {
    config_path: Option<PathBuf>,
    entries: Vec<SshHostEntry>,
    keys: KeySet,
}

impl SshHostsView {
    fn empty() -> Self {
        Self {
            config_path: None,
            entries: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }

    fn build(config_path: Option<PathBuf>, mut entries: Vec<SshHostEntry>) -> Self {
        entries.sort_unstable_by(|a, b| {
            a.alias
                .to_ascii_lowercase()
                .cmp(&b.alias.to_ascii_lowercase())
                .then_with(|| a.alias.cmp(&b.alias))
        });
        let mut builder = KeySet::builder();
        for entry in &entries {
            let mut alts: Vec<&str> = Vec::new();
            if !entry.hostname.is_empty() {
                alts.push(&entry.hostname);
            }
            if !entry.user.is_empty() {
                alts.push(&entry.user);
            }
            if !entry.proxy_jump.is_empty() {
                alts.push(&entry.proxy_jump);
            }
            builder.push_item(&entry.alias, &alts);
        }
        Self {
            config_path,
            entries,
            keys: builder.build(),
        }
    }
}

impl PluginView for SshHostsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entries.is_empty() {
            return;
        }
        if q.folded.is_empty() {
            for (idx, entry) in self.entries.iter().enumerate() {
                let slot = u32::try_from(idx).unwrap_or(u32::MAX);
                let idx_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
                out.push(Hit {
                    plugin: PluginId::SSH_HOSTS,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(idx_u16),
                    title_len: u16::try_from(entry.alias.len()).unwrap_or(u16::MAX),
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        let keys = &self.keys;
        let end = u32::try_from(keys.len_keys()).unwrap_or(u32::MAX);
        search_source(&keys, PluginId::SSH_HOSTS, 0..end, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let _ = input;
        let entry = self.entries.get(hit.slot as usize)?;
        scratch.subtitle = entry.subtitle();
        entry.accessory().clone_into(&mut scratch.accessory);
        scratch.stable_id.clone_from(&entry.alias);
        "ssh.host".clone_into(&mut scratch.icon_key);
        Some(Row {
            kind: RecordKind::SshHost,
            title: &entry.alias,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.entries
            .iter()
            .position(|e| e.alias == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

impl Plugin for SshHostsPlugin {
    fn id(&self) -> u16 {
        PluginId::SSH_HOSTS
    }

    fn name(&self) -> &'static str {
        "ssh_hosts"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::SshHosts
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.enabled && scope == Scope::SshHosts
    }

    fn view(&self) -> Arc<dyn PluginView> {
        if !self.enabled {
            return Arc::new(SshHostsView::empty());
        }
        let cached = lock(&self.cache).clone();
        cached.unwrap_or_else(|| self.load_view())
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        for action in SSH_ACTIONS {
            out.push(action);
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "ssh" });
        }
        let cached = lock(&self.cache).clone();
        let view = cached.unwrap_or_else(|| self.load_view());
        let entry = view
            .entries
            .iter()
            .find(|e| e.alias == stable_id)
            .ok_or(Error::NotFound { what: "ssh" })?;
        if !is_valid_ssh_alias(&entry.alias) {
            return Err(Error::InvalidArgument { what: "ssh alias" });
        }
        let cmd = format!("ssh -- {}", entry.alias);
        match pick {
            Pick::Primary => {
                let home = self.effective_home().unwrap_or_else(|| PathBuf::from("."));
                let home_str = home.to_string_lossy();
                if let Some(action) = self.terminals.open_terminal_with_command(
                    &home_str,
                    &cmd,
                    &default_shell_program(),
                ) {
                    Ok(action)
                } else {
                    Ok(Action::CopyText(cmd))
                }
            }
            Pick::Alternate => Ok(Action::CopyText(cmd)),
            Pick::Action3 => Ok(Action::CopyText(entry.copy_hostname().to_owned())),
            Pick::Action4 => {
                let path = view
                    .config_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .ok_or(Error::NotFound { what: "ssh config" })?;
                Ok(Action::RevealFile(path))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher};

    #[test]
    fn view_uses_cache_until_leave_scope_and_title_is_key_distinguishes_hostname_match() {
        let dir = flash_testkit::Scratch::new("ssh-plugin", "cache-and-key");
        let ssh_dir = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh_dir).unwrap();
        std::fs::write(
            ssh_dir.join("config"),
            "Host prod\n  HostName unique-backend.internal\n",
        )
        .unwrap();

        let terminals = Arc::new(TerminalResolver::new());
        let plugin = SshHostsPlugin::new(true, Some(dir.path().to_path_buf()), terminals);

        let v1 = plugin.view();
        // Overwrite config on disk; view() must still return cached v1 until leave_scope().
        std::fs::write(
            ssh_dir.join("config"),
            "Host staging\n  HostName stage.internal\n",
        )
        .unwrap();
        let v2 = plugin.view();
        assert!(Arc::ptr_eq(&v1, &v2));

        // Verify title_is_key is false on hostname match and true on alias match.
        for (raw, expect_title_is_key) in [("unique-backend", false), ("prod", true)] {
            let mut folded = FoldedQuery::new();
            folded.set(raw);
            let mut matcher = DefaultMatcher::default();
            matcher.prepare(&folded);
            let mut candidates = Vec::new();
            let boosts = Boosts::default();
            let mut q = Query {
                raw,
                folded: &folded,
                matcher: &mut matcher,
                candidates: &mut candidates,
                chunk: CHUNK,
                boosts: &boosts,
            };
            let mut sink = Sink::new(8);
            v1.search(&mut q, &mut sink);
            let hits = sink.finish();
            assert_eq!(hits.len(), 1);
            let input = RowInput {
                raw,
                folded: &folded,
                query_no: 1,
            };
            let mut scratch = RowScratch::default();
            let row = v1.row(&hits[0], &input, &mut scratch).unwrap();
            assert_eq!(row.title_is_key, expect_title_is_key, "query={raw}");
        }

        // leave_scope evicts cache so subsequent view() reloads disk edits.
        plugin.leave_scope();
        let v3 = plugin.view();
        assert!(!Arc::ptr_eq(&v1, &v3));
        assert!(v3.slot_of("staging").is_some());
        assert_eq!(
            plugin.activate("staging", "", Pick::Alternate).unwrap(),
            Action::CopyText("ssh -- staging".to_owned())
        );
    }
}
