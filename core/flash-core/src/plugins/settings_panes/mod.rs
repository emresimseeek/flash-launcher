//! System Settings panes (macOS) and Settings pages (Windows) as root rows.
//!
//! Both OS tables are always compiled so one test holds both to the same uniqueness, alt-name,
//! clash, and URL rules. Opt-in through `CoreConfig::settings_panes`.

mod mac_panes;
mod windows_panes;

use std::sync::{Arc, OnceLock};

use flash_search::{FoldedQuery, Hit, KeySet, Query, Sink, search_keys};
use tracing::info;

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, ENTER, RowAction, RowPlace, SET_HOTKEY, Shortcut,
    shortcuts_of,
};

#[cfg(target_os = "macos")]
const OPEN_VERB: &str = "Open in System Settings";
#[cfg(not(target_os = "macos"))]
const OPEN_VERB: &str = "Open in Settings";

const PANE_ACTIONS: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        OPEN_VERB,
        OPEN_VERB,
    )),
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];

/// One settings pane / page entry in the static per-OS table.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SettingsPane {
    pub(crate) id: &'static str,
    pub(crate) title: &'static str,
    pub(crate) subtitle: &'static str,
    pub(crate) alt_names: &'static [&'static str],
    pub(crate) url: &'static str,
}

/// Empty table until the Linux app defines its own settings pane URIs.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const LINUX_PANES: &[SettingsPane] = &[];

fn os_table() -> &'static [SettingsPane] {
    #[cfg(target_os = "macos")]
    {
        mac_panes::MAC_PANES
    }
    #[cfg(target_os = "windows")]
    {
        windows_panes::WINDOWS_PANES
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        LINUX_PANES
    }
}

struct SettingsPanesView {
    panes: &'static [SettingsPane],
    keys: KeySet,
}

impl SettingsPanesView {
    fn build(panes: &'static [SettingsPane]) -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        for pane in panes {
            builder.push_item(pane.title, pane.alt_names);
        }
        Self {
            panes,
            keys: builder.build(),
        }
    }

    fn row_for(&self, slot: u32, title_is_key: bool) -> Option<Row<'_>> {
        let pane = self.panes.get(slot as usize)?;
        Some(Row {
            kind: RecordKind::SettingsPane,
            title: pane.title,
            subtitle: pane.subtitle,
            icon_key: "",
            accessory: "",
            stable_id: pane.id,
            title_is_key,
            arg: "",
        })
    }
}

impl PluginView for SettingsPanesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        search_keys(&self.keys, PluginId::SETTINGS_PANES, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.row_for(hit.slot, hit.key_index == self.keys.title_key(hit.slot))
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.panes
            .iter()
            .position(|p| p.id == stable_id)
            .and_then(|idx| u32::try_from(idx).ok())
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.row_for(slot, false)
    }
}

struct EmptyPanesView;

impl PluginView for EmptyPanesView {
    fn search<'v>(&'v self, _q: &mut Query<'_>, _out: &mut Sink<'v>) {}

    fn row<'a>(
        &'a self,
        _hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        None
    }
}

fn shared_view() -> Arc<SettingsPanesView> {
    static VIEW: OnceLock<Arc<SettingsPanesView>> = OnceLock::new();
    Arc::clone(VIEW.get_or_init(|| Arc::new(SettingsPanesView::build(os_table()))))
}

fn empty_view() -> Arc<EmptyPanesView> {
    static EMPTY: OnceLock<Arc<EmptyPanesView>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(EmptyPanesView)))
}

/// Built-in plugin listing this OS's System Settings panes / Settings pages.
pub struct SettingsPanesPlugin {
    enabled: bool,
    view: Arc<dyn PluginView>,
}

impl SettingsPanesPlugin {
    /// Creates the plugin; when `enabled` is false, its view is empty and it adds no rows.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        let view: Arc<dyn PluginView> = if enabled {
            let v = shared_view();
            info!(
                target: "flash::core",
                plugin = "settings_panes",
                rows = v.panes.len(),
                "settings panes catalog ready"
            );
            v
        } else {
            empty_view()
        };
        Self { enabled, view }
    }
}

impl Plugin for SettingsPanesPlugin {
    fn id(&self) -> u16 {
        PluginId::SETTINGS_PANES
    }

