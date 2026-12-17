//! Built-in commands: the system commands, the way into clipboard history and flash's own rows
//! (settings, release notes, quit, reload apps). The core only names them; the app performs the
//! action, so the core never touches the OS.

mod extra_defs;
mod groups;
mod m3_defs;
mod m4_defs;
mod m5_defs;
mod m7_defs;
mod m8_defs;
mod pack16_a_defs;
mod pack16_b_defs;
mod pack16_c_defs;
mod pack16_d_defs;
mod pack16_e_defs;
mod pack16_f_defs;
mod pack16_g_defs;
mod pack30_a_defs;
mod pack30_b_defs;
mod pack30_c_defs;
mod pack30_d_defs;
mod pack36_a_defs;
mod pack36_b_defs;
mod pack36_c_defs;
mod pack36_d_defs;
mod pack36_e_defs;
mod pack36_f_defs;
mod personal_defs;
mod sparks_defs;
mod table;
mod table_mac;
mod table_win;
mod tools_defs;

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, KeySource, Query, Sink, push_alias_hits, search_source};

use crate::abi::{Pick, PluginId, RecordKind};
use crate::action::Action;
use crate::calendar::CalendarService;
use crate::calendar::window::{
    join_next_subtitle, my_schedule_subtitle, next_joinable_meeting_today,
};
use crate::clock::CoreClock;
use crate::devtools::random::RandomStream;
use crate::devtools::uuid::{UuidCase, generate_v4, generate_v7};
use crate::error::Error;
use crate::front_app::{FrontApp, FrontAppKind, FrontNeed};
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::clipboard::ClipboardPlugin;
use crate::plugins::paste_stack::PasteStackState;
use crate::plugins::projects::IntegrationPresence;
use crate::plugins::snippets::ArgumentSpec;
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, ActionsOut, ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction,
    RowActionKind, RowPlace, SET_HOTKEY, Shortcut, shortcuts_of,
};

use groups::CommandGroup;
pub(crate) use groups::{CommandGroups, command_groups};
pub(crate) use m4_defs::CustomAiCommandEntry;

use table::{COMMANDS, EMPTY_TRASH, RUN_COMMAND, command};
#[cfg(test)]
pub(crate) use table::{MAC_COMMANDS, MAC_COUNT, WINDOWS_COMMANDS, WINDOWS_COUNT};

/// Which UUID version a generator command produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Generator {
    /// RFC 9562 random UUID v4.
    UuidV4,
    /// RFC 9562 Unix-timestamp-ordered UUID v7.
    UuidV7,
}

/// Which paste-sequence step a clipboard sequence command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SequenceStep {
    Next,
    Reset,
}

