//! Executes `flash_core::Action` values on Linux, reporting unsupported actions clearly.

use std::path::Path;
use std::process::{Command, Stdio};

use flash_core::Action;
use gtk4::gdk;

use crate::desktop;

/// Outcome returned after executing a core action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionOutcome {
    Hide,
    /// The plugin answers later; the panel stays as it is until then.
    Pending,
    Status(String),
    CopyText(String),
    CopyConcealed(String),
    PasteText(String),
    CopyClip {
        id: String,
        plain: bool,
    },
    PasteClip {
        id: String,
        plain: bool,
    },
    PasteClipAs {
        id: String,
        format: String,
    },
    PasteClipUnrecorded {
        id: String,
    },
    ShowQrCode(String),
    Snippet {
        template: String,
        paste: bool,
    },
    OpenQuicklink {
        id: i64,
        first_arg: String,
    },
    OpenWith {
        launch: String,
        target: String,
    },
    OpenInApp(String),
    OpenTerminal(String),
    RunWithOutput {
        run_key: String,
        command: String,
    },
    RunProgram(String),
    TimersChanged,
    CleanKeyboard,
    EnterScope {
        scope_name: String,
        query: String,
    },
    FocusWindow(String),
    WindowCommand(String),
    WindowLayout(i64),
    ConfirmQuitAll,
    ConfirmEndProcess {
        identity: String,
        name: String,
        force: bool,
    },
    SetAudioDevice {
        is_output: bool,
        name: String,
    },
    TogglePlayback(String),
    SetBluetoothConnection {
        address: String,
        connect: bool,
    },
    JoinWifiNetwork(String),
    OpenAudioMixer,
    ToggleMicMute,
    OpenBluetoothHud,
    ToggleTrayMonitor,
    MediaSystem(String),
    SetQuery(String),
    OpenSettings,
    OpenWhatsNew,
    OpenPlugin {
        id: String,
        query: String,
    },
    OpenPluginSettings(String),
    OpenStoreSource(String),
    StoreTask,
    PublishPlugin,
    ShowPage {
        plugin: String,
        page_no: u32,
    },
    SaveFile {
        path: String,
        suggested: String,
    },
    CreatePlugin {
        template_id: String,
        name: String,
    },
    OpenNotesWindow(String),
    OpenNotesDaily,
    OpenCalendarWindow(String),
    CalendarTask(String),
    OpenFloating(crate::floating::FloatingKind),
    OpenTool(String),
    CopySecret(String),
    AskMasterPassword,
    OpenWebPanel(String),
    OpenMigrator,
    FocusCommand(String),
    OpenSettingsPage(String),
    PackageInfo(String),
    TaskAdded(String),
    Capture(crate::capture::CaptureMode),
    LatestScreenshot(String),
    PasteImage(String),
    CopyImage(String),
    PickColor,
    ScreenDraw,
    ScreenOcr,
    ColorLoupe,
    ScreenRecorder,
    PinOverlay,
    ScreenRuler,
    Dictate,
    DictateToNote,
    DictationHistory,
    DictationVocabulary,
    VoiceNote,
    QuitApp,
    ReloadApps,
}

