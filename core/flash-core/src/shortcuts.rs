//! Aliases and per-item hotkeys, read from the core-owned `[commands]`
//! section of config.toml.
//!
//! A core service like ranking, not a plugin, because aliases and hotkeys name items of
//! every plugin. The snapshot is rebuilt whenever the effective section changes and read lock-free
//! by the search thread.

use std::collections::HashMap;
use std::sync::Arc;

use arc_swap::ArcSwap;
use flash_search::{MAX_ALIAS_HITS, Tier, fold};

use crate::abi::MAX_APP_STRING_BYTES;
use crate::hotkey;
use crate::settings::{Table, Value};

/// Longest alias as written, in UTF-8 bytes; keeps alias tables compact and easy to type.
pub const MAX_ALIAS_BYTES: usize = 64;
/// Longest plugin name prefix in an item key, in UTF-8 bytes; plugin names are short identifiers.
const MAX_PLUGIN_NAME_BYTES: usize = 64;
/// Longest item key in UTF-8 bytes: a plugin name plus a stable id of up to [`MAX_APP_STRING_BYTES`] bytes.
pub const MAX_ITEM_KEY_BYTES: usize = MAX_APP_STRING_BYTES + MAX_PLUGIN_NAME_BYTES;

/// The launcher hotkey when the file sets none.
pub const DEFAULT_LAUNCHER: &str = "alt+Space";

/// Whether `item_key` is `<plugin>:<stable id>`: a plugin name of lowercase ASCII letters,
/// digits, `_` or `-`, a non-empty id, no control chars, at most [`MAX_ITEM_KEY_BYTES`] bytes.
#[must_use]
pub fn valid_item_key(item_key: &str) -> bool {
    let Some((plugin, id)) = item_key.split_once(':') else {
        return false;
    };
    item_key.len() <= MAX_ITEM_KEY_BYTES
        && !plugin.is_empty()
        && plugin
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        && !id.is_empty()
        && !id.chars().any(char::is_control)
}

/// The folded form of `alias`, or why it is refused; the reason never holds the alias.
pub fn folded_alias(alias: &str) -> Result<String, &'static str> {
    if alias.is_empty() || alias.len() > MAX_ALIAS_BYTES {
        return Err("an alias is 1 to 64 bytes");
    }
    if alias.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("an alias has no spaces");
    }
    let folded = fold(alias);
    if folded.is_empty() || folded.contains(' ') {
        return Err("an alias needs letters or digits");
    }
    Ok(folded)
}

/// One version of the `[commands]` shortcuts.
#[derive(Debug, Default)]
pub(crate) struct ShortcutsSnapshot {
    // (folded alias, item key, alias as written), sorted by folded alias.
    aliases: Vec<(Box<str>, Arc<str>, Box<str>)>,
    // Canonical combo -> item key.
    hotkeys: HashMap<Box<str>, Arc<str>>,
    // (item key, canonical combo), sorted by item key, for the list.
    by_item: Vec<(Arc<str>, Box<str>)>,
    launcher: Box<str>,
    // Whether any alias or hotkey names a `files:` item, so file batches skip the dangling
    // recount when none does.
    targets_files: bool,
}

impl ShortcutsSnapshot {
    /// From a validated `[commands]` table; entries that do not check out are skipped, which only
    /// happens for a table that bypassed the settings checks.
    pub(crate) fn from_table(commands: &Table) -> ShortcutsSnapshot {
        let launcher = commands
            .get("launcher_hotkey")
            .and_then(Value::as_str)
            .and_then(|c| hotkey::canonical(c).ok())
            .unwrap_or_else(|| DEFAULT_LAUNCHER.to_owned())
            .into_boxed_str();
        let aliases = alias_entries(commands);
        let (hotkeys, by_item) = hotkey_entries(commands);
        let mut snap = ShortcutsSnapshot {
            aliases,
            hotkeys,
            by_item,
            launcher,
            targets_files: false,
        };
        let targets_files = snap.item_keys().any(|key| key.starts_with("files:"));
        snap.targets_files = targets_files;
        snap
    }

    /// True when an alias or a hotkey names a `files:` item.
    pub(crate) fn targets_files(&self) -> bool {
        self.targets_files
    }

    /// True when no alias is set; the search thread then does no alias work at all.
    pub(crate) fn has_aliases(&self) -> bool {
        !self.aliases.is_empty()
    }

    /// The exact alias of the whole folded query first (`Alias`), then every alias the query is a
    /// strict prefix of (`Prefix`), in folded-alias order, at most [`MAX_ALIAS_HITS`].
    pub(crate) fn alias_matches(&self, folded: &str, out: &mut Vec<(Arc<str>, Tier)>) {
        out.clear();
        if folded.is_empty() {
            return;
        }
        let start = self.aliases.partition_point(|a| &*a.0 < folded);
        for (alias, item_key, _) in self.aliases.get(start..).unwrap_or_default() {
            if out.len() == MAX_ALIAS_HITS || !alias.starts_with(folded) {
                break;
            }
            let tier = if &**alias == folded {
                Tier::Alias
            } else {
                Tier::Prefix
            };
            out.push((Arc::clone(item_key), tier));
        }
    }

