//! What the dock shows, without the OS: pinned apps in the user's order with the windows that
//! belong to them, then running apps nobody pinned, then folder stacks and the Recycle Bin, with
//! dividers between the sections. Also which windows count as apps and when the dock hides.

use super::config::{AutoHide, Pin, normalize};
use super::layout::SlotKind;
use super::shell_buttons::ShellButton;

/// An open top-level window, as the tracker read it. Names and paths never leave the helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindow {
    /// The window handle (as a number).
    pub handle: isize,
    /// Its app id (AUMID), as written.
    pub app_id: Option<String>,
    /// The program behind it, as written.
    pub exe: Option<String>,
    /// The app's display name.
    pub name: String,
    /// Whether it is minimized.
    pub minimized: bool,
}

impl AppWindow {
    /// The group key: the app id when it has one, else the program, in lower case.
    #[must_use]
    pub fn key(&self) -> String {
        self.app_id
            .as_deref()
            .filter(|a| !a.trim().is_empty())
            .or(self.exe.as_deref())
            .map_or_else(String::new, normalize)
    }

    /// Whether it belongs to the app keyed `key` (by app id or by program).
    #[must_use]
    pub fn matches(&self, key: &str) -> bool {
        !key.is_empty()
            && (self.app_id.as_deref().map(normalize).as_deref() == Some(key)
                || self.exe.as_deref().map(normalize).as_deref() == Some(key))
    }
}

/// What a slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A pinned or running app.
    App,
    /// The line between sections.
    Divider,
    /// A folder stack.
    Stack,
    /// The Recycle Bin.
    RecycleBin,
    /// A shell button (Start, Search, Task View, Show Desktop).
    Button(ShellButton),
}

/// Where an item's icon comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconSource {
    /// A PNG Flash.exe already drew.
    File(String),
    /// The shell's icon for a path or `shell:AppsFolder\<id>`.
    Shell(String),
    /// An app with an app id (AUMID): its package's own unplated logo when it is packaged, else
    /// the shell's icon for the id, else for the program (the second field).
    App(String, Option<String>),
    /// A picture shown as it is (a cover), never cropped or resized to an icon slot.
    Art(String),
    /// Flash's drawn folder stack.
    Stack,
    /// Flash's drawn Recycle Bin (empty or full).
    RecycleBin(bool),
    /// Flash's drawn shell button.
    Button(ShellButton),
    /// Nothing to draw.
    None,
}

/// One slot of the dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What it holds.
    pub kind: ItemKind,
    /// The match key (apps), the folder (stacks), or a fixed name.
    pub key: String,
    /// What opening it starts.
    pub target: String,
    /// The name shown on hover.
    pub label: String,
    /// Whether the app is pinned.
    pub pinned: bool,
    /// Its open windows, in the order found.
    pub windows: Vec<isize>,
    /// Whether one of its windows is in front.
    pub active: bool,
    /// Where its icon comes from.
    pub icon: IconSource,
}

impl Item {
    /// Whether an app has a window open.
    #[must_use]
    pub fn running(&self) -> bool {
        !self.windows.is_empty()
    }

    /// The slot geometry.
    #[must_use]
    pub fn slot(&self) -> SlotKind {
        if self.kind == ItemKind::Divider {
            SlotKind::Divider
        } else {
            SlotKind::Icon
        }
    }

    /// The line between sections.
    #[must_use]
    pub fn divider() -> Self {
        Self {
            kind: ItemKind::Divider,
            key: "divider".to_owned(),
            target: String::new(),
            label: String::new(),
            pinned: false,
            windows: Vec::new(),
            active: false,
            icon: IconSource::None,
        }
    }
}

/// The Recycle Bin's key.
pub const RECYCLE_BIN: &str = "recycle-bin";
/// The shell link that opens the Recycle Bin.
pub const RECYCLE_BIN_TARGET: &str = "shell:RecycleBinFolder";

/// A pinned app's icon: a packaged or registered app (`shell:AppsFolder\<id>`) draws its own
/// logo, so pinned and running copies of it match; anything else uses the picture Flash.exe drew,
/// else the shell's icon for the target.
fn pin_icon(target: &str, drawn: Option<&String>) -> IconSource {
    let id = target
        .get(..APPS_FOLDER.len())
        .filter(|head| head.eq_ignore_ascii_case(APPS_FOLDER))
        .map(|_| &target[APPS_FOLDER.len()..])
        .filter(|id| !id.trim().is_empty());
    match (id, drawn) {
        (Some(id), _) => IconSource::App(id.to_owned(), None),
        (None, Some(file)) => IconSource::File(file.clone()),
        (None, None) => IconSource::Shell(target.to_owned()),
    }
}

