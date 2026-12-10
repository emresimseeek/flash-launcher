//! Bounds-checked little-endian readers and saturating length conversion for on-disk formats.

/// Converts `n` to `u32`, saturating at `u32::MAX` for counts bounded by format caps.
#[must_use]
pub(crate) fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Reads a little-endian `u16` at `at`, returning `None` if fewer than 2 bytes remain.
#[must_use]
pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

/// Reads a little-endian `u32` at `at`, returning `None` if fewer than 4 bytes remain.
#[must_use]
pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Reads a little-endian `u64` at `at`, returning `None` if fewer than 8 bytes remain.
#[must_use]
pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let slice = bytes.get(at..at.checked_add(8)?)?;
    let mut arr = [0_u8; 8];
    arr.copy_from_slice(slice);
    Some(u64::from_le_bytes(arr))
}

/// Sequential bounds-checked little-endian cursor over a byte slice.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    #[must_use]
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.bytes.len() {
            return None;
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Some(head)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        let value = u32_at(self.bytes, 0)?;
        self.bytes = &self.bytes[4..];
        Some(value)
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        let value = u64_at(self.bytes, 0)?;
        self.bytes = &self.bytes[8..];
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::{Reader, to_u32, u16_at, u32_at, u64_at};

    #[test]
    fn readers_refuse_reads_past_the_end() {
        let bytes = [1_u8, 2, 3];
        assert_eq!(u16_at(&bytes, 0), Some(u16::from_le_bytes([1, 2])));
        assert_eq!(u16_at(&bytes, 2), None);
        assert_eq!(u32_at(&bytes, 0), None);
        assert_eq!(u64_at(&bytes, 0), None);

        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.u32(), None);
        assert_eq!(reader.take(4), None);
        assert_eq!(reader.take(3), Some(&bytes[..]));
        assert!(reader.is_empty());
    }

    #[test]
    fn to_u32_saturates_above_u32_max() {
        assert_eq!(to_u32(0), 0);
        assert_eq!(to_u32(42), 42);
        assert_eq!(to_u32(usize::MAX), u32::MAX);
    }
}