    /// The item whose alias is exactly `folded_atom`, for the quicklink keyword.
    pub(crate) fn alias_exact(&self, folded_atom: &str) -> Option<&Arc<str>> {
        let i = self
            .aliases
            .binary_search_by(|a| (*a.0).cmp(folded_atom))
            .ok()?;
        self.aliases.get(i).map(|a| &a.1)
    }

    /// The item key of a canonical combo; the launcher combo is never in here.
    pub(crate) fn hotkey(&self, canonical: &str) -> Option<&Arc<str>> {
        self.hotkeys.get(canonical)
    }

    /// The canonical launcher combo.
    pub(crate) fn launcher(&self) -> &str {
        &self.launcher
    }

    /// Every `(folded_alias, quicklink_stable_id)` pointing at a quicklink item.
    pub(crate) fn quicklink_aliases(&self) -> impl Iterator<Item = (&str, &str)> {
        self.aliases.iter().filter_map(|(folded, key, _)| {
            key.strip_prefix("quicklinks:")
                .map(|stable_id| (&**folded, stable_id))
        })
    }

    /// `(alias as written, item key)` in folded-alias order.
    pub(crate) fn aliases(&self) -> Vec<(String, String)> {
        self.aliases
            .iter()
            .map(|(_, key, written)| (written.to_string(), key.to_string()))
            .collect()
    }

    /// `(canonical combo, item key)` in item-key order.
    pub(crate) fn hotkeys(&self) -> Vec<(String, String)> {
        self.by_item
            .iter()
            .map(|(key, combo)| (combo.to_string(), key.to_string()))
            .collect()
    }

    /// The item key of every alias name, one per name.
    pub(crate) fn alias_targets(&self) -> impl Iterator<Item = &str> {
        self.aliases.iter().map(|a| &*a.1)
    }

    /// The item key of every hotkey entry.
    pub(crate) fn hotkey_targets(&self) -> impl Iterator<Item = &str> {
        self.by_item.iter().map(|e| &*e.0)
    }

    /// Every item key an alias or a hotkey names, with repeats.
    pub(crate) fn item_keys(&self) -> impl Iterator<Item = &str> {
        self.aliases
            .iter()
            .map(|a| &*a.1)
            .chain(self.by_item.iter().map(|e| &*e.0))
    }

    /// The canonical combo of `item_key`, if it has one.
    pub(crate) fn hotkey_of(&self, item_key: &str) -> Option<&str> {
        let i = self
            .by_item
            .binary_search_by(|e| (*e.0).cmp(item_key))
            .ok()?;
        self.by_item.get(i).map(|e| &*e.1)
    }
}

type AliasEntry = (Box<str>, Arc<str>, Box<str>);
type HotkeyMaps = (HashMap<Box<str>, Arc<str>>, Vec<(Arc<str>, Box<str>)>);

fn alias_entries(commands: &Table) -> Vec<AliasEntry> {
    let Some(table) = commands.get("aliases").and_then(Value::as_table) else {
        return Vec::new();
    };
    let mut aliases = Vec::new();
    for (item_key, names) in table {
        let key: Arc<str> = Arc::from(item_key.as_str());
        for name in names.as_array().into_iter().flatten() {
            let Some(written) = name.as_str() else {
                continue;
            };
            if let Ok(folded) = folded_alias(written) {
                aliases.push((folded.into_boxed_str(), Arc::clone(&key), written.into()));
            }
        }
    }
    aliases.sort_by(|a, b| a.0.cmp(&b.0));
    aliases.dedup_by(|a, b| a.0 == b.0);
    aliases
}

fn hotkey_entries(commands: &Table) -> HotkeyMaps {
    let Some(table) = commands.get("hotkeys").and_then(Value::as_table) else {
        return (HashMap::new(), Vec::new());
    };
    let mut hotkeys = HashMap::new();
    let mut by_item = Vec::new();
    for (item_key, combo) in table {
        let Some(canonical) = combo.as_str().and_then(|c| hotkey::canonical(c).ok()) else {
            continue;
        };
        let key: Arc<str> = Arc::from(item_key.as_str());
        let canonical = canonical.into_boxed_str();
        hotkeys.insert(canonical.clone(), Arc::clone(&key));
        by_item.push((key, canonical));
    }
    by_item.sort_by(|a, b| a.0.cmp(&b.0));
    (hotkeys, by_item)
}

/// The shortcuts of one core.
pub(crate) struct Shortcuts {
    current: ArcSwap<ShortcutsSnapshot>,
}

impl Shortcuts {
    /// No aliases, no hotkeys, the default launcher combo.
    pub(crate) fn new() -> Shortcuts {
        Shortcuts {
            current: ArcSwap::from_pointee(ShortcutsSnapshot {
                launcher: DEFAULT_LAUNCHER.into(),
                ..ShortcutsSnapshot::default()
            }),
        }
    }

