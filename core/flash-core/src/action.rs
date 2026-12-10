//! What the app does for a picked row. The app owns all OS work; plugins only say
//! what to do.

use crate::abi::ActionKind;

/// True when `text` may stand in an LF-separated action payload field.
///
/// The apps split such payloads on LF, so a line break in a path or name would add a path or
/// shift text into the next field; no other control character belongs in one either.
#[must_use]
pub fn is_line_field(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

/// An action returned by `Core::activate`; new kinds are only appended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do.
    None,
    /// Open an application by its launch value (path on macOS, AUMID on Windows).
    OpenApp(String),
    /// Open a file by path.
    OpenFile(String),
    /// Open a URL.
    OpenUrl(String),
    /// Copy the text to the clipboard.
    CopyText(String),
    /// Paste the text into the frontmost app.
    PasteText(String),
    /// Run a named system command (`lock`, `sleep`, `empty_trash`, `restart`, `shut_down`,
    /// `log_out`, `screen_saver`, `sleep_displays`, `eject_all`, `volume_up`, `volume_down`,
    /// `toggle_mute`, `play_pause`, `next_track`, `previous_track`, `quit_all_apps`,
    /// `show_desktop`, `unhide_all_apps`, `toggle_hidden_files`, `wifi_on`, `wifi_off`,
    /// `wifi_toggle`, `toggle_dark_mode`).
    System(String),
    /// Show a named sub-list inside flash.
    ShowList(String),
    /// Paste the clipboard item with this hex id in all its formats.
    PasteClip(String),
    /// Paste a calculator result into the frontmost app: the copy form, never the grouped title
    /// (its own kind, so the app can tell it from a clip paste).
    PasteCalcResult(String),
    /// Show this absolute path selected in the OS file manager, without opening it.
    RevealFile(String),
    /// Run one of flash's own commands by name (`settings`, `whats_new`, `quit`, `reload_apps`).
    FlashCommand(String),
    /// Copy the clipboard item with this hex id in all its formats, without pasting.
    CopyClip(String),
    /// Open the sub-list named before the LF (`files`, `clipboard`) and search it for the text
    /// after the LF (may be empty); the panel stays.
    SearchList(String),
    /// Open an installed plugin's scope: the plugin id, an LF, then the text to search.
    OpenPlugin(String),
    /// Replace the search text in the current scope and search it.
    SetQuery(String),
    /// The plugin performs it; a plugin action event may follow.
    Pending,
    /// Show one line in the panel's status line while the panel stays.
    ShowMessage(String),
    /// Copy an image file to the clipboard; `arg` is `<png|gif|jpeg>\n<absolute path>`.
    CopyImage(String),
    /// Copy a file reference to the clipboard; `arg` is `<absolute path>`.
    CopyFile(String),
    /// Paste only the plain text of the clipboard item with this hex id; HTML and RTF are left out.
    PasteClipPlain(String),
    /// Run a core-managed program for this item key through `flash_program_run`.
    RunProgram(String),
    /// Ask the process identified by `"<pid>.<start_us>"` to quit cleanly.
    QuitProcess(String),
    /// Force-quit the process identified by `"<pid>.<start_us>"` at once.
    ForceQuitProcess(String),
    /// Set the default audio device; `arg` is `"output"` or `"input"`, LF, then the device UID.
    SetAudioDevice(String),
    /// Timer, pomodoro, or keep-awake state changed; app reconciles from `timer_list`.
    TimersChanged,
    /// Place the front window using the window command id (`left_half`, `7`).
    Window(String),
    /// Apply the saved window layout whose id is `arg`.
    WindowLayout(String),
    /// Copy the text marked confidential and restricted to the current device.
    CopyConcealed(String),
    /// Show the system colour sampler and report the picked sRGB colour back to the core.
    PickColor,
    /// Paste a generated or transformed result into the frontmost app with temporary-paste markers.
    PasteResult(String),
    /// Focus the open window whose token is `arg`.
    FocusWindow(String),
    /// Render the snippet template, paste it, and place the caret at `cursor_at`.
    PasteSnippet(String),
    /// Render the snippet template and copy it; `cursor_at` is ignored.
    CopySnippet(String),
    /// Press the menu bar item whose token is `arg`.
    PressMenuItem(String),
    /// Open the system's dictionary app at the word or phrase in `arg`.
    ShowDefinition(String),
    /// Open one or more paths with a named app (`mode LF app LF path (LF path)*`).
    OpenInApp(String),
    /// Open the output scope and run the shell command: `<run_key>\n<command>`.
    RunWithOutput(String),
    /// Open a terminal tab/window/command: `<id>\n<tab|window>\n<folder>\n<profile>\n<command>`.
    OpenTerminal(String),
    /// Hide the panel, then call `flash_secret_fetch` with `arg` (decimal request id).
    CopySecret(String),
    /// Turn the search field into a password field for provider `arg`; Enter calls `flash_passwords_unlock`.
    AskMasterPassword(String),
    /// Open target (after LF) with the application whose launch value is before LF.
    OpenWith(String),
    /// Collect arguments for quicklink `<id>` (before LF, first value after LF) and render it.
    OpenQuicklink(String),
    /// Paste clipboard item `<hex>` (before LF) in the format named after LF.
    PasteClipAs(String),
    /// Paste clipboard item `<hex>` in all its formats without recording it in history.
    PasteClipUnrecorded(String),
    /// Show a QR code for the text in `arg` (or the command's argument field when empty).
    ShowQrCode(String),
    /// Connect or disconnect a paired Bluetooth device: `"connect"|"disconnect"`, LF, address.
    SetBluetoothConnection(String),
    /// Join a Wi-Fi network by SSID using OS-held credentials.
    JoinWifiNetwork(String),
    /// Ask the OS once for Location access so Wi-Fi network names can be shown.
    AllowWifiNames,
    /// Hide the launcher and open Settings at the plugin whose id is the argument.
    OpenPluginSettings(String),
    /// The core queued a store background task named by the argument.
    StoreTask(String),
    /// Enter `Scope::StoreSource` for the plugin id in the argument.
    OpenStoreSource(String),
    /// Prompt for a plugin folder, prepare a publish draft off main, and open `"store-publish"`.
    PublishPlugin,
    /// Show page number after LF for plugin id before LF (`PLUGIN_ACTION` only); 0 returns to scope rows.
    ShowPage(String),
    /// Hide the launcher panel (`PLUGIN_ACTION` only).
    HidePanel,
    /// Save file at absolute path before LF with suggested name after LF, marking it downloaded.
    SaveFile(String),
    /// Open an app-object scope (`<list>\n<route>`), reading from the front app through `route`.
    OpenAppObjects(String),
    /// Create a plugin from template id before LF and name after LF; call `flash_plugin_create` off main.
    CreatePlugin(String),
    /// Toggle play/pause on the player identified by its token; the panel hides first.
    TogglePlayback(String),
    /// Open `arg` inside Flash's web panel; the launcher stays.
    OpenWebPanel(String),
    /// Perform a browser tab command (`switch|reload|close LF app LF window LF tab LF url`, or `allow LF app`).
    BrowserTab(String),
    /// Paste an image file (`"<type>\n<path>"`) into the front app as a temporary paste.
    PasteImage(String),
    /// Read screenshot folders and resolve the latest screenshot (`"paste"` or `"copy"`).
    LatestScreenshot(String),
    /// Core runs a calendar task (`"refresh"`). Panel stays open.
    CalendarTask(String),
    /// Open the native Calendar day/week window (optional event item key or empty).
    OpenCalendarWindow(String),
    /// Mark the reminder identified by its ephemeral token completed; panel stays open.
    CompleteReminder(String),
    /// Mark the reminder identified by its ephemeral token incomplete; panel stays open.
    ReopenReminder(String),
    /// Add a reminder with this title to the default list; panel hides immediately.
    AddReminder(String),
    /// Open the note identified by its ephemeral token in the notes app; panel hides first.
    ShowAppNote(String),
    /// Create a note with this text in the default folder and open it; panel hides first.
    CreateAppNote(String),
    /// Lock keyboard input with a fail-safe overlay (`⌘⌃U` / button / timeout) for cleaning.
    CleanKeyboard,
    /// Open the floating Notes & Tasks window (`arg`: note id, `"new"`, `"tab:tasks"`, `"task:<id>"`, or empty).
    OpenFlashNotesWindow(String),
    /// Quick-added a local Flash task (`arg`: created task id); panel stays open and refreshes.
    QuickAddFlashTask(String),
}

