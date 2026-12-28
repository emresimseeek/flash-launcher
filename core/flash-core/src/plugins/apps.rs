//! The apps plugin: installed apps the app hands over, searched by name
//! and alt names, opened by their launch value.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, Query, Sink, search_keys};
use tracing::warn;

use crate::abi::{MAX_ALT_NAMES, MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, COPY_NAME, ENTER, PRIMARY_ENTER,
    ROW_ACTION_FLAG_DESTRUCTIVE, ROW_ACTION_FLAG_WHILE_RUNNING, RowAction, RowActionKind, RowPlace,
    SET_HOTKEY, SHORTCUT_MOD_ALT, SHORTCUT_MOD_PRIMARY, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey,
    shortcuts_of,
};

/// One installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRecord {
    /// Bundle id on macOS, AUMID on Windows.
    pub stable_id: String,
    /// Display name.
    pub name: String,
    /// Other names it is found by (localized names, exe name).
    pub alt_names: Vec<String>,
    /// What the app opens: a path on macOS, an AUMID on Windows.
    pub launch: String,
    /// Key of the icon in the app's own cache; may be empty.
    pub icon_key: String,
    /// Modification time, Unix milliseconds.
    pub modified_ms: i64,
    /// The file the reveal action selects in the file manager; empty when the app has none (a
    /// packaged app), which drops the reveal entry from its action list.
    pub reveal_path: String,
}

fn check_text(text: &str, what: &'static str, is_required: bool) -> Result<(), Error> {
    if (is_required && text.is_empty()) || text.len() > MAX_APP_STRING_BYTES {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

impl AppRecord {
    /// Checks the record rules: non-empty id, name, launch and alt names; every string at most
    /// 4096 bytes; at most 32 alt names. The reveal path is only measured: like the launch value,
    /// what it names is the app's business.
    pub fn validate(&self) -> Result<(), Error> {
        check_text(&self.stable_id, "app.stable_id", true)?;
        check_text(&self.name, "app.name", true)?;
        check_text(&self.launch, "app.launch", true)?;
        check_text(&self.icon_key, "app.icon_key", false)?;
        check_text(&self.reveal_path, "app.reveal_path", false)?;
        if self.alt_names.len() > MAX_ALT_NAMES {
            return Err(Error::InvalidArgument {
                what: "app.alt_names",
            });
        }
        for alt in &self.alt_names {
            check_text(alt, "app.alt_names", true)?;
        }
        Ok(())
    }
}

/// One immutable snapshot of the installed apps.
#[derive(Debug, Default)]
pub struct AppsView {
    apps: Vec<AppRecord>,
    keys: KeySet,
    by_id: HashMap<Box<str>, u32>,
}

impl AppsView {
    fn build(apps: Vec<AppRecord>) -> AppsView {
        let mut builder = KeySet::builder();
        let mut by_id = HashMap::with_capacity(apps.len());
        for (slot, app) in (0_u32..).zip(&apps) {
            let alts: Vec<&str> = app.alt_names.iter().map(String::as_str).collect();
            builder.push_item(&app.name, &alts);
            by_id.insert(app.stable_id.clone().into_boxed_str(), slot);
        }
        AppsView {
            apps,
            keys: builder.build(),
            by_id,
        }
    }

    /// The apps in slot order.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn apps(&self) -> &[AppRecord] {
        &self.apps
    }
}

impl AppsView {
    fn row_of(app: &AppRecord, title_is_key: bool) -> Row<'_> {
        Row {
            kind: RecordKind::App,
            title: &app.name,
            subtitle: "",
            icon_key: &app.icon_key,
            accessory: "",
            stable_id: &app.stable_id,
            title_is_key,
            arg: "",
        }
    }

    fn app(&self, stable_id: &str) -> Option<&AppRecord> {
        let slot = *self.by_id.get(stable_id)?;
        self.apps.get(slot as usize)
    }

    /// Launch value (app bundle path on macOS, AUMID on Windows) for `stable_id`, if installed.
    #[must_use]
    pub(crate) fn launch_for(&self, stable_id: &str) -> Option<&str> {
        self.app(stable_id).map(|a| a.launch.as_str())
    }

    /// Resolves an imported `openWith` value (stable id first, then Turkish-folded display name)
    /// to the installed app's `stable_id`.
    #[must_use]
    pub(crate) fn match_open_with(&self, query: &str) -> Option<String> {
        if query.is_empty() {
            return None;
        }
        if let Some(app) = self.app(query) {
            return Some(app.stable_id.clone());
        }
        let target = flash_search::fold(query);
        self.apps
            .iter()
            .find(|a| flash_search::fold(&a.name) == target)
            .map(|a| a.stable_id.clone())
    }
}

