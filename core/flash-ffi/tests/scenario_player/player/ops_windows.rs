//! Window management scenario ops for the Rust scenario player.

use std::ptr;

use flash_ffi::{
    FLASH_WINDOW_LAYOUT_OTHERS_LEAVE, FLASH_WINDOW_LAYOUT_OTHERS_MINIMIZE,
    FLASH_WINDOW_PLACEMENT_FLAG_NO_OTHER_SCREEN, FLASH_WINDOW_PLACEMENT_FLAG_NOTHING_TO_RESTORE,
    FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED, FlashError, FlashListHeader, FlashListKind, FlashStatus,
    FlashStr, FlashWindowAnchor, FlashWindowCommandRecord, FlashWindowCommandSpec,
    FlashWindowLayoutDraft, FlashWindowLayoutDraftWindow, FlashWindowLayoutRecord,
    FlashWindowLength, FlashWindowPlacement, FlashWindowRect, FlashWindowRequest,
    FlashWindowScreen, FlashWindowUnit, flash_error_free, flash_list_free,
    flash_window_command_add, flash_window_command_list, flash_window_command_remove,
    flash_window_command_update, flash_window_layout_list, flash_window_layout_remove,
    flash_window_layout_save, flash_window_place,
};

use super::super::bridge::Called;
use super::super::format::{Expect, Step};
use super::checks::{check_status, eq, ok};
use super::{Bound, Out, Player};

fn parse_anchor(name: &str) -> Result<u32, String> {
    match name {
        "top_left" => Ok(FlashWindowAnchor::TopLeft as u32),
        "top" => Ok(FlashWindowAnchor::Top as u32),
        "top_right" => Ok(FlashWindowAnchor::TopRight as u32),
        "left" => Ok(FlashWindowAnchor::Left as u32),
        "center" => Ok(FlashWindowAnchor::Center as u32),
        "right" => Ok(FlashWindowAnchor::Right as u32),
        "bottom_left" => Ok(FlashWindowAnchor::BottomLeft as u32),
        "bottom" => Ok(FlashWindowAnchor::Bottom as u32),
        "bottom_right" => Ok(FlashWindowAnchor::BottomRight as u32),
        other => Err(format!("unknown window anchor {other:?}")),
    }
}

fn parse_length(pair: &(f64, String)) -> Result<FlashWindowLength, String> {
    let unit = match pair.1.as_str() {
        "percent" => FlashWindowUnit::Percent as u32,
        "points" => FlashWindowUnit::Points as u32,
        other => return Err(format!("unknown window unit {other:?}")),
    };
    Ok(FlashWindowLength {
        value: pair.0,
        unit,
        reserved: 0,
    })
}

fn parse_screens(raw: &[[f64; 9]]) -> Vec<FlashWindowScreen> {
    raw.iter()
        .map(|s| FlashWindowScreen {
            frame: FlashWindowRect {
                x: s[0],
                y: s[1],
                width: s[2],
                height: s[3],
            },
            visible: FlashWindowRect {
                x: s[4],
                y: s[5],
                width: s[6],
                height: s[7],
            },
            scale: s[8],
        })
        .collect()
}

fn placement_flags(bits: u32) -> Vec<String> {
    let mut out = Vec::new();
    if bits & FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED != 0 {
        out.push("unchanged".into());
    }
    if bits & FLASH_WINDOW_PLACEMENT_FLAG_NOTHING_TO_RESTORE != 0 {
        out.push("nothing_to_restore".into());
    }
    if bits & FLASH_WINDOW_PLACEMENT_FLAG_NO_OTHER_SCREEN != 0 {
        out.push("no_other_screen".into());
    }
    out
}

fn finish_call(status: FlashStatus, err: *mut FlashError) -> Called {
    if !err.is_null() {
        // SAFETY: error came from an FFI call.
        unsafe { flash_error_free(err) };
    }
    Called {
        status,
        message: String::new(),
        details: String::new(),
    }
}

