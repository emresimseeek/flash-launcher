//! Pure cross-platform system tray icon store and `SHELLTRAYDATA` (`NOTIFYICONDATA32`) wire
//! parser. Compiled and tested on every OS with zero `unsafe`.
//!
//! Inside `WM_COPYDATA` (`dwData == 1`), `shell32.dll` marshals `NOTIFYICONDATAW` using 32-bit
//! handles (`hWnd: u32`, `hIcon: u32`, `hBalloonIcon: u32`) even on 64-bit Windows. Handles are
//! parsed directly from little-endian byte offsets and sign-extended to 64-bit (`i64::from(raw as
//! i32)`), avoiding any struct alignment or pointer-width UB.

#![deny(unsafe_code)]

/// `SHELLTRAYDATA.dwSignature` (`0x34753423`).
pub const SHELLTRAY_SIGNATURE: u32 = 0x3475_3423;

/// `COPYDATASTRUCT.dwData` value carrying `SHELLTRAYDATA`.
pub const COPYDATA_TRAY_ICON: usize = 1;

/// `NIM_ADD`.
pub const NIM_ADD: u32 = 0;
/// `NIM_MODIFY`.
pub const NIM_MODIFY: u32 = 1;
/// `NIM_DELETE`.
pub const NIM_DELETE: u32 = 2;
/// `NIM_SETFOCUS`.
pub const NIM_SETFOCUS: u32 = 3;
/// `NIM_SETVERSION`.
pub const NIM_SETVERSION: u32 = 4;

/// `NIF_MESSAGE`.
pub const NIF_MESSAGE: u32 = 0x0000_0001;
/// `NIF_ICON`.
pub const NIF_ICON: u32 = 0x0000_0002;
/// `NIF_TIP`.
pub const NIF_TIP: u32 = 0x0000_0004;
/// `NIF_STATE`.
pub const NIF_STATE: u32 = 0x0000_0008;
/// `NIF_GUID`.
pub const NIF_GUID: u32 = 0x0000_0020;

/// `NIS_HIDDEN`.
pub const NIS_HIDDEN: u32 = 0x0000_0001;

/// Maximum pixel dimension kept for a decoded tray icon bitmap. Icons up to this size (including
/// native 16×16, 20×20, 24×24, 32×32, 40×40 and 48×48 DPI-scaled HICONs) are preserved
/// pixel-for-pixel without upscaling or padding crops; oversized icons are downscaled cleanly.
pub const MAX_TRAY_ICON_PX: u32 = 48;

/// Encodes a standard Windows `GUID` into its 16-byte little-endian binary representation.
#[must_use]
pub const fn guid_le(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    let b1 = d1.to_le_bytes();
    let b2 = d2.to_le_bytes();
    let b3 = d3.to_le_bytes();
    [
        b1[0], b1[1], b1[2], b1[3], b2[0], b2[1], b3[0], b3[1], d4[0], d4[1], d4[2], d4[3], d4[4],
        d4[5], d4[6], d4[7],
    ]
}

/// Windows Explorer built-in Volume (`SndVolSSO`) tray icon GUID:
/// `{7820AE73-23E3-4229-82C1-E41CB67D5B9C}`.
pub const SHELL_VOLUME_GUID: [u8; 16] = guid_le(
    0x7820_AE73,
    0x23E3,
    0x4229,
    [0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C],
);

/// Windows Explorer built-in Network (`pnidui`) tray icon GUID:
/// `{7820AE74-23E3-4229-82C1-E41CB67D5B9C}`.
pub const SHELL_NETWORK_GUID: [u8; 16] = guid_le(
    0x7820_AE74,
    0x23E3,
    0x4229,
    [0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C],
);

/// Windows Explorer built-in Power/Battery (`batmeter`) tray icon GUID:
/// `{7820AE75-23E3-4229-82C1-E41CB67D5B9C}`.
pub const SHELL_POWER_GUID: [u8; 16] = guid_le(
    0x7820_AE75,
    0x23E3,
    0x4229,
    [0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C],
);

/// Flash's own notification-area icon GUID (`{B72CEE4A-7C3E-48A3-ABA6-3E319761AE48}`), excluded
/// from the fallback popover so Flash never shows itself inside its own tray grid.
pub const FLASH_OWN_TRAY_GUID: [u8; 16] = guid_le(
    0xB72C_EE4A,
    0x7C3E,
    0x48A3,
    [0xAB, 0xA6, 0x3E, 0x31, 0x97, 0x61, 0xAE, 0x48],
);