/// What a command does when picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommandAction {
    /// A named system command the app runs.
    System(&'static str),
    /// A sub-list inside flash; `"clipboard"` is the clipboard scope, `"files"` the files scope.
    ShowList(&'static str),
    /// One of flash's own commands, run by the app itself.
    Flash(&'static str),
    /// Generate a fresh value on activation and copy it.
    Generate(Generator),
    /// Open the system colour sampler.
    PickColor,
    /// Replace the search query in the current scope.
    SetQuery(&'static str),
    /// Advance or reset the clipboard paste sequence.
    PasteSequence(SequenceStep),
    /// Open the QR code view using the command's argument field value.
    ShowQrCode,
    /// Queue a store background task (e.g. `"check"`).
    StoreTask(&'static str),
    /// Prompt for a plugin folder, prepare a publish draft off main, and open `"store-publish"`.
    PublishPlugin,
    /// Open an app-object scope (`<list>\n<route>`) routed by the held front-app kind.
    AppObjects(&'static str),
    /// Resolve the latest screenshot (`"paste"` or `"copy"`).
    LatestScreenshot(&'static str),
    /// Run a built-in core-managed program key (`capture:area`, etc.).
    RunProgram(&'static str),
    /// Open the native Calendar day/week window.
    OpenCalendarWindow,
    /// Join the next meeting today with a video link, else open My Schedule.
    JoinNextMeeting,
    /// Open the native Create Event form page (`native.calendar`).
    CreateCalendarEvent,
    /// Engage the Clean Keyboard lock overlay.
    CleanKeyboard,
    /// Open the floating Markdown Notes & Tasks window.
    OpenFlashNotesWindow,
    /// Pop and paste the next item from the RAM-only paste stack.
    PasteStackNext,
}

#[derive(Clone, Copy)]
struct CommandDeps<'a> {
    front_app: &'a FrontApp,
    random: Option<&'a RandomStream>,
    clock: &'a CoreClock,
    clipboard: Option<&'a ClipboardPlugin>,
    calendar: Option<&'a CalendarService>,
    paste_stack: Option<&'a PasteStackState>,
}

impl CommandAction {
    fn action(self, needs: FrontNeed, deps: CommandDeps<'_>) -> Result<Action, Error> {
        let CommandDeps {
            front_app,
            random,
            clock,
            clipboard,
            calendar,
            paste_stack,
        } = deps;
        match self {
            CommandAction::System(name) => Ok(Action::System(name.to_owned())),
            CommandAction::ShowList(name) => Ok(Action::ShowList(name.to_owned())),
            CommandAction::Flash(name) => Ok(Action::FlashCommand(name.to_owned())),
            CommandAction::PickColor => Ok(Action::PickColor),
            CommandAction::SetQuery(text) => Ok(Action::SetQuery(text.to_owned())),
            CommandAction::ShowQrCode => Ok(Action::ShowQrCode(String::new())),
            CommandAction::StoreTask(name) => Ok(Action::StoreTask(name.to_owned())),
            CommandAction::PublishPlugin => Ok(Action::PublishPlugin),
            CommandAction::AppObjects(list) => {
                let kind = front_app.get();
                let route = if needs.family().is_some() && needs.matches(kind) {
                    kind.route()
                } else {
                    ""
                };
                Ok(Action::OpenAppObjects(format!("{list}\n{route}")))
            }
            CommandAction::LatestScreenshot(arg) => Ok(Action::LatestScreenshot(arg.to_owned())),
            CommandAction::RunProgram(key) => Ok(Action::RunProgram((*key).to_owned())),
            CommandAction::OpenCalendarWindow => Ok(Action::OpenCalendarWindow(String::new())),
            CommandAction::OpenFlashNotesWindow => Ok(Action::OpenFlashNotesWindow(String::new())),
            CommandAction::JoinNextMeeting => {
                if let Some(cal) = calendar {
                    let snap = cal.snapshot();
                    let (zone, _) = cal.locale_parts();
                    if let Some(ev) =
                        next_joinable_meeting_today(&snap, cal.now_secs(), zone.as_ref())
                    {
                        return Ok(Action::OpenUrl(ev.join_url.clone()));
                    }
                }
                Ok(Action::ShowList("calendar".to_owned()))
            }
            CommandAction::CreateCalendarEvent => {
                if let Some(cal) = calendar {
                    let _ = cal.open_create_form();
                }
                Ok(Action::Pending)
            }
            CommandAction::CleanKeyboard => Ok(Action::CleanKeyboard),
            CommandAction::PasteStackNext => Ok(paste_stack.map_or_else(
                || Action::ShowMessage("Paste stack is empty".to_owned()),
                PasteStackState::paste_next_action,
            )),
            CommandAction::PasteSequence(step) => {
                let Some(clip) = clipboard else {
                    return Ok(Action::None);
                };
                Ok(match step {
                    SequenceStep::Next => clip.paste_sequence_next(),
                    SequenceStep::Reset => clip.paste_sequence_reset(),
                })
            }
            CommandAction::Generate(gen_kind) => {
                let Some(stream) = random else {
                    return Err(Error::NotFound { what: "command" });
                };
                let mut reader = stream.made_reader();
                let mut out = String::with_capacity(36);
                match gen_kind {
                    Generator::UuidV4 => generate_v4(&mut reader, UuidCase::Lower, &mut out),
                    Generator::UuidV7 => generate_v7(clock.now_ms(), &mut reader, &mut out),
                }
                Ok(Action::CopyText(out))
            }
        }
    }
}

/// One built-in command: its stable id, shown title, extra names, the footer's verb and action.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Command {
    pub(crate) stable_id: &'static str,
    pub(crate) title: &'static str,
    // The settings window lists the command under this title: the search title of the release
    // notes carries the version, which a list of commands does not need.
    pub(crate) list_title: &'static str,
    pub(crate) alt_names: &'static [&'static str],
    pub(crate) accessory: &'static str,
    // What the footer says Enter does on the row.
    pub(crate) verb: &'static str,
    pub(super) action: CommandAction,
    pub(super) group: CommandGroup,
    pub(super) needs: FrontNeed,
}

/// The stable id of the release-notes row, which the home builder puts first after an update.
pub(crate) const WHATS_NEW: &str = "flash.whats_new";
/// The stable id of the settings row, shown alone in the empty window on a cold start.
pub(crate) const SETTINGS: &str = "flash.settings";

/// This system's commands, in table order.
pub(crate) fn commands() -> &'static [Command] {
    COMMANDS
}

// A command outside the table: the verb every system command has, and no action of its own.
const UNKNOWN: Command = command("", "", &[], CommandAction::Flash(""), RUN_COMMAND);

const RUN: RowAction = RowAction::activate(Pick::Primary, ENTER, "Run", "");
const SHOW_RELEASE_NOTES: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Show Release Notes", "");
const DISMISS: RowAction = RowAction::other(RowActionKind::DismissWhatsNew, None, "Dismiss");

// A command's list; its first entry takes the command's own verb as footer words at call time.
const COMMAND_TABLE: [ActionSpec; 5] = [
    ActionSpec::Fixed(RUN),
    ActionSpec::PinToggle,
    ActionSpec::HideIfSuggested,
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
];
// The release-notes row at the top of the empty window.
const WHATS_NEW_TABLE: [ActionSpec; 2] = [
    ActionSpec::Fixed(SHOW_RELEASE_NOTES),
    ActionSpec::Fixed(DISMISS),
];

/// The action list of `command` at `place`.
pub(crate) fn command_actions(command: &Command, place: RowPlace, out: &mut ActionsOut) {
    if command.stable_id == WHATS_NEW && place == RowPlace::Flash {
        out.push(RowAction {
            footer: Cow::Borrowed(command.verb),
            ..SHOW_RELEASE_NOTES
        });
        out.extend(&WHATS_NEW_TABLE[1..]);
        return;
    }
    let flags = if command.stable_id == EMPTY_TRASH {
        ROW_ACTION_FLAG_DESTRUCTIVE
    } else {
        0
    };
    out.push(
        RowAction {
            title: Cow::Borrowed(command.verb),
            footer: Cow::Borrowed(command.verb),
            ..RUN
        }
        .with_flags(flags),
    );
    out.extend(&COMMAND_TABLE[1..]);
}

#[derive(Debug, Clone, Copy, Default)]
struct IntegrationSwitches(u8);

impl IntegrationSwitches {
    const BROWSERS: u8 = 1 << 0;
    const CONTACTS: u8 = 1 << 1;
    const CALENDAR: u8 = 1 << 2;
    const REMINDERS: u8 = 1 << 3;
    const APP_NOTES: u8 = 1 << 4;

    fn is_disabled_group(self, group: CommandGroup) -> bool {
        let mask = match group {
            CommandGroup::Browsers | CommandGroup::BrowserTabs => Self::BROWSERS,
            CommandGroup::Contacts => Self::CONTACTS,
            CommandGroup::Calendar => Self::CALENDAR,
            CommandGroup::Reminders => Self::REMINDERS,
            CommandGroup::AppNotes | CommandGroup::AppNoteCreate => Self::APP_NOTES,
            _ => return false,
        };
        self.0 & mask == 0
    }
}

struct CustomAiCommandRow {
    id: String,
    stable_id: String,
    title: String,
    subtitle: String,
    icon_key: String,
}

/// A view of the commands enabled for this core. Rebuilt only when dynamic switches flip.
pub struct CommandsView {
    enabled: Vec<Command>,
    custom_ai: Vec<CustomAiCommandRow>,
    keys: KeySet,
    front_app: Arc<FrontApp>,
    calendar: Option<Arc<CalendarService>>,
    switches: IntegrationSwitches,
}

impl CommandsView {
    fn build(
        groups: CommandGroups,
        presence: Option<&IntegrationPresence>,
        front_app: Arc<FrontApp>,
        calendar: Option<Arc<CalendarService>>,
        switches: IntegrationSwitches,
        custom_entries: &[CustomAiCommandEntry],
    ) -> CommandsView {
        let enabled: Vec<Command> = COMMANDS
            .iter()
            .copied()
            .filter(|c| groups.allows(c.group, presence))
            .collect();
        let custom_ai: Vec<CustomAiCommandRow> = custom_entries
            .iter()
            .map(|e| CustomAiCommandRow {
                id: e.id.clone(),
                stable_id: e.stable_id(),
                title: e.title.clone(),
                subtitle: if e.slug.is_empty() {
                    String::new()
                } else {
                    format!("/{}", e.slug)
                },
                icon_key: e.icon_key().to_owned(),
            })
            .collect();
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        for command in &enabled {
            builder.push_item(command.title, command.alt_names);
        }
        for (entry, row) in custom_entries.iter().zip(&custom_ai) {
            if entry.slug.is_empty() {
                builder.push_item(&row.title, &["AI Command"]);
            } else {
                let slash = format!("/{}", entry.slug);
                builder.push_item(
                    &row.title,
                    &[entry.slug.as_str(), slash.as_str(), "AI Command"],
                );
            }
        }
        CommandsView {
            enabled,
            custom_ai,
            keys: builder.build(),
            front_app,
            calendar,
            switches,
        }
    }

    /// The enabled commands in this view, in table order.
    #[must_use]
    pub(crate) fn enabled(&self) -> &[Command] {
        &self.enabled
    }

    fn row_of<'a>(
        &self,
        command: &Command,
        title_is_key: bool,
        scratch: &'a mut RowScratch,
    ) -> Row<'a> {
        let subtitle: &'a str = if self.switches.is_disabled_group(command.group) {
            "Turn on in Settings -> Integrations"
        } else if let Some(cal) = &self.calendar {
            match command.stable_id {
                "calendar.schedule" => {
                    let snap = cal.snapshot();
                    let (zone, hour_12) = cal.locale_parts();
                    scratch.subtitle = my_schedule_subtitle(
                        &snap,
                        !cal.accounts().is_empty(),
                        cal.now_secs(),
                        zone.as_ref(),
                        hour_12,
                    );
                    scratch.subtitle.as_str()
                }
                "calendar.join_next" => {
                    let snap = cal.snapshot();
                    let (zone, hour_12) = cal.locale_parts();
                    scratch.subtitle =
                        join_next_subtitle(&snap, cal.now_secs(), zone.as_ref(), hour_12);
                    scratch.subtitle.as_str()
                }
                "calendar.window" => "Day & week schedule view",
                _ => "",
            }
        } else {
            ""
        };
        Row {
            kind: RecordKind::Command,
            title: command.title,
            subtitle,
            // The app ships the icons and keys them by the stable id.
            icon_key: command.stable_id,
            accessory: command.accessory,
            stable_id: command.stable_id,
            title_is_key,
            arg: "",
        }
    }

    fn find(&self, stable_id: &str) -> Option<(u32, &Command)> {
        (0_u32..)
            .zip(&self.enabled)
            .find(|(_, c)| c.stable_id == stable_id)
    }

    fn find_custom_ai(&self, stable_id: &str) -> Option<(u32, &CustomAiCommandRow)> {
        let base = u32::try_from(self.enabled.len()).unwrap_or(u32::MAX);
        (0_u32..)
            .zip(&self.custom_ai)
            .find(|(_, c)| c.stable_id == stable_id)
            .map(|(i, c)| (base.saturating_add(i), c))
    }

    fn custom_row_of(item: &CustomAiCommandRow, title_is_key: bool) -> Row<'_> {
        Row {
            kind: RecordKind::Command,
            title: item.title.as_str(),
            subtitle: item.subtitle.as_str(),
            icon_key: item.icon_key.as_str(),
            accessory: "AI Command",
            stable_id: item.stable_id.as_str(),
            title_is_key,
            arg: "",
        }
    }
}

