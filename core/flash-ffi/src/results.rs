//! Result blocks as one 8-byte aligned allocation the app reads in place, and the
//! aligned copy that list blocks share with them.

use flash_core::{AlignedBytes, Error};

use crate::boundary::boundary_void;
use crate::types::{FlashListHeader, FlashResultHeader};

// 8 so that the u64 query_no in the header (and a list's i64 ids) are aligned loads on every
// reader.
const BLOCK_ALIGN: usize = 8;
// The bytes every block header starts with: up to and including `total_len`.
const COMMON_PREFIX_BYTES: usize = 24;
// Both headers keep `total_len` at this offset, so one transfer and one free path serve both.
const TOTAL_LEN_AT: usize = std::mem::offset_of!(FlashResultHeader, total_len);

const _: () = assert!(std::mem::align_of::<u64>() == BLOCK_ALIGN);
const _: () = assert!(std::mem::align_of::<FlashResultHeader>() <= BLOCK_ALIGN);
const _: () = assert!(std::mem::align_of::<FlashListHeader>() <= BLOCK_ALIGN);
const _: () = assert!(std::mem::offset_of!(FlashListHeader, total_len) == TOTAL_LEN_AT);

/// Transfers ownership of an 8-byte-aligned block whose u32 `total_len` sits at [`TOTAL_LEN_AT`]
/// without copying or allocating; [`free_aligned`] releases the backing `Box<[u64]>`.
pub(crate) fn into_aligned(block: AlignedBytes) -> Result<*mut u8, Error> {
    let bytes = block.as_bytes();
    let declared = bytes
        .get(TOTAL_LEN_AT..TOTAL_LEN_AT + std::mem::size_of::<u32>())
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes);
    // Result headers (32 bytes) and list headers (24) share the first 24, which hold total_len.
    if bytes.len() < COMMON_PREFIX_BYTES || declared.map(|n| n as usize) != Some(bytes.len()) {
        return Err(Error::Internal {
            message: "block header does not match its length".to_owned(),
        });
    }
    let (words, len) = block.into_boxed_words();
    let expected_words = len.div_ceil(BLOCK_ALIGN);
    if words.len() != expected_words {
        return Err(Error::Internal {
            message: "aligned block word count mismatch".to_owned(),
        });
    }
    // Zero-copy transfer: the boxed `[u64]` slice stays live until `free_aligned` reconstructs it.
    Ok(Box::into_raw(words).cast::<u8>())
}

/// Releases a block from [`into_aligned`].
///
/// # Safety
/// `block` must be a live, unfreed block from [`into_aligned`].
pub(crate) unsafe fn free_aligned(block: *mut u8, what: &'static str) {
    // SAFETY: a live block starts with an initialised header whose u32 at TOTAL_LEN_AT is its total
    // length; read unaligned, so the cast needs no alignment proof.
    let total_len = unsafe { block.add(TOTAL_LEN_AT).cast::<u32>().read_unaligned() } as usize;
    if total_len < COMMON_PREFIX_BYTES {
        tracing::error!(target: "flash::core", what, "block header too short; leaked");
        return;
    }
    let word_count = total_len.div_ceil(BLOCK_ALIGN);
    #[expect(
        clippy::cast_ptr_alignment,
        reason = "allocated as Box<[u64]> with align_of::<u64>() == BLOCK_ALIGN"
    )]
    let slice_ptr = std::ptr::slice_from_raw_parts_mut(block.cast::<u64>(), word_count);
    // SAFETY: `into_aligned` produced this pointer via `Box::into_raw` on a `Box<[u64]>` of length
    // `total_len.div_ceil(8)`, and the caller guarantees it is freed once.
    drop(unsafe { Box::from_raw(slice_ptr) });
}

/// Transfers a finished result block into an owned pointer `flash_results_free` releases.
pub(crate) fn into_raw_block(block: AlignedBytes) -> Result<*mut FlashResultHeader, Error> {
    let ptr = into_aligned(block)?;
    #[expect(
        clippy::cast_ptr_alignment,
        reason = "allocated with BLOCK_ALIGN, which the const assert above checks"
    )]
    let raw = ptr.cast::<FlashResultHeader>();
    Ok(raw)
}

/// Frees a result block (from the event callback or `flash_test_dummy_results`). NULL is a no-op.
///
/// The app must free every block it receives, stale ones included, exactly once. Thread-safe.
/// List blocks are freed with `flash_list_free`, never with this function.
///
/// # Safety
/// `block` must be NULL or a block from this library that has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_results_free(block: *mut FlashResultHeader) {
    if block.is_null() {
        return;
    }
    boundary_void("flash_results_free", || {
        // SAFETY: per the contract a live result block from `into_raw_block`, freed once.
        unsafe { free_aligned(block.cast::<u8>(), "result block") };
    });
}

#[cfg(test)]
mod tests {
    use flash_core::results::{BlockBuilder, dummy_block};

    use super::{flash_results_free, into_raw_block};

    #[test]
    fn into_raw_block_transfers_aligned_buffer_without_copy() {
        let mut builder = BlockBuilder::new();
        let block = dummy_block(&mut builder).unwrap();
        let orig_ptr = block.as_ptr();
        assert_eq!(orig_ptr as usize % 8, 0);

        let raw = into_raw_block(block).unwrap();
        assert_eq!(
            raw.cast::<u8>().cast_const(),
            orig_ptr,
            "into_raw_block must transfer the Box<[u64]> buffer in O(1) without copying"
        );
        // SAFETY: `raw` was just produced by `into_raw_block` and is freed once here.
        unsafe { flash_results_free(raw) };
    }
}
