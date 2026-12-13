//! Typed edits on `config.toml` that preserve comments and formatting.

use super::parse::SettingsSnapshot;
use super::schema::{
    COMMANDS_SCHEMA, HOME_SCHEMA, MAX_DISABLED, MAX_HIDDEN, MAX_PINS, ROOT_SCHEMA, Schema,
    fallback_lists, home_lists, root_lists,
};
use super::service::SettingsService;
use crate::error::Error;
use crate::hotkey;
use crate::plugins::fallbacks::{FALLBACKS_SCHEMA, FallbackEdit, ListsEdit, edited_lists};
use crate::shortcuts::{ShortcutsSnapshot, folded_alias};

impl SettingsService {
    /// Adds `alias` to `item_key` in `[commands]`. The caller checked the target.
    /// An alias already on another item is `InvalidArgument`; already on this item it is
    /// Ok and writes nothing.
    pub(crate) fn alias_add(&self, item_key: &str, alias: &str) -> Result<(), Error> {
        let folded = folded_alias(alias).map_err(|_| Error::InvalidArgument { what: "alias" })?;
        self.edit_file(
            Written(COMMANDS_SCHEMA.section, "aliases"),
            |doc, on_file| {
                let file = commands_of(on_file);
                match file.alias_exact(&folded) {
                    Some(owner) if &**owner == item_key => return Ok(false),
                    Some(_) => return Err(Error::InvalidArgument { what: "alias" }),
                    None => {}
                }
                let map = map_table(doc, "aliases")?;
                if let Some(names) = map
                    .get_mut(item_key)
                    .and_then(toml_edit::Item::as_array_mut)
                {
                    names.push(alias);
                } else {
                    let names: toml_edit::Array = std::iter::once(alias).collect();
                    map.insert(item_key, toml_edit::Item::Value(names.into()));
                }
                Ok(true)
            },
        )
    }

    /// Removes the alias whose folded form equals `alias`'s; unknown is `NotFound`. An item left
    /// without aliases loses its entry.
    pub(crate) fn alias_remove(&self, alias: &str) -> Result<(), Error> {
        let folded = folded_alias(alias).map_err(|_| Error::NotFound { what: "alias" })?;
        self.edit_file(Written::NOTHING, |doc, on_file| {
            let file = commands_of(on_file);
            let owner = file
                .alias_exact(&folded)
                .ok_or(Error::NotFound { what: "alias" })?
                .to_string();
            let map = map_table(doc, "aliases")?;
            let empty = match map.get_mut(&owner).and_then(toml_edit::Item::as_array_mut) {
                Some(names) => {
                    names.retain(|v| {
                        v.as_str().and_then(|n| folded_alias(n).ok()) != Some(folded.clone())
                    });
                    names.is_empty()
                }
                None => return Err(Error::NotFound { what: "alias" }),
            };
            if empty {
                map.remove(&owner);
            }
            Ok(true)
        })
    }

    /// Sets `item_key`'s hotkey to the canonical form of `combo`, replacing its old one.
    /// The launcher combo or another item's combo is `InvalidArgument`.
    pub(crate) fn hotkey_set(&self, item_key: &str, combo: &str) -> Result<(), Error> {
        let canonical =
            hotkey::canonical(combo).map_err(|_| Error::InvalidArgument { what: "combo" })?;
        self.edit_file(
            Written(COMMANDS_SCHEMA.section, "hotkeys"),
            |doc, on_file| {
                let file = commands_of(on_file);
                if file.launcher() == canonical {
                    return Err(Error::InvalidArgument { what: "combo" });
                }
                if let Some(owner) = file.hotkey(&canonical)
                    && &**owner != item_key
                {
                    return Err(Error::InvalidArgument { what: "combo" });
                }
                let map = map_table(doc, "hotkeys")?;
                // A hand-written non-canonical spelling of the same combo is the same hotkey, and
                // the file text is never rewritten just to canonicalise it.
                if map
                    .get(item_key)
                    .and_then(toml_edit::Item::as_str)
                    .and_then(|c| hotkey::canonical(c).ok())
                    .as_deref()
                    == Some(canonical.as_str())
                {
                    return Ok(false);
                }
                put_keeping_decor(map, item_key, toml_edit::Value::from(canonical.as_str()));
                Ok(true)
            },
        )
    }