struct CommandsKeySource<'v> {
    keys: &'v KeySet,
    enabled: &'v [Command],
    custom_len: usize,
    front_kind: FrontAppKind,
}

impl<'v> KeySource<'v> for CommandsKeySource<'v> {
    fn short_queries_contiguous(&self) -> bool {
        self.keys.short_queries_contiguous()
    }

    #[inline]
    fn len_keys(&self) -> usize {
        self.keys.len_keys()
    }

    #[inline]
    fn key(&self, i: u32) -> &'v str {
        self.keys.key(i)
    }

    #[inline]
    fn slot_of(&self, i: u32) -> u32 {
        self.keys.slot_of(i)
    }

    #[inline]
    fn len_items(&self) -> usize {
        self.keys.len_items()
    }

    #[inline]
    fn title_key(&self, slot: u32) -> u32 {
        self.keys.title_key(slot)
    }

    #[inline]
    fn word_starts(&self, i: u32) -> u64 {
        self.keys.word_starts(i)
    }

    #[inline]
    fn title_len(&self, slot: u32) -> u16 {
        self.keys.title_len(slot)
    }

    #[inline]
    fn admits(&self, slot: u32) -> bool {
        let idx = slot as usize;
        if let Some(cmd) = self.enabled.get(idx) {
            cmd.needs.matches(self.front_kind)
        } else {
            idx < self.enabled.len() + self.custom_len
        }
    }
}