/// Returns `true` for Windows Explorer's built-in Quick Settings shell icons (Volume, Network,
/// Power/Battery) which Windows 11 hides from its own `^` overflow grid and which ignore
/// `PostMessageW` tray click callbacks.
#[must_use]
pub fn is_explorer_quick_settings_guid(guid: Option<[u8; 16]>) -> bool {
    matches!(
        guid,
        Some(SHELL_VOLUME_GUID | SHELL_NETWORK_GUID | SHELL_POWER_GUID)
    )
}

/// Returns `true` for tray icon GUIDs excluded from Flash's fallback System Tray Popover:
/// Explorer's Quick Settings shell icons and Flash's own notification-area icon.
#[must_use]
pub fn is_excluded_tray_guid(guid: Option<[u8; 16]>) -> bool {
    is_explorer_quick_settings_guid(guid) || guid == Some(FLASH_OWN_TRAY_GUID)
}

/// Normalizes a decoded premultiplied-BGRA tray bitmap without ever upscaling or cropping
/// intentional transparent padding.
///
/// - Bitmaps with `width <= MAX_TRAY_ICON_PX && height <= MAX_TRAY_ICON_PX` are preserved at their
///   exact native dimensions for razor-sharp 1:1 rendering.
/// - Oversized bitmaps are cleanly area-averaged down to fit within `MAX_TRAY_ICON_PX` while
///   preserving aspect ratio.
/// - Empty or fully transparent bitmaps return `None`.
#[must_use]
pub fn normalize_tray_bitmap(pixels: &[u8], width: u32, height: u32) -> Option<TrayBitmap> {
    if width == 0 || height == 0 {
        return None;
    }
    let len = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    let src = pixels.get(..len)?;
    if !src.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
        return None;
    }
    if width <= MAX_TRAY_ICON_PX && height <= MAX_TRAY_ICON_PX {
        return Some(TrayBitmap {
            width,
            height,
            pixels: src.to_vec(),
        });
    }
    let (dst_w, dst_h) = if width >= height {
        let scaled_h = (u64::from(height) * u64::from(MAX_TRAY_ICON_PX) + u64::from(width) / 2)
            / u64::from(width);
        let h = u32::try_from(scaled_h.clamp(1, u64::from(MAX_TRAY_ICON_PX))).unwrap_or(1);
        (MAX_TRAY_ICON_PX, h)
    } else {
        let scaled_w = (u64::from(width) * u64::from(MAX_TRAY_ICON_PX) + u64::from(height) / 2)
            / u64::from(height);
        let w = u32::try_from(scaled_w.clamp(1, u64::from(MAX_TRAY_ICON_PX))).unwrap_or(1);
        (w, MAX_TRAY_ICON_PX)
    };
    Some(TrayBitmap {
        width: dst_w,
        height: dst_h,
        pixels: downscale_area(src, (width, height), (dst_w, dst_h)),
    })
}

fn downscale_area(src: &[u8], (sw, sh): (u32, u32), (dw, dh): (u32, u32)) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    let scale_x = crate::units::fu(sw) / crate::units::fu(dw);
    let scale_y = crate::units::fu(sh) / crate::units::fu(dh);
    let area = scale_x * scale_y;
    for dy in 0..dh {
        let y0 = crate::units::fu(dy) * scale_y;
        let y1 = (y0 + scale_y).min(crate::units::fu(sh));
        for dx in 0..dw {
            let x0 = crate::units::fu(dx) * scale_x;
            let x1 = (x0 + scale_x).min(crate::units::fu(sw));
            let mut acc = [0.0f32; 4];
            let mut sy = y0.floor();
            while sy < y1 {
                let wy = (sy + 1.0).min(y1) - sy.max(y0);
                let row_idx = crate::units::to_u32(sy).min(sh - 1);
                let mut sx = x0.floor();
                while sx < x1 {
                    let wx = (sx + 1.0).min(x1) - sx.max(x0);
                    let col_idx = crate::units::to_u32(sx).min(sw - 1);
                    let at = ((row_idx * sw + col_idx) * 4) as usize;
                    let w = wx * wy;
                    for c in 0..4 {
                        acc[c] += f32::from(src[at + c]) * w;
                    }
                    sx += 1.0;
                }
                sy += 1.0;
            }
            let dst_at = ((dy * dw + dx) * 4) as usize;
            for c in 0..4 {
                out[dst_at + c] = crate::units::to_u8(acc[c] / area);
            }
        }
    }
    out
}