impl Action {
    /// The ABI kind of this action.
    #[must_use]
    pub fn kind(&self) -> ActionKind {
        match self {
            Action::None => ActionKind::None,
            Action::OpenApp(_) => ActionKind::OpenApp,
            Action::OpenFile(_) => ActionKind::OpenFile,
            Action::OpenUrl(_) => ActionKind::OpenUrl,
            Action::CopyText(_) => ActionKind::CopyText,
            Action::PasteText(_) => ActionKind::PasteText,
            Action::System(_) => ActionKind::System,
            Action::ShowList(_) => ActionKind::ShowList,
            Action::SearchList(_) => ActionKind::SearchList,
            Action::PasteClip(_) => ActionKind::PasteClip,
            Action::PasteCalcResult(_) => ActionKind::PasteCalcResult,
            Action::RevealFile(_) => ActionKind::RevealFile,
            Action::FlashCommand(_) => ActionKind::FlashCommand,
            Action::CopyClip(_) => ActionKind::CopyClip,
            Action::OpenPlugin(_) => ActionKind::OpenPlugin,
            Action::SetQuery(_) => ActionKind::SetQuery,
            Action::Pending => ActionKind::Pending,
            Action::ShowMessage(_) => ActionKind::ShowMessage,
            Action::CopyImage(_) => ActionKind::CopyImage,
            Action::CopyFile(_) => ActionKind::CopyFile,
            Action::PasteClipPlain(_) => ActionKind::PasteClipPlain,
            Action::RunProgram(_) => ActionKind::RunProgram,
            Action::QuitProcess(_) => ActionKind::QuitProcess,
            Action::ForceQuitProcess(_) => ActionKind::ForceQuitProcess,
            Action::SetAudioDevice(_) => ActionKind::SetAudioDevice,
            Action::TimersChanged => ActionKind::TimersChanged,
            Action::Window(_) => ActionKind::Window,
            Action::WindowLayout(_) => ActionKind::WindowLayout,
            Action::CopyConcealed(_) => ActionKind::CopyConcealed,
            Action::PickColor => ActionKind::PickColor,
            Action::PasteResult(_) => ActionKind::PasteResult,
            Action::FocusWindow(_) => ActionKind::FocusWindow,
            Action::PasteSnippet(_) => ActionKind::PasteSnippet,
            Action::CopySnippet(_) => ActionKind::CopySnippet,
            Action::PressMenuItem(_) => ActionKind::PressMenuItem,
            Action::ShowDefinition(_) => ActionKind::ShowDefinition,
            Action::OpenInApp(_) => ActionKind::OpenInApp,
            Action::RunWithOutput(_) => ActionKind::RunWithOutput,
            Action::OpenTerminal(_) => ActionKind::OpenTerminal,
            Action::CopySecret(_) => ActionKind::CopySecret,
            Action::AskMasterPassword(_) => ActionKind::AskMasterPassword,
            Action::OpenWith(_) => ActionKind::OpenWith,
            Action::OpenQuicklink(_) => ActionKind::OpenQuicklink,
            Action::PasteClipAs(_) => ActionKind::PasteClipAs,
            Action::PasteClipUnrecorded(_) => ActionKind::PasteClipUnrecorded,
            Action::ShowQrCode(_) => ActionKind::ShowQrCode,
            Action::SetBluetoothConnection(_) => ActionKind::SetBluetoothConnection,
            Action::JoinWifiNetwork(_) => ActionKind::JoinWifiNetwork,
            Action::AllowWifiNames => ActionKind::AllowWifiNames,
            Action::OpenPluginSettings(_) => ActionKind::OpenPluginSettings,
            Action::StoreTask(_) => ActionKind::StoreTask,
            Action::OpenStoreSource(_) => ActionKind::OpenStoreSource,
            Action::PublishPlugin => ActionKind::PublishPlugin,
            Action::ShowPage(_) => ActionKind::ShowPage,
            Action::HidePanel => ActionKind::HidePanel,
            Action::SaveFile(_) => ActionKind::SaveFile,
            Action::OpenAppObjects(_) => ActionKind::OpenAppObjects,
            Action::CreatePlugin(_) => ActionKind::CreatePlugin,
            Action::TogglePlayback(_) => ActionKind::TogglePlayback,
            Action::OpenWebPanel(_) => ActionKind::OpenWebPanel,
            Action::BrowserTab(_) => ActionKind::BrowserTab,
            Action::PasteImage(_) => ActionKind::PasteImage,
            Action::LatestScreenshot(_) => ActionKind::LatestScreenshot,
            Action::CalendarTask(_) => ActionKind::CalendarTask,
            Action::OpenCalendarWindow(_) => ActionKind::OpenCalendarWindow,
            Action::CompleteReminder(_) => ActionKind::CompleteReminder,
            Action::ReopenReminder(_) => ActionKind::ReopenReminder,
            Action::AddReminder(_) => ActionKind::AddReminder,
            Action::ShowAppNote(_) => ActionKind::ShowAppNote,
            Action::CreateAppNote(_) => ActionKind::CreateAppNote,
            Action::CleanKeyboard => ActionKind::CleanKeyboard,
            Action::OpenFlashNotesWindow(_) => ActionKind::OpenFlashNotesWindow,
            Action::QuickAddFlashTask(_) => ActionKind::QuickAddFlashTask,
        }
    }