impl PluginView for AppsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        search_keys(&self.keys, PluginId::APPS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let app = self.apps.get(hit.slot as usize)?;
        Some(Self::row_of(
            app,
            hit.key_index == self.keys.title_key(hit.slot),
        ))
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.by_id.get(stable_id).copied()
    }

    fn item_row<'a>(&'a self, slot: u32, _scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let app = self.apps.get(slot as usize)?;
        Some(Self::row_of(app, false))
    }
}

/// Installed apps, held in RAM only; the app re-sends them at every start.
pub struct AppsPlugin {
    // Readers load lock-free; writers build a whole new view and swap it in.
    current: ArcSwap<AppsView>,
    write: Mutex<()>,
    app_actions: bool,
    file_selection: bool,
}

impl Default for AppsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

/// The records of `apps` whose stable id is the first of its kind. A scanner that meets one app
/// twice (two copies on disk) is a fact of the machine, not a broken call, so the first copy stays
/// and the call goes on; the app sends its preferred copy first.
fn keep_first(apps: &[AppRecord]) -> Vec<AppRecord> {
    let mut seen = HashSet::with_capacity(apps.len());
    let mut kept = Vec::with_capacity(apps.len());
    for app in apps {
        if seen.insert(app.stable_id.as_str()) {
            kept.push(app.clone());
        }
    }
    let skipped = apps.len() - kept.len();
    if skipped > 0 {
        // A count only: ids, names and paths stay out of the log.
        warn!(target: "flash::core", skipped, "duplicate app records skipped");
    }
    kept
}

impl AppsPlugin {
    /// An empty plugin with only the base app actions.
    #[must_use]
    pub fn new() -> Self {
        Self::with_actions(false)
    }

    /// An empty plugin; `app_actions` turns on the extended app row-action entries.
    #[must_use]
    pub fn with_actions(app_actions: bool) -> Self {
        Self::with_features(app_actions, false)
    }

    /// An empty plugin with explicit feature toggles (`app_actions`, `file_selection` for Show Info).
    #[must_use]
    pub fn with_features(app_actions: bool, file_selection: bool) -> Self {
        Self {
            current: ArcSwap::from_pointee(AppsView::default()),
            write: Mutex::new(()),
            app_actions,
            file_selection,
        }
    }

    /// Maps each installed app's `stable_id` to its `launch` path/value.
    #[must_use]
    pub(crate) fn launch_by_stable_id(&self) -> std::collections::HashMap<String, String> {
        let view = self.current.load();
        view.apps
            .iter()
            .map(|a| (a.stable_id.clone(), a.launch.clone()))
            .collect()
    }

    /// The current snapshot.
    #[must_use]
    pub(crate) fn snapshot(&self) -> Arc<AppsView> {
        self.current.load_full()
    }

    /// Clones the installed app list from the current lock-free snapshot (for `apps.list`).
    #[must_use]
    pub(crate) fn snapshot_apps(&self) -> Vec<AppRecord> {
        self.current.load().apps.clone()
    }

    fn sync(&self, apps: &[AppRecord]) -> Result<Reply, Error> {
        // Everything is checked before anything changes, so a bad call leaves the old set.
        for app in apps {
            app.validate()?;
        }
        let apps = keep_first(apps);
        let view = AppsView::build(apps);
        let _guard = crate::sync::lock(&self.write);
        self.current.store(Arc::new(view));
        Ok(Reply::Changed)
    }