    /// Removes every alias and the hotkey of exactly `item_key`, in
    /// whatever form the file holds the maps. Writes nothing when the file names neither.
    pub(crate) fn remove_item_shortcuts(&self, item_key: &str) -> Result<(), Error> {
        self.edit_file(Written::NOTHING, |doc, on_file| {
            let in_commands = commands_of(on_file).item_keys().any(|k| k == item_key);
            let (pins, hidden) = home_lists(on_file);
            // A pin or a hidden entry of a removed quicklink would otherwise name the next item
            // that ever got its id back, so it leaves with the item, in the same write. The
            // fallback lists name quicklinks the same way.
            let in_home = pins.contains(&item_key) || hidden.contains(&item_key);
            let (order, unshown) = fallback_lists(on_file);
            let in_fallbacks = order.contains(&item_key) || unshown.contains(&item_key);
            let (_, _, disabled) = root_lists(on_file);
            let in_root = disabled.contains(&item_key);
            if !in_commands && !in_home && !in_fallbacks && !in_root {
                return Ok(false);
            }
            if in_fallbacks {
                let lists = [("order", &*order), ("hidden", &*unshown)];
                drop_key_from_lists(doc, FALLBACKS_SCHEMA.section, &lists, item_key)?;
            }
            if in_commands {
                drop_key_from_maps(doc, item_key)?;
            }
            if in_home {
                let lists = [("pins", &*pins), ("hidden", &*hidden)];
                drop_key_from_lists(doc, HOME_SCHEMA.section, &lists, item_key)?;
            }
            if in_root {
                let lists = [("disabled", &*disabled)];
                drop_key_from_lists(doc, ROOT_SCHEMA.section, &lists, item_key)?;
            }
            Ok(true)
        })
    }

    /// Pins `item_key` at `position`, the index it gets in the list without itself (so one up is
    /// its index minus one); a position at or past that list's end appends. A move to where it
    /// already is writes nothing. The caller checked which plugins may be pinned.
    pub(crate) fn pin_set(&self, item_key: &str, position: u32) -> Result<(), Error> {
        self.edit_file(Written(HOME_SCHEMA.section, "pins"), |doc, on_file| {
            let (pins, _) = home_lists(on_file);
            let mut next: Vec<&str> = pins.iter().copied().filter(|k| *k != item_key).collect();
            if next.len() >= MAX_PINS {
                return Err(Error::InvalidArgument {
                    what: "at most 20 pins",
                });
            }
            let at = (position as usize).min(next.len());
            next.insert(at, item_key);
            if next == pins {
                return Ok(false);
            }
            write_list(doc, HOME_SCHEMA.section, "pins", &next)?;
            Ok(true)
        })
    }

    /// Unpins `item_key`; one that is not pinned is `NotFound`.
    pub(crate) fn pin_remove(&self, item_key: &str) -> Result<(), Error> {
        self.edit_file(Written::NOTHING, |doc, on_file| {
            let (pins, _) = home_lists(on_file);
            if !pins.contains(&item_key) {
                return Err(Error::NotFound { what: "pin" });
            }
            let next: Vec<&str> = pins.iter().copied().filter(|k| *k != item_key).collect();
            write_list(doc, HOME_SCHEMA.section, "pins", &next)?;
            Ok(true)
        })
    }

    /// Adds `item_key` to the hidden suggestions; already hidden is Ok and writes nothing. At the
    /// cap the keys whose item is gone (`exists` says no) leave first, in the same write, since
    /// they can never be suggested anyway; still full is `InvalidArgument`.
    pub(crate) fn suggestion_hide(
        &self,
        item_key: &str,
        exists: impl Fn(&str) -> bool,
    ) -> Result<(), Error> {
        self.edit_file(Written(HOME_SCHEMA.section, "hidden"), |doc, on_file| {
            let (_, hidden) = home_lists(on_file);
            if hidden.contains(&item_key) {
                return Ok(false);
            }
            let mut next = hidden;
            if next.len() >= MAX_HIDDEN {
                next.retain(|k| exists(k));
            }
            if next.len() >= MAX_HIDDEN {
                return Err(Error::InvalidArgument {
                    what: "at most 500 hidden items",
                });
            }
            next.push(item_key);
            write_list(doc, HOME_SCHEMA.section, "hidden", &next)?;
            Ok(true)
        })
    }

