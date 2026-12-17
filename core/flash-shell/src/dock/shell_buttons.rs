//! The shell buttons the dock can carry: Start, File Explorer, Search and Task View before the
//! pins, System Tray and Show Desktop at the far end. Each one is a switch of its own. Pure:
//! which buttons show, where they go and which keys the system shortcut uses; pressing them is
//! Windows glue.

use super::config::{Buttons, SearchTarget};
use super::model::{IconSource, Item, ItemKind};

/// One shell button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellButton {
    /// Opens Start.
    Start,
    /// Opens File Explorer.
    FileExplorer,
    /// Opens search (Flash's launcher or Windows Search).
    Search,
    /// Opens Task View.
    TaskView,
    /// Opens the Glass System Tray Popover.
    Tray,
    /// Shows the desktop (again: brings the windows back).
    ShowDesktop,
}

/// `VK_LWIN`.
pub const VK_LWIN: u16 = 0x5B;
/// `VK_TAB`.
pub const VK_TAB: u16 = 0x09;
/// The E key.
pub const VK_E: u16 = 0x45;
/// The S key.
pub const VK_S: u16 = 0x53;
/// The D key.
pub const VK_D: u16 = 0x44;

impl ShellButton {
    /// Every button in dock order.
    pub const ALL: [Self; 6] = [
        Self::Start,
        Self::FileExplorer,
        Self::Search,
        Self::TaskView,
        Self::Tray,
        Self::ShowDesktop,
    ];

    /// Its slot key (never clashes with an app key: those are ids or paths).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Start => "button:start",
            Self::FileExplorer => "button:file-explorer",
            Self::Search => "button:search",
            Self::TaskView => "button:task-view",
            Self::Tray => "button:tray",
            Self::ShowDesktop => "button:show-desktop",
        }
    }

    /// The name shown on hover.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::FileExplorer => "File Explorer",
            Self::Search => "Search",
            Self::TaskView => "Task View",
            Self::Tray => "System tray",
            Self::ShowDesktop => "Show desktop",
        }
    }

    /// Whether it sits before the pins (else at the far end).
    #[must_use]
    pub fn leading(self) -> bool {
        !matches!(self, Self::Tray | Self::ShowDesktop)
    }

    /// Whether the settings turn it on.
    #[must_use]
    pub fn enabled(self, b: &Buttons) -> bool {
        match self {
            Self::Start => b.start,
            Self::FileExplorer => b.file_explorer,
            Self::Search => b.search,
            Self::TaskView => b.task_view,
            Self::Tray => b.tray,
            Self::ShowDesktop => b.show_desktop,
        }
    }

    /// The system shortcut it sends, as virtual keys pressed in order and released in reverse;
    /// `None` when Flash handles it (search in Flash's launcher or the system tray popover).
    #[must_use]
    pub fn keys(self, search: SearchTarget) -> Option<&'static [u16]> {
        match (self, search) {
            (Self::Start, _) => Some(&[VK_LWIN]),
            (Self::FileExplorer, _) => Some(&[VK_LWIN, VK_E]),
            (Self::Search, SearchTarget::Flash) | (Self::Tray, _) => None,
            (Self::Search, SearchTarget::Windows) => Some(&[VK_LWIN, VK_S]),
            (Self::TaskView, _) => Some(&[VK_LWIN, VK_TAB]),
            (Self::ShowDesktop, _) => Some(&[VK_LWIN, VK_D]),
        }
    }

    /// The button a slot key names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.key() == key)
    }
}

fn item(button: ShellButton) -> Item {
    Item {
        kind: ItemKind::Button(button),
        key: button.key().to_owned(),
        target: String::new(),
        label: button.label().to_owned(),
        pinned: false,
        windows: Vec::new(),
        active: false,
        icon: IconSource::Button(button),
    }
}