const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// Builds the dock's slots. `recycle` is `None` when the Recycle Bin is not shown, else whether
/// it holds anything.
#[must_use]
pub fn build(
    pins: &[Pin],
    windows: &[AppWindow],
    foreground: isize,
    stacks: &[String],
    recycle: Option<bool>,
) -> Vec<Item> {
    let mut taken = vec![false; windows.len()];
    let mut items = Vec::new();
    for pin in pins {
        let mut own = Vec::new();
        for (i, w) in windows.iter().enumerate() {
            if !taken[i] && w.matches(&pin.key) {
                taken[i] = true;
                own.push(w.handle);
            }
        }
        items.push(Item {
            kind: ItemKind::App,
            key: pin.key.clone(),
            target: pin.target.clone(),
            label: pin.label.clone(),
            pinned: true,
            active: own.contains(&foreground),
            windows: own,
            icon: pin_icon(&pin.target, pin.icon.as_ref()),
        });
    }
    let mut running: Vec<Item> = Vec::new();
    for (i, w) in windows.iter().enumerate() {
        if taken[i] {
            continue;
        }
        let key = w.key();
        if key.is_empty() {
            continue;
        }
        if let Some(group) = running.iter_mut().find(|r| r.key == key) {
            group.windows.push(w.handle);
            group.active |= w.handle == foreground;
            continue;
        }
        let target = match (&w.app_id, &w.exe) {
            (Some(id), _) if !id.trim().is_empty() => format!("shell:AppsFolder\\{id}"),
            (_, Some(exe)) => exe.clone(),
            _ => continue,
        };
        running.push(Item {
            kind: ItemKind::App,
            icon: match &w.app_id {
                Some(id) if !id.trim().is_empty() => IconSource::App(id.clone(), w.exe.clone()),
                _ => IconSource::Shell(w.exe.clone().unwrap_or_else(|| target.clone())),
            },
            key,
            target,
            label: w.name.clone(),
            pinned: false,
            windows: vec![w.handle],
            active: w.handle == foreground,
        });
    }
    if !items.is_empty() && !running.is_empty() {
        items.push(Item::divider());
    }
    items.extend(running);
    let tail = !stacks.is_empty() || recycle.is_some();
    if tail && !items.is_empty() {
        items.push(Item::divider());
    }
    for path in stacks {
        items.push(Item {
            kind: ItemKind::Stack,
            key: normalize(path),
            target: path.clone(),
            label: folder_name(path),
            pinned: true,
            windows: Vec::new(),
            active: false,
            icon: IconSource::Stack,
        });
    }
    if let Some(full) = recycle {
        items.push(Item {
            kind: ItemKind::RecycleBin,
            key: RECYCLE_BIN.to_owned(),
            target: RECYCLE_BIN_TARGET.to_owned(),
            label: "Recycle Bin".to_owned(),
            pinned: true,
            windows: Vec::new(),
            active: false,
            icon: IconSource::RecycleBin(full),
        });
    }
    items
}

/// A readable name for a program known only by its file: the file name without `.exe`, and when
/// that is all lower case (`goodbyedpi`, `my_tool`) each word capitalised, underscores as spaces.
#[must_use]
pub fn program_name(path: &str) -> String {
    let file = folder_name(path);
    let stem = match file.len().checked_sub(4) {
        Some(cut) if file.is_char_boundary(cut) && file[cut..].eq_ignore_ascii_case(".exe") => {
            &file[..cut]
        }
        _ => file.as_str(),
    };
    if stem.chars().any(char::is_uppercase) {
        return stem.to_owned();
    }
    let mut out = String::with_capacity(stem.len());
    let mut start = true;
    for c in stem.chars() {
        let c = if c == '_' { ' ' } else { c };
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = matches!(c, ' ' | '-' | '.');
    }
    out
}

/// The last path component (without a trailing separator), or the whole path.
#[must_use]
pub fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(trimmed)
        .to_owned()
}

