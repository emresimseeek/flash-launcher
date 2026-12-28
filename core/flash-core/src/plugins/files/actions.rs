//! Per-OS row action tables for file and folder rows.

use std::borrow::Cow;

use crate::abi::Pick;
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_TERTIARY, RowAction, RowActionKind,
    SHORTCUT_MOD_ALT, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey,
};

// Words follow each OS's own; both tables are always compiled so one test can hold them to the
// same kinds, picks and shortcuts.
#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS table is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_ACTIONS: [RowAction; 4] = [
    OPEN,
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in Finder",
        "Show in Finder",
    ),
    QUICK_LOOK,
    COPY_PATH,
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows table is only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_ACTIONS: [RowAction; 4] = [
    OPEN,
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in File Explorer",
        "Show in File Explorer",
    ),
    // Windows names it after what it shows; the entry is otherwise the Mac's.
    RowAction::other(RowActionKind::QuickLook, Some(QUICK_LOOK_KEY), "Preview"),
    COPY_PATH,
];

#[cfg_attr(
    all(not(target_os = "macos"), not(test)),
    expect(
        dead_code,
        reason = "the macOS table is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_EXTENDED_ACTIONS: [RowAction; 10] = [
    OPEN,
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in Finder",
        "Show in Finder",
    ),
    RowAction::other(
        RowActionKind::OpenWith,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'O'),
            SHORTCUT_MOD_ALT,
        )),
        "Open With\u{2026}",
    )
    .with_flag(ROW_ACTION_FLAG_TERTIARY),
    QUICK_LOOK,
    COPY_PATH,
    OPEN_IN_TERMINAL,
    DUPLICATE,
    SHARE,
    RowAction::other(RowActionKind::MoveToTrash, None, "Move to Trash"),
    EXCLUDE_FROM_INDEX,
];

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows table is only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_EXTENDED_ACTIONS: [RowAction; 10] = [
    OPEN,
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in File Explorer",
        "Show in File Explorer",
    ),
    // Ctrl+Alt+O is AltGr on many Windows keyboard layouts, so Windows Open With has no key.
    RowAction::other(RowActionKind::OpenWith, None, "Open With\u{2026}")
        .with_flag(ROW_ACTION_FLAG_TERTIARY),
    RowAction::other(RowActionKind::QuickLook, Some(QUICK_LOOK_KEY), "Preview"),
    COPY_PATH,
    OPEN_IN_TERMINAL,
    DUPLICATE,
    SHARE,
    RowAction::other(RowActionKind::MoveToTrash, None, "Move to Recycle Bin"),
    EXCLUDE_FROM_INDEX,
];

// Enter's footer words name what the row is; the table carries the file's, and a folder row gets
// its own at call time.
const OPEN: RowAction = RowAction::activate(Pick::Primary, ENTER, OPEN_FILE, OPEN_FILE);
const OPEN_FILE: &str = "Open File";
const OPEN_FOLDER: &str = "Open Folder";
const QUICK_LOOK_KEY: Shortcut = Shortcut::primary(ShortcutKey::Letter(b'Y'), 0);
const QUICK_LOOK: RowAction =
    RowAction::other(RowActionKind::QuickLook, Some(QUICK_LOOK_KEY), "Quick Look");
const COPY_PATH: RowAction = RowAction::other(
    RowActionKind::CopyPath,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Path",
);
const OPEN_IN_TERMINAL: RowAction =
    RowAction::other(RowActionKind::OpenInTerminal, None, "Open in Terminal");
const DUPLICATE: RowAction = RowAction::other(
    RowActionKind::Duplicate,
    Some(Shortcut::primary(ShortcutKey::Letter(b'D'), 0)),
    "Duplicate",
);
const SHARE: RowAction = RowAction::other(RowActionKind::Share, None, "Share\u{2026}");
const EXCLUDE_FROM_INDEX: RowAction =
    RowAction::other(RowActionKind::ExcludeFromIndex, None, "Exclude from Index");
/// Appended to file and folder rows when `TEXT_RECORDS` is enabled.
pub(super) const SAVE_AS_QUICKLINK: RowAction = RowAction::other(
    RowActionKind::SaveAsQuicklink,
    None,
    "Save as Quicklink\u{2026}",
);

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS Show Info entry is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_SHOW_INFO: RowAction = RowAction::other(
    RowActionKind::ShowInfo,
    Some(Shortcut::primary(ShortcutKey::Letter(b'I'), 0)),
    "Show Info",
);

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows Properties entry is only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_SHOW_INFO: RowAction =
    RowAction::other(RowActionKind::ShowInfo, None, "Properties");

