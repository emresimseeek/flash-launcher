//! Privacy dots: whether any app is using the microphone or the camera right now.
//!
//! Windows records every app's use of a sensor under the current user's capability consent store
//! (`...\CapabilityAccessManager\ConsentStore\{microphone,webcam}`): one key per packaged app and
//! one per desktop app under `NonPackaged`, each with `LastUsedTimeStart` and `LastUsedTimeStop`
//! as FILETIME ticks. A key whose use started and has not stopped (`LastUsedTimeStop` is 0) is an
//! app using the sensor now. Only those two numbers are read; the key names (app names and
//! paths) never leave the reader, and only two booleans come out.
//!
//! The decision is pure and tested on every OS; the registry walk runs on Windows only, on the
//! chips worker, and only while the privacy chip is switched on.

/// What is in use now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Privacy {
    /// The microphone is in use.
    pub mic: bool,
    /// The camera is in use.
    pub camera: bool,
}

impl Privacy {
    /// Whether anything shows.
    #[must_use]
    pub fn any(self) -> bool {
        self.mic || self.camera
    }
}

/// Whether one app's entry says it is using the sensor now: it started and has not stopped.
/// A missing value counts as 0.
#[must_use]
pub fn in_use(start: Option<u64>, stop: Option<u64>) -> bool {
    start.unwrap_or(0) > 0 && stop.unwrap_or(0) == 0
}

/// Whether any of the `(start, stop)` entries is in use now.
#[must_use]
pub fn any_in_use<I: IntoIterator<Item = (Option<u64>, Option<u64>)>>(entries: I) -> bool {
    entries.into_iter().any(|(start, stop)| in_use(start, stop))
}

/// The sensors, by their consent store key.
pub const SENSORS: [&str; 2] = ["microphone", "webcam"];

/// The consent store under the current user's hive.
pub const STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

/// Reads both sensors now (Windows: the registry; elsewhere nothing is ever in use).
#[must_use]
pub fn read() -> Privacy {
    #[cfg(windows)]
    {
        Privacy {
            mic: os::sensor_in_use(SENSORS[0]),
            camera: os::sensor_in_use(SENSORS[1]),
        }
    }
    #[cfg(not(windows))]
    {
        Privacy::default()
    }
}

#[cfg(windows)]
#[expect(unsafe_code, reason = "registry reads of the consent store")]
mod os {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD, RegCloseKey, RegEnumKeyExW,
        RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};

    /// An open registry key, closed when dropped.
    struct Key(HKEY);

    impl Key {
        fn open(parent: HKEY, path: &HSTRING) -> Option<Self> {
            let mut key = HKEY::default();
            // SAFETY: a read-only open of a key under a valid parent; `key` receives the handle.
            let rc = unsafe { RegOpenKeyExW(parent, path, None, KEY_READ, &raw mut key) };
            (rc == ERROR_SUCCESS).then_some(Self(key))
        }

        /// The names of the direct subkeys.
        fn children(&self) -> Vec<Vec<u16>> {
            let mut out = Vec::new();
            let mut buf = [0u16; 512];
            for index in 0..4096u32 {
                let mut len = u32::try_from(buf.len()).unwrap_or(0);
                // SAFETY: `buf` holds `len` UTF-16 units; the name is copied out before reuse.
                let rc = unsafe {
                    RegEnumKeyExW(
                        self.0,
                        index,
                        Some(PWSTR(buf.as_mut_ptr())),
                        &raw mut len,
                        None,
                        None,
                        None,
                        None,
                    )
                };
                if rc != ERROR_SUCCESS {
                    break;
                }
                let n = usize::try_from(len).unwrap_or(0).min(buf.len());
                let mut name = buf.get(..n).map_or_else(Vec::new, <[u16]>::to_vec);
                name.push(0);
                out.push(name);
            }
            out
        }

        /// A QWORD value of the subkey `child` (a NUL-terminated name), if it is there.
        fn qword(&self, child: &[u16], value: PCWSTR) -> Option<u64> {
            let mut data = 0u64;
            let mut size = u32::try_from(size_of::<u64>()).unwrap_or(8);
            // SAFETY: `child` is NUL-terminated; `data` is 8 bytes and `size` says so.
            let rc = unsafe {
                RegGetValueW(
                    self.0,
                    PCWSTR(child.as_ptr()),
                    value,
                    RRF_RT_REG_QWORD,
                    None,
                    Some((&raw mut data).cast()),
                    Some(&raw mut size),
                )
            };
            (rc == ERROR_SUCCESS).then_some(data)
        }

        /// Whether any direct subkey of this key is using the sensor now.
        fn any_child_in_use(&self) -> bool {
            self.children().iter().any(|child| {
                super::in_use(
                    self.qword(child, w!("LastUsedTimeStart")),
                    self.qword(child, w!("LastUsedTimeStop")),
                )
            })
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: closing a handle this wrapper opened, once.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    /// Whether any packaged or desktop app is using `sensor` now.
    pub fn sensor_in_use(sensor: &str) -> bool {
        let Some(store) = Key::open(
            HKEY_CURRENT_USER,
            &HSTRING::from(format!(r"{}\{sensor}", super::STORE)),
        ) else {
            return false;
        };
        if store.any_child_in_use() {
            return true;
        }
        Key::open(store.0, &HSTRING::from("NonPackaged")).is_some_and(|d| d.any_child_in_use())
    }
}

#[cfg(test)]
#[path = "privacy_tests.rs"]
mod tests;
