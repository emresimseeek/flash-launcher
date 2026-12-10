//! C-compatible types for the web panel and web history.

use super::status::FlashStr;

/// Decision for one address in Flash's web panel.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashWebTarget {
    /// Never loaded; the app cancels navigation and reports why.
    Refused = 0,
    /// Allowed inside Flash's web panel.
    Panel = 1,
    /// `mailto:` handed to the system on a user's link click.
    Os = 2,
}

/// `FlashWebCheck.flags` bit: the address uses plain `http` on a local host.
pub const FLASH_WEB_CHECK_FLAG_NOT_SECURE: u32 = 1;

/// `flash_web_actions` `state` bit: the panel's back-forward list has a previous page.
pub const FLASH_WEB_STATE_CAN_GO_BACK: u32 = 1;
/// `flash_web_actions` `state` bit: the panel's back-forward list has a next page.
pub const FLASH_WEB_STATE_CAN_GO_FORWARD: u32 = 2;
/// `flash_web_actions` `state` bit: the panel is currently loading a page.
pub const FLASH_WEB_STATE_LOADING: u32 = 4;

/// `FlashWebVisit.flags` bit: update the title of the address without counting a visit.
pub const FLASH_WEB_VISIT_FLAG_TITLE_ONLY: u32 = 1;

/// Result of `flash_web_check` (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlashWebCheck {
    /// Bytes the core wrote (`sizeof(FlashWebCheck)` = 24).
    pub struct_size: u32,
    /// `FlashWebTarget` value.
    pub target: u32,
    /// `FLASH_WEB_CHECK_FLAG_*` bits.
    pub flags: u32,
    /// Byte offset of the host inside the `url` argument (0 unless `PANEL`).
    pub host_offset: u32,
    /// Byte length of the host inside the `url` argument (0 unless `PANEL`).
    pub host_len: u32,
    /// Milliseconds a hidden launcher may keep this page; 0 means free at the hide.
    pub keep_ms: u32,
}

/// Input to `flash_web_visit` (40 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWebVisit {
    /// `sizeof(FlashWebVisit)` as the caller sees it; must be at least 40.
    pub struct_size: u32,
    /// `FLASH_WEB_VISIT_FLAG_*` bits.
    pub flags: u32,
    /// The page's address as the engine reports it, UTF-8.
    pub url: FlashStr,
    /// The page's title, UTF-8; may be empty.
    pub title: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashWebCheck>() == 24);
const _: () = assert!(std::mem::align_of::<FlashWebCheck>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, target) == 4);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, flags) == 8);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, host_offset) == 12);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, host_len) == 16);
const _: () = assert!(std::mem::offset_of!(FlashWebCheck, keep_ms) == 20);

const _: () = assert!(std::mem::size_of::<FlashWebVisit>() == 40);
const _: () = assert!(std::mem::align_of::<FlashWebVisit>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashWebVisit, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashWebVisit, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashWebVisit, url) == 8);
const _: () = assert!(std::mem::offset_of!(FlashWebVisit, title) == 24);

const _: () = assert!(FLASH_WEB_STATE_CAN_GO_BACK == flash_core::abi::WEB_STATE_CAN_GO_BACK);
const _: () = assert!(FLASH_WEB_STATE_CAN_GO_FORWARD == flash_core::abi::WEB_STATE_CAN_GO_FORWARD);
const _: () = assert!(FLASH_WEB_STATE_LOADING == flash_core::abi::WEB_STATE_LOADING);
const _: () =
    assert!(FLASH_WEB_VISIT_FLAG_TITLE_ONLY == flash_core::abi::WEB_VISIT_FLAG_TITLE_ONLY);
