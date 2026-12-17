//! Icons straight from a program's or library's icon resources, at a size the file really ships.
//!
//! The shell's image for a program is built for the size asked: past the largest image the file
//! carries it frames a small icon on a jumbo tile or stretches one. Reading the icon group's
//! directory first tells which sizes exist, so the extraction asks for one of them exactly and the
//! only resampling left is the dock's own high-quality fit. Stock shell icons (the Recycle Bin)
//! come the same way from the location `SHGetStockIconInfo` names.

/// The sizes (in pixels, square) listed by an icon group resource (`GRPICONDIR`): a six-byte header
/// whose third word is the count, then fourteen-byte entries whose first byte is the width (0
/// meaning 256). Truncated data yields the entries that fit.
#[must_use]
pub fn group_sizes(data: &[u8]) -> Vec<u32> {
    let Some(count) = data.get(4..6).map(|c| u16::from_le_bytes([c[0], c[1]])) else {
        return Vec::new();
    };
    let mut sizes: Vec<u32> = (0..usize::from(count))
        .filter_map(|i| data.get(6 + i * 14).copied())
        .map(|w| if w == 0 { 256 } else { u32::from(w) })
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

/// The size to extract for a `px` slot: the smallest shipped size at least `px` (shrinking a
/// larger image keeps detail), else the largest one there is (enlarged by as little as possible).
#[must_use]
pub fn pick(sizes: &[u32], px: u32) -> Option<u32> {
    sizes
        .iter()
        .copied()
        .filter(|&s| s >= px)
        .min()
        .or_else(|| sizes.iter().copied().max())
}

/// Whether `path` names a file whose icons live in PE or icon resources.
#[must_use]
pub fn has_resources(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    [
        ".exe", ".dll", ".ico", ".icl", ".cpl", ".ocx", ".scr", ".mun",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

#[cfg(windows)]
pub(crate) use win::icon_pixels;
#[cfg(windows)]
pub use win::{from_resources, stock_recycle_bin};

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
    use windows::Win32::System::LibraryLoader::{
        EnumResourceNamesW, FindResourceW, LOAD_LIBRARY_AS_DATAFILE,
        LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW, LoadResource, LockResource, SizeofResource,
    };
    use windows::Win32::UI::Shell::{
        SHGSI_ICONLOCATION, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_RECYCLER, SIID_RECYCLERFULL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, LR_DEFAULTCOLOR, PrivateExtractIconsW,
        RT_GROUP_ICON,
    };
    use windows::core::{BOOL, HSTRING, PCWSTR};

    use crate::icons::{Image, fix_alpha, read_raw};

    /// The icon at `index` of `path` (a zero-based position, or a negative resource id as shell
    /// icon locations use) at the shipped size [`super::pick`] chooses for `px`.
    #[must_use]
    pub fn from_resources(path: &str, index: i32, px: u32) -> Option<Image> {
        if !super::has_resources(path) {
            return None;
        }
        let side = super::pick(&shipped_sizes(path, index)?, px)?;
        extract(path, index, side)
    }

    /// The shell's own Recycle Bin icon, empty or full, for a `px` slot.
    #[must_use]
    pub fn stock_recycle_bin(full: bool, px: u32) -> Option<Image> {
        let mut info = SHSTOCKICONINFO {
            cbSize: u32::try_from(size_of::<SHSTOCKICONINFO>()).unwrap_or(0),
            ..SHSTOCKICONINFO::default()
        };
        let id = if full {
            SIID_RECYCLERFULL
        } else {
            SIID_RECYCLER
        };
        // SAFETY: `info` is a live structure with its size set, as the call requires.
        unsafe { SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &raw mut info) }.ok()?;
        let end = info
            .szPath
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szPath.len());
        let path = String::from_utf16_lossy(&info.szPath[..end]);
        from_resources(&path, info.iIcon, px)
    }

    /// What the enumeration callback looks for and what it found.
    struct Seek {
        wanted: usize,
        seen: usize,
        sizes: Option<Vec<u32>>,
    }

    fn shipped_sizes(path: &str, index: i32) -> Option<Vec<u32>> {
        // SAFETY: the module is mapped as data only and freed before returning.
        unsafe {
            let module = LoadLibraryExW(
                &HSTRING::from(path),
                None,
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
            )
            .ok()?;
            let sizes = if index < 0 {
                // An integer resource id travels as the name pointer itself (MAKEINTRESOURCE).
                let id = PCWSTR(index.unsigned_abs() as usize as *const u16);
                read_group(module, id)
            } else {
                let mut seek = Seek {
                    wanted: usize::try_from(index).unwrap_or(0),
                    seen: 0,
                    sizes: None,
                };
                let _ = EnumResourceNamesW(
                    Some(module),
                    RT_GROUP_ICON,
                    Some(each_group),
                    (&raw mut seek) as isize,
                );
                seek.sizes
            };
            let _ = FreeLibrary(module);
            sizes.filter(|s| !s.is_empty())
        }
    }

    unsafe extern "system" fn each_group(
        module: HMODULE,
        _kind: PCWSTR,
        name: PCWSTR,
        param: isize,
    ) -> BOOL {
        // SAFETY: `param` is the `Seek` `shipped_sizes` passed, alive for the whole enumeration.
        let seek = unsafe { &mut *(param as *mut Seek) };
        if seek.seen == seek.wanted {
            // SAFETY: `name` is valid for the duration of this callback.
            seek.sizes = unsafe { read_group(module, name) };
            return BOOL(0);
        }
        seek.seen += 1;
        BOOL(1)
    }

    /// # Safety
    /// `module` must be a loaded module and `name` a valid resource name for the call.
    unsafe fn read_group(module: HMODULE, name: PCWSTR) -> Option<Vec<u32>> {
        // SAFETY: resource data of a loaded module stays mapped while the module is.
        unsafe {
            let found = FindResourceW(Some(module), name, RT_GROUP_ICON);
            if found.is_invalid() {
                return None;
            }
            let loaded = LoadResource(Some(module), found).ok()?;
            let at = LockResource(loaded);
            let len = usize::try_from(SizeofResource(Some(module), found)).ok()?;
            if at.is_null() || len == 0 {
                return None;
            }
            Some(super::group_sizes(std::slice::from_raw_parts(
                at.cast::<u8>(),
                len,
            )))
        }
    }

    fn extract(path: &str, index: i32, side: u32) -> Option<Image> {
        let mut name = [0u16; 260];
        let wide: Vec<u16> = path.encode_utf16().collect();
        if wide.len() >= name.len() {
            return None;
        }
        name[..wide.len()].copy_from_slice(&wide);
        let side = i32::try_from(side).ok()?;
        let mut icon = [HICON::default()];
        // SAFETY: one icon handle slot; the icon is destroyed below.
        let count = unsafe {
            PrivateExtractIconsW(
                &name,
                index,
                side,
                side,
                Some(&mut icon),
                None,
                LR_DEFAULTCOLOR.0,
            )
        };
        if count == 0 || count == u32::MAX || icon[0].is_invalid() {
            return None;
        }
        // SAFETY: `icon[0]` is the live icon just extracted.
        let image = unsafe { icon_pixels(icon[0]) };
        // SAFETY: destroying the icon this function owns, once.
        let _ = unsafe { DestroyIcon(icon[0]) };
        image
    }

    /// The colour bitmap of `icon` with its alpha fixed; an icon without alpha takes its mask,
    /// and a monochrome icon (no colour bitmap) builds its alpha and pixels from the double-height
    /// mask bitmap.
    ///
    /// # Safety
    /// `icon` must be a live icon handle.
    pub(crate) unsafe fn icon_pixels(icon: HICON) -> Option<Image> {
        let mut info = ICONINFO::default();
        // SAFETY: GetIconInfo fills `info`; both bitmaps it makes are deleted below.
        unsafe {
            GetIconInfo(icon, &raw mut info).ok()?;
            let colour = (!info.hbmColor.is_invalid())
                .then(|| read_raw(info.hbmColor).ok())
                .flatten();
            let mask = (!info.hbmMask.is_invalid())
                .then(|| read_raw(info.hbmMask).ok())
                .flatten();
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
            if let Some(mut image) = colour {
                match mask {
                    Some(m) if super::alpha_less(&image.pixels) => {
                        super::apply_mask(&mut image.pixels, &m.pixels);
                    }
                    _ => fix_alpha(&mut image.pixels),
                }
                return Some(image);
            }
            // Monochrome icon: `hbmMask` holds the AND mask in the top half and XOR in the bottom.
            let m = mask?;
            if m.height < 2 || m.height % 2 != 0 {
                return None;
            }
            let h = m.height / 2;
            let half = (m.width * h * 4) as usize;
            let and = m.pixels.get(..half)?;
            let xor = m.pixels.get(half..half * 2)?;
            let mut pixels = vec![0u8; half];
            for ((dst, a), x) in pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(and.as_chunks::<4>().0)
                .zip(xor.as_chunks::<4>().0)
            {
                if a[0] > 127 {
                    *dst = [0; 4];
                } else {
                    let v = if x[0] > 127 { 255 } else { 0 };
                    *dst = [v, v, v, 255];
                }
            }
            Some(Image {
                width: m.width,
                height: h,
                pixels,
            })
        }
    }
}