/// `items` with the enabled buttons added: the leading ones first, then a divider; a divider and
/// the trailing buttons (System Tray, Show Desktop) at the end.
#[must_use]
pub fn decorate(items: Vec<Item>, buttons: &Buttons) -> Vec<Item> {
    let lead: Vec<Item> = ShellButton::ALL
        .into_iter()
        .filter(|b| b.leading() && b.enabled(buttons))
        .map(item)
        .collect();
    let tail: Vec<Item> = ShellButton::ALL
        .into_iter()
        .filter(|b| !b.leading() && b.enabled(buttons))
        .map(item)
        .collect();
    if lead.is_empty() && tail.is_empty() {
        return items;
    }
    let mut out = lead;
    if !out.is_empty() && !items.is_empty() {
        out.push(Item::divider());
    }
    let any = !items.is_empty();
    out.extend(items);
    if !tail.is_empty() {
        if any || !out.is_empty() {
            out.push(Item::divider());
        }
        out.extend(tail);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(key: &str) -> Item {
        Item {
            kind: ItemKind::App,
            key: key.to_owned(),
            target: key.to_owned(),
            label: key.to_owned(),
            pinned: true,
            windows: Vec::new(),
            active: false,
            icon: IconSource::None,
        }
    }

    fn keys(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn no_buttons_changes_nothing() {
        let items = vec![app("a"), app("b")];
        assert_eq!(decorate(items.clone(), &Buttons::NONE), items);
    }

    #[test]
    fn leading_buttons_then_divider_then_items_then_show_desktop() {
        let all = Buttons {
            start: true,
            file_explorer: true,
            search: true,
            task_view: true,
            show_desktop: true,
            tray: false,
        };
        let out = decorate(vec![app("a")], &all);
        assert_eq!(
            keys(&out),
            vec![
                "button:start",
                "button:file-explorer",
                "button:search",
                "button:task-view",
                "divider",
                "a",
                "divider",
                "button:show-desktop"
            ]
        );
        assert!(matches!(out[0].kind, ItemKind::Button(ShellButton::Start)));
        assert!(matches!(
            out[1].kind,
            ItemKind::Button(ShellButton::FileExplorer)
        ));

        let with_tray = Buttons { tray: true, ..all };
        assert_eq!(
            keys(&decorate(vec![app("a")], &with_tray)),
            vec![
                "button:start",
                "button:file-explorer",
                "button:search",
                "button:task-view",
                "divider",
                "a",
                "divider",
                "button:tray",
                "button:show-desktop"
            ]
        );
    }

    #[test]
    fn each_switch_is_independent() {
        let only_view = Buttons {
            task_view: true,
            ..Buttons::NONE
        };
        assert_eq!(
            keys(&decorate(vec![app("a")], &only_view)),
            vec!["button:task-view", "divider", "a"]
        );
        let only_desktop = Buttons {
            show_desktop: true,
            ..Buttons::NONE
        };
        assert_eq!(
            keys(&decorate(vec![app("a")], &only_desktop)),
            vec!["a", "divider", "button:show-desktop"]
        );
        assert_eq!(
            keys(&decorate(Vec::new(), &only_desktop)),
            vec!["button:show-desktop"]
        );
    }

    #[test]
    fn shortcuts() {
        assert_eq!(
            ShellButton::Start.keys(SearchTarget::Flash),
            Some(&[VK_LWIN][..])
        );
        assert_eq!(
            ShellButton::FileExplorer.keys(SearchTarget::Flash),
            Some(&[VK_LWIN, VK_E][..])
        );
        assert_eq!(ShellButton::Search.keys(SearchTarget::Flash), None);
        assert_eq!(
            ShellButton::Search.keys(SearchTarget::Windows),
            Some(&[VK_LWIN, 0x53][..])
        );
        assert_eq!(
            ShellButton::TaskView.keys(SearchTarget::Flash),
            Some(&[VK_LWIN, VK_TAB][..])
        );
        assert_eq!(ShellButton::Tray.keys(SearchTarget::Flash), None);
        assert_eq!(
            ShellButton::ShowDesktop.keys(SearchTarget::Windows),
            Some(&[VK_LWIN, 0x44][..])
        );
    }

    #[test]
    fn keys_round_trip() {
        for b in ShellButton::ALL {
            assert_eq!(ShellButton::from_key(b.key()), Some(b));
        }
        assert_eq!(ShellButton::from_key("button:other"), None);
    }
}
