//! Built-in window management commands and their stable table order.

/// Identifier of one built-in window placement command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinId {
    /// Left half of the screen.
    LeftHalf,
    /// Right half of the screen.
    RightHalf,
    /// Top half of the screen.
    TopHalf,
    /// Bottom half of the screen.
    BottomHalf,
    /// Top-left quarter of the screen.
    TopLeftQuarter,
    /// Top-right quarter of the screen.
    TopRightQuarter,
    /// Bottom-left quarter of the screen.
    BottomLeftQuarter,
    /// Bottom-right quarter of the screen.
    BottomRightQuarter,
    /// First third (left column on landscape, top row on portrait).
    FirstThird,
    /// Center third.
    CenterThird,
    /// Last third (right column on landscape, bottom row on portrait).
    LastThird,
    /// First two thirds.
    FirstTwoThirds,
    /// Last two thirds.
    LastTwoThirds,
    /// Fill the screen's usable area.
    Maximize,
    /// Center the window at its current size.
    Center,
    /// Move the window to the next display.
    NextDisplay,
    /// Move the window to the previous display.
    PreviousDisplay,
    /// Restore the window to its frame before Flash moved it.
    Restore,
}

/// One built-in window command's static metadata.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinCommand {
    /// Stable id used in `windows:<id>` and action args.
    pub id: &'static str,
    /// Enum variant for zero-allocation dispatch.
    pub kind: BuiltinId,
    /// Display title for this OS.
    pub title: &'static str,
    /// Extra searchable names.
    pub alt_names: &'static [&'static str],
}

/// Every built-in window command in fixed display order. New entries are appended only.
pub static BUILTINS: &[BuiltinCommand] = &[
    BuiltinCommand {
        id: "left_half",
        kind: BuiltinId::LeftHalf,
        title: "Left Half",
        alt_names: &["Snap Left"],
    },
    BuiltinCommand {
        id: "right_half",
        kind: BuiltinId::RightHalf,
        title: "Right Half",
        alt_names: &["Snap Right"],
    },
    BuiltinCommand {
        id: "top_half",
        kind: BuiltinId::TopHalf,
        title: "Top Half",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "bottom_half",
        kind: BuiltinId::BottomHalf,
        title: "Bottom Half",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "top_left_quarter",
        kind: BuiltinId::TopLeftQuarter,
        title: "Top Left Quarter",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "top_right_quarter",
        kind: BuiltinId::TopRightQuarter,
        title: "Top Right Quarter",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "bottom_left_quarter",
        kind: BuiltinId::BottomLeftQuarter,
        title: "Bottom Left Quarter",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "bottom_right_quarter",
        kind: BuiltinId::BottomRightQuarter,
        title: "Bottom Right Quarter",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "first_third",
        kind: BuiltinId::FirstThird,
        title: "First Third",
        alt_names: &["Left Third"],
    },
    BuiltinCommand {
        id: "center_third",
        kind: BuiltinId::CenterThird,
        title: "Center Third",
        alt_names: &["Middle Third"],
    },
    BuiltinCommand {
        id: "last_third",
        kind: BuiltinId::LastThird,
        title: "Last Third",
        alt_names: &["Right Third"],
    },
    BuiltinCommand {
        id: "first_two_thirds",
        kind: BuiltinId::FirstTwoThirds,
        title: "First Two Thirds",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "last_two_thirds",
        kind: BuiltinId::LastTwoThirds,
        title: "Last Two Thirds",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "maximize",
        kind: BuiltinId::Maximize,
        title: "Maximize",
        alt_names: &["Fill"],
    },
    BuiltinCommand {
        id: "center",
        kind: BuiltinId::Center,
        title: "Center",
        alt_names: &[],
    },
    BuiltinCommand {
        id: "next_display",
        kind: BuiltinId::NextDisplay,
        title: "Next Display",
        alt_names: &["Move to Next Display"],
    },
    BuiltinCommand {
        id: "previous_display",
        kind: BuiltinId::PreviousDisplay,
        title: "Previous Display",
        alt_names: &["Move to Previous Display"],
    },
    BuiltinCommand {
        id: "restore",
        kind: BuiltinId::Restore,
        title: "Restore",
        alt_names: &["Restore Window"],
    },
];

/// Looks up a built-in command by its stable id.
#[must_use]
pub fn builtin_by_id(id: &str) -> Option<&'static BuiltinCommand> {
    BUILTINS.iter().find(|entry| entry.id == id)
}