    /// Empties the hidden suggestions; already empty is Ok and writes nothing.
    pub(crate) fn suggestion_unhide_all(&self) -> Result<(), Error> {
        self.edit_file(Written::NOTHING, |doc, on_file| {
            if home_lists(on_file).1.is_empty() {
                return Ok(false);
            }
            write_list(doc, HOME_SCHEMA.section, "hidden", &[])?;
            Ok(true)
        })
    }

    /// Adds `item_key` to `[root] disabled`; already disabled is Ok and writes nothing. At the
    /// cap the keys whose item is gone (`exists` says no) leave first in the same write; still
    /// full is `InvalidArgument`.
    pub(crate) fn item_disable(
        &self,
        item_key: &str,
        exists: impl Fn(&str) -> bool,
    ) -> Result<(), Error> {
        self.edit_file(Written(ROOT_SCHEMA.section, "disabled"), |doc, on_file| {
            let (_, _, disabled) = root_lists(on_file);
            if disabled.contains(&item_key) {
                return Ok(false);
            }
            let mut next = disabled;
            if next.len() >= MAX_DISABLED {
                next.retain(|k| exists(k));
            }
            if next.len() >= MAX_DISABLED {
                return Err(Error::InvalidArgument {
                    what: "at most 500 disabled items",
                });
            }
            next.push(item_key);
            write_list(doc, ROOT_SCHEMA.section, "disabled", &next)?;
            Ok(true)
        })
    }

    /// Removes `item_key` from `[root] disabled`; an unlisted key is `NotFound`.
    pub(crate) fn item_enable(&self, item_key: &str) -> Result<(), Error> {
        self.edit_file(Written::NOTHING, |doc, on_file| {
            let (_, _, disabled) = root_lists(on_file);
            if !disabled.contains(&item_key) {
                return Err(Error::NotFound {
                    what: "disabled item",
                });
            }
            let next: Vec<&str> = disabled
                .iter()
                .copied()
                .filter(|k| *k != item_key)
                .collect();
            write_list(doc, ROOT_SCHEMA.section, "disabled", &next)?;
            Ok(true)
        })
    }

    /// Applies `edit` of `key` to the `[fallbacks]` lists on file, both lists in one write; `keys`
    /// are every eligible entry in default order. An edit that changes nothing writes nothing.
    pub(crate) fn fallback_edit(
        &self,
        keys: &[&str],
        key: &str,
        edit: FallbackEdit,
    ) -> Result<(), Error> {
        self.edit_file(
            Written(FALLBACKS_SCHEMA.section, edit.first_list()),
            |doc, on_file| {
                let (order, hidden) = fallback_lists(on_file);
                let lists = edited_lists(keys, &order, &hidden, key, edit)?;
                if lists == ListsEdit::default() {
                    return Ok(false);
                }
                for (name, list) in [("order", &lists.order), ("hidden", &lists.hidden)] {
                    if let Some(list) = list {
                        write_list(doc, FALLBACKS_SCHEMA.section, name, list)?;
                    }
                }
                Ok(true)
            },
        )
    }

    /// Removes `item_key`'s hotkey; an item without one is `NotFound`.
    pub(crate) fn hotkey_remove(&self, item_key: &str) -> Result<(), Error> {
        self.edit_file(Written::NOTHING, |doc, on_file| {
            if commands_of(on_file).hotkey_of(item_key).is_none() {
                return Err(Error::NotFound { what: "hotkey" });
            }
            map_table(doc, "hotkeys")?.remove(item_key);
            Ok(true)
        })
    }

