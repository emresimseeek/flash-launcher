//! `flash harness <folder>`: NDJSON test harness over the real `ThreadHost` and embedded runner.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use flash_plugin_check::{read_box_manifest, read_manifest};
use flash_plugin_host::{
    ActionEnd, FolderCheck, FolderVerdict, HostEvents, HostState, PluginInput, PluginRows,
    ProcessHost,
};
use flash_plugin_protocol::harness::{
    HarnessErrorReply, HarnessFailed, HarnessHello, HarnessInputReply, HarnessLogReply,
    HarnessMenuReply, HarnessPluginState, HarnessQueryReply, HarnessReply, HarnessRequest,
    HarnessRunReply, HarnessSettingsReply, HarnessStateReply, HarnessVersion,
};
use flash_plugin_protocol::limits::PLUGIN_INPUT_MAX_BYTES;
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::menu::{
    CheckedMenuBar, CheckedMenuItem, InputSource, MenuBarResult, MenuItem, MenuReason,
};
use flash_plugin_protocol::message::Os;
use flash_plugin_protocol::row::{
    Action, CheckedRow, FollowUp, Lenient, LenientObject, Row, cut_query_text,
};
use serde_json::{Map, Value};

use crate::check_cmd::TempDir;
use crate::harness_auth::{HarnessOptions, build_harness_host, prepare_transport};

const STOP_WAIT: Duration = Duration::from_secs(3);

/// Accepts the author's working copy without pinning its hash.
pub(super) struct AcceptFolder;

impl FolderCheck for AcceptFolder {
    fn check(&self, _folder: &Path, _pin: &str) -> FolderVerdict {
        FolderVerdict::Matches
    }
}

#[derive(Default)]
struct SignalState {
    query_failed: Option<u64>,
    last_rows: Option<Arc<PluginRows>>,
    last_follow_up: Option<(Option<FollowUp>, bool)>,
    action_end: Option<ActionEnd>,
    last_menu: Option<Arc<CheckedMenuBar>>,
    menu_failed: bool,
    states_gen: u64,
}

#[derive(Default)]
pub(super) struct HarnessEvents {
    state: Mutex<SignalState>,
    changed: Condvar,
}

impl HarnessEvents {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, SignalState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl HostEvents for HarnessEvents {
    fn rows(&self, _plugin: &str, rows: Arc<PluginRows>) {
        let mut s = self.lock_state();
        s.last_rows = Some(rows);
        self.changed.notify_all();
    }

    fn update_rows(&self, _plugin: &str, _rows: Arc<PluginRows>) {
        // Intermediate ctx.update() progress snapshots stay non-terminal in the harness so
        // wait_for_query resolves only on the final query reply.
    }

    fn follow_up(&self, _plugin: &str, follow_up: Option<FollowUp>, refresh: bool) {
        let mut s = self.lock_state();
        s.last_follow_up = Some((follow_up, refresh));
        self.changed.notify_all();
    }

    fn manifest(&self, _plugin: &str, _manifest: Arc<Manifest>) {}

    fn states_changed(&self) {
        let mut s = self.lock_state();
        s.states_gen += 1;
        self.changed.notify_all();
    }

    fn reaped(&self, _plugin: &str) {}

    fn query_failed(&self, _plugin: &str, query_no: u64) {
        let mut s = self.lock_state();
        s.query_failed = Some(query_no);
        self.changed.notify_all();
    }

    fn action_done(&self, _plugin: &str, end: ActionEnd) {
        let mut s = self.lock_state();
        s.action_end = Some(end);
        self.changed.notify_all();
    }

    fn menu(&self, _plugin: &str, menu: Arc<CheckedMenuBar>) {
        let mut s = self.lock_state();
        s.last_menu = Some(menu);
        self.changed.notify_all();
    }

