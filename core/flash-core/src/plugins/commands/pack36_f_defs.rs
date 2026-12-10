//! Shared command constants for Pack-36 Batch 6 (`PACK36_F`):
//! Folder Diff & BLAKE3 Content Compare and Composable Offline `.gitignore` Generator & Matcher.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const DIR_COMPARE: Command = grouped(
    "files.dir_compare",
    "Folder Diff & Compare",
    &["folder diff", "compare folders", "blake3 diff"],
    CommandAction::ShowList("dir_compare"),
    "Compare Folders",
    CommandGroup::Pack36F,
);

pub(super) const GITIGNORE_GEN: Command = grouped(
    "dev.gitignore_gen",
    "Gitignore Generator",
    &["gitignore", "ignore rules", "gitignore matcher"],
    CommandAction::ShowList("gitignore_gen"),
    "Generate Gitignore",
    CommandGroup::Pack36F,
);