    /// Replaces the snapshot from the validated effective `[commands]` section.
    pub(crate) fn rebuild(&self, commands: &Table) {
        self.current
            .store(Arc::new(ShortcutsSnapshot::from_table(commands)));
    }

    /// The current snapshot; lock-free.
    pub(crate) fn snapshot(&self) -> Arc<ShortcutsSnapshot> {
        self.current.load_full()
    }
}

#[cfg(test)]
mod tests {
    use flash_search::{MAX_ALIAS_HITS, Tier};

    use super::{ShortcutsSnapshot, Table, folded_alias, valid_item_key};

    fn table(text: &str) -> Table {
        crate::settings::read_document(text).unwrap()
    }

    #[test]
    fn aliases_fold_and_collide_across_case_and_marks() {
        assert_eq!(folded_alias("ÇAĞRI").unwrap(), "cagri");
        assert_eq!(folded_alias("cagri").unwrap(), "cagri");
        assert_eq!(folded_alias("two words"), Err("an alias has no spaces"));
        assert_eq!(folded_alias(""), Err("an alias is 1 to 64 bytes"));
        assert_eq!(folded_alias(&"a".repeat(64)).unwrap(), "a".repeat(64));
        assert_eq!(
            folded_alias(&"a".repeat(65)),
            Err("an alias is 1 to 64 bytes")
        );
        assert_eq!(folded_alias("tab\tbed"), Err("an alias has no spaces"));
    }

    #[test]
    fn item_keys_need_a_plugin_and_an_id() {
        assert!(valid_item_key("apps:com.apple.Safari"));
        assert!(valid_item_key("quicklinks:7"));
        assert!(!valid_item_key("apps"));
        assert!(!valid_item_key(":x"));
        assert!(!valid_item_key("apps:"));
        assert!(!valid_item_key("Apps:x"));
        assert!(!valid_item_key("apps:a\nb"));
    }

    #[test]
    fn exact_first_then_prefixes_in_folded_order() {
        let snap = ShortcutsSnapshot::from_table(&table(
            r#"aliases = { "apps:slack" = ["chat", "Chatter"], "apps:mail" = ["ch"], "apps:x" = ["zz"] }"#,
        ));
        let mut out = Vec::new();
        snap.alias_matches("ch", &mut out);
        let got: Vec<(&str, Tier)> = out.iter().map(|(k, t)| (&**k, *t)).collect();
        assert_eq!(
            got,
            [
                ("apps:mail", Tier::Alias),
                ("apps:slack", Tier::Prefix),
                ("apps:slack", Tier::Prefix)
            ]
        );
        snap.alias_matches("chatt", &mut out);
        assert_eq!(out.len(), 1);
        snap.alias_matches("chatterbox", &mut out);
        assert!(out.is_empty(), "a longer query has no alias effect");
        assert_eq!(snap.alias_exact("chat").map(|k| &**k), Some("apps:slack"));
        assert_eq!(snap.alias_exact("cha"), None);
        assert_eq!(
            snap.aliases(),
            [
                ("ch".to_owned(), "apps:mail".to_owned()),
                ("chat".to_owned(), "apps:slack".to_owned()),
                ("Chatter".to_owned(), "apps:slack".to_owned()),
                ("zz".to_owned(), "apps:x".to_owned()),
            ]
        );
    }

    #[test]
    fn at_most_sixty_four_matches() {
        let names: Vec<String> = (0..100).map(|i| format!("\"w{i:03}\"")).collect();
        let snap = ShortcutsSnapshot::from_table(&table(&format!(
            "aliases = {{ \"apps:a\" = [{}] }}",
            names.join(", ")
        )));
        let mut out = Vec::new();
        snap.alias_matches("w", &mut out);
        assert_eq!(out.len(), MAX_ALIAS_HITS);
    }

    #[test]
    fn hotkeys_are_canonical_and_listed_by_item() {
        let snap = ShortcutsSnapshot::from_table(&table(
            r#"launcher_hotkey = "Space+alt"
hotkeys = { "apps:b" = "cmd+shift+KeyS", "apps:a" = "F5" }"#,
        ));
        assert_eq!(snap.hotkey("shift+cmd+KeyS").map(|k| &**k), Some("apps:b"));
        assert_eq!(
            snap.hotkey("cmd+shift+KeyS"),
            None,
            "lookups take canonical text"
        );
        assert_eq!(
            snap.hotkeys(),
            [
                ("F5".to_owned(), "apps:a".to_owned()),
                ("shift+cmd+KeyS".to_owned(), "apps:b".to_owned())
            ]
        );
        assert_eq!(snap.hotkey_of("apps:a"), Some("F5"));
        assert_eq!(snap.hotkey_of("apps:c"), None);
        // An unparsable launcher falls back to the default; real tables are validated first.
        assert_eq!(snap.launcher(), "alt+Space");
        let empty = ShortcutsSnapshot::from_table(&Table::new());
        assert!(!empty.has_aliases());
    }
}