    fn menu_failed(&self, _plugin: &str) {
        let mut s = self.lock_state();
        s.menu_failed = true;
        self.changed.notify_all();
    }
}

pub(crate) struct Session {
    _temp: TempDir,
    plugin_id: String,
    manifest: Manifest,
    overrides: Map<String, Value>,
    host: Box<dyn ProcessHost>,
    events: Arc<HarnessEvents>,
    log_dir: PathBuf,
    log_lines_seen: usize,
    next_query_no: u64,
    input_gen: u64,
    last_query_cut: Option<String>,
    last_rows: Vec<CheckedRow>,
}

/// Runs `flash harness [--box] [--token <text>] [--token-on-refresh <text>] [--net-fixture <file>] [--os macos|windows] <folder>` until stdin EOF.
pub fn run_harness(folder: &Path, options: HarnessOptions<'_>) -> i32 {
    let mut session = match Session::open(folder, options) {
        Ok(session) => session,
        Err(msg) => {
            eprintln!("flash harness: {msg}");
            return 2;
        }
    };

    let stdout = io::stdout();
    let mut out = stdout.lock();
    let hello = HarnessHello {
        harness: HarnessVersion,
        flash: env!("CARGO_PKG_VERSION").to_owned(),
    };
    if write_line(&mut out, &hello).is_err() {
        session.stop();
        return 0;
    }

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<HarnessRequest>(&line) {
            Ok(req) => session.handle(req),
            Err(err) => HarnessReply::Error(HarnessErrorReply {
                n: 0,
                error: format!("invalid request: {err}"),
            }),
        };
        if write_line(&mut out, &reply).is_err() {
            break;
        }
    }

    session.stop();
    0
}

impl Session {
    pub(crate) fn open(folder: &Path, options: HarnessOptions<'_>) -> Result<Session, String> {
        let manifest_res = if options.is_box {
            read_box_manifest(folder)
        } else {
            read_manifest(folder)
        };
        let manifest = manifest_res.map_err(|problem| format!("{problem:?}"))?;
        let judged_os = options.target_os.unwrap_or_else(Os::current);
        if !manifest.supports_os(judged_os) {
            return Err(format!("plugin does not support {}", judged_os.as_str()));
        }
        let abs_folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let temp = TempDir::new("flash-harness")
            .map_err(|_| "cannot create temporary folder".to_owned())?;
        let transport = prepare_transport(temp.path(), &manifest, options)?;

        let plugin_id = manifest.id.clone();
        let events = Arc::new(HarnessEvents::default());
        let host = build_harness_host(
            temp.path(),
            abs_folder,
            manifest.clone(),
            transport,
            Arc::clone(&events),
        );
        let log_dir = temp.path().join("logs").join("plugins");

        Ok(Session {
            _temp: temp,
            plugin_id,
            manifest,
            overrides: Map::new(),
            host: Box::new(host),
            events,
            log_dir,
            log_lines_seen: 0,
            next_query_no: 0,
            input_gen: 0,
            last_query_cut: None,
            last_rows: Vec::new(),
        })
    }

    pub(crate) fn stop(&self) {
        self.host.begin_stop();
        self.host.finish_stop(STOP_WAIT);
    }

    pub(crate) fn last_rows(&self) -> &[CheckedRow] {
        &self.last_rows
    }

    pub(crate) fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    fn effective_settings(&self) -> Map<String, Value> {
        let mut out = self.manifest.default_settings();
        for (k, v) in &self.overrides {
            out.insert(k.clone(), v.clone());
        }
        out
    }

    fn is_needs_setup(&self) -> bool {
        let effective = self.effective_settings();
        self.manifest
            .settings
            .iter()
            .any(|s| s.required && !effective.contains_key(&s.key))
    }

    fn current_status(&self) -> (HarnessPluginState, bool) {
        if self.is_needs_setup() {
            return (HarnessPluginState::NeedsSetup, false);
        }
        self.host
            .states()
            .into_iter()
            .find(|s| s.id == self.plugin_id)
            .map_or((HarnessPluginState::Off, false), |s| {
                (map_state(&s.state), s.running)
            })
    }