/// `NOTIFYICONDATA32` fixed header before `szTip` (`cbSize`, `hWnd`, `uID`, `uFlags`,
/// `uCallbackMessage`, `hIcon`).
const HEADER_LEN: usize = 24;
/// `SHELLTRAYDATA` prefix (`dwSignature`, `dwMessage`).
const PREFIX_LEN: usize = 8;
/// V1 `NOTIFYICONDATA32` size (`szTip` is 64 UTF-16 code units).
const NID32_V1_SIZE: usize = 152;
/// End of V2+ `szTip` (128 UTF-16 code units).
const TIP_V2_END: usize = 280;
/// Offset of `dwState` / `dwStateMask` (8 bytes total).
const STATE_OFFSET: usize = 280;
/// Offset of `uTimeout` / `uVersion`.
const VERSION_OFFSET: usize = 800;
/// Offset of `guidItem` (16 bytes).
const GUID_OFFSET: usize = 936;

/// Stable identity of one tray icon: its owning window handle (sign-extended to 64 bits) and app
/// icon id (`uID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrayKey {
    /// Sign-extended `HWND`.
    pub hwnd: u64,
    /// `NOTIFYICONDATA.uID`.
    pub uid: u32,
}

/// Decoded premultiplied BGRA pixels of a tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayBitmap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Premultiplied BGRA bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
}

/// One live tray icon tracked by [`TrayStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayIconData {
    /// Window handle and app id.
    pub key: TrayKey,
    /// Optional `NIF_GUID` identity (non-zero).
    pub guid: Option<[u8; 16]>,
    /// Tooltip text from `szTip` (may be empty).
    pub tooltip: String,
    /// Fallback process display name when `tooltip` is empty.
    pub fallback_name: String,
    /// `uCallbackMessage` registered by the app.
    pub callback_message: u32,
    /// `NOTIFYICON_VERSION` (0, 3 or 4).
    pub version: u32,
    /// Whether `NIS_HIDDEN` hides this icon.
    pub hidden: bool,
    /// Captured icon bitmap, if available.
    pub icon: Option<TrayBitmap>,
}

impl TrayIconData {
    /// Best human-readable label for hover tooltips and monogram fallbacks.
    #[must_use]
    pub fn display_name(&self) -> &str {
        let tip = self.tooltip.trim();
        if tip.is_empty() {
            self.fallback_name.trim()
        } else {
            tip
        }
    }

    /// Single-line label (first non-empty line of [`Self::display_name`]).
    #[must_use]
    pub fn single_line_label(&self) -> &str {
        self.display_name()
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
    }
}

/// Parsed fields of a `NOTIFYICONDATA32` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayPayload {
    /// Owning window + uid.
    pub key: TrayKey,
    /// Optional non-zero GUID when `NIF_GUID` is set.
    pub guid: Option<[u8; 16]>,
    /// Raw `uFlags`.
    pub flags: u32,
    /// `uCallbackMessage` when `NIF_MESSAGE` is set.
    pub callback_message: Option<u32>,
    /// Sign-extended `HICON` when `NIF_ICON` is set (0 if cleared).
    pub hicon: Option<i64>,
    /// Decoded `szTip` when `NIF_TIP` is set.
    pub tooltip: Option<String>,
    /// Updated `NIS_HIDDEN` flag when `NIF_STATE` masks `NIS_HIDDEN`.
    pub hidden: Option<bool>,
    /// `uVersion` field when present in the struct.
    pub version: u32,
}

/// Typed command parsed from a `SHELLTRAYDATA` buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    /// `NIM_ADD`.
    Add(TrayPayload),
    /// `NIM_MODIFY`.
    Modify(TrayPayload),
    /// `NIM_DELETE`.
    Delete {
        /// Owning window + uid.
        key: TrayKey,
        /// Optional non-zero GUID.
        guid: Option<[u8; 16]>,
    },
    /// `NIM_SETFOCUS`.
    SetFocus {
        /// Owning window + uid.
        key: TrayKey,
        /// Optional non-zero GUID.
        guid: Option<[u8; 16]>,
    },
    /// `NIM_SETVERSION`.
    SetVersion {
        /// Owning window + uid.
        key: TrayKey,
        /// Optional non-zero GUID.
        guid: Option<[u8; 16]>,
        /// Target `NOTIFYICON_VERSION`.
        version: u32,
    },
}

