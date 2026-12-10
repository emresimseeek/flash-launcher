//! Shared command constant for Pack-16G Fast Image Tools appended to the OS command tables.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const IMAGE_TOOLS: Command = grouped(
    "files.image_tools",
    "Image Tools",
    &[
        "Resize Image",
        "Compress Image",
        "Convert Image",
        "Remove Background",
        "Image Converter",
    ],
    CommandAction::ShowList("image_tools"),
    "Open Image Tools",
    CommandGroup::Pack16G,
);