impl PluginView for CommandsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let source = CommandsKeySource {
            keys: &self.keys,
            enabled: &self.enabled,
            custom_len: self.custom_ai.len(),
            front_kind: self.front_app.get(),
        };
        let end = u32::try_from(source.len_keys()).unwrap_or(u32::MAX);
        search_source(&source, PluginId::COMMANDS, 0..end, q, out);
        push_alias_hits(&source, PluginId::COMMANDS, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let idx = hit.slot as usize;
        let title_is_key = hit.key_index == self.keys.title_key(hit.slot);
        if let Some(command) = self.enabled.get(idx) {
            return Some(self.row_of(command, title_is_key, scratch));
        }
        let custom = self.custom_ai.get(idx.checked_sub(self.enabled.len())?)?;
        Some(Self::custom_row_of(custom, title_is_key))
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        let idx = slot as usize;
        if let Some(command) = self.enabled.get(idx) {
            return Some(self.row_of(command, false, scratch));
        }
        let custom = self.custom_ai.get(idx.checked_sub(self.enabled.len())?)?;
        Some(Self::custom_row_of(custom, false))
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.find(stable_id)
            .map(|(slot, _)| slot)
            .or_else(|| self.find_custom_ai(stable_id).map(|(slot, _)| slot))
    }
}