    fn changed(&self, added: &[AppRecord], removed: &[&str]) -> Result<Reply, Error> {
        for app in added {
            app.validate()?;
        }
        // An id in both lists is a contradiction, not a scanner repeat, so it is still refused.
        if added
            .iter()
            .any(|app| removed.contains(&app.stable_id.as_str()))
        {
            return Err(Error::InvalidArgument {
                what: "app in both added and removed",
            });
        }
        let added = keep_first(added);
        let _guard = crate::sync::lock(&self.write);
        let current = self.current.load_full();
        let mut apps = current.apps.clone();
        let before = apps.len();
        apps.retain(|app| !removed.contains(&app.stable_id.as_str()));
        let mut changed = apps.len() != before;
        for app in &added {
            match apps.iter_mut().find(|a| a.stable_id == app.stable_id) {
                Some(existing) if existing == app => {}
                Some(existing) => {
                    existing.clone_from(app);
                    changed = true;
                }
                None => {
                    apps.push(app.clone());
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(Reply::None);
        }
        self.current.store(Arc::new(AppsView::build(apps)));
        Ok(Reply::Changed)
    }
}

// Every app opens; only an app with a file can be shown in the file manager, so the reveal entry
// stands apart from the shared rest. Words follow each OS's own; both reveal entries are always
// compiled so one test can hold them to the same kind, pick and shortcut.
pub(crate) const OPEN: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Application",
    "Open Application",
))];

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "the macOS entry is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_REVEAL: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Show in Finder",
    "Show in Finder",
))];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows entry is only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_REVEAL: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Show in File Explorer",
    "Show in File Explorer",
))];

pub(crate) const AFTER_REVEAL: [ActionSpec; 5] = [
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

const MAC_QUIT_APP: ActionSpec = ActionSpec::Fixed(
    RowAction::other(
        RowActionKind::QuitApp,
        Some(Shortcut::control(
            ShortcutKey::Letter(b'Q'),
            SHORTCUT_MOD_SHIFT,
        )),
        "Quit Application",
    )
    .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
);
const MAC_HIDE_APP: ActionSpec = ActionSpec::Fixed(
    RowAction::other(
        RowActionKind::HideApp,
        Some(Shortcut::control(
            ShortcutKey::Letter(b'H'),
            SHORTCUT_MOD_PRIMARY,
        )),
        "Hide Application",
    )
    .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
);
const MAC_RESTART_APP: ActionSpec = ActionSpec::Fixed(
    RowAction::other(
        RowActionKind::RestartApp,
        Some(Shortcut::primary(ShortcutKey::Letter(b'R'), 0)),
        "Restart Application",
    )
    .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
);
const MAC_FORCE_QUIT_APP: ActionSpec = ActionSpec::Fixed(
    RowAction::other(
        RowActionKind::ForceQuitApp,
        Some(Shortcut::control(
            ShortcutKey::Letter(b'Q'),
            SHORTCUT_MOD_SHIFT | SHORTCUT_MOD_ALT,
        )),
        "Force Quit Application",
    )
    .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING | ROW_ACTION_FLAG_DESTRUCTIVE),
);

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS entries are only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_RUNNING: [ActionSpec; 4] = [
    MAC_QUIT_APP,
    MAC_HIDE_APP,
    MAC_RESTART_APP,
    MAC_FORCE_QUIT_APP,
];

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS entries are only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_COPY_BUNDLE_ID: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::other(
    RowActionKind::CopyAppId,
    None,
    "Copy Bundle Identifier",
))];

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS Show Info entry is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_SHOW_INFO: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::other(
    RowActionKind::ShowInfo,
    Some(Shortcut::primary(ShortcutKey::Letter(b'I'), 0)),
    "Show Info",
))];

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS entries are only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_FILE_EXTRA: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::CopyAppPath,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'C'),
            SHORTCUT_MOD_ALT,
        )),
        "Copy Path",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::ShowPackageContents,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'I'),
            SHORTCUT_MOD_ALT,
        )),
        "Show Package Contents",
    )),
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::UninstallApp,
        None,
        "Move to Trash",
    )),
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows entries are only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_RUNNING: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::RunAsAdmin,
        Some(Shortcut::primary(ShortcutKey::Enter, SHORTCUT_MOD_SHIFT)),
        "Run as Administrator",
    )),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::QuitApp,
            Some(Shortcut::primary(ShortcutKey::Letter(b'Q'), 0)),
            "Quit Application",
        )
        .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
    ),
    ActionSpec::Fixed(
        RowAction::other(RowActionKind::HideApp, None, "Hide Application")
            .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
    ),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::RestartApp,
            Some(Shortcut::primary(ShortcutKey::Letter(b'R'), 0)),
            "Restart Application",
        )
        .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING),
    ),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::ForceQuitApp,
            Some(Shortcut::primary(
                ShortcutKey::Letter(b'Q'),
                SHORTCUT_MOD_SHIFT,
            )),
            "Force Quit Application",
        )
        .with_flags(ROW_ACTION_FLAG_WHILE_RUNNING | ROW_ACTION_FLAG_DESTRUCTIVE),
    ),
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows entries are only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_FILE_EXTRA: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::other(
    RowActionKind::CopyAppPath,
    None,
    "Copy Path",
))];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows entries are only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_UNINSTALL: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::other(
    RowActionKind::UninstallApp,
    None,
    "Uninstall",
))];

