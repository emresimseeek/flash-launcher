//! Shared command constants for Pack-16A power tools appended to the OS command tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const BROWSE_FOLDERS: Command = grouped(
    "files.browse",
    "Browse Folders",
    &["browse", "Browse Folder", "Directory", "Navigate"],
    CommandAction::ShowList("folder_browse"),
    "Browse Folders",
    CommandGroup::Pack16A,
);

pub(super) const LARGE_FILES: Command = grouped(
    "files.large",
    "Large & Old Files",
    &[
        "large",
        "Large Files",
        "Old Files",
        "Big Files",
        "Disk Space",
    ],
    CommandAction::ShowList("large_files"),
    "Find Large Files",
    CommandGroup::Pack16A,
);

pub(super) const GIT_REPOS: Command = grouped(
    "dev.git_repos",
    "Search Git Repositories",
    &["git", "Git Repos", "Repositories"],
    CommandAction::ShowList("git_repos"),
    "Search Git Repos",
    CommandGroup::Pack16A,
);

pub(super) const SSH_HOSTS: Command = grouped(
    "dev.ssh",
    "SSH Connections",
    &["ssh", "SSH Hosts", "SSH Config"],
    CommandAction::ShowList("ssh_hosts"),
    "Search SSH Hosts",
    CommandGroup::Pack16A,
);

pub(super) const DEV_TESTER: Command = grouped(
    "dev.tester",
    "Cron & Regex Tester",
    &["cron", "Crontab", "Cron Schedule"],
    CommandAction::ShowList("dev_tester"),
    "Open Tester",
    CommandGroup::Pack16A,
);

pub(super) const REGEX_TESTER: Command = grouped(
    "dev.regex",
    "Regex Tester",
    &["regex", "Regexp", "Regular Expression"],
    CommandAction::ShowList("dev_tester"),
    "Open Regex Tester",
    CommandGroup::Pack16A,
);
