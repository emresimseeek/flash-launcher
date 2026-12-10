//! Shared C-struct builders for the scenario player and its raw misuse suite.

use std::ptr;

use flash_ffi::{FlashBytes, FlashTextRef};

/// Returns `slice.as_ptr()`, or NULL when empty (matching C API optional arrays).
pub fn ptr_or_null<T>(slice: &[T]) -> *const T {
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

/// Borrows `bytes` as a `FlashBytes` (NULL when empty).
pub fn flash_bytes(bytes: &[u8]) -> FlashBytes {
    FlashBytes {
        ptr: ptr_or_null(bytes),
        len: bytes.len(),
    }
}

/// Packs strings/paths into one contiguous byte buffer, returning `FlashTextRef`s into it.
#[derive(Default)]
pub struct TextPack {
    pub text: Vec<u8>,
}

impl TextPack {
    #[expect(
        clippy::unwrap_used,
        reason = "test buffers are far smaller than u32::MAX"
    )]
    pub fn push(&mut self, bytes: &[u8]) -> FlashTextRef {
        if bytes.is_empty() {
            return FlashTextRef { offset: 0, len: 0 };
        }
        let offset = u32::try_from(self.text.len()).unwrap();
        self.text.extend_from_slice(bytes);
        FlashTextRef {
            offset,
            len: u32::try_from(bytes.len()).unwrap(),
        }
    }
}
