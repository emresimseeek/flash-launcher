//! Web panel ⌘K / Ctrl+K action entries and footer words, built per OS from the core's tables.

use std::borrow::Cow;

use crate::abi::{
    Pick, WEB_STATE_CAN_GO_BACK, WEB_STATE_CAN_GO_FORWARD, WEB_STATE_LOADING, WEB_STATE_MASK,
};
use crate::error::Error;
use crate::row_actions::{
    PRIMARY_ENTER, RowAction, RowActionKind, SHORTCUT_MOD_ALT, SHORTCUT_MOD_SHIFT, Shortcut,
    ShortcutKey, ShortcutOs, THIS_OS,
};

const OPEN_IN_BROWSER: RowAction = RowAction {
    kind: RowActionKind::OpenInBrowser,
    pick: Pick::Primary,
    shortcut: Some(PRIMARY_ENTER),
    flags: 0,
    title: Cow::Borrowed("Open in Browser"),
    footer: Cow::Borrowed("Open in Browser"),
    title_with_app: "",
    footer_with_app: "",
    extra: None,
};

const MAC_BACK: RowAction = RowAction::other(
    RowActionKind::WebBack,
    Some(Shortcut::primary(ShortcutKey::BracketLeft, 0)),
    "Back",
);

const WIN_BACK: RowAction = RowAction::other(
    RowActionKind::WebBack,
    Some(Shortcut {
        key: ShortcutKey::ArrowLeft,
        mods: SHORTCUT_MOD_ALT,
    }),
    "Back",
);

const MAC_FORWARD: RowAction = RowAction::other(
    RowActionKind::WebForward,
    Some(Shortcut::primary(ShortcutKey::BracketRight, 0)),
    "Forward",
);

const WIN_FORWARD: RowAction = RowAction::other(
    RowActionKind::WebForward,
    Some(Shortcut {
        key: ShortcutKey::ArrowRight,
        mods: SHORTCUT_MOD_ALT,
    }),
    "Forward",
);

const RELOAD: RowAction = RowAction::other(
    RowActionKind::WebReload,
    Some(Shortcut::primary(ShortcutKey::Letter(b'R'), 0)),
    "Reload",
);

const COPY_URL: RowAction = RowAction::other(
    RowActionKind::CopyUrl,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy URL",
);

const SAVE_AS_QUICKLINK: RowAction =
    RowAction::other(RowActionKind::SaveAsQuicklink, None, "Save as Quicklink…");

/// Builds the web panel's action list for the current OS and page `state`.
pub fn web_actions(state: u32) -> Result<Vec<RowAction>, Error> {
    web_actions_for_os(THIS_OS, state)
}

/// Builds the web panel's action list for `os` and page `state`.
pub fn web_actions_for_os(os: ShortcutOs, state: u32) -> Result<Vec<RowAction>, Error> {
    if state & !WEB_STATE_MASK != 0 {
        return Err(Error::InvalidArgument { what: "state" });
    }
    let mut actions = Vec::with_capacity(6);
    actions.push(OPEN_IN_BROWSER);
    if state & WEB_STATE_CAN_GO_BACK != 0 {
        actions.push(match os {
            ShortcutOs::Mac => MAC_BACK,
            ShortcutOs::Windows => WIN_BACK,
        });
    }
    if state & WEB_STATE_CAN_GO_FORWARD != 0 {
        actions.push(match os {
            ShortcutOs::Mac => MAC_FORWARD,
            ShortcutOs::Windows => WIN_FORWARD,
        });
    }
    if state & WEB_STATE_LOADING == 0 {
        actions.push(RELOAD);
    }
    actions.push(COPY_URL);
    actions.push(SAVE_AS_QUICKLINK);
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::row_actions::SHORTCUT_MOD_PRIMARY;

    #[test]
    fn web_actions_table() {
        for state in 0..=WEB_STATE_MASK {
            let mac = web_actions_for_os(ShortcutOs::Mac, state).unwrap();
            let win = web_actions_for_os(ShortcutOs::Windows, state).unwrap();
            assert_eq!(mac.len(), win.len(), "state {state}");
            for (m, w) in mac.iter().zip(win.iter()) {
                assert_eq!(m.kind, w.kind);
                assert_eq!(m.title, w.title);
                assert_eq!(m.footer, w.footer);
            }
            assert_eq!(mac[0].kind, RowActionKind::OpenInBrowser);
            assert_eq!(mac[0].footer, "Open in Browser");
            assert_eq!(
                mac.iter().any(|a| a.kind == RowActionKind::WebBack),
                state & WEB_STATE_CAN_GO_BACK != 0
            );
            assert_eq!(
                mac.iter().any(|a| a.kind == RowActionKind::WebForward),
                state & WEB_STATE_CAN_GO_FORWARD != 0
            );
            assert_eq!(
                mac.iter().any(|a| a.kind == RowActionKind::WebReload),
                state & WEB_STATE_LOADING == 0
            );
            assert!(mac.iter().any(|a| a.kind == RowActionKind::CopyUrl));
            assert!(mac.iter().any(|a| a.kind == RowActionKind::SaveAsQuicklink));
        }

        let mac_all = web_actions_for_os(
            ShortcutOs::Mac,
            WEB_STATE_CAN_GO_BACK | WEB_STATE_CAN_GO_FORWARD,
        )
        .unwrap();
        assert_eq!(
            mac_all[1].shortcut,
            Some(Shortcut {
                key: ShortcutKey::BracketLeft,
                mods: SHORTCUT_MOD_PRIMARY,
            })
        );
        assert_eq!(
            mac_all[2].shortcut,
            Some(Shortcut {
                key: ShortcutKey::BracketRight,
                mods: SHORTCUT_MOD_PRIMARY,
            })
        );

        let win_all = web_actions_for_os(
            ShortcutOs::Windows,
            WEB_STATE_CAN_GO_BACK | WEB_STATE_CAN_GO_FORWARD,
        )
        .unwrap();
        assert_eq!(
            win_all[1].shortcut,
            Some(Shortcut {
                key: ShortcutKey::ArrowLeft,
                mods: SHORTCUT_MOD_ALT,
            })
        );
        assert_eq!(
            win_all[2].shortcut,
            Some(Shortcut {
                key: ShortcutKey::ArrowRight,
                mods: SHORTCUT_MOD_ALT,
            })
        );

        assert!(matches!(
            web_actions_for_os(ShortcutOs::Mac, 8),
            Err(Error::InvalidArgument { what: "state" })
        ));
    }
}