/// Runs `action` on Linux. Unsupported actions always return a plain user-facing message.
pub fn execute(action: Action, _display: Option<&gdk::Display>) -> ActionOutcome {
    match action {
        Action::None => ActionOutcome::Status("Nothing to run for this item.".to_owned()),
        Action::OpenApp(path) => match desktop::launch_desktop_file(Path::new(&path)) {
            Ok(()) => ActionOutcome::Hide,
            Err(msg) => ActionOutcome::Status(msg),
        },
        Action::OpenFile(path) | Action::OpenUrl(path) => spawn_xdg_open(&path),
        Action::RevealFile(path) => match crate::files_hub::reveal_in_file_manager(&path) {
            Ok(()) => ActionOutcome::Hide,
            Err(msg) => ActionOutcome::Status(msg),
        },
        Action::CopyText(text) => ActionOutcome::CopyText(text),
        Action::CopyConcealed(text) => ActionOutcome::CopyConcealed(text),
        Action::ShowQrCode(text) => ActionOutcome::ShowQrCode(text),
        Action::RunWithOutput(payload) => {
            let (run_key, command) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(k, c)| (k, c));
            ActionOutcome::RunWithOutput {
                run_key: run_key.to_owned(),
                command: command.to_owned(),
            }
        }
        Action::OpenTerminal(payload) => ActionOutcome::OpenTerminal(payload),
        Action::OpenInApp(payload) => ActionOutcome::OpenInApp(payload),
        Action::RunProgram(key) => {
            if let Some(mode) = crate::capture::CaptureMode::from_program_key(&key) {
                ActionOutcome::Capture(mode)
            } else {
                ActionOutcome::RunProgram(key)
            }
        }
        Action::LatestScreenshot(arg) => ActionOutcome::LatestScreenshot(arg),
        Action::PasteImage(payload) => ActionOutcome::PasteImage(payload),
        Action::CopyImage(payload) => ActionOutcome::CopyImage(payload),
        Action::PickColor => ActionOutcome::PickColor,
        Action::TimersChanged => ActionOutcome::TimersChanged,
        Action::CleanKeyboard => ActionOutcome::CleanKeyboard,
        Action::PasteText(text) | Action::PasteCalcResult(text) | Action::PasteResult(text) => {
            ActionOutcome::PasteText(text)
        }
        Action::CopyClip(id) => ActionOutcome::CopyClip { id, plain: false },
        Action::PasteClip(id) => ActionOutcome::PasteClip { id, plain: false },
        Action::PasteClipPlain(id) => ActionOutcome::PasteClip { id, plain: true },
        Action::PasteClipAs(payload) => {
            let (id, fmt) = payload
                .split_once('\n')
                .map_or((payload.as_str(), "plain"), |(i, f)| (i, f));
            ActionOutcome::PasteClipAs {
                id: id.to_owned(),
                format: fmt.to_owned(),
            }
        }
        Action::PasteClipUnrecorded(id) => ActionOutcome::PasteClipUnrecorded { id },
        Action::PasteSnippet(template) => ActionOutcome::Snippet {
            template,
            paste: true,
        },
        Action::CopySnippet(template) => ActionOutcome::Snippet {
            template,
            paste: false,
        },
        Action::OpenQuicklink(payload) => {
            let (raw_id, first_arg) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(i, a)| (i, a));
            let id_str = raw_id.strip_suffix(":alt").unwrap_or(raw_id);
            match id_str.parse::<i64>() {
                Ok(id) => ActionOutcome::OpenQuicklink {
                    id,
                    first_arg: first_arg.to_owned(),
                },
                Err(_) => ActionOutcome::Status("Invalid quicklink identifier.".to_owned()),
            }
        }
        Action::OpenWith(payload) => {
            let (launch, target) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(l, t)| (l, t));
            ActionOutcome::OpenWith {
                launch: launch.to_owned(),
                target: target.to_owned(),
            }
        }
        Action::ShowList(name) => ActionOutcome::EnterScope {
            scope_name: name,
            query: String::new(),
        },
        Action::FocusWindow(token) => ActionOutcome::FocusWindow(token),
        Action::Window(cmd_id) => ActionOutcome::WindowCommand(cmd_id),
        Action::WindowLayout(raw_id) => match raw_id.parse::<i64>() {
            Ok(id) => ActionOutcome::WindowLayout(id),
            Err(_) => ActionOutcome::Status("Invalid window layout identifier.".to_owned()),
        },
        Action::SearchList(payload) => {
            let (scope, query) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(s, q)| (s, q));
            ActionOutcome::EnterScope {
                scope_name: scope.to_owned(),
                query: query.to_owned(),
            }
        }
        Action::SetQuery(text) => ActionOutcome::SetQuery(text),
        Action::ShowMessage(msg) => ActionOutcome::Status(msg),
        Action::QuitProcess(identity) => ActionOutcome::ConfirmEndProcess {
            identity,
            name: "process".to_owned(),
            force: false,
        },
        Action::ForceQuitProcess(identity) => ActionOutcome::ConfirmEndProcess {
            identity,
            name: "process".to_owned(),
            force: true,
        },
        Action::SetAudioDevice(payload) => {
            let (dir, name) = payload
                .split_once('\n')
                .map_or(("output", payload.as_str()), |(d, n)| (d, n));
            ActionOutcome::SetAudioDevice {
                is_output: dir != "input",
                name: name.to_owned(),
            }
        }
        Action::TogglePlayback(token) => ActionOutcome::TogglePlayback(token),
        Action::SetBluetoothConnection(payload) => {
            let (op, addr) = payload
                .split_once('\n')
                .map_or(("connect", payload.as_str()), |(o, a)| (o, a));
            ActionOutcome::SetBluetoothConnection {
                address: addr.to_owned(),
                connect: op != "disconnect",
            }
        }
        Action::JoinWifiNetwork(ssid) => ActionOutcome::JoinWifiNetwork(ssid),
        Action::AllowWifiNames => {
            ActionOutcome::Status("Wi-Fi names do not require Location access on Linux.".to_owned())
        }
        Action::FlashCommand(cmd) => match cmd.as_str() {
            "quit" => ActionOutcome::QuitApp,
            "reload_apps" => ActionOutcome::ReloadApps,
            "settings" => ActionOutcome::OpenSettings,
            "notes_daily" => ActionOutcome::OpenNotesDaily,
            "quick_checklist" => {
                ActionOutcome::OpenFloating(crate::floating::FloatingKind::Checklist)
            }
            "world_clock" => ActionOutcome::OpenFloating(crate::floating::FloatingKind::WorldClock),
            "floating_timer" => ActionOutcome::OpenFloating(crate::floating::FloatingKind::Timer),
            "audio_mixer" => ActionOutcome::OpenAudioMixer,
            "mic_mute" => ActionOutcome::ToggleMicMute,
            "bluetooth_hud" => ActionOutcome::OpenBluetoothHud,
            "menubar_monitor" => ActionOutcome::ToggleTrayMonitor,
            "screen_draw" => ActionOutcome::ScreenDraw,
            "screen_ocr" => ActionOutcome::ScreenOcr,
            "color_loupe" => ActionOutcome::ColorLoupe,
            "screen_recorder" => ActionOutcome::ScreenRecorder,
            "pin_overlay" => ActionOutcome::PinOverlay,
            "screen_ruler" => ActionOutcome::ScreenRuler,
            "whats_new" => ActionOutcome::OpenWhatsNew,
            other => crate::dictation::outcome_for_command(other)
                .or_else(|| crate::tools::outcome_for_command(other))
                .or_else(|| crate::integrations::outcome_for_command(other))
                .unwrap_or_else(|| {
                    ActionOutcome::Status(format!(
                        "Command \"{other}\" is not available on Linux yet."
                    ))
                }),
        },
        Action::System(cmd) if cmd == "quit_all_apps" => ActionOutcome::ConfirmQuitAll,
        Action::System(cmd)
            if matches!(
                cmd.as_str(),
                "volume_up"
                    | "volume_down"
                    | "toggle_mute"
                    | "play_pause"
                    | "next_track"
                    | "previous_track"
                    | "wifi_on"
                    | "wifi_off"
                    | "wifi_toggle"
            ) =>
        {
            ActionOutcome::MediaSystem(cmd)
        }
        Action::System(cmd) => match crate::system_cmds::execute(&cmd) {
            Ok(None) => ActionOutcome::Hide,
            Ok(Some(msg)) => ActionOutcome::Status(msg),
            Err(msg) => ActionOutcome::Status(msg),
        },
        Action::OpenFlashNotesWindow(target) => ActionOutcome::OpenNotesWindow(target),
        Action::OpenPlugin(payload) => {
            let (id, query) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(i, q)| (i, q));
            ActionOutcome::OpenPlugin {
                id: id.to_owned(),
                query: query.to_owned(),
            }
        }
        Action::OpenPluginSettings(id) => ActionOutcome::OpenPluginSettings(id),
        Action::OpenStoreSource(id) => ActionOutcome::OpenStoreSource(id),
        Action::StoreTask(_) => ActionOutcome::StoreTask,
        Action::PublishPlugin => ActionOutcome::PublishPlugin,
        Action::ShowPage(payload) => {
            let (plugin, no_str) = payload
                .split_once('\n')
                .map_or((payload.as_str(), "0"), |(p, n)| (p, n));
            ActionOutcome::ShowPage {
                plugin: plugin.to_owned(),
                page_no: no_str.parse().unwrap_or(0),
            }
        }
        Action::SaveFile(payload) => {
            let (path, suggested) = payload
                .split_once('\n')
                .map_or((payload.as_str(), "download"), |(p, s)| (p, s));
            ActionOutcome::SaveFile {
                path: path.to_owned(),
                suggested: suggested.to_owned(),
            }
        }
        Action::CreatePlugin(payload) => {
            let (template_id, name) = payload
                .split_once('\n')
                .map_or((payload.as_str(), ""), |(t, n)| (t, n));
            ActionOutcome::CreatePlugin {
                template_id: template_id.to_owned(),
                name: name.to_owned(),
            }
        }
        Action::OpenCalendarWindow(key) => ActionOutcome::OpenCalendarWindow(key),
        Action::CalendarTask(op) => ActionOutcome::CalendarTask(op),
        Action::QuickAddFlashTask(id) => ActionOutcome::TaskAdded(id),
        Action::CopySecret(arg) => ActionOutcome::CopySecret(arg),
        Action::AskMasterPassword(_) => ActionOutcome::AskMasterPassword,
        Action::OpenWebPanel(url) => ActionOutcome::OpenWebPanel(url),
        Action::HidePanel => ActionOutcome::Hide,
        Action::Pending => ActionOutcome::Pending,
        other => ActionOutcome::Status(format!(
            "Action \"{:?}\" is not available on Linux yet.",
            other.kind()
        )),
    }
}

pub fn spawn_xdg_open_url(target: &str) -> bool {
    Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| {
            // Waited for on its own thread: an unwaited child stays as a zombie while Flash runs.
            std::thread::spawn(move || child.wait());
        })
        .is_ok()
}

fn spawn_xdg_open(target: &str) -> ActionOutcome {
    if spawn_xdg_open_url(target) {
        ActionOutcome::Hide
    } else {
        ActionOutcome::Status("Failed to open target.".to_owned())
    }
}