#[cfg(not(target_os = "windows"))]
pub(crate) const SHOW_INFO: RowAction = MAC_SHOW_INFO;
#[cfg(target_os = "windows")]
pub(crate) const SHOW_INFO: RowAction = WINDOWS_SHOW_INFO;

#[cfg(not(target_os = "windows"))]
pub(crate) const ACTIONS: &[RowAction] = &MAC_ACTIONS;
#[cfg(target_os = "windows")]
pub(crate) const ACTIONS: &[RowAction] = &WINDOWS_ACTIONS;

#[cfg(target_os = "linux")]
// Share is omitted on Linux: there is no standard cross-compositor desktop share sheet.
pub(crate) const LINUX_EXTENDED_ACTIONS: [RowAction; 9] = [
    OPEN,
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show in File Manager",
        "Show in File Manager",
    ),
    RowAction::other(
        RowActionKind::OpenWith,
        Some(Shortcut::primary(
            ShortcutKey::Letter(b'O'),
            SHORTCUT_MOD_ALT,
        )),
        "Open With\u{2026}",
    )
    .with_flag(ROW_ACTION_FLAG_TERTIARY),
    QUICK_LOOK,
    COPY_PATH,
    OPEN_IN_TERMINAL,
    DUPLICATE,
    RowAction::other(RowActionKind::MoveToTrash, None, "Move to Trash"),
    EXCLUDE_FROM_INDEX,
];

#[cfg(target_os = "macos")]
pub(crate) const EXTENDED_ACTIONS: &[RowAction] = &MAC_EXTENDED_ACTIONS;
#[cfg(target_os = "linux")]
pub(crate) const EXTENDED_ACTIONS: &[RowAction] = &LINUX_EXTENDED_ACTIONS;
#[cfg(target_os = "windows")]
pub(crate) const EXTENDED_ACTIONS: &[RowAction] = &WINDOWS_EXTENDED_ACTIONS;

#[derive(Clone, Copy)]
enum LabelMode {
    #[cfg(test)]
    Raw,
    ForOs,
}

/// The list of a file or folder row: `table` with Enter's footer words for what the row is,
/// Open in Terminal included only for folders that are not packages, optional Show Info right
/// after Quick Look, and optional Exclude from Index.
#[cfg(test)]
pub(crate) fn file_actions_with_options(
    table: &[RowAction],
    is_dir: bool,
    is_package: bool,
    show_info: Option<&RowAction>,
    include_exclude: bool,
    out: &mut ActionsOut,
) {
    file_actions_with_options_inner(
        table,
        is_dir,
        is_package,
        show_info,
        include_exclude,
        LabelMode::Raw,
        out,
    );
}

/// Same as [`file_actions_with_options`], adapting macOS-only action labels on Linux.
pub(crate) fn file_actions_for_os(
    table: &[RowAction],
    is_dir: bool,
    is_package: bool,
    show_info: Option<&RowAction>,
    include_exclude: bool,
    out: &mut ActionsOut,
) {
    file_actions_with_options_inner(
        table,
        is_dir,
        is_package,
        show_info,
        include_exclude,
        LabelMode::ForOs,
        out,
    );
}

fn file_actions_with_options_inner(
    table: &[RowAction],
    is_dir: bool,
    is_package: bool,
    show_info: Option<&RowAction>,
    include_exclude: bool,
    mode: LabelMode,
    out: &mut ActionsOut,
) {
    for action in table {
        if action.kind == RowActionKind::ExcludeFromIndex && !include_exclude {
            continue;
        }
        if action.kind == RowActionKind::OpenInTerminal && (!is_dir || is_package) {
            continue;
        }
        let next =
            if action.kind == RowActionKind::Activate && action.pick == Pick::Primary && is_dir {
                RowAction {
                    title: Cow::Borrowed(OPEN_FOLDER),
                    footer: Cow::Borrowed(OPEN_FOLDER),
                    ..action.clone()
                }
            } else {
                action.clone()
            };
        #[cfg(target_os = "linux")]
        let next = if matches!(mode, LabelMode::ForOs) {
            crate::row_actions::adapt_action_for_linux(next)
        } else {
            next
        };
        #[cfg(not(target_os = "linux"))]
        let _ = mode;
        out.push(next);
        if action.kind == RowActionKind::QuickLook
            && let Some(info) = show_info
        {
            out.push(info.clone());
        }
    }
}

/// The list of a file or folder row without Show Info (kept for existing table tests).
#[cfg(test)]
pub(crate) fn file_actions(
    table: &[RowAction],
    is_dir: bool,
    is_package: bool,
    out: &mut ActionsOut,
) {
    file_actions_with_options(table, is_dir, is_package, None, true, out);
}