/// The system commands plugin.
pub struct CommandsPlugin {
    base_groups: CommandGroups,
    store_check_switch: AtomicBool,
    store_publish_switch: AtomicBool,
    rates_switch: AtomicBool,
    create_plugin_switch: AtomicBool,
    browsers_switch: AtomicBool,
    contacts_switch: AtomicBool,
    calendar_switch: AtomicBool,
    reminders_switch: AtomicBool,
    app_notes_switch: AtomicBool,
    presence: Option<Arc<IntegrationPresence>>,
    view: ArcSwap<CommandsView>,
    random: Option<Arc<RandomStream>>,
    clock: Arc<CoreClock>,
    clipboard: OnceLock<Arc<ClipboardPlugin>>,
    paste_stack: OnceLock<Arc<PasteStackState>>,
    calendar: OnceLock<Arc<CalendarService>>,
    front_app: Arc<FrontApp>,
    custom_ai_commands: Mutex<Vec<CustomAiCommandEntry>>,
}

impl Default for CommandsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandsPlugin {
    /// The plugin with only the core commands enabled.
    #[must_use]
    pub fn new() -> Self {
        Self::with_groups(CommandGroups::default())
    }

    /// The plugin with the enabled command groups.
    #[must_use]
    pub fn with_groups(groups: CommandGroups) -> Self {
        Self::with_deps(groups, None, Arc::new(CoreClock::system()))
    }