/// The pinned order after moving the pin at `from` to `to` (both pin indexes).
#[must_use]
pub fn reorder(keys: &[String], from: usize, to: usize) -> Vec<String> {
    let mut out = keys.to_vec();
    if from < out.len() {
        let moved = out.remove(from);
        let at = to.min(out.len());
        out.insert(at, moved);
    }
    out
}

/// What the tracker knows about a top-level window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a flat record of independent window facts"
)]
pub struct WindowFacts {
    /// `IsWindowVisible`.
    pub visible: bool,
    /// DWM cloaks it (another virtual desktop, a suspended app).
    pub cloaked: bool,
    /// It has an owner window (dialogs, palettes).
    pub owned: bool,
    /// `WS_EX_TOOLWINDOW`.
    pub tool: bool,
    /// `WS_EX_APPWINDOW`: always counts as an app.
    pub app_window: bool,
    /// `WS_EX_NOACTIVATE`.
    pub no_activate: bool,
    /// It has a title.
    pub titled: bool,
    /// It has no area.
    pub empty: bool,
    /// It belongs to this helper.
    pub own: bool,
    /// It is part of the shell (desktop, taskbar).
    pub shell: bool,
}

/// Whether a window gets a dock slot (the same rule the taskbar follows for its buttons).
#[must_use]
pub fn eligible(f: WindowFacts) -> bool {
    if !f.visible || f.cloaked || f.own || f.shell || f.empty {
        return false;
    }
    if f.app_window {
        return true;
    }
    !f.owned && !f.tool && !f.no_activate && f.titled
}

/// The monitors a fullscreen window holds, from `(monitor, covers it)` for each shown,
/// unminimized app window in z-order (front first): only the frontmost window on each monitor
/// decides, so a fullscreen game behind a browser on the same monitor does not hide its dock,
/// and a game on one monitor leaves the other monitors' docks alone.
#[must_use]
pub fn fullscreen_monitors(front_to_back: &[(isize, bool)]) -> Vec<isize> {
    let mut decided: Vec<isize> = Vec::new();
    let mut full = Vec::new();
    for &(monitor, covers) in front_to_back {
        if decided.contains(&monitor) {
            continue;
        }
        decided.push(monitor);
        if covers {
            full.push(monitor);
        }
    }
    full
}

/// The least a hidden dock slides toward its edge, in DIPs.
pub const HIDDEN_MIN: f32 = 72.0;
/// Room a hidden dock keeps past its own extent, in DIPs, so no rim or shadow peeks out.
pub const HIDDEN_CLEAR: f32 = 16.0;
/// The reveal strip along a hidden dock's edge, in DIPs.
pub const EDGE_BAND: f32 = 5.0;

/// How far a hidden dock slides, in pixels: at least 72 DIP, and always past its own `cross`
/// extent (pixels) plus the larger of 16 DIP and the shadow's reach above it (`shadow_above`).
#[must_use]
pub fn hidden_offset(cross: f32, shadow_above: f32, scale: f32) -> f32 {
    (HIDDEN_MIN * scale)
        .max(cross + (HIDDEN_CLEAR * scale).max(shadow_above))
        .ceil()
}

/// The reveal strip's depth in pixels: 5 DIP rounded up, at least 4 px, plus 2 px so the
/// pointer finds it against the screen edge at any scale.
#[must_use]
pub fn edge_band(scale: f32) -> f32 {
    (EDGE_BAND * scale).ceil().max(4.0) + 2.0
}

/// What decides whether the dock shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a flat record of independent inputs"
)]
pub struct Visibility {
    /// The auto-hide mode.
    pub mode: AutoHide,
    /// Flash's game mode is on.
    pub game: bool,
    /// A fullscreen window is in front on this monitor.
    pub fullscreen: bool,
    /// A window covers the dock's strip.
    pub overlapped: bool,
    /// The pointer is over the dock.
    pub pointer_inside: bool,
    /// The pointer touches the edge the dock hides at.
    pub pointer_at_edge: bool,
    /// A menu, drag or preview of the dock is open.
    pub holding: bool,
}

/// Whether the dock should show now.
#[must_use]
pub fn shows(v: Visibility) -> bool {
    if v.game || (v.fullscreen && !v.holding) {
        return false;
    }
    if v.holding || v.pointer_inside || v.pointer_at_edge {
        return true;
    }
    match v.mode {
        AutoHide::Never => true,
        AutoHide::Smart => !v.overlapped,
        AutoHide::Always => false,
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