/// An update sent from the proxy thread to the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayUpdate {
    /// Parsed wire command.
    pub command: TrayCommand,
    /// Captured bitmap pixels (decoded immediately inside `WM_COPYDATA` before the app destroys
    /// its `HICON`).
    pub bitmap: Option<TrayBitmap>,
    /// Fallback process stem name when `szTip` is empty.
    pub fallback_name: Option<String>,
}

/// Sign-extends a 32-bit Win32 handle marshalled inside `NOTIFYICONDATA32` to 64 bits.
#[must_use]
pub const fn sign_extend_handle(raw: u32) -> i64 {
    raw.cast_signed() as i64
}

/// Parses a raw `SHELLTRAYDATA` byte slice (`COPYDATASTRUCT.dwData == 1`) into a typed
/// [`TrayCommand`]. Returns `None` for malformed, truncated or unrecognized buffers.
#[must_use]
pub fn parse_shelltraydata(bytes: &[u8]) -> Option<TrayCommand> {
    if bytes.len() < PREFIX_LEN + HEADER_LEN {
        return None;
    }
    let signature = read_u32(bytes, 0)?;
    if signature != SHELLTRAY_SIGNATURE {
        return None;
    }
    let message = read_u32(bytes, 4)?;
    let nid = &bytes[PREFIX_LEN..];
    let cb_size = usize::try_from(read_u32(nid, 0)?).ok()?;
    if cb_size < HEADER_LEN {
        return None;
    }
    let nid_len = nid.len().min(cb_size);
    let nid = &nid[..nid_len];

    let hwnd = sign_extend_handle(read_u32(nid, 4)?).cast_unsigned();
    let uid = read_u32(nid, 8)?;
    let flags = read_u32(nid, 12)?;
    let cb_msg = read_u32(nid, 16)?;
    let hicon_raw = read_u32(nid, 20)?;

    let key = TrayKey { hwnd, uid };
    let guid = if flags & NIF_GUID != 0 && nid.len() >= GUID_OFFSET + 16 {
        let mut g = [0u8; 16];
        g.copy_from_slice(&nid[GUID_OFFSET..GUID_OFFSET + 16]);
        (g != [0u8; 16]).then_some(g)
    } else {
        None
    };

    let version = if nid.len() >= VERSION_OFFSET + 4 {
        read_u32(nid, VERSION_OFFSET).unwrap_or(0)
    } else {
        0
    };

    match message {
        NIM_DELETE => Some(TrayCommand::Delete { key, guid }),
        NIM_SETFOCUS => Some(TrayCommand::SetFocus { key, guid }),
        NIM_SETVERSION => Some(TrayCommand::SetVersion { key, guid, version }),
        NIM_ADD | NIM_MODIFY => {
            let tooltip = if flags & NIF_TIP != 0 {
                let tip_end = if nid.len() >= TIP_V2_END {
                    TIP_V2_END
                } else {
                    nid.len().min(NID32_V1_SIZE)
                };
                Some(decode_utf16_nul(&nid[HEADER_LEN..tip_end]))
            } else {
                None
            };
            let hidden = if flags & NIF_STATE != 0 && nid.len() >= STATE_OFFSET + 8 {
                let state = read_u32(nid, STATE_OFFSET).unwrap_or(0);
                let mask = read_u32(nid, STATE_OFFSET + 4).unwrap_or(0);
                (mask & NIS_HIDDEN != 0).then_some(state & NIS_HIDDEN != 0)
            } else {
                None
            };
            let payload = TrayPayload {
                key,
                guid,
                flags,
                callback_message: (flags & NIF_MESSAGE != 0).then_some(cb_msg),
                hicon: (flags & NIF_ICON != 0).then_some(sign_extend_handle(hicon_raw)),
                tooltip,
                hidden,
                version,
            };
            if message == NIM_ADD {
                Some(TrayCommand::Add(payload))
            } else {
                Some(TrayCommand::Modify(payload))
            }
        }
        _ => None,
    }
}