    /// The text argument; empty for [`Action::None`].
    #[must_use]
    pub fn into_arg(self) -> String {
        match self {
            Action::None
            | Action::Pending
            | Action::TimersChanged
            | Action::PickColor
            | Action::AllowWifiNames
            | Action::PublishPlugin
            | Action::HidePanel
            | Action::CleanKeyboard => String::new(),
            Action::OpenApp(s)
            | Action::OpenFile(s)
            | Action::OpenUrl(s)
            | Action::CopyText(s)
            | Action::PasteText(s)
            | Action::System(s)
            | Action::ShowList(s)
            | Action::SearchList(s)
            | Action::PasteClip(s)
            | Action::PasteCalcResult(s)
            | Action::RevealFile(s)
            | Action::FlashCommand(s)
            | Action::CopyClip(s)
            | Action::OpenPlugin(s)
            | Action::SetQuery(s)
            | Action::ShowMessage(s)
            | Action::CopyImage(s)
            | Action::CopyFile(s)
            | Action::PasteClipPlain(s)
            | Action::RunProgram(s)
            | Action::QuitProcess(s)
            | Action::ForceQuitProcess(s)
            | Action::SetAudioDevice(s)
            | Action::Window(s)
            | Action::WindowLayout(s)
            | Action::CopyConcealed(s)
            | Action::PasteResult(s)
            | Action::FocusWindow(s)
            | Action::PasteSnippet(s)
            | Action::CopySnippet(s)
            | Action::PressMenuItem(s)
            | Action::ShowDefinition(s)
            | Action::OpenInApp(s)
            | Action::RunWithOutput(s)
            | Action::OpenTerminal(s)
            | Action::CopySecret(s)
            | Action::AskMasterPassword(s)
            | Action::OpenWith(s)
            | Action::OpenQuicklink(s)
            | Action::PasteClipAs(s)
            | Action::PasteClipUnrecorded(s)
            | Action::ShowQrCode(s)
            | Action::SetBluetoothConnection(s)
            | Action::JoinWifiNetwork(s)
            | Action::OpenPluginSettings(s)
            | Action::StoreTask(s)
            | Action::OpenStoreSource(s)
            | Action::ShowPage(s)
            | Action::SaveFile(s)
            | Action::OpenAppObjects(s)
            | Action::CreatePlugin(s)
            | Action::TogglePlayback(s)
            | Action::OpenWebPanel(s)
            | Action::BrowserTab(s)
            | Action::PasteImage(s)
            | Action::LatestScreenshot(s)
            | Action::CalendarTask(s)
            | Action::OpenCalendarWindow(s)
            | Action::CompleteReminder(s)
            | Action::ReopenReminder(s)
            | Action::AddReminder(s)
            | Action::ShowAppNote(s)
            | Action::CreateAppNote(s)
            | Action::OpenFlashNotesWindow(s)
            | Action::QuickAddFlashTask(s) => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Action;
    use crate::abi::ActionKind;

    fn assert_all(all: impl IntoIterator<Item = (Action, ActionKind, &'static str)>) {
        for (action, kind, arg) in all {
            assert_eq!(action.kind(), kind);
            assert_eq!(action.into_arg(), arg);
        }
    }

    #[test]
    fn kind_and_arg() {
        assert_all([
            (Action::None, ActionKind::None, ""),
            (Action::OpenApp("a".into()), ActionKind::OpenApp, "a"),
            (Action::OpenFile("f".into()), ActionKind::OpenFile, "f"),
            (Action::OpenUrl("u".into()), ActionKind::OpenUrl, "u"),
            (Action::CopyText("c".into()), ActionKind::CopyText, "c"),
            (Action::PasteText("p".into()), ActionKind::PasteText, "p"),
            (Action::System("lock".into()), ActionKind::System, "lock"),
            (Action::ShowList("l".into()), ActionKind::ShowList, "l"),
            (
                Action::SearchList("files\nx".into()),
                ActionKind::SearchList,
                "files\nx",
            ),
            (Action::PasteClip("ab".into()), ActionKind::PasteClip, "ab"),
            (
                Action::PasteCalcResult("14".into()),
                ActionKind::PasteCalcResult,
                "14",
            ),
            (
                Action::RevealFile("/a".into()),
                ActionKind::RevealFile,
                "/a",
            ),
            (
                Action::FlashCommand("quit".into()),
                ActionKind::FlashCommand,
                "quit",
            ),
            (Action::CopyClip("ab".into()), ActionKind::CopyClip, "ab"),
            (
                Action::OpenPlugin("me/x\nrust".into()),
                ActionKind::OpenPlugin,
                "me/x\nrust",
            ),
            (Action::SetQuery("q".into()), ActionKind::SetQuery, "q"),
            (Action::Pending, ActionKind::Pending, ""),
            (
                Action::ShowMessage("Done".into()),
                ActionKind::ShowMessage,
                "Done",
            ),
            (
                Action::CopyImage("png\n/a.png".into()),
                ActionKind::CopyImage,
                "png\n/a.png",
            ),
            (
                Action::CopyFile("/a.txt".into()),
                ActionKind::CopyFile,
                "/a.txt",
            ),
        ]);
    }

    #[test]
    fn kind_and_arg_extended() {
        assert_all([
            (
                Action::PasteClipPlain("ab".into()),
                ActionKind::PasteClipPlain,
                "ab",
            ),
            (
                Action::RunProgram("apple_shortcuts:abc".into()),
                ActionKind::RunProgram,
                "apple_shortcuts:abc",
            ),
            (
                Action::QuitProcess("42.1000".into()),
                ActionKind::QuitProcess,
                "42.1000",
            ),
            (
                Action::ForceQuitProcess("42.1000".into()),
                ActionKind::ForceQuitProcess,
                "42.1000",
            ),
            (
                Action::SetAudioDevice("output\nuid-1".into()),
                ActionKind::SetAudioDevice,
                "output\nuid-1",
            ),
            (Action::TimersChanged, ActionKind::TimersChanged, ""),
            (
                Action::Window("left_half".into()),
                ActionKind::Window,
                "left_half",
            ),
            (
                Action::WindowLayout("1".into()),
                ActionKind::WindowLayout,
                "1",
            ),
            (
                Action::CopyConcealed("secret".into()),
                ActionKind::CopyConcealed,
                "secret",
            ),
            (Action::PickColor, ActionKind::PickColor, ""),
            (
                Action::PasteResult("42".into()),
                ActionKind::PasteResult,
                "42",
            ),
            (
                Action::FocusWindow("w1".into()),
                ActionKind::FocusWindow,
                "w1",
            ),
            (
                Action::PasteSnippet("{date}".into()),
                ActionKind::PasteSnippet,
                "{date}",
            ),
            (
                Action::CopySnippet("{date}".into()),
                ActionKind::CopySnippet,
                "{date}",
            ),
            (
                Action::PressMenuItem("m1".into()),
                ActionKind::PressMenuItem,
                "m1",
            ),
            (
                Action::ShowDefinition("serendipity".into()),
                ActionKind::ShowDefinition,
                "serendipity",
            ),
            (
                Action::RunWithOutput("shell:run.1\necho hi".into()),
                ActionKind::RunWithOutput,
                "shell:run.1\necho hi",
            ),
            (
                Action::OpenTerminal("terminal\ntab\n/tmp\n\n".into()),
                ActionKind::OpenTerminal,
                "terminal\ntab\n/tmp\n\n",
            ),
            (
                Action::BrowserTab("switch\ncom.apple.Safari\n1\n2\nhttps://example.com".into()),
                ActionKind::BrowserTab,
                "switch\ncom.apple.Safari\n1\n2\nhttps://example.com",
            ),
            (
                Action::PasteImage("png\n/tmp/shot.png".into()),
                ActionKind::PasteImage,
                "png\n/tmp/shot.png",
            ),
            (
                Action::LatestScreenshot("paste".into()),
                ActionKind::LatestScreenshot,
                "paste",
            ),
        ]);
    }

    #[test]
    fn kind_and_arg_reminders() {
        assert_all([
            (
                Action::CompleteReminder("r1".into()),
                ActionKind::CompleteReminder,
                "r1",
            ),
            (
                Action::ReopenReminder("r1".into()),
                ActionKind::ReopenReminder,
                "r1",
            ),
            (
                Action::AddReminder("Buy milk".into()),
                ActionKind::AddReminder,
                "Buy milk",
            ),
        ]);
    }

    #[test]
    fn kind_and_arg_app_notes() {
        assert_all([
            (
                Action::ShowAppNote("n1".into()),
                ActionKind::ShowAppNote,
                "n1",
            ),
            (
                Action::CreateAppNote("Meeting notes".into()),
                ActionKind::CreateAppNote,
                "Meeting notes",
            ),
            (Action::CleanKeyboard, ActionKind::CleanKeyboard, ""),
        ]);
    }
}
