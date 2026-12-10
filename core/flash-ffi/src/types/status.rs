//! Status codes, borrowed slices and error objects.

/// Result of every fallible export. 0 is success; the other values equal the error kinds.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashStatus {
    /// Success.
    Ok = 0,
    /// A caller passed a value the core cannot accept.
    InvalidArgument = 1,
    /// The requested item does not exist.
    NotFound = 2,
    /// The OS refused access.
    PermissionDenied = 3,
    /// The database stayed locked after retries.
    DatabaseBusy = 4,
    /// The database file is damaged.
    DatabaseCorrupt = 5,
    /// A file or folder operation failed.
    Io = 6,
    /// config.toml could not be parsed or holds a bad value.
    ConfigInvalid = 7,
    /// A newer query replaced this one, or the core is shutting down.
    Cancelled = 8,
    /// A plugin ran past its time budget.
    Timeout = 9,
    /// A bug in the core, including a caught panic.
    Internal = 10,
    /// flash.db was written by a newer version of flash; it was left untouched.
    DatabaseTooNew = 11,
}

impl From<flash_core::ErrorKind> for FlashStatus {
    fn from(kind: flash_core::ErrorKind) -> Self {
        use flash_core::ErrorKind as K;
        match kind {
            K::InvalidArgument => FlashStatus::InvalidArgument,
            K::NotFound => FlashStatus::NotFound,
            K::PermissionDenied => FlashStatus::PermissionDenied,
            K::DatabaseBusy => FlashStatus::DatabaseBusy,
            K::DatabaseCorrupt => FlashStatus::DatabaseCorrupt,
            K::Io => FlashStatus::Io,
            K::ConfigInvalid => FlashStatus::ConfigInvalid,
            K::Cancelled => FlashStatus::Cancelled,
            K::Timeout => FlashStatus::Timeout,
            K::Internal => FlashStatus::Internal,
            K::DatabaseTooNew => FlashStatus::DatabaseTooNew,
        }
    }
}

/// A UTF-8 string slice: `len` bytes at `ptr`, not NUL-terminated.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashStr {
    /// First byte; may be NULL or dangling when `len` is 0.
    pub ptr: *const u8,
    /// Length in bytes.
    pub len: usize,
}

/// Bytes that are not UTF-8 text (HTML, RTF, PNG): `len` bytes at `ptr`. NULL with `len` 0 is
/// empty; NULL with a length is `FLASH_STATUS_INVALID_ARGUMENT`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBytes {
    /// First byte; may be NULL or dangling when `len` is 0.
    pub ptr: *const u8,
    /// Length in bytes.
    pub len: usize,
}

/// An error object. Owned by the core; release it with `flash_error_free`.
#[repr(C)]
#[derive(Debug)]
pub struct FlashError {
    /// The `FlashStatus` number of this error (never 0).
    pub kind: u32,
    /// Short, plain message for the user; valid until `flash_error_free`.
    pub message: FlashStr,
    /// Extra context for logs and bug reports, may be empty; valid until `flash_error_free`.
    /// May quote user text: never log it.
    pub details: FlashStr,
}