    pub(crate) fn handle(&mut self, req: HarnessRequest) -> HarnessReply {
        match req {
            HarnessRequest::Query { n, text } => self.handle_query(n, &text),
            HarnessRequest::Run { n, row, action } => self.handle_run(n, &row, action),
            HarnessRequest::Log { n } => HarnessReply::Log(HarnessLogReply {
                n,
                lines: self.read_new_log_lines(),
            }),
            HarnessRequest::State { n } => {
                let (state, running) = self.current_status();
                HarnessReply::State(HarnessStateReply { n, state, running })
            }
            HarnessRequest::Settings { n, values } => self.handle_settings(n, values),
            HarnessRequest::Menu { n, reason } => self.handle_menu(n, reason),
            HarnessRequest::Input {
                n,
                source,
                text,
                editable,
            } => self.handle_input(n, source, text, editable),
        }
    }

    fn handle_menu(&mut self, n: u64, reason: MenuReason) -> HarnessReply {
        {
            let mut s = self.events.lock_state();
            s.last_menu = None;
            s.menu_failed = false;
        }
        self.host.menu_refresh(&self.plugin_id, reason);
        let mut s = self.events.lock_state();
        loop {
            if let Some(checked) = s.last_menu.take() {
                return HarnessReply::Menu(HarnessMenuReply {
                    n,
                    menu: Some(checked_to_menu_bar(&checked)),
                    failed: None,
                });
            }
            if s.menu_failed {
                s.menu_failed = false;
                return HarnessReply::Menu(HarnessMenuReply {
                    n,
                    menu: None,
                    failed: Some(true),
                });
            }
            let state_epoch = s.states_gen;
            drop(s);
            let (state, _) = self.current_status();
            if state != HarnessPluginState::Ready {
                return HarnessReply::Menu(HarnessMenuReply {
                    n,
                    menu: None,
                    failed: Some(true),
                });
            }
            s = self.events.lock_state();
            if s.last_menu.is_some() || s.menu_failed || s.states_gen != state_epoch {
                continue;
            }
            s = self
                .events
                .changed
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn handle_input(
        &mut self,
        n: u64,
        source: Option<InputSource>,
        text: Option<String>,
        editable: Option<bool>,
    ) -> HarnessReply {
        match (source, text) {
            (None, None) => {
                self.host.set_input(&self.plugin_id, None);
                HarnessReply::Input(HarnessInputReply { n, failed: None })
            }
            (Some(src), Some(value)) => {
                let declared = self
                    .manifest
                    .permissions
                    .as_ref()
                    .is_some_and(|p| p.input.contains(&src));
                if !declared {
                    return HarnessReply::Input(HarnessInputReply {
                        n,
                        failed: Some(format!(
                            "manifest does not declare permissions.input \"{}\"",
                            src.as_str()
                        )),
                    });
                }
                if value.len() > PLUGIN_INPUT_MAX_BYTES {
                    return HarnessReply::Input(HarnessInputReply {
                        n,
                        failed: Some("input exceeds 256 KiB limit".to_owned()),
                    });
                }
                self.input_gen += 1;
                self.host.set_input(
                    &self.plugin_id,
                    Some(Arc::new(PluginInput {
                        generation: self.input_gen,
                        source: src,
                        text: Arc::from(value.as_str()),
                        not_editable: editable == Some(false),
                    })),
                );
                HarnessReply::Input(HarnessInputReply { n, failed: None })
            }
            _ => HarnessReply::Input(HarnessInputReply {
                n,
                failed: Some("input requires both source and text, or neither to clear".to_owned()),
            }),
        }
    }

    fn handle_settings(&mut self, n: u64, values: Map<String, Value>) -> HarnessReply {
        let mut next = self.overrides.clone();
        for (key, value) in values {
            let Some(desc) = self.manifest.settings.iter().find(|s| s.key == key) else {
                return HarnessReply::Settings(HarnessSettingsReply {
                    n,
                    failed: Some(format!("unknown setting \"{key}\"")),
                });
            };
            if value.is_null() {
                next.remove(&key);
            } else if let Err(refusal) = desc.accepts(&value) {
                return HarnessReply::Settings(HarnessSettingsReply {
                    n,
                    failed: Some(format!("{key}: {}", refusal.message())),
                });
            } else {
                next.insert(key, value);
            }
        }
        self.overrides = next;
        let effective = self.effective_settings();
        let secret_values: Vec<String> = self
            .manifest
            .settings
            .iter()
            .filter(|s| s.kind == flash_plugin_protocol::manifest::SettingKind::Secret)
            .filter_map(|s| {
                effective
                    .get(&s.key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .collect();
        self.host
            .settings_changed(&self.plugin_id, Arc::new(effective), secret_values);
        HarnessReply::Settings(HarnessSettingsReply { n, failed: None })
    }

    fn handle_query(&mut self, n: u64, text: &str) -> HarnessReply {
        let (state, _) = self.current_status();
        if state == HarnessPluginState::NeedsSetup {
            return HarnessReply::Query(HarnessQueryReply {
                n,
                rows: Vec::new(),
                ms: 0,
                state,
                failed: Some(HarnessFailed::Reason("needs setup".to_owned())),
            });
        }
        if state != HarnessPluginState::Ready {
            return HarnessReply::Query(HarnessQueryReply {
                n,
                rows: Vec::new(),
                ms: 0,
                state,
                failed: Some(HarnessFailed::Flag(true)),
            });
        }

        let cut = cut_query_text(text, false).to_owned();
        self.next_query_no += 1;
        let query_no = self.next_query_no;
        let started = Instant::now();
        {
            let mut s = self.events.lock_state();
            s.query_failed = None;
            s.last_rows = None;
        }
        if self.last_query_cut.as_deref() == Some(cut.as_str()) {
            self.host.refresh(&self.plugin_id, query_no);
        } else {
            self.last_query_cut = Some(cut);
            self.host.want(&self.plugin_id, query_no, text);
        }

        let (rows, failed, final_state) = self.wait_for_query(query_no);
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_rows.clone_from(&rows);
        HarnessReply::Query(HarnessQueryReply {
            n,
            rows: rows.into_iter().map(checked_to_row).collect(),
            ms,
            state: final_state,
            failed: failed.then_some(HarnessFailed::Flag(true)),
        })
    }

    fn wait_for_query(&self, query_no: u64) -> (Vec<CheckedRow>, bool, HarnessPluginState) {
        let mut s = self.events.lock_state();
        loop {
            if let Some(ref r) = s.last_rows
                && r.query_no == query_no
            {
                let failed = s.query_failed == Some(query_no);
                let rows = r.rows.rows.clone();
                drop(s);
                let (state, _) = self.current_status();
                return (rows, failed, state);
            }
            let state_epoch = s.states_gen;
            drop(s);
            let (state, _) = self.current_status();
            if state != HarnessPluginState::Ready {
                return (Vec::new(), true, state);
            }
            s = self.events.lock_state();
            if s.last_rows.as_ref().is_some_and(|r| r.query_no == query_no)
                || s.states_gen != state_epoch
            {
                continue;
            }
            s = self
                .events
                .changed
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn handle_run(&mut self, n: u64, row_id: &str, action_index: usize) -> HarnessReply {
        let Some(row) = self.last_rows.iter().find(|r| r.id == row_id).cloned() else {
            return HarnessReply::Error(HarnessErrorReply {
                n,
                error: "no such row".to_owned(),
            });
        };
        let Some(action) = row.actions.get(action_index).cloned() else {
            return HarnessReply::Error(HarnessErrorReply {
                n,
                error: "no such action".to_owned(),
            });
        };

        let (act_id, act_data) = match action {
            Action::Run { id, data, .. } => (id, data),
            non_run => {
                return HarnessReply::Run(HarnessRunReply {
                    n,
                    then: action_to_follow_up(non_run),
                    refresh: false,
                    rows: None,
                    failed: None,
                });
            }
        };

        let (state, _) = self.current_status();
        if state != HarnessPluginState::Ready {
            return HarnessReply::Run(HarnessRunReply {
                n,
                then: None,
                refresh: false,
                rows: None,
                failed: Some(true),
            });
        }

        {
            let mut s = self.events.lock_state();
            s.last_follow_up = None;
            s.action_end = None;
        }
        self.host.run(&self.plugin_id, row_id, &act_id, act_data);

        let (then, refresh, failed) = self.wait_for_action();
        let refreshed_rows = if refresh && !failed && self.last_query_cut.is_some() {
            self.next_query_no += 1;
            let qno = self.next_query_no;
            {
                let mut s = self.events.lock_state();
                s.query_failed = None;
                s.last_rows = None;
            }
            self.host.refresh(&self.plugin_id, qno);
            let (rows, _, _) = self.wait_for_query(qno);
            self.last_rows.clone_from(&rows);
            Some(rows.into_iter().map(checked_to_row).collect())
        } else {
            None
        };

        HarnessReply::Run(HarnessRunReply {
            n,
            then,
            refresh,
            rows: refreshed_rows,
            failed: failed.then_some(true),
        })
    }

    fn wait_for_action(&self) -> (Option<FollowUp>, bool, bool) {
        let mut s = self.events.lock_state();
        loop {
            if let Some(end) = s.action_end.take() {
                let (then, refresh) = s.last_follow_up.take().unwrap_or((None, false));
                return (then, refresh, end == ActionEnd::Failed);
            }
            let state_epoch = s.states_gen;
            drop(s);
            let (state, _) = self.current_status();
            if state != HarnessPluginState::Ready {
                return (None, false, true);
            }
            s = self.events.lock_state();
            if s.action_end.is_some() || s.states_gen != state_epoch {
                continue;
            }
            s = self
                .events
                .changed
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn read_new_log_lines(&mut self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.log_dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "log"))
            .collect();
        files.sort();
        let mut all_lines = Vec::new();
        for file in files {
            if let Ok(text) = fs::read_to_string(file) {
                all_lines.extend(text.lines().map(str::to_owned));
            }
        }
        if all_lines.len() <= self.log_lines_seen {
            return Vec::new();
        }
        let fresh = all_lines[self.log_lines_seen..].to_vec();
        self.log_lines_seen = all_lines.len();
        fresh
    }
}

fn checked_to_row(row: CheckedRow) -> Row {
    Row {
        id: row.id,
        title: row.title,
        subtitle: row.subtitle,
        accessory: row.accessory,
        image: row.image,
        start: row.start,
        end: row.end,
        all_day: row.all_day,
        section: row.section,
        icon: row.icon,
        badges: row.badges,
        detail: row.detail,
        metric: row
            .metric
            .map(|m| flash_plugin_protocol::rich_ui::RowMetric {
                value: m.value,
                progress: m.progress_permille.map(|p| f64::from(p) / 1000.0),
                tone: m.tone,
                series: m.sparkline.into_iter().map(f64::from).collect(),
            }),
        color: row.color,
        glyph: row.glyph,
        visual: None,
        cell: row.cell,
        indent: (row.indent > 0).then_some(row.indent),
        disclosure: (row.disclosure != flash_plugin_protocol::visuals::RowDisclosure::None)
            .then_some(row.disclosure),
        actions: Lenient::of(row.actions),
    }
}

fn action_to_follow_up(action: Action) -> Option<FollowUp> {
    match action {
        Action::OpenUrl { url, target, .. } => Some(FollowUp::OpenUrl { url, target }),
        Action::OpenFile { path, .. } => Some(FollowUp::OpenFile { path }),
        Action::RevealFile { path, .. } => Some(FollowUp::RevealFile { path }),
        Action::CopyText { text, .. } => Some(FollowUp::CopyText { text }),
        Action::PasteText { text, .. } => Some(FollowUp::PasteText { text }),
        Action::SetQuery { text, .. } => Some(FollowUp::SetQuery { text }),
        Action::OpenSettings { .. } => Some(FollowUp::OpenSettings),
        Action::CopyImage { path, .. } => Some(FollowUp::CopyImage { path }),
        Action::CopyFile { path, .. } => Some(FollowUp::CopyFile { path }),
        Action::Push { view, .. } => Some(FollowUp::Push { view }),
        Action::Run { .. } | Action::SaveFile { .. } => None,
    }
}

fn checked_to_menu_item(item: &CheckedMenuItem) -> MenuItem {
    match item {
        CheckedMenuItem::Item {
            title,
            subtitle,
            checked,
            disabled,
            action,
        } => MenuItem::Item {
            title: title.clone(),
            subtitle: subtitle.clone(),
            checked: *checked,
            disabled: *disabled,
            action: action.clone().map(|a| LenientObject(Ok(a))),
        },
        CheckedMenuItem::Section { title } => MenuItem::Section {
            title: title.clone(),
        },
        CheckedMenuItem::Separator => MenuItem::Separator {},
        CheckedMenuItem::Submenu { title, items } => MenuItem::Submenu {
            title: title.clone(),
            items: Lenient::of(items.iter().map(checked_to_menu_item).collect()),
        },
    }
}

fn checked_to_menu_bar(menu: &CheckedMenuBar) -> MenuBarResult {
    MenuBarResult {
        title: (!menu.title.is_empty()).then(|| menu.title.clone()),
        tooltip: (!menu.tooltip.is_empty()).then(|| menu.tooltip.clone()),
        items: Lenient::of(menu.items.iter().map(checked_to_menu_item).collect()),
        hidden: menu.hidden,
    }
}

fn map_state(state: &HostState) -> HarnessPluginState {
    match state {
        HostState::Ready => HarnessPluginState::Ready,
        HostState::Off => HarnessPluginState::Off,
        HostState::Crashed | HostState::StartFailed(_) => HarnessPluginState::Crashed,
        HostState::Changed => HarnessPluginState::Changed,
        HostState::Invalid(_) => HarnessPluginState::Invalid,
        HostState::NoNode => HarnessPluginState::NoNode,
        HostState::OldNode(_) => HarnessPluginState::OldNode,
        HostState::NoBuildForOs => HarnessPluginState::NoBuildForOs,
        HostState::Preparing => HarnessPluginState::Preparing,
        HostState::NoBox => HarnessPluginState::NoBox,
    }
}

fn write_line<T: serde::Serialize>(out: &mut impl Write, value: &T) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value).map_err(io::Error::other)?;
    out.write_all(b"\n")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use flash_plugin_protocol::rich_ui::ActionMeta;
    use flash_plugin_protocol::row::{Action, FollowUp, OpenUrlTarget};

    use super::action_to_follow_up;

    #[test]
    fn open_url_target_panel_serializes_in_harness_follow_up() {
        let follow_up = action_to_follow_up(Action::OpenUrl {
            title: "Open in Flash".to_owned(),
            destructive: false,
            url: "https://docs.rs/flash".to_owned(),
            target: OpenUrlTarget::Panel,
            meta: ActionMeta::default(),
        });
        assert_eq!(
            follow_up,
            Some(FollowUp::OpenUrl {
                url: "https://docs.rs/flash".to_owned(),
                target: OpenUrlTarget::Panel,
            })
        );
        let json = serde_json::to_string(&follow_up).expect("follow_up serializes");
        assert!(json.contains("\"target\":\"panel\""), "{json}");
    }
}