    /// Applies batched alias and hotkey changes in a single atomic `config.toml` write,
    /// preserving comments and emitting a single `SettingsChanged` update.
    pub(crate) fn apply_shortcuts_batch(
        &self,
        edit: &crate::migrator::apply::ShortcutsBatchEdit,
    ) -> Result<(), Error> {
        if edit.is_empty() {
            return Ok(());
        }
        let written = if !edit.alias_adds.is_empty() {
            Written(COMMANDS_SCHEMA.section, "aliases")
        } else if !edit.hotkey_sets.is_empty() {
            Written(COMMANDS_SCHEMA.section, "hotkeys")
        } else {
            Written::NOTHING
        };
        self.edit_file(written, |doc, on_file| {
            let file = commands_of(on_file);
            let launcher = file.launcher().to_owned();
            let mut changed = false;

            if !edit.alias_removes.is_empty() || !edit.alias_adds.is_empty() {
                let aliases_map = map_table(doc, "aliases")?;
                for folded in &edit.alias_removes {
                    let owners: Vec<String> =
                        aliases_map.iter().map(|(k, _)| k.to_owned()).collect();
                    for owner in owners {
                        let empty = match aliases_map
                            .get_mut(&owner)
                            .and_then(toml_edit::Item::as_array_mut)
                        {
                            Some(names) => {
                                let before = names.len();
                                names.retain(|v| {
                                    v.as_str().and_then(|n| folded_alias(n).ok()).as_deref()
                                        != Some(folded.as_str())
                                });
                                if names.len() != before {
                                    changed = true;
                                }
                                names.is_empty()
                            }
                            None => false,
                        };
                        if empty {
                            aliases_map.remove(&owner);
                        }
                    }
                }
                for (item_key, alias) in &edit.alias_adds {
                    let folded = folded_alias(alias)
                        .map_err(|_| Error::InvalidArgument { what: "alias" })?;
                    if let Some(names) = aliases_map
                        .get_mut(item_key)
                        .and_then(toml_edit::Item::as_array_mut)
                    {
                        let already = names.iter().any(|v| {
                            v.as_str().and_then(|n| folded_alias(n).ok()).as_deref()
                                == Some(folded.as_str())
                        });
                        if !already {
                            names.push(alias.as_str());
                            changed = true;
                        }
                    } else {
                        let names: toml_edit::Array = std::iter::once(alias.as_str()).collect();
                        aliases_map.insert(item_key, toml_edit::Item::Value(names.into()));
                        changed = true;
                    }
                }
            }

            if !edit.hotkey_removes.is_empty() || !edit.hotkey_sets.is_empty() {
                let hotkeys_map = map_table(doc, "hotkeys")?;
                for item_key in &edit.hotkey_removes {
                    if hotkeys_map.remove(item_key).is_some() {
                        changed = true;
                    }
                }
                for (item_key, combo) in &edit.hotkey_sets {
                    let canonical = hotkey::canonical(combo)
                        .map_err(|_| Error::InvalidArgument { what: "combo" })?;
                    if canonical == launcher {
                        return Err(Error::InvalidArgument { what: "combo" });
                    }
                    let same = hotkeys_map
                        .get(item_key)
                        .and_then(toml_edit::Item::as_str)
                        .and_then(|c| hotkey::canonical(c).ok())
                        .as_deref()
                        == Some(canonical.as_str());
                    if !same {
                        put_keeping_decor(
                            hotkeys_map,
                            item_key,
                            toml_edit::Value::from(canonical.as_str()),
                        );
                        changed = true;
                    }
                }
            }

            Ok(changed)
        })
    }
}

/// The `section.key` a typed edit writes, whose commented default line it drops.
#[derive(Debug, Clone, Copy)]
pub(super) struct Written(pub(super) &'static str, pub(super) &'static str);

impl Written {
    /// An edit that only removes.
    pub(super) const NOTHING: Written = Written("", "");