    /// The plugin with the enabled command groups, optional random stream, and core clock.
    /// Lookup commands start absent until `[translate] enabled` is applied.
    #[must_use]
    pub fn with_deps(
        groups: CommandGroups,
        random: Option<Arc<RandomStream>>,
        clock: Arc<CoreClock>,
    ) -> Self {
        Self::with_integrations(groups, None, random, clock)
    }

    /// The plugin with enabled command groups, optional dynamic integration presence, random
    /// stream, and core clock.
    #[must_use]
    pub fn with_integrations(
        groups: CommandGroups,
        presence: Option<Arc<IntegrationPresence>>,
        random: Option<Arc<RandomStream>>,
        clock: Arc<CoreClock>,
    ) -> Self {
        Self::with_front_app(groups, presence, random, clock, Arc::new(FrontApp::new()))
    }

    /// The plugin with enabled command groups, optional dynamic integration presence, random
    /// stream, core clock, and shared front-app kind holder.
    #[must_use]
    pub fn with_front_app(
        groups: CommandGroups,
        presence: Option<Arc<IntegrationPresence>>,
        random: Option<Arc<RandomStream>>,
        clock: Arc<CoreClock>,
        front_app: Arc<FrontApp>,
    ) -> Self {
        let initial_groups = CommandGroups {
            store_check: false,
            store_publish: false,
            rates: groups.rates,
            create_plugin: false,
            ..groups
        };
        let initial = CommandsView::build(
            initial_groups,
            presence.as_deref(),
            Arc::clone(&front_app),
            None,
            IntegrationSwitches::default(),
            &[],
        );
        Self {
            base_groups: groups,
            store_check_switch: AtomicBool::new(false),
            store_publish_switch: AtomicBool::new(false),
            rates_switch: AtomicBool::new(groups.rates),
            create_plugin_switch: AtomicBool::new(false),
            browsers_switch: AtomicBool::new(false),
            contacts_switch: AtomicBool::new(false),
            calendar_switch: AtomicBool::new(false),
            reminders_switch: AtomicBool::new(false),
            app_notes_switch: AtomicBool::new(false),
            presence,
            view: ArcSwap::from_pointee(initial),
            random,
            clock,
            clipboard: OnceLock::new(),
            paste_stack: OnceLock::new(),
            calendar: OnceLock::new(),
            front_app,
            custom_ai_commands: Mutex::new(Vec::new()),
        }
    }

    /// Replaces the dynamically indexed custom AI commands surfaced in Root Search.
    pub(crate) fn set_custom_ai_commands(&self, entries: Vec<CustomAiCommandEntry>) {
        {
            let mut g = self
                .custom_ai_commands
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *g = entries;
        }
        self.rebuild_view();
    }