fn read_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let slice = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn decode_utf16_nul(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

/// Ordered store of active system tray icons.
#[derive(Debug, Default, Clone)]
pub struct TrayStore {
    items: Vec<TrayIconData>,
}

impl TrayStore {
    /// Creates an empty store.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Number of tracked icons (including hidden).
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether no icons are tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// All non-hidden user/app tray icons in stable insertion order (excluding Explorer's built-in
    /// Quick Settings shell icons and Flash's own icon).
    #[must_use]
    pub fn visible_icons(&self) -> Vec<&TrayIconData> {
        self.items
            .iter()
            .filter(|i| !i.hidden && !is_excluded_tray_guid(i.guid))
            .collect()
    }

    /// Cloned snapshot of all non-hidden user/app tray icons in stable insertion order.
    #[must_use]
    pub fn visible_snapshot(&self) -> Vec<TrayIconData> {
        self.items
            .iter()
            .filter(|i| !i.hidden && !is_excluded_tray_guid(i.guid))
            .cloned()
            .collect()
    }

    /// Finds an icon by GUID first, then by `(hwnd, uid)`.
    fn find_index(&self, key: TrayKey, guid: Option<[u8; 16]>) -> Option<usize> {
        if let Some(g) = guid
            && let Some(pos) = self.items.iter().position(|i| i.guid == Some(g))
        {
            return Some(pos);
        }
        self.items.iter().position(|i| i.key == key)
    }

    /// Applies a [`TrayUpdate`] to the store; returns whether visible or tracked state changed.
    pub fn apply(&mut self, update: TrayUpdate) -> bool {
        match update.command {
            TrayCommand::Add(payload) => {
                self.upsert(payload, update.bitmap, update.fallback_name, true)
            }
            TrayCommand::Modify(payload) => {
                self.upsert(payload, update.bitmap, update.fallback_name, false)
            }
            TrayCommand::Delete { key, guid } => {
                if let Some(idx) = self.find_index(key, guid) {
                    self.items.remove(idx);
                    true
                } else {
                    false
                }
            }
            TrayCommand::SetVersion { key, guid, version } => {
                if let Some(idx) = self.find_index(key, guid)
                    && self.items[idx].version != version
                {
                    self.items[idx].version = version;
                    return true;
                }
                false
            }
            TrayCommand::SetFocus { .. } => false,
        }
    }

    fn upsert(
        &mut self,
        payload: TrayPayload,
        bitmap: Option<TrayBitmap>,
        fallback_name: Option<String>,
        is_add: bool,
    ) -> bool {
        if let Some(idx) = self.find_index(payload.key, payload.guid) {
            let entry = &mut self.items[idx];
            let before = entry.clone();
            if payload.key.hwnd != 0 {
                entry.key = payload.key;
            }
            if let Some(g) = payload.guid {
                entry.guid = Some(g);
            }
            if let Some(cb) = payload.callback_message {
                entry.callback_message = cb;
            }
            if let Some(tip) = payload.tooltip {
                entry.tooltip = tip;
            }
            if let Some(hidden) = payload.hidden {
                entry.hidden = hidden;
            }
            if let Some(bmp) = bitmap {
                entry.icon = Some(bmp);
            }
            if let Some(name) = fallback_name
                && entry.fallback_name.is_empty()
                && !name.is_empty()
            {
                entry.fallback_name = name;
            }
            *entry != before
        } else {
            // Skip stray messages with no valid window handle unless identified by GUID.
            if payload.key.hwnd == 0 && payload.guid.is_none() {
                return false;
            }
            // Avoid growing unboundedly if a rogue app spams unique uids.
            if self.items.len() >= 128 && !is_add {
                return false;
            }
            if self.items.len() >= 128 {
                return false;
            }
            self.items.push(TrayIconData {
                key: payload.key,
                guid: payload.guid,
                tooltip: payload.tooltip.unwrap_or_default(),
                fallback_name: fallback_name.unwrap_or_default(),
                callback_message: payload.callback_message.unwrap_or(0),
                version: 0,
                hidden: payload.hidden.unwrap_or(false),
                icon: bitmap,
            });
            true
        }
    }

    /// Removes entries whose owning window is no longer alive according to `is_alive`.
    /// Returns whether any entry was pruned.
    pub fn prune_dead<F: FnMut(u64) -> bool>(&mut self, mut is_alive: F) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| item.key.hwnd != 0 && is_alive(item.key.hwnd));
        self.items.len() != before
    }

    /// Clears every entry.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
