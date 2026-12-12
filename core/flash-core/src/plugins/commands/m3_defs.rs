//! Built-in command definitions for Flash Focus and Offline System-Wide Dictation.

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const FOCUS_START: Command = grouped(
    "focus.start",
    "Start Focus",
    &[
        "Focus Session",
        "Deep Work",
        "Block Distractions",
        "Focus Mode",
    ],
    CommandAction::Flash("focus_start"),
    "Start Focus",
    CommandGroup::SmallWins,
);
pub(super) const FOCUS_TOGGLE: Command = grouped(
    "focus.toggle",
    "Toggle Focus",
    &["Focus On Off", "Start or Stop Focus"],
    CommandAction::Flash("focus_toggle"),
    "Toggle Focus",
    CommandGroup::SmallWins,
);
pub(super) const FOCUS_PAUSE: Command = grouped(
    "focus.pause",
    "Pause or Resume Focus",
    &["Pause Focus", "Resume Focus"],
    CommandAction::Flash("focus_pause"),
    "Pause or Resume",
    CommandGroup::SmallWins,
);
pub(super) const FOCUS_COMPLETE: Command = grouped(
    "focus.complete",
    "Complete Focus Session",
    &["Stop Focus", "End Focus", "Finish Focus"],
    CommandAction::Flash("focus_complete"),
    "Complete Focus",
    CommandGroup::SmallWins,
);
pub(super) const FOCUS_EDIT: Command = grouped(
    "focus.edit",
    "Edit Focus Session",
    &["Modify Focus", "Extend Focus", "Snooze Focus"],
    CommandAction::Flash("focus_edit"),
    "Edit Focus",
    CommandGroup::SmallWins,
);
pub(super) const FOCUS_CATEGORIES: Command = grouped(
    "focus.categories",
    "Manage Focus Categories",
    &[
        "Focus Categories",
        "Blocklist",
        "Allowlist",
        "Focus Settings",
    ],
    CommandAction::Flash("focus_categories"),
    "Open Focus Settings",
    CommandGroup::SmallWins,
);
pub(super) const DICTATION_DICTATE: Command = grouped(
    "dictation.dictate",
    "Dictate",
    &[
        "Voice to Text",
        "Speech to Text",
        "Voice Typing",
        "Start Dictation",
    ],
    CommandAction::Flash("dictate"),
    "Start Dictation",
    CommandGroup::SmallWins,
);
pub(super) const DICTATION_TO_NOTE: Command = grouped(
    "dictation.to_note",
    "Dictate to Note",
    &["Voice Note Dictation", "Speak to Note"],
    CommandAction::Flash("dictate_to_note"),
    "Dictate to Note",
    CommandGroup::SmallWins,
);
pub(super) const DICTATION_HISTORY: Command = grouped(
    "dictation.history",
    "Dictation History",
    &["Past Dictations", "Voice History", "Transcripts"],
    CommandAction::Flash("dictation_history"),
    "Show Dictation History",
    CommandGroup::SmallWins,
);
pub(super) const DICTATION_VOCABULARY: Command = grouped(
    "dictation.vocabulary",
    "Manage Dictation Vocabulary",
    &["Dictation Settings", "Custom Vocabulary", "Whisper Model"],
    CommandAction::Flash("dictation_vocabulary"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