/// Per-OS app action tables.
pub(crate) struct AppTables<'a> {
    pub(crate) reveal: &'a [ActionSpec],
    pub(crate) after_reveal_extended: &'a [ActionSpec],
    pub(crate) after_common_extended: &'a [ActionSpec],
    pub(crate) file_extra: &'a [ActionSpec],
    pub(crate) show_info: &'a [ActionSpec],
    pub(crate) tail_extended: &'a [ActionSpec],
}

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "the macOS tables are only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_TABLES: AppTables<'static> = AppTables {
    reveal: &MAC_REVEAL,
    after_reveal_extended: &MAC_RUNNING,
    after_common_extended: &MAC_COPY_BUNDLE_ID,
    file_extra: &MAC_FILE_EXTRA,
    show_info: &MAC_SHOW_INFO,
    tail_extended: &[],
};

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows tables are only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_TABLES: AppTables<'static> = AppTables {
    reveal: &WINDOWS_REVEAL,
    after_reveal_extended: &WINDOWS_RUNNING,
    after_common_extended: &[],
    file_extra: &WINDOWS_FILE_EXTRA,
    show_info: &[],
    tail_extended: &WINDOWS_UNINSTALL,
};

#[cfg(target_os = "linux")]
// HideApp is omitted on Linux: Wayland has no standard hide/unhide protocol.
const LINUX_RUNNING: [ActionSpec; 3] = [MAC_QUIT_APP, MAC_RESTART_APP, MAC_FORCE_QUIT_APP];

#[cfg(target_os = "linux")]
const LINUX_REVEAL: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Show in File Manager",
    "Show in File Manager",
))];

// UninstallApp is omitted on Linux: apps are managed by distro package managers or Flatpak, and
// trashing a `.desktop` file does not uninstall the underlying package.
#[cfg(target_os = "linux")]
const LINUX_FILE_EXTRA: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::other(
    RowActionKind::CopyAppPath,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_ALT,
    )),
    "Copy Path",
))];

#[cfg(target_os = "linux")]
const LINUX_TABLES: AppTables<'static> = AppTables {
    reveal: &LINUX_REVEAL,
    after_reveal_extended: &LINUX_RUNNING,
    after_common_extended: &MAC_COPY_BUNDLE_ID,
    file_extra: &LINUX_FILE_EXTRA,
    show_info: &[],
    tail_extended: &[],
};

#[cfg(target_os = "macos")]
const TABLES: &AppTables<'static> = &MAC_TABLES;
#[cfg(target_os = "linux")]
const TABLES: &AppTables<'static> = &LINUX_TABLES;
#[cfg(target_os = "windows")]
const TABLES: &AppTables<'static> = &WINDOWS_TABLES;

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn os_tables() -> &'static AppTables<'static> {
    TABLES
}

