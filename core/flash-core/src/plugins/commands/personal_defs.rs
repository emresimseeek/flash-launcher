//! Shared command constants for personal, calendar, and OS notes entries appended after
//! the core/browser/screenshot tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const SEARCH_CONTACTS: Command = grouped(
    "contacts.search",
    "Search Contacts",
    &[
        "Contacts",
        "People",
        "Address Book",
        "Phone Number",
        "Email Address",
        "Call",
        "FaceTime",
    ],
    CommandAction::ShowList("contacts"),
    "Search Contacts",
    CommandGroup::Contacts,
);

pub(super) const CALENDAR_SCHEDULE: Command = grouped(
    "calendar.schedule",
    "My Schedule",
    &["Calendar", "Agenda", "Events", "Schedule"],
    CommandAction::ShowList("calendar"),
    "Open Schedule",
    CommandGroup::Calendar,
);

pub(super) const CALENDAR_WINDOW: Command = grouped(
    "calendar.window",
    "Open Calendar",
    &["Calendar Window", "Week View", "Day View"],
    CommandAction::OpenCalendarWindow,
    "Open Calendar",
    CommandGroup::Calendar,
);

pub(super) const CALENDAR_JOIN_NEXT: Command = grouped(
    "calendar.join_next",
    "Join Next Meeting",
    &["Join", "Join Meeting", "Meeting"],
    CommandAction::JoinNextMeeting,
    "Join Meeting",
    CommandGroup::Calendar,
);

pub(super) const CALENDAR_CREATE: Command = grouped(
    "calendar.create",
    "Create Event",
    &["New Event", "Add Event", "Schedule Meeting"],
    CommandAction::CreateCalendarEvent,
    "Create Event",
    CommandGroup::Calendar,
);

pub(super) const SEARCH_REMINDERS: Command = grouped(
    "reminders.search",
    "Search Reminders",
    &["Reminders", "To Do", "Tasks", "Complete Reminder"],
    CommandAction::ShowList("reminders"),
    "Search Reminders",
    CommandGroup::Reminders,
);

pub(super) const ADD_REMINDER: Command = grouped(
    "reminders.add",
    "Add Reminder",
    &["New Reminder", "Remind Me", "Quick Reminder"],
    CommandAction::ShowList("reminder_add"),
    "Add Reminder",
    CommandGroup::Reminders,
);

pub(super) const SEARCH_APP_NOTES_MAC: Command = grouped(
    "app_notes.search",
    "Search Apple Notes",
    &["Notes", "Apple Notes", "Find Note"],
    CommandAction::ShowList("app_notes"),
    "Search Notes",
    CommandGroup::AppNotes,
);

pub(super) const CREATE_APP_NOTE_MAC: Command = grouped(
    "app_notes.create",
    "Create Apple Note",
    &["New Apple Note", "New Note", "Quick Note"],
    CommandAction::ShowList("app_note_create"),
    "Create Note",
    CommandGroup::AppNoteCreate,
);

pub(super) const SEARCH_APP_NOTES_WIN: Command = grouped(
    "app_notes.search",
    "Search OneNote",
    &["OneNote", "Notes", "Find Note"],
    CommandAction::ShowList("app_notes"),
    "Search Notes",
    CommandGroup::AppNotes,
);

pub(super) const CREATE_APP_NOTE_WIN: Command = grouped(
    "app_notes.create",
    "Create Note",
    &["New Note", "Quick Note"],
    CommandAction::ShowList("app_note_create"),
    "Create Note",
    CommandGroup::AppNoteCreate,
);

pub(super) const SEARCH_EMOJI: Command = grouped(
    "emoji.search",
    "Search Emoji",
    &["Emoji", "Emojis", "Emoticon", "Symbols", "Smiley"],
    CommandAction::ShowList("emoji"),
    "Search Emoji",
    CommandGroup::Emoji,
);

pub(super) const SEARCH_DOWNLOADS: Command = grouped(
    "files.downloads",
    "Search Downloads",
    &["Downloads", "Downloaded Files"],
    CommandAction::ShowList("downloads"),
    "Search Downloads",
    CommandGroup::SmallWins,
);

