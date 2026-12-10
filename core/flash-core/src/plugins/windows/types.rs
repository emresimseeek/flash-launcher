//! Window management DTOs, input validation, and SQLite row mappers.

use flash_store::{WindowCommandRow, WindowLayoutRow};

use crate::error::Error;

use super::{
    CustomCommand, CustomGeometry, LAYOUT_KEY_PREFIX, LAYOUT_OTHERS_MINIMIZE, LayoutEntryGeometry,
    MAX_LAYOUT_APP_BYTES, MAX_LAYOUT_DRAFT_WINDOWS, MAX_PERCENT, MAX_POINTS, MAX_SCREENS,
    MAX_WINDOW_COMMAND_NAME_CHARS, WindowAnchor, WindowLength, WindowRect, WindowScreen,
    WindowUnit,
};

/// Validated specification of a user-defined custom window command.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowCommandSpec {
    /// Display name (trimmed on save).
    pub name: String,
    /// Anchor point on the target screen.
    pub anchor: WindowAnchor,
    /// Target width.
    pub width: WindowLength,
    /// Target height.
    pub height: WindowLength,
    /// Horizontal offset.
    pub offset_x: WindowLength,
    /// Vertical offset.
    pub offset_y: WindowLength,
}

impl WindowCommandSpec {
    /// Geometry of this command definition.
    #[must_use]
    pub fn geometry(&self) -> CustomGeometry {
        CustomGeometry {
            anchor: self.anchor,
            width: self.width,
            height: self.height,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
        }
    }
}

/// One window command returned by `flash_window_command_list` (built-in or custom).
#[derive(Debug, Clone, PartialEq)]
pub struct WindowCommandEntry {
    /// Full item key (`"windows:left_half"`, `"windows:7"`).
    pub item_key: String,
    /// Display title.
    pub title: String,
    /// Symbol key (`"left_half"`, `"custom"`).
    pub icon_key: String,
    /// `WINDOW_COMMAND_FLAG_*` bits.
    pub flags: u32,
    /// Custom geometry when `flags & WINDOW_COMMAND_FLAG_CUSTOM != 0`, else zeroed defaults.
    pub geometry: Option<CustomGeometry>,
}

/// One window passed in a layout save draft.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayoutDraftWindow {
    /// App identity (bundle id on macOS, AUMID or path on Windows).
    pub app: String,
    /// Current window frame in the app's coordinate space.
    pub frame: WindowRect,
}

/// Input to `Core::window_layout_save`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayoutDraft {
    /// `0` to create a new layout, or an existing layout id to replace its entries.
    pub layout_id: i64,
    /// Display name.
    pub name: String,
    /// What to do with other windows (`LAYOUT_OTHERS_*`).
    pub others: u32,
    /// Displays in the app's coordinate space.
    pub screens: Vec<WindowScreen>,
    /// Captured windows in app order (up to [`MAX_LAYOUT_DRAFT_WINDOWS`]).
    pub windows: Vec<WindowLayoutDraftWindow>,
}

/// One entry of a saved window layout.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayoutEntry {
    /// App identity.
    pub app: String,
    /// Display slot index.
    pub display: u32,
    /// Fractional geometry on that display.
    pub geometry: LayoutEntryGeometry,
    /// Whether applying the layout opens the app when not running.
    pub opens_app: bool,
}

/// One saved window layout.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowLayout {
    /// Database id (never reused).
    pub id: i64,
    /// Full item key (`"windows:layout.<id>"`).
    pub item_key: String,
    /// Display name.
    pub name: String,
    /// What to do with other windows (`LAYOUT_OTHERS_*`).
    pub others: u32,
    /// Ordered entries.
    pub entries: Vec<WindowLayoutEntry>,
}

/// Target of a `window_place` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceTarget<'a> {
    /// Built-in or custom command id (`"left_half"`, `"7"`).
    Command(&'a str),
    /// Saved layout entry `(layout_id, entry_index)`.
    LayoutEntry {
        /// Layout database id.
        layout_id: i64,
        /// Zero-based entry index.
        entry: u32,
    },
}

/// Input to `Core::window_place`.
#[derive(Debug, Clone, Copy)]
pub struct WindowPlaceRequest<'a> {
    /// Current displays (1..=[`MAX_SCREENS`]).
    pub screens: &'a [WindowScreen],
    /// Current frame of the window to place.
    pub window: WindowRect,
    /// Opaque stable token for the window.
    pub window_token: u64,
    /// Built-in/custom command id or layout entry.
    pub target: PlaceTarget<'a>,
}

pub(super) fn check_window_name<'a>(name: &'a str, what: &'static str) -> Result<&'a str, Error> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_WINDOW_COMMAND_NAME_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(Error::InvalidArgument { what });
    }
    Ok(trimmed)
}