/// The list of an app row, given whether the app has a file to reveal, whether extended app
/// actions are enabled, and whether Show Info is enabled.
pub(crate) fn app_actions_with_show_info(
    tables: &AppTables<'_>,
    has_file: bool,
    extended: bool,
    show_info: bool,
    out: &mut ActionsOut,
) {
    out.extend(&OPEN);
    if has_file {
        out.extend(tables.reveal);
    }
    if extended {
        out.extend(tables.after_reveal_extended);
    }
    out.extend(&AFTER_REVEAL);
    if extended {
        out.extend(tables.after_common_extended);
        if has_file {
            // Insert Show Info right after Show Package Contents, before Move to Trash.
            for spec in tables.file_extra {
                out.extend(std::slice::from_ref(spec));
                if show_info
                    && matches!(
                        spec,
                        ActionSpec::Fixed(RowAction {
                            kind: RowActionKind::ShowPackageContents,
                            ..
                        })
                    )
                {
                    out.extend(tables.show_info);
                }
            }
        }
        out.extend(tables.tail_extended);
    } else if has_file && show_info {
        out.extend(tables.show_info);
    }
}

/// The list of an app row without Show Info (kept for existing table tests).
#[cfg(test)]
pub(crate) fn app_actions(
    tables: &AppTables<'_>,
    has_file: bool,
    extended: bool,
    out: &mut ActionsOut,
) {
    app_actions_with_show_info(tables, has_file, extended, false, out);
}

impl Plugin for AppsPlugin {
    fn linkable(&self) -> bool {
        true
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        // An id the view no longer holds (a block older than a removal) has no file to offer; its
        // activation reports the app gone.
        let view = self.current.load();
        let has_file = view
            .app(stable_id)
            .is_some_and(|app| !app.reveal_path.is_empty());
        app_actions_with_show_info(TABLES, has_file, self.app_actions, self.file_selection, out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        for table in [&OPEN[..], TABLES.reveal, &AFTER_REVEAL] {
            shortcuts_of(table, out);
        }
        if self.app_actions {
            for table in [
                TABLES.after_reveal_extended,
                TABLES.after_common_extended,
                TABLES.file_extra,
                TABLES.tail_extended,
            ] {
                shortcuts_of(table, out);
            }
        }
        if self.file_selection {
            shortcuts_of(TABLES.show_info, out);
        }
    }

    fn id(&self) -> u16 {
        PluginId::APPS
    }

    fn name(&self) -> &'static str {
        "apps"
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        // App rows carry no argument.
        let _ = arg;
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.current.load();
        let app = view.app(stable_id).ok_or(Error::NotFound { what: "app" })?;
        // The alternate pick shows the app's file; an app without one opens as Enter does, so
        // the key never silently does nothing.
        if pick == Pick::Alternate && !app.reveal_path.is_empty() {
            return Ok(Action::RevealFile(app.reveal_path.clone()));
        }
        Ok(Action::OpenApp(app.launch.clone()))
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::AppsSync(apps) => self.sync(apps),
            PluginEvent::AppsChanged { added, removed } => self.changed(added, removed),
            PluginEvent::ClipboardChanged(_)
            | PluginEvent::SettingsChanged { .. }
            | PluginEvent::KeyTyped(_) => Ok(Reply::None),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{AppRecord, AppsPlugin};
    use crate::abi::{MAX_ALT_NAMES, MAX_APP_STRING_BYTES, Pick};
    use crate::action::Action;
    use crate::error::ErrorKind;
    use crate::plugin::{Plugin, PluginEvent, Reply};
    use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};
    use crate::test_support::records::app;

    fn names(p: &AppsPlugin) -> Vec<String> {
        p.snapshot().apps().iter().map(|a| a.name.clone()).collect()
    }

    fn sync(p: &AppsPlugin, apps: &[AppRecord]) -> Result<Reply, ErrorKind> {
        p.on_event(&PluginEvent::AppsSync(apps))
            .map_err(|e| e.kind())
    }

    fn changed(p: &AppsPlugin, added: &[AppRecord], removed: &[&str]) -> Result<Reply, ErrorKind> {
        p.on_event(&PluginEvent::AppsChanged { added, removed })
            .map_err(|e| e.kind())
    }

    #[test]
    fn sync_replaces() {
        let p = AppsPlugin::new();
        assert_eq!(
            sync(&p, &[app("a", "A"), app("b", "B")]),
            Ok(Reply::Changed)
        );
        assert_eq!(sync(&p, &[app("c", "C")]), Ok(Reply::Changed));
        assert_eq!(names(&p), ["C"]);
        assert_eq!(sync(&p, &[]), Ok(Reply::Changed));
        assert_eq!(names(&p), [] as [String; 0]);
    }