    fn name(&self) -> &'static str {
        "settings_panes"
    }

    fn source_title(&self) -> Option<&'static str> {
        self.enabled.then_some(if cfg!(target_os = "linux") {
            "Settings"
        } else {
            "System Settings"
        })
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::Root
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.view)
    }

    fn activate(&self, stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "settings pane",
            });
        }
        let pane = os_table()
            .iter()
            .find(|p| p.id == stable_id)
            .ok_or(Error::NotFound {
                what: "settings pane",
            })?;
        Ok(Action::OpenUrl(pane.url.to_owned()))
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(&PANE_ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&PANE_ACTIONS, out);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::{OPEN_VERB, SettingsPane, SettingsPanesPlugin, mac_panes, windows_panes};
    use crate::abi::{Pick, PluginId, RecordKind};
    use crate::plugin::Plugin;
    use crate::plugins::commands::{Command, MAC_COMMANDS, WINDOWS_COMMANDS};
    use crate::row_actions::{ActionsOut, RowPlace};

    const MAX_PANE_ALT_NAMES: usize = 8;

    fn forbidden_words(commands: &[Command]) -> HashSet<String> {
        let mut set = HashSet::new();
        for cmd in commands {
            // Appearance / Colors and Keyboard settings panes keep "Dark Mode" / "Light Mode" /
            // "Dictation" alt names so users can still reach those macOS system settings panes.
            if matches!(
                cmd.stable_id,
                "system.toggle_dark_mode" | "dictation.history" | "dictation.vocabulary"
            ) {
                continue;
            }
            let title = cmd.title.to_ascii_lowercase();
            if let Some(first) = title.split_whitespace().next() {
                set.insert(first.to_owned());
            }
            set.insert(title);
            for alt in cmd.alt_names {
                let lower = alt.to_ascii_lowercase();
                if let Some(first) = lower.split_whitespace().next() {
                    set.insert(first.to_owned());
                }
                set.insert(lower);
            }
        }
        set
    }

    fn check_table(
        name: &str,
        panes: &[SettingsPane],
        commands: &[Command],
        url_prefix: &str,
        strict_id_chars: bool,
    ) {
        let forbidden = forbidden_words(commands);
        let mut ids = HashSet::new();
        let mut title_counts: HashMap<&str, usize> = HashMap::new();
        for pane in panes {
            assert!(!pane.id.is_empty(), "{name}: empty id");
            assert!(
                !pane.title.is_empty(),
                "{name}: empty title for {}",
                pane.id
            );
            assert!(ids.insert(pane.id), "{name}: duplicate id {}", pane.id);
            *title_counts.entry(pane.title).or_insert(0) += 1;
            assert!(
                pane.alt_names.len() <= MAX_PANE_ALT_NAMES,
                "{name}: too many alt names on {}",
                pane.id
            );
            for alt in pane.alt_names {
                let lower = alt.to_ascii_lowercase();
                assert!(
                    !forbidden.contains(&lower),
                    "{name}: alt name {alt:?} on {} clashes with a command",
                    pane.id
                );
            }
            let expected_url = format!("{url_prefix}{}", pane.id);
            assert_eq!(
                pane.url, expected_url,
                "{name}: unexpected URL for {}",
                pane.id
            );
            if strict_id_chars {
                assert!(
                    pane.id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                    "{name}: invalid id chars in {}",
                    pane.id
                );
            }
        }
        let mut pairs = HashSet::new();
        for pane in panes {
            assert!(
                pairs.insert((pane.title, pane.subtitle)),
                "{name}: duplicate (title, subtitle) ({:?}, {:?})",
                pane.title,
                pane.subtitle
            );
            let repeats = title_counts[pane.title] > 1;
            if repeats {
                assert!(
                    !pane.subtitle.is_empty(),
                    "{name}: repeated title {:?} must have a subtitle",
                    pane.title
                );
            } else {
                assert!(
                    pane.subtitle.is_empty(),
                    "{name}: unique title {:?} must have an empty subtitle",
                    pane.title
                );
            }
        }
    }

    #[test]
    fn pane_tables_hold_their_rules() {
        check_table(
            "mac",
            mac_panes::MAC_PANES,
            &MAC_COMMANDS,
            "x-apple.systempreferences:",
            false,
        );
        check_table(
            "windows",
            windows_panes::WINDOWS_PANES,
            &WINDOWS_COMMANDS,
            "ms-settings:",
            true,
        );
        // Pinned prefixes guarantee tables stay append-only.
        assert_eq!(
            mac_panes::MAC_PANES[0].id,
            "com.apple.systempreferences.AppleIDSettings"
        );
        assert_eq!(mac_panes::MAC_PANES[3].id, "com.apple.BluetoothSettings");
        assert_eq!(windows_panes::WINDOWS_PANES[0].id, "workplace");
        assert_eq!(windows_panes::WINDOWS_PANES[17].id, "bluetooth");
    }

    #[test]
    fn a_pane_opens_its_url_for_both_picks() {
        let plugin = SettingsPanesPlugin::new(true);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            use crate::action::Action;

            #[cfg(target_os = "macos")]
            let (id, expected) = (
                "com.apple.BluetoothSettings",
                "x-apple.systempreferences:com.apple.BluetoothSettings",
            );
            #[cfg(target_os = "windows")]
            let (id, expected) = ("bluetooth", "ms-settings:bluetooth");

            assert_eq!(
                plugin.activate(id, "", Pick::Primary).unwrap(),
                Action::OpenUrl(expected.to_owned())
            );
            assert_eq!(
                plugin.activate(id, "", Pick::Alternate).unwrap(),
                Action::OpenUrl(expected.to_owned())
            );
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            assert_eq!(plugin.view().slot_of("com.apple.BluetoothSettings"), None);
            assert_eq!(plugin.view().slot_of("bluetooth"), None);
            assert!(
                plugin
                    .activate("com.apple.BluetoothSettings", "", Pick::Primary)
                    .is_err()
            );
            assert!(plugin.activate("bluetooth", "", Pick::Primary).is_err());
        }
        assert_eq!(plugin.id(), PluginId::SETTINGS_PANES);
    }

    #[test]
    fn pane_actions_read_like_the_footer() {
        let plugin = SettingsPanesPlugin::new(true);
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("any", RowPlace::Search, &mut out);
        let actions = out.finish();
        assert_eq!(actions[0].title, OPEN_VERB);
        assert_eq!(actions[0].footer, OPEN_VERB);
    }

    #[test]
    fn without_the_flag_no_pane_rows() {
        let plugin = SettingsPanesPlugin::new(false);
        let view = plugin.view();
        assert_eq!(view.slot_of("com.apple.BluetoothSettings"), None);
        assert_eq!(view.slot_of("bluetooth"), None);
        assert!(plugin.activate("bluetooth", "", Pick::Primary).is_err());
        assert_eq!(RecordKind::SettingsPane as u16, 11);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn every_mac_pane_is_a_settings_extension_here() {
        let root = std::path::Path::new("/System/Library/ExtensionKit/Extensions");
        let entries = std::fs::read_dir(root).expect("read ExtensionKit Extensions folder");
        let mut installed = HashSet::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("appex") {
                continue;
            }
            let plist_path = path.join("Contents").join("Info.plist");
            let Ok(bytes) = std::fs::read(&plist_path) else {
                continue;
            };
            assert!(
                !bytes.starts_with(b"bplist"),
                "binary plist encountered: {}",
                plist_path.display()
            );
            let text = String::from_utf8_lossy(&bytes);
            if !text.contains("<string>com.apple.Settings.extension.ui</string>") {
                continue;
            }
            if !has_true_bool_key(&text, "allowsXAppleSystemPreferencesURLScheme") {
                continue;
            }
            if let Some(bundle_id) = extract_string_key(&text, "CFBundleIdentifier") {
                installed.insert(bundle_id);
            }
        }
        let is_macos_26_or_earlier = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|s| s.trim().split('.').next()?.parse::<u32>().ok())
            .is_some_and(|major| major < 27);
        let missing: Vec<&str> = mac_panes::MAC_PANES
            .iter()
            .map(|p| p.id)
            .filter(|id| {
                if is_macos_26_or_earlier && *id == "com.apple.systempreferences.GeneralSettings" {
                    return false;
                }
                !installed.contains(*id)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "macOS System Settings extensions missing on this OS: {missing:?}"
        );
    }

    #[cfg(target_os = "macos")]
    fn has_true_bool_key(xml: &str, key: &str) -> bool {
        let needle = format!("<key>{key}</key>");
        let Some(pos) = xml.find(&needle) else {
            return false;
        };
        xml[pos + needle.len()..]
            .trim_start()
            .starts_with("<true/>")
    }

    #[cfg(target_os = "macos")]
    fn extract_string_key(xml: &str, key: &str) -> Option<String> {
        let needle = format!("<key>{key}</key>");
        let pos = xml.find(&needle)?;
        let rest = xml[pos + needle.len()..].trim_start();
        let inner = rest.strip_prefix("<string>")?;
        let end = inner.find("</string>")?;
        Some(inner[..end].to_owned())
    }
}
