//! Capture and image-text recognition ABI types shared between `flash-core` and `flash-ffi`.

/// Purpose of an [`ImageTextRequest`] sent through `Event::ImageTextWanted`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageTextPurpose {
    /// Interactive screen-area OCR (`capture:text`); the app reads accurately and returns text for copying.
    ScreenArea = 1,
    /// Background OCR of a copied image clip.
    Clip = 2,
    /// Background OCR of a screenshot file in the open Search Screenshots scope.
    Screenshot = 3,
}

impl ImageTextPurpose {
    /// The purpose with this ABI number, if there is one.
    #[must_use]
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::ScreenArea),
            2 => Some(Self::Clip),
            3 => Some(Self::Screenshot),
            _ => None,
        }
    }
}

/// Recognition accuracy/speed trade-off requested by [`ImageTextRequest`].
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ImageTextLevel {
    /// Accurate recognition with language correction (user-waiting captures and 32-byte requests).
    #[default]
    Accurate = 0,
    /// Fast low-priority recognition without language correction (background lane).
    Fast = 1,
}

impl ImageTextLevel {
    /// The recognition level with this ABI number, if there is one.
    #[must_use]
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Accurate),
            1 => Some(Self::Fast),
            _ => None,
        }
    }
}

/// Outcome of the app's attempt to recognize text in an image.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageTextStatus {
    /// Text recognition ran and `text` holds the recognized lines (possibly empty).
    Read = 1,
    /// The image could not be opened or the OS refused recognition.
    NotRead = 2,
}

impl ImageTextStatus {
    /// The recognition status with this ABI number, if there is one.
    #[must_use]
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Read),
            2 => Some(Self::NotRead),
            _ => None,
        }
    }
}

/// Payload for `Event::ImageTextWanted`: asks the app to read text from the image at `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageTextRequest {
    /// Why the image is being read and how the app should configure its recognizer.
    pub purpose: ImageTextPurpose,
    /// Monotonic identifier unique within this core, passed back to `image_text_recognized`.
    pub request_id: u64,
    /// Absolute UTF-8 path of the image file on disk.
    pub path: String,
    /// Recognition level requested by the core (`Accurate` for user lane, `Fast` for background).
    pub level: ImageTextLevel,
}