    #[test]
    fn changed_upserts_and_removes() {
        let p = AppsPlugin::new();
        sync(&p, &[app("a", "A"), app("b", "B")]).unwrap();
        let mut b2 = app("b", "B2");
        b2.alt_names.push("Bee".into());
        assert_eq!(
            changed(&p, &[b2, app("c", "C")], &["a"]),
            Ok(Reply::Changed)
        );
        assert_eq!(names(&p), ["B2", "C"]);
        assert_eq!(changed(&p, &[], &["nobody"]), Ok(Reply::None));
        assert_eq!(changed(&p, &[app("c", "C")], &[]), Ok(Reply::None));
        assert_eq!(names(&p), ["B2", "C"]);
    }

    #[test]
    fn bad_input_is_invalid_and_changes_nothing() {
        let p = AppsPlugin::new();
        sync(&p, &[app("a", "A")]).unwrap();
        let mut no_name = app("x", "X");
        no_name.name.clear();
        let mut no_launch = app("x", "X");
        no_launch.launch.clear();
        let mut many_alts = app("x", "X");
        many_alts.alt_names = (0..=MAX_ALT_NAMES).map(|i| format!("alt {i}")).collect();
        let mut empty_alt = app("x", "X");
        empty_alt.alt_names.push(String::new());
        let mut long = app("x", "X");
        long.icon_key = "k".repeat(MAX_APP_STRING_BYTES + 1);
        let mut no_id = app("x", "X");
        no_id.stable_id.clear();
        for bad in [no_name, no_launch, many_alts, empty_alt, long, no_id] {
            assert_eq!(
                sync(&p, std::slice::from_ref(&bad)),
                Err(ErrorKind::InvalidArgument)
            );
            assert_eq!(changed(&p, &[bad], &[]), Err(ErrorKind::InvalidArgument));
        }
        // An invalid record next to a repeated id still refuses the whole call.
        let mut bad = app("d", "D3");
        bad.name.clear();
        assert_eq!(
            sync(&p, &[app("d", "D"), app("d", "D2"), bad.clone()]),
            Err(ErrorKind::InvalidArgument)
        );
        assert_eq!(
            changed(&p, &[app("d", "D"), app("d", "D2"), bad], &[]),
            Err(ErrorKind::InvalidArgument)
        );
        assert_eq!(
            changed(&p, &[app("a", "A2")], &["a"]),
            Err(ErrorKind::InvalidArgument)
        );
        assert_eq!(names(&p), ["A"]);
    }

    #[test]
    fn max_alt_names_and_icon_key_are_accepted() {
        let p = AppsPlugin::new();
        let mut max = app("m", "M");
        max.alt_names = (0..MAX_ALT_NAMES).map(|i| format!("alt {i}")).collect();
        max.icon_key = "k".repeat(MAX_APP_STRING_BYTES);
        assert_eq!(sync(&p, &[max]), Ok(Reply::Changed));
    }

    #[test]
    fn a_repeated_stable_id_keeps_its_first_record() {
        let capture = crate::test_log::capture();
        let p = AppsPlugin::new();
        // The repeat is skipped, the rest applies.
        assert_eq!(
            sync(
                &p,
                &[app("s", "Slack"), app("t", "Teams"), app("s", "Slack Beta")]
            ),
            Ok(Reply::Changed)
        );
        assert_eq!(names(&p), ["Slack", "Teams"]);
        let lines = capture.lines_of_this_thread();
        let warn: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains("duplicate app records skipped"))
            .collect();
        assert_eq!(warn.len(), 1, "{lines:?}");
        assert!(warn[0].starts_with("WARN flash::core"), "{}", warn[0]);
        assert!(warn[0].contains("skipped=1"), "{}", warn[0]);
        assert!(
            !warn[0].contains("Slack") && !warn[0].contains(" s "),
            "{}",
            warn[0]
        );

