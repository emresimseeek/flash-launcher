//! Built-in command definitions for Flash AI (Quick AI, AI Chat, AI Commands, Models, Dictate to AI).

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const AI_QUICK: Command = grouped(
    "ai.quick",
    "Ask AI",
    &["Quick AI", "Ask Question", "Local AI", "Ollama", "Prompt"],
    CommandAction::Flash("ai_quick"),
    "Ask AI",
    CommandGroup::SmallWins,
);
pub(super) const AI_CHAT: Command = grouped(
    "ai.chat",
    "AI Chat",
    &["Open AI Chat", "Chat Window", "Assistant", "Conversation"],
    CommandAction::Flash("ai_chat"),
    "Open AI Chat",
    CommandGroup::SmallWins,
);
pub(super) const AI_COMMANDS: Command = grouped(
    "ai.commands",
    "AI Commands",
    &["Custom AI Prompts", "Prompt Library", "AI Actions"],
    CommandAction::Flash("ai_commands"),
    "Open AI Commands",
    CommandGroup::SmallWins,
);
pub(super) const AI_QUICK_FIX: Command = grouped(
    "ai.quick_fix",
    "AI Quick Fix",
    &["Fix Spelling and Grammar", "Fix Selected Text", "Proofread"],
    CommandAction::Flash("ai_quick_fix"),
    "Run Quick Fix",
    CommandGroup::SmallWins,
);
pub(super) const AI_MODELS: Command = grouped(
    "ai.models",
    "Manage AI Models",
    &[
        "AI Settings",
        "Ollama Models",
        "API Keys",
        "BYOK",
        "Local Models",
        "Apple MLX",
    ],
    CommandAction::Flash("ai_models"),
    "Open AI Settings",
    CommandGroup::SmallWins,
);
pub(super) const AI_DICTATE: Command = grouped(
    "ai.dictate",
    "Dictate to AI",
    &["Voice to AI", "Speak to AI", "Ask AI by Voice"],
    CommandAction::Flash("ai_dictate"),
    "Dictate to AI",
    CommandGroup::SmallWins,
);
pub(super) const AI_IMPROVE_WRITING: Command = grouped(
    "ai.improve_writing",
    "Improve Writing",
    &["Rewrite Text", "Polish Writing", "AI Rewrite"],
    CommandAction::Flash("ai_improve_writing"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
pub(super) const AI_SUMMARIZE: Command = grouped(
    "ai.summarize",
    "Summarize",
    &["TLDR", "Summarize Selection", "AI Summary"],
    CommandAction::Flash("ai_summarize"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
pub(super) const AI_EXPLAIN: Command = grouped(
    "ai.explain",
    "Explain Simply",
    &["ELI5", "Explain Selection", "Explain Code"],
    CommandAction::Flash("ai_explain"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
pub(super) const AI_FIND_BUGS: Command = grouped(
    "ai.find_bugs",
    "Find Bugs",
    &["Code Review", "Debug Code", "Review Selection"],
    CommandAction::Flash("ai_find_bugs"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