pub(super) fn validate_size(len: WindowLength, what: &'static str) -> Result<(), Error> {
    if !len.value.is_finite() || len.value <= 0.0 {
        return Err(Error::InvalidArgument { what });
    }
    let max = match len.unit {
        WindowUnit::Percent => MAX_PERCENT,
        WindowUnit::Points => MAX_POINTS,
    };
    if len.value > max {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

pub(super) fn validate_offset(len: WindowLength, what: &'static str) -> Result<(), Error> {
    if !len.value.is_finite() {
        return Err(Error::InvalidArgument { what });
    }
    let max = match len.unit {
        WindowUnit::Percent => MAX_PERCENT,
        WindowUnit::Points => MAX_POINTS,
    };
    if !(-max..=max).contains(&len.value) {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

pub(super) fn validate_command_spec(spec: &WindowCommandSpec) -> Result<&str, Error> {
    let name = check_window_name(&spec.name, "name")?;
    validate_size(spec.width, "width")?;
    validate_size(spec.height, "height")?;
    validate_offset(spec.offset_x, "offset_x")?;
    validate_offset(spec.offset_y, "offset_y")?;
    Ok(name)
}

pub(super) fn validate_screens(screens: &[WindowScreen]) -> Result<(), Error> {
    if screens.is_empty() || screens.len() > MAX_SCREENS {
        return Err(Error::InvalidArgument { what: "screens" });
    }
    if !screens.iter().all(|s| s.is_valid()) {
        return Err(Error::InvalidArgument { what: "screens" });
    }
    Ok(())
}

pub(super) fn validate_layout_draft(draft: &WindowLayoutDraft) -> Result<&str, Error> {
    if draft.layout_id < 0 {
        return Err(Error::InvalidArgument { what: "layout_id" });
    }
    let name = check_window_name(&draft.name, "name")?;
    if draft.others > LAYOUT_OTHERS_MINIMIZE {
        return Err(Error::InvalidArgument { what: "others" });
    }
    validate_screens(&draft.screens)?;
    if draft.windows.len() > MAX_LAYOUT_DRAFT_WINDOWS {
        return Err(Error::InvalidArgument { what: "windows" });
    }
    for win in &draft.windows {
        if win.app.is_empty() || win.app.len() > MAX_LAYOUT_APP_BYTES || !win.frame.is_valid() {
            return Err(Error::InvalidArgument { what: "windows" });
        }
    }
    Ok(name)
}

pub(super) fn row_from_spec(id: i64, name: &str, spec: &WindowCommandSpec) -> WindowCommandRow {
    WindowCommandRow {
        id,
        name: name.to_owned(),
        anchor: spec.anchor as u32,
        width: spec.width.value,
        width_unit: spec.width.unit as u32,
        height: spec.height.value,
        height_unit: spec.height.unit as u32,
        offset_x: spec.offset_x.value,
        offset_x_unit: spec.offset_x.unit as u32,
        offset_y: spec.offset_y.value,
        offset_y_unit: spec.offset_y.unit as u32,
    }
}

pub(super) fn custom_from_row(row: WindowCommandRow) -> Option<CustomCommand> {
    let anchor = WindowAnchor::from_u32(row.anchor)?;
    let width = WindowLength {
        value: row.width,
        unit: WindowUnit::from_u32(row.width_unit)?,
    };
    let height = WindowLength {
        value: row.height,
        unit: WindowUnit::from_u32(row.height_unit)?,
    };
    let offset_x = WindowLength {
        value: row.offset_x,
        unit: WindowUnit::from_u32(row.offset_x_unit)?,
    };
    let offset_y = WindowLength {
        value: row.offset_y,
        unit: WindowUnit::from_u32(row.offset_y_unit)?,
    };
    Some(CustomCommand {
        id: row.id,
        stable_id: row.id.to_string().into_boxed_str(),
        name: row.name,
        geometry: CustomGeometry {
            anchor,
            width,
            height,
            offset_x,
            offset_y,
        },
    })
}

pub(super) fn layout_from_row(row: WindowLayoutRow) -> WindowLayout {
    let entries = row
        .entries
        .into_iter()
        .map(|e| WindowLayoutEntry {
            app: e.app,
            display: e.display,
            geometry: LayoutEntryGeometry {
                display: e.display,
                x: e.x,
                y: e.y,
                width: e.width,
                height: e.height,
            },
            opens_app: e.opens_app,
        })
        .collect();
    WindowLayout {
        id: row.id,
        item_key: format!("windows:{LAYOUT_KEY_PREFIX}{}", row.id),
        name: row.name,
        others: row.others,
        entries,
    }
}