pub(super) const RECENT_FILES: Command = grouped(
    "files.recent",
    "Recent Files",
    &["Recent", "Recent Documents"],
    CommandAction::ShowList("recent_files"),
    "Open Recent Files",
    CommandGroup::SmallWins,
);

pub(super) const CLEAN_KEYBOARD: Command = grouped(
    "system.clean_keyboard",
    "Clean Keyboard",
    &["Keyboard Clean", "Lock Keyboard", "Wipe Keyboard"],
    CommandAction::CleanKeyboard,
    "Lock Keyboard",
    CommandGroup::SmallWins,
);

pub(super) const FLASH_NOTES: Command = grouped(
    "notes.open",
    "Flash Notes",
    &["notes", "Markdown Notes", "Floating Notes"],
    CommandAction::ShowList("flash_notes"),
    "Open Flash Notes",
    CommandGroup::Notes,
);

pub(super) const OPEN_FLOATING_NOTES: Command = grouped(
    "notes.window",
    "Open Floating Notes",
    &["Floating Notes", "Notes Window", "Pin Notes"],
    CommandAction::OpenFlashNotesWindow,
    "Open Floating Notes",
    CommandGroup::Notes,
);

pub(super) const CREATE_DAILY_NOTE: Command = grouped(
    "notes.daily",
    "Create Daily Note",
    &["Daily Note", "Today Note", "Journal"],
    CommandAction::Flash("notes_daily"),
    "Open Daily Note",
    CommandGroup::Notes,
);

pub(super) const SAVE_WINDOW_LAYOUT: Command = grouped(
    "windows.save_layout",
    "Save Current Window Layout",
    &["Capture Layout", "Snapshot Windows", "Save Layout"],
    CommandAction::Flash("windows_save_layout"),
    "Save Current Layout",
    CommandGroup::SmallWins,
);

pub(super) const MANAGE_AUTO_QUITS: Command = grouped(
    "apps.auto_quit",
    "Manage Auto Quits",
    &["Auto Quit", "Idle Apps", "Quit Inactive"],
    CommandAction::Flash("auto_quit_settings"),
    "Open Auto-Quit Settings",
    CommandGroup::SmallWins,
);

pub(super) const CAPTURE_AREA: Command = grouped(
    "capture.area",
    "Capture Area",
    &["Screenshot Area", "Take Screenshot"],
    CommandAction::RunProgram("capture:area"),
    "Capture Area",
    CommandGroup::Capture,
);

pub(super) const CAPTURE_COPY: Command = grouped(
    "capture.copy",
    "Capture Area to Clipboard",
    &[
        "Quick Copy Area",
        "Copy Area",
        "Quick Screenshot",
        "Instant Screenshot",
    ],
    CommandAction::RunProgram("capture:copy"),
    "Capture Area to Clipboard",
    CommandGroup::Capture,
);

pub(super) const CAPTURE_WINDOW: Command = grouped(
    "capture.window",
    "Capture Window",
    &["Screenshot Window"],
    CommandAction::RunProgram("capture:window"),
    "Capture Window",
    CommandGroup::Capture,
);

pub(super) const CAPTURE_SCREEN: Command = grouped(
    "capture.screen",
    "Capture Screen",
    &["Screenshot Screen", "Full Screenshot"],
    CommandAction::RunProgram("capture:screen"),
    "Capture Screen",
    CommandGroup::Capture,
);

pub(super) const CAPTURE_TEXT: Command = grouped(
    "capture.text",
    "Copy Text from Screen",
    &["OCR", "Recognize Text", "Text from Screen"],
    CommandAction::RunProgram("capture:text"),
    "Copy Text from Screen",
    CommandGroup::Capture,
);

pub(super) const FLASH_TASKS: Command = grouped(
    "tasks.open",
    "Flash Tasks",
    &["todo", "Tasks", "To-Do", "Todo List"],
    CommandAction::ShowList("flash_tasks"),
    "Open Flash Tasks",
    CommandGroup::Notes,
);
