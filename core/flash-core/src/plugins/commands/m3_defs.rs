//! Built-in command definitions for Offline System-Wide Dictation.

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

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
