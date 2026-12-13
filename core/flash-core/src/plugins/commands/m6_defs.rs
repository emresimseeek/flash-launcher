//! Built-in command definitions for the Flash Browser Extension & Web Context Bridge.

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const BROWSER_EXTENSION_SETTINGS: Command = grouped(
    "browser.extension_settings",
    "Browser Extension Settings",
    &[
        "Browser Bridge Settings",
        "Extension Preferences",
        "Web Extension Setup",
    ],
    CommandAction::Flash("browser_settings"),
    "Open Settings",
    CommandGroup::SmallWins,
);
pub(super) const BROWSER_COPY_ACTIVE_TAB_URL: Command = grouped(
    "browser.copy_active_tab_url",
    "Copy Active Tab URL",
    &[
        "Copy Browser URL",
        "Copy Current Tab Link",
        "Browser Tab URL",
    ],
    CommandAction::Flash("browser_copy_url"),
    "Copy URL",
    CommandGroup::SmallWins,
);
pub(super) const BROWSER_COPY_ACTIVE_TAB_MARKDOWN: Command = grouped(
    "browser.copy_active_tab_markdown",
    "Copy Active Tab as Markdown",
    &[
        "Copy Page Markdown",
        "Extract Tab Content",
        "Browser Tab Markdown",
    ],
    CommandAction::Flash("browser_copy_markdown"),
    "Copy Markdown",
    CommandGroup::SmallWins,
);
pub(super) const BROWSER_ASK_AI_ABOUT_TAB: Command = grouped(
    "browser.ask_ai_about_tab",
    "Ask AI About Active Tab",
    &[
        "Summarize Active Tab",
        "AI Browser Page",
        "@browser",
        "Chat With Tab",
    ],
    CommandAction::Flash("browser_ask_ai"),
    "Ask Flash AI",
    CommandGroup::SmallWins,
);
pub(super) const BROWSER_INSTALL_NATIVE_HOST: Command = grouped(
    "browser.install_native_host",
    "Install Browser Extension Host",
    &[
        "Setup Browser Extension",
        "Register Native Messaging Host",
        "Connect Browser Extension",
    ],
    CommandAction::Flash("browser_install_host"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