        assert_eq!(
            changed(&p, &[app("u", "Ulysses"), app("u", "Ulysses Beta")], &["t"]),
            Ok(Reply::Changed)
        );
        assert_eq!(names(&p), ["Slack", "Ulysses"]);
    }

    #[test]
    fn slot_of_maps_stable_ids_of_the_current_view() {
        use crate::plugin::PluginView;
        let p = AppsPlugin::new();
        sync(&p, &[app("a", "A"), app("b", "B")]).unwrap();
        let view = p.snapshot();
        assert_eq!(view.slot_of("b"), Some(1));
        assert_eq!(view.slot_of("a"), Some(0));
        assert_eq!(view.slot_of("c"), None);
    }

    #[test]
    fn primary_opens_the_launch_value() {
        let p = AppsPlugin::new();
        sync(&p, &[app("com.apple.Safari", "Safari")]).unwrap();
        assert_eq!(
            p.activate("com.apple.Safari", "", Pick::Primary).unwrap(),
            Action::OpenApp("/Applications/Safari.app".into())
        );
    }

    #[test]
    fn activating_an_unknown_app_is_not_found() {
        let p = AppsPlugin::new();
        sync(&p, &[app("com.apple.Safari", "Safari")]).unwrap();
        assert_eq!(
            p.activate("nope", "", Pick::Primary).map_err(|e| e.kind()),
            Err(ErrorKind::NotFound)
        );
        assert_eq!(
            p.activate("nope", "", Pick::Alternate)
                .map_err(|e| e.kind()),
            Err(ErrorKind::NotFound)
        );
    }

    #[test]
    fn alternate_reveals_with_a_path_and_opens_without() {
        let p = AppsPlugin::new();
        let mut packaged = app("com.example.Packaged", "Packaged");
        packaged.reveal_path.clear();
        sync(&p, &[app("com.apple.Safari", "Safari"), packaged]).unwrap();
        assert_eq!(
            p.activate("com.apple.Safari", "", Pick::Alternate).unwrap(),
            Action::RevealFile("/Applications/Safari.app".into())
        );
        assert_eq!(
            p.activate("com.example.Packaged", "", Pick::Alternate)
                .unwrap(),
            Action::OpenApp("/Applications/Packaged.app".into())
        );
    }

    #[test]
    fn a_long_reveal_path_is_refused_and_the_set_stays() {
        let p = AppsPlugin::new();
        sync(&p, &[app("a", "A")]).unwrap();
        let mut long = app("x", "X");
        long.reveal_path = "r".repeat(MAX_APP_STRING_BYTES + 1);
        assert_eq!(
            sync(&p, std::slice::from_ref(&long)),
            Err(ErrorKind::InvalidArgument)
        );
        assert_eq!(changed(&p, &[long], &[]), Err(ErrorKind::InvalidArgument));
        assert_eq!(names(&p), ["A"]);
    }

    #[test]
    fn max_length_reveal_path_is_accepted() {
        let p = AppsPlugin::new();
        let mut max = app("m", "M");
        max.reveal_path = "r".repeat(MAX_APP_STRING_BYTES);
        assert_eq!(sync(&p, &[max]), Ok(Reply::Changed));
    }

    fn reveal_entries(p: &AppsPlugin, stable_id: &str) -> usize {
        let mut out = ActionsOut::new(RowPlace::Search, false);
        p.row_actions(stable_id, RowPlace::Search, &mut out);
        out.finish()
            .iter()
            .filter(|a| a.kind == RowActionKind::Activate && a.pick == Pick::Alternate)
            .count()
    }

    #[test]
    fn only_an_app_with_a_file_lists_the_reveal_entry() {
        let p = AppsPlugin::new();
        let mut packaged = app("com.example.Packaged", "Packaged");
        packaged.reveal_path.clear();
        sync(&p, &[app("com.apple.Safari", "Safari"), packaged]).unwrap();
        assert_eq!(reveal_entries(&p, "com.apple.Safari"), 1);
        assert_eq!(reveal_entries(&p, "com.example.Packaged"), 0);
        // A row from a block older than the app's removal.
        sync(&p, &[]).unwrap();
        assert_eq!(reveal_entries(&p, "com.apple.Safari"), 0);
    }
}