    /// Attaches the clipboard plugin so Paste Sequentially and Reset Paste Sequence reach it.
    pub(crate) fn attach_clipboard(&self, clipboard: Arc<ClipboardPlugin>) {
        let _ = self.clipboard.set(clipboard);
    }

    /// Attaches the shared RAM-only paste stack so `Paste Next from Stack` pops from it.
    pub(crate) fn attach_paste_stack(&self, paste_stack: Arc<PasteStackState>) {
        let _ = self.paste_stack.set(paste_stack);
    }

    /// Attaches the calendar service for live command subtitles and `Join Next Meeting`.
    pub(crate) fn attach_calendar(&self, calendar: Arc<CalendarService>) {
        let _ = self.calendar.set(calendar);
        self.rebuild_view();
    }

    /// Returns the argument specifications of command `stable_id`, or `NotFound` if disabled/unknown.
    pub(crate) fn item_arguments(&self, stable_id: &str) -> Result<Vec<ArgumentSpec>, Error> {
        let view = self.view.load();
        if view.find_custom_ai(stable_id).is_some() {
            return Ok(Vec::new());
        }
        let (_, cmd) = view
            .find(stable_id)
            .ok_or(Error::NotFound { what: "command" })?;
        if cmd.action == CommandAction::ShowQrCode {
            Ok(vec![ArgumentSpec {
                name: "Text".to_owned(),
                default_value: String::new(),
                options: Vec::new(),
                is_required: true,
            }])
        } else {
            Ok(Vec::new())
        }
    }

    fn effective_groups(&self) -> CommandGroups {
        CommandGroups {
            store_check: self.store_check_switch.load(Ordering::SeqCst),
            store_publish: self.store_publish_switch.load(Ordering::SeqCst),
            rates: self.rates_switch.load(Ordering::SeqCst),
            create_plugin: self.create_plugin_switch.load(Ordering::SeqCst),
            ..self.base_groups
        }
    }

    fn current_switches(&self) -> IntegrationSwitches {
        let mut bits = 0_u8;
        if self.browsers_switch.load(Ordering::SeqCst) {
            bits |= IntegrationSwitches::BROWSERS;
        }
        if self.contacts_switch.load(Ordering::SeqCst) {
            bits |= IntegrationSwitches::CONTACTS;
        }
        if self.calendar_switch.load(Ordering::SeqCst) {
            bits |= IntegrationSwitches::CALENDAR;
        }
        if self.reminders_switch.load(Ordering::SeqCst) {
            bits |= IntegrationSwitches::REMINDERS;
        }
        if self.app_notes_switch.load(Ordering::SeqCst) {
            bits |= IntegrationSwitches::APP_NOTES;
        }
        IntegrationSwitches(bits)
    }