fn read_list_text(
    base: *const u8,
    text_off: usize,
    total: usize,
    offset: u32,
    len: u32,
) -> Result<String, String> {
    let start = text_off + offset as usize;
    let end = start + len as usize;
    if end > total {
        return Err("list text ref out of bounds".into());
    }
    // SAFETY: bounds checked against `total`.
    let bytes = unsafe { std::slice::from_raw_parts(base.add(start), len as usize) };
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| "invalid utf-8 in list text".to_owned())
}

impl Player<'_> {
    fn resolve_bound_id(&self, value: &serde_json::Value) -> Result<i64, String> {
        if let Some(n) = value.as_i64() {
            return Ok(n);
        }
        if let Some(s) = value.as_str() {
            return self.id(&Some(super::super::format::IdRef::Name(s.to_owned())));
        }
        Err(format!("invalid id value {value:?}"))
    }

    pub(super) fn op_window_place(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let screens = parse_screens(step.screens.as_deref().unwrap_or(&[]));
        let w = step.window.ok_or("window_place needs window")?;
        let token = step.token.unwrap_or(0);
        let layout_id = match &step.layout_id {
            Some(v) => self.resolve_bound_id(v)?,
            None => 0,
        };
        let cmd_owned = match step.command.as_deref() {
            Some(s) if s.starts_with('$') => self
                .id(&Some(super::super::format::IdRef::Name(s.to_owned())))?
                .to_string(),
            Some(s) => s.to_owned(),
            None => String::new(),
        };
        let req = FlashWindowRequest {
            struct_size: u32::try_from(size_of::<FlashWindowRequest>()).unwrap_or(88),
            screen_count: u32::try_from(screens.len()).unwrap_or(0),
            screens: screens.as_ptr(),
            window: FlashWindowRect {
                x: w[0],
                y: w[1],
                width: w[2],
                height: w[3],
            },
            window_token: token,
            command: FlashStr {
                ptr: cmd_owned.as_ptr(),
                len: cmd_owned.len(),
            },
            layout_id,
            entry: step.entry.unwrap_or(0),
            reserved: 0,
        };
        let mut out = FlashWindowPlacement {
            struct_size: 0,
            screen: 0,
            frame: FlashWindowRect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            flags: 0,
            reserved: 0,
        };
        let mut err = ptr::null_mut();
        // SAFETY: pointers are valid for the duration of this call.
        let status = unsafe {
            flash_window_place(
                core,
                &raw const req,
                &raw mut out,
                u32::try_from(size_of::<FlashWindowPlacement>()).unwrap_or(48),
                &raw mut err,
            )
        };
        let call = finish_call(status, err);
        check_status(step, &call)?;
        if !ok(&call) {
            return Ok(());
        }
        if let Some(want_screen) = e.screen {
            eq("screen", &out.screen, &want_screen)?;
        }
        if let Some(want_frame) = e.frame {
            let got = [out.frame.x, out.frame.y, out.frame.width, out.frame.height];
            eq("frame", &got, &want_frame)?;
        }
        if let Some(want_flags) = &e.flags {
            eq("flags", &placement_flags(out.flags), want_flags)?;
        }
        Ok(())
    }

    pub(super) fn op_window_command_list(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let mut raw: *mut FlashListHeader = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live; `raw` and `err` are writable.
        let status = unsafe { flash_window_command_list(core, &raw mut raw, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)?;
        if !ok(&call) {
            return Ok(());
        }
        if raw.is_null() {
            return Err("window_command_list returned NULL".into());
        }
        // SAFETY: `raw` came from `flash_window_command_list`.
        let header = unsafe { *raw };
        if header.list_kind != FlashListKind::WindowCommands as u32 {
            // SAFETY: `raw` came from `flash_window_command_list`.
            unsafe { flash_list_free(raw) };
            return Err(format!("unexpected list_kind {}", header.list_kind));
        }
        let base = raw.cast::<u8>();
        let header_len = size_of::<FlashListHeader>();
        let text_off = header.text_offset as usize;
        let total = header.total_len as usize;
        let mut keys = Vec::new();
        for i in 0..header.item_count as usize {
            // SAFETY: within record bounds.
            let r = unsafe {
                base.add(header_len + i * header.record_size as usize)
                    .cast::<FlashWindowCommandRecord>()
                    .read_unaligned()
            };
            keys.push(read_list_text(
                base,
                text_off,
                total,
                r.item_key.offset,
                r.item_key.len,
            )?);
        }
        // SAFETY: `raw` came from `flash_window_command_list`.
        unsafe { flash_list_free(raw) };
        if let Some(count) = e.count {
            eq("count", &u32::try_from(keys.len()).unwrap_or(0), &count)?;
        }
        if let Some(want_keys) = &e.keys {
            for want in want_keys {
                if !keys.contains(want) {
                    return Err(format!("window_command_list missing {want:?} in {keys:?}"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn op_window_command_add(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)?;
        let name = self.field(&step.name, "name", None)?;
        let anchor = parse_anchor(step.anchor.as_deref().unwrap_or("top_left"))?;
        let width = parse_length(
            step.width
                .as_ref()
                .ok_or("window_command_add needs width")?,
        )?;
        let height = parse_length(
            step.height
                .as_ref()
                .ok_or("window_command_add needs height")?,
        )?;
        let zero = FlashWindowLength {
            value: 0.0,
            unit: 0,
            reserved: 0,
        };
        let offset_x = match &step.offset_x {
            Some(p) => parse_length(p)?,
            None => zero,
        };
        let offset_y = match &step.offset_y {
            Some(p) => parse_length(p)?,
            None => zero,
        };
        let spec = FlashWindowCommandSpec {
            struct_size: u32::try_from(size_of::<FlashWindowCommandSpec>()).unwrap_or(88),
            anchor,
            name: FlashStr {
                ptr: name.as_ptr(),
                len: name.len(),
            },
            width,
            height,
            offset_x,
            offset_y,
        };
        let mut id: i64 = 0;
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live and pointers are valid.
        let status =
            unsafe { flash_window_command_add(core, &raw const spec, &raw mut id, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)?;
        if ok(&call) {
            self.bind(step, Bound::Int(id));
        }
        Ok(())
    }

    pub(super) fn op_window_command_update(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)?;
        let id = self.id(&step.id)?;
        let name = self.field(&step.name, "name", None)?;
        let anchor = parse_anchor(step.anchor.as_deref().unwrap_or("top_left"))?;
        let width = parse_length(
            step.width
                .as_ref()
                .ok_or("window_command_update needs width")?,
        )?;
        let height = parse_length(
            step.height
                .as_ref()
                .ok_or("window_command_update needs height")?,
        )?;
        let zero = FlashWindowLength {
            value: 0.0,
            unit: 0,
            reserved: 0,
        };
        let offset_x = match &step.offset_x {
            Some(p) => parse_length(p)?,
            None => zero,
        };
        let offset_y = match &step.offset_y {
            Some(p) => parse_length(p)?,
            None => zero,
        };
        let spec = FlashWindowCommandSpec {
            struct_size: u32::try_from(size_of::<FlashWindowCommandSpec>()).unwrap_or(88),
            anchor,
            name: FlashStr {
                ptr: name.as_ptr(),
                len: name.len(),
            },
            width,
            height,
            offset_x,
            offset_y,
        };
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live and pointers are valid.
        let status =
            unsafe { flash_window_command_update(core, id, &raw const spec, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)
    }

    pub(super) fn op_window_command_remove(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)?;
        let id = self.id(&step.id)?;
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live.
        let status = unsafe { flash_window_command_remove(core, id, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)
    }

    pub(super) fn op_window_layout_save(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let layout_id = match &step.layout_id {
            Some(v) => self.resolve_bound_id(v)?,
            None => 0,
        };
        let name = self.field(&step.name, "name", None)?;
        let others = match step.others.as_deref().unwrap_or("leave") {
            "leave" => FLASH_WINDOW_LAYOUT_OTHERS_LEAVE,
            "minimize" => FLASH_WINDOW_LAYOUT_OTHERS_MINIMIZE,
            other => return Err(format!("unknown others mode {other:?}")),
        };
        let screens = parse_screens(step.screens.as_deref().unwrap_or(&[]));
        let raw_wins = step.draft_windows.as_deref().unwrap_or(&[]);
        let native_wins: Vec<FlashWindowLayoutDraftWindow> = raw_wins
            .iter()
            .map(|(app, x, y, w, h)| FlashWindowLayoutDraftWindow {
                app: FlashStr {
                    ptr: app.as_ptr(),
                    len: app.len(),
                },
                frame: FlashWindowRect {
                    x: *x,
                    y: *y,
                    width: *w,
                    height: *h,
                },
            })
            .collect();
        let draft = FlashWindowLayoutDraft {
            struct_size: u32::try_from(size_of::<FlashWindowLayoutDraft>()).unwrap_or(56),
            others,
            layout_id,
            name: FlashStr {
                ptr: name.as_ptr(),
                len: name.len(),
            },
            screen_count: u32::try_from(screens.len()).unwrap_or(0),
            window_count: u32::try_from(native_wins.len()).unwrap_or(0),
            screens: screens.as_ptr(),
            windows: if native_wins.is_empty() {
                ptr::null()
            } else {
                native_wins.as_ptr()
            },
        };
        let mut id: i64 = 0;
        let mut dropped: u32 = 0;
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live and all pointers stay valid through the call.
        let status = unsafe {
            flash_window_layout_save(
                core,
                &raw const draft,
                &raw mut id,
                &raw mut dropped,
                &raw mut err,
            )
        };
        let call = finish_call(status, err);
        check_status(step, &call)?;
        if ok(&call) {
            self.bind(step, Bound::Int(id));
            if let Some(want_dropped) = e.count {
                eq("dropped", &dropped, &want_dropped)?;
            }
        }
        Ok(())
    }

    pub(super) fn op_window_layout_list(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let core = self.core(label)?;
        let mut raw: *mut FlashListHeader = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live.
        let status = unsafe { flash_window_layout_list(core, &raw mut raw, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)?;
        if !ok(&call) {
            return Ok(());
        }
        if raw.is_null() {
            return Err("window_layout_list returned NULL".into());
        }
        // SAFETY: `raw` came from `flash_window_layout_list`.
        let header = unsafe { *raw };
        if header.list_kind != FlashListKind::WindowLayouts as u32 {
            // SAFETY: `raw` came from `flash_window_layout_list`.
            unsafe { flash_list_free(raw) };
            return Err(format!("unexpected list_kind {}", header.list_kind));
        }
        let base = raw.cast::<u8>();
        let header_len = size_of::<FlashListHeader>();
        let text_off = header.text_offset as usize;
        let total = header.total_len as usize;
        let mut names = Vec::new();
        for i in 0..header.item_count as usize {
            // SAFETY: within layout records prefix.
            let rec = unsafe {
                base.add(header_len + i * header.record_size as usize)
                    .cast::<FlashWindowLayoutRecord>()
                    .read_unaligned()
            };
            names.push(read_list_text(
                base,
                text_off,
                total,
                rec.name.offset,
                rec.name.len,
            )?);
        }
        // SAFETY: `raw` came from `flash_window_layout_list`.
        unsafe { flash_list_free(raw) };
        if let Some(want_names) = &e.names {
            eq("names", &names, want_names)?;
        }
        if let Some(want_count) = e.count {
            eq(
                "count",
                &u32::try_from(names.len()).unwrap_or(0),
                &want_count,
            )?;
        }
        Ok(())
    }

    pub(super) fn op_window_layout_remove(&mut self, step: &Step, label: usize) -> Out {
        let core = self.core(label)?;
        let id = self.id(&step.id)?;
        let mut err = ptr::null_mut();
        // SAFETY: `core` is live.
        let status = unsafe { flash_window_layout_remove(core, id, &raw mut err) };
        let call = finish_call(status, err);
        check_status(step, &call)
    }
}