    /// Removes from `[section]`'s text (its header line up to the next header line) the first
    /// line that is exactly `# <key> = <default>` apart from trailing whitespace. That is the
    /// line the default file wrote; uncommenting it next to the written key would give a duplicate
    /// key. The doc line above it stays, and a comment the user changed never matches.
    pub(super) fn drop_commented_default(self, text: &mut String, schemas: &[&'static Schema]) {
        let Written(section, key) = self;
        let Some(default) = schemas
            .iter()
            .find(|s| s.section == section)
            .and_then(|s| s.settings.iter().find(|d| d.key == key))
            .map(|d| d.default)
        else {
            return;
        };
        let header = format!("[{section}]");
        let commented = format!("# {key} = {default}");
        let mut in_section = false;
        let mut at = 0;
        let mut found = None;
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                if in_section {
                    break;
                }
                in_section = trimmed == header
                    || trimmed
                        .strip_prefix(header.as_str())
                        .is_some_and(|rest| rest.trim_start().starts_with('#'));
            } else if in_section && line.trim_end() == commented {
                found = Some(at..at + line.len());
                break;
            }
            at += line.len();
        }
        if let Some(range) = found {
            text.replace_range(range, "");
        }
    }
}

/// The shortcuts as the file itself says, for checks made against the file a typed edit changes.
fn commands_of(snapshot: &SettingsSnapshot) -> ShortcutsSnapshot {
    snapshot
        .section(COMMANDS_SCHEMA.section)
        .map_or_else(ShortcutsSnapshot::default, ShortcutsSnapshot::from_table)
}

/// The `[section]` table of `doc`, created at the end when the file has none.
pub(super) fn section_table<'d>(
    doc: &'d mut toml_edit::DocumentMut,
    section: &str,
) -> Result<&'d mut dyn toml_edit::TableLike, Error> {
    doc.entry(section)
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| Error::Internal {
            message: format!("[{section}] is not a table"),
        })
}

/// Replaces `key` in `table` with `value`, keeping the existing value's comments and spacing.
pub(super) fn put_keeping_decor(
    table: &mut dyn toml_edit::TableLike,
    key: &str,
    mut value: toml_edit::Value,
) {
    match table.get_mut(key) {
        Some(item) => {
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *item = toml_edit::Item::Value(value);
        }
        None => {
            table.insert(key, toml_edit::Item::Value(value));
        }
    }
}

/// Removes `item_key` from `[commands]`'s `aliases` and `hotkeys` maps when present.
fn drop_key_from_maps(doc: &mut toml_edit::DocumentMut, item_key: &str) -> Result<(), Error> {
    let commands = section_table(doc, COMMANDS_SCHEMA.section)?;
    for map in ["aliases", "hotkeys"] {
        if let Some(table) = commands
            .get_mut(map)
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            table.remove(item_key);
        }
    }
    Ok(())
}

/// Writes back, without `item_key`, each list of `[<section>]` in `lists` (its key and its entries
/// on file) that holds it.
fn drop_key_from_lists(
    doc: &mut toml_edit::DocumentMut,
    section: &str,
    lists: &[(&str, &[&str])],
    item_key: &str,
) -> Result<(), Error> {
    for (key, list) in lists {
        if list.contains(&item_key) {
            let kept: Vec<&str> = list.iter().copied().filter(|k| *k != item_key).collect();
            write_list(doc, section, key, &kept)?;
        }
    }
    Ok(())
}

/// Writes `[<section>] <key> = [...]`, keeping the comments around an existing value.
fn write_list(
    doc: &mut toml_edit::DocumentMut,
    section: &str,
    key: &str,
    keys: &[&str],
) -> Result<(), Error> {
    let table = section_table(doc, section)?;
    let value: toml_edit::Value = keys.iter().copied().collect::<toml_edit::Array>().into();
    put_keeping_decor(table, key, value);
    Ok(())
}

/// The `commands.<key>` map in whatever form the file has it (a standard `[commands.<key>]`
/// table or an inline table). A missing map is created as an inline-table key of `[commands]`,
/// never as a new `[commands.<key>]` header: a header placed after `[commands]` would capture the
/// commented default lines that follow it, and uncommenting one would land in the wrong table.
fn map_table<'d>(
    doc: &'d mut toml_edit::DocumentMut,
    key: &str,
) -> Result<&'d mut dyn toml_edit::TableLike, Error> {
    let commands = section_table(doc, COMMANDS_SCHEMA.section)?;
    if !commands.contains_key(key) {
        commands.insert(
            key,
            toml_edit::Item::Value(toml_edit::InlineTable::new().into()),
        );
    }
    commands
        .get_mut(key)
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or_else(|| Error::Internal {
            message: format!("commands.{key} is not a table"),
        })
}