    /// Rebuilds the view when `[contacts] enabled` changes on a core with `groups.contacts`.
    /// Returns true if the effective contacts-command presence changed.
    pub(crate) fn set_contacts_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.contacts && enabled;
        let prev = self.contacts_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `[calendar] enabled` changes on a core with `groups.calendar`.
    pub(crate) fn set_calendar_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.calendar && enabled;
        let prev = self.calendar_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `[reminders] enabled` changes on a core with `groups.reminders`.
    /// Returns true if the effective reminders-command presence changed.
    pub(crate) fn set_reminders_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.reminders && enabled;
        let prev = self.reminders_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `[app_notes] enabled` changes on a core with `groups.app_notes`.
    /// Returns true if the effective notes-command presence changed.
    pub(crate) fn set_app_notes_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.app_notes && enabled;
        let prev = self.app_notes_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `[browsers] enabled` changes on a core with `groups.browsers`.
    /// Returns true if the effective browser-command presence changed.
    pub(crate) fn set_browsers_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.browsers && enabled;
        let prev = self.browsers_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `[calculator] online_rates` changes on a core with `groups.rates`.
    pub(crate) fn set_rates_enabled(&self, enabled: bool) -> bool {
        let effective = self.base_groups.rates && enabled;
        let prev = self.rates_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when the installed store-plugin count transitions between 0 and >= 1.
    pub(crate) fn set_store_has_installed(&self, has_installed: bool) -> bool {
        let effective = self.base_groups.store && has_installed;
        let prev = self.store_check_switch.swap(effective, Ordering::SeqCst);
        if prev == effective {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the view when `core.developer_mode` changes (gates `store.publish` and `plugins.create`).
    pub(crate) fn set_developer_mode(&self, on: bool) -> bool {
        let publish = self.base_groups.store && on;
        let create = self.base_groups.create_plugin && on;
        let prev_publish = self.store_publish_switch.swap(publish, Ordering::SeqCst);
        let prev_create = self.create_plugin_switch.swap(create, Ordering::SeqCst);
        if prev_publish == publish && prev_create == create {
            return false;
        }
        self.rebuild_view();
        true
    }

    /// Rebuilds the enabled-commands view when dynamic integration presence changes.
    pub(crate) fn rebuild_view(&self) {
        let custom = self
            .custom_ai_commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let next = CommandsView::build(
            self.effective_groups(),
            self.presence.as_deref(),
            Arc::clone(&self.front_app),
            self.calendar.get().cloned(),
            self.current_switches(),
            &custom,
        );
        self.view.store(Arc::new(next));
    }

    /// True when both the config reminders bit and `[reminders] enabled` are on.
    #[must_use]
    pub(crate) fn reminders_present(&self) -> bool {
        self.reminders_switch.load(Ordering::SeqCst)
    }

    /// True when `app_notes`, `app_note_create`, and `[app_notes] enabled` are all on.
    #[must_use]
    pub(crate) fn app_note_create_present(&self) -> bool {
        self.base_groups.app_note_create && self.app_notes_switch.load(Ordering::SeqCst)
    }

    /// The current enabled commands view.
    #[must_use]
    pub(crate) fn current_view(&self) -> Arc<CommandsView> {
        self.view.load_full()
    }
}

impl Plugin for CommandsPlugin {
    fn id(&self) -> u16 {
        PluginId::COMMANDS
    }

    fn name(&self) -> &'static str {
        "commands"
    }

    fn linkable(&self) -> bool {
        true
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full() as Arc<dyn PluginView>
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let _ = arg;
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let view = self.view.load();
        if let Some((_, custom)) = view.find_custom_ai(stable_id) {
            return Ok(Action::FlashCommand(format!("ai_command:{}", custom.id)));
        }
        let (_, cmd) = view
            .find(stable_id)
            .ok_or(Error::NotFound { what: "command" })?;
        if view.switches.is_disabled_group(cmd.group) {
            return Ok(Action::FlashCommand("settings:integrations".to_owned()));
        }
        cmd.action.action(
            cmd.needs,
            CommandDeps {
                front_app: &self.front_app,
                random: self.random.as_deref(),
                clock: &self.clock,
                clipboard: self.clipboard.get().map(Arc::as_ref),
                calendar: self.calendar.get().map(Arc::as_ref),
                paste_stack: self.paste_stack.get().map(Arc::as_ref),
            },
        )
    }

    fn row_actions(&self, stable_id: &str, place: RowPlace, out: &mut ActionsOut) {
        // Rows of a block always come from this table; should an id ever be missing, the row
        // still gets the list every command has rather than none.
        let view = self.view.load();
        let known = view.find(stable_id).map(|(_, c)| c);
        command_actions(known.unwrap_or(&UNKNOWN), place, out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&COMMAND_TABLE, out);
        shortcuts_of(&WHATS_NEW_TABLE, out);
    }
}

#[cfg(test)]
mod tests;