/// Whether no pixel of a BGRA image carries alpha (an old colour-plus-mask icon).
#[cfg(windows)]
fn alpha_less(pixels: &[u8]) -> bool {
    pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
}

/// Gives an alpha-less icon its alpha from the AND mask: white mask pixels are transparent.
#[cfg(windows)]
fn apply_mask(pixels: &mut [u8], mask: &[u8]) {
    for (p, m) in pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(mask.as_chunks::<4>().0)
    {
        if m[0] > 127 {
            *p = [0; 4];
        } else {
            p[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(widths: &[u8]) -> Vec<u8> {
        let mut d = vec![0, 0, 1, 0];
        d.extend_from_slice(&u16::try_from(widths.len()).unwrap_or(0).to_le_bytes());
        for &w in widths {
            let mut e = [0u8; 14];
            e[0] = w;
            e[1] = w;
            d.extend_from_slice(&e);
        }
        d
    }

    #[test]
    fn group_sizes_reads_every_entry_and_256_as_zero() {
        assert_eq!(
            group_sizes(&group(&[48, 16, 0, 32, 48])),
            vec![16, 32, 48, 256]
        );
        assert_eq!(group_sizes(&[0, 0]), Vec::<u32>::new());
        let mut cut = group(&[64, 32]);
        cut.truncate(6 + 14);
        assert_eq!(group_sizes(&cut), vec![64]);
    }

    #[test]
    fn pick_prefers_the_smallest_size_that_covers_the_slot() {
        assert_eq!(pick(&[16, 32, 48, 256], 77), Some(256));
        assert_eq!(pick(&[16, 32, 48, 64, 128, 256], 48), Some(48));
        assert_eq!(pick(&[32, 48, 64], 77), Some(64));
        assert_eq!(pick(&[], 48), None);
    }

    #[cfg(windows)]
    #[test]
    fn an_alpha_less_icon_takes_its_mask() {
        let mut px = vec![10, 20, 30, 0, 40, 50, 60, 0];
        assert!(alpha_less(&px));
        apply_mask(&mut px, &[0, 0, 0, 0, 255, 255, 255, 0]);
        assert_eq!(px, vec![10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn resource_files_are_recognised() {
        assert!(has_resources(r"C:\Apps\goodbyedpi.EXE"));
        assert!(has_resources(r"C:\Windows\system32\imageres.dll"));
        assert!(!has_resources(r"C:\Users\me\Desktop\App.lnk"));
        assert!(!has_resources("shell:AppsFolder\\Some.App"));
    }
}
