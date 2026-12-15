//! Icon loading off the UI thread. A worker with its own COM apartment turns an [`IconSource`]
//! into premultiplied BGRA pixels at the exact pixel size the dock draws: PNG files Flash.exe
//! already rendered (WIC, high-quality cubic scaling) or the shell's own image for a program,
//! shortcut or installed app (`IShellItemImageFactory`). Shell bitmaps that carry no alpha at all
//! (older GDI icons) are made opaque instead of drawing as a black box, and straight-alpha ones
//! are premultiplied, so every icon composites cleanly on glass.

use std::sync::mpsc::{self, Sender};
use std::thread;

use windows::Win32::Foundation::{GENERIC_READ, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeHighQualityCubic, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, Result};

use crate::dock::model::IconSource;
use crate::ui::{Courier, Delivery};

/// Decoded icon pixels: premultiplied BGRA, `width * 4` bytes per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: Vec<u8>,
    /// A dark, nearly colourless icon that needs a soft halo to read on dark glass.
    pub dark_mono: bool,
}

/// One finished request.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// What was asked for.
    pub source: IconSource,
    /// At what pixel size.
    pub px: u32,
    /// The image, `None` when the source gave nothing.
    pub image: Option<Image>,
}

/// The worker.
pub struct Icons {
    tx: Sender<(IconSource, u32)>,
}

impl Icons {
    /// Starts the worker; results come back through `courier`.
    #[must_use]
    pub fn spawn(courier: Courier) -> Option<Self> {
        let (tx, rx) = mpsc::channel::<(IconSource, u32)>();
        thread::Builder::new()
            .name("flash-shell-icons".to_owned())
            .spawn(move || {
                // SAFETY: once at the start of this thread.
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                // SAFETY: plain creation of the in-process WIC factory.
                let wic: Option<IWICImagingFactory> = unsafe {
                    CoCreateInstance(
                        &windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory,
                        None,
                        CLSCTX_INPROC_SERVER,
                    )
                    .ok()
                };
                for (source, px) in rx {
                    let image = load(wic.as_ref(), &source, px);
                    courier.deliver(Delivery::Icon(Loaded { source, px, image }));
                }
            })
            .ok()?;
        Some(Self { tx })
    }

    /// Asks for `source` at `px` pixels.
    pub fn request(&self, source: IconSource, px: u32) {
        let _ = self.tx.send((source, px));
    }
}

fn load(wic: Option<&IWICImagingFactory>, source: &IconSource, px: u32) -> Option<Image> {
    let px = px.clamp(8, 512);
    // Picture files (Flash.exe's icons, package logos) are read larger than drawn and brought down
    // here, so the shrink averages areas instead of dropping pixels. The shell is asked at the
    // drawn size: past an app's largest icon it frames a small icon on a jumbo tile.
    let read = (px * 2).clamp(SOURCE_MIN, SOURCE_MAX).max(px);
    let image = match source {
        IconSource::Art(path) => {
            let mut art = wic.and_then(|f| from_file(f, path, px).ok())?;
            art.dark_mono = false;
            return Some(art);
        }
        IconSource::File(path) => wic.and_then(|f| from_file(f, path, read).ok()),
        IconSource::Shell(path) => shell_icon(path, px),
        IconSource::App(id, exe) => crate::package_icon::unplated_logo(id, read)
            .and_then(|logo| wic.and_then(|f| from_file(f, &logo.to_string_lossy(), read).ok()))
            .or_else(|| shell_icon(&format!("shell:AppsFolder\\{id}"), px))
            .or_else(|| exe.as_ref().and_then(|e| shell_icon(e, px))),
        _ => None,
    }?;
    let pixels = crate::icon_fit::fit(&image.pixels, image.width, image.height, px)?;
    let dark_mono = dark_mono(&pixels);
    Some(Image {
        width: px,
        height: px,
        pixels,
        dark_mono,
    })
}

/// The smallest and largest size an icon is read at before it is fitted to its slot.
const SOURCE_MIN: u32 = 96;
const SOURCE_MAX: u32 = 256;

fn from_file(wic: &IWICImagingFactory, path: &str, px: u32) -> Result<Image> {
    // SAFETY: WIC objects used in sequence on this thread; the buffer is sized for the copy.
    unsafe {
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&raw mut w, &raw mut h)?;
        let (tw, th) = fit(w, h, px);
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeHighQualityCubic)?;
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0u8; (tw * th * 4) as usize];
        converter.CopyPixels(std::ptr::null(), tw * 4, &mut pixels)?;
        Ok(Image {
            width: tw,
            height: th,
            pixels,
            dark_mono: false,
        })
    }
}

/// The largest `w` x `h` that fits `px` x `px` with the same aspect.
fn fit(w: u32, h: u32, px: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (px, px);
    }
    if w >= h {
        (
            px,
            (u64::from(h) * u64::from(px) / u64::from(w))
                .max(1)
                .try_into()
                .unwrap_or(px),
        )
    } else {
        (
            (u64::from(w) * u64::from(px) / u64::from(h))
                .max(1)
                .try_into()
                .unwrap_or(px),
            px,
        )
    }
}

/// The shell's icon for `path` at `px`. An app whose largest icon is smaller comes back as that
/// icon framed on an opaque jumbo tile; then its plain standard-size icon is used instead (the
/// fitting enlarges it), so the magnified icon is the same artwork as the one at rest.
fn shell_icon(path: &str, px: u32) -> Option<Image> {
    let image = from_shell(path, px).ok()?;
    if px <= STANDARD_ICON {
        return Some(image);
    }
    match from_shell(path, STANDARD_ICON) {
        Ok(small)
            if crate::icon_fit::framed(
                (&image.pixels, image.width, image.height),
                (&small.pixels, small.width, small.height),
            ) =>
        {
            Some(small)
        }
        _ => Some(image),
    }
}

/// The largest icon size every Windows app ships (the shell's "extra large" icon).
const STANDARD_ICON: u32 = 48;

fn from_shell(path: &str, px: u32) -> Result<Image> {
    let side = i32::try_from(px).unwrap_or(256);
    // SAFETY: the shell item and the bitmap are owned here; the bitmap is deleted below.
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let wanted = SIZE { cx: side, cy: side };
        // Some apps-folder items have no icon-only image; their full image is still the app's icon.
        let bitmap = item
            .GetImage(wanted, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .or_else(|_| item.GetImage(wanted, SIIGBF_BIGGERSIZEOK))?;
        let image = read_bitmap(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        image
    }
}

/// Copies a 32-bit bitmap's pixels top-down and fixes its alpha (see the module docs).
///
/// # Safety
/// `bitmap` must be a live GDI bitmap.
unsafe fn read_bitmap(bitmap: HBITMAP) -> Result<Image> {
    // SAFETY: the caller hands a live bitmap; the DC is created and deleted here.
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(bitmap.0),
            i32::try_from(size_of::<BITMAP>()).unwrap_or(32),
            Some((&raw mut info).cast()),
        ) == 0
        {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let w = info.bmWidth.max(1);
        let h = info.bmHeight.abs().max(1);
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let width = w.cast_unsigned();
        let height = h.cast_unsigned();
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if rows == 0 {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        fix_alpha(&mut pixels);
        Ok(Image {
            width,
            height,
            pixels,
            dark_mono: false,
        })
    }
}

/// Makes alpha-less bitmaps opaque and premultiplies straight alpha (BGRA in place).
pub fn fix_alpha(pixels: &mut [u8]) {
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        for p in pixels.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        return;
    }
    let straight = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    if straight {
        for p in pixels.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = u8::try_from((u16::from(*c) * a + 127) / 255).unwrap_or(255);
            }
        }
    }
}

/// Whether the opaque part of an icon is dark and nearly colourless (a black glyph).
#[must_use]
pub fn dark_mono(pixels: &[u8]) -> bool {
    let (mut weight, mut luma, mut chroma) = (0u64, 0u64, 0u64);
    for p in pixels.as_chunks::<4>().0 {
        let a = u64::from(p[3]);
        if a < 128 {
            continue;
        }
        let (b, g, r) = (u64::from(p[0]), u64::from(p[1]), u64::from(p[2]));
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        luma += (r * 54 + g * 183 + b * 19) / 256;
        chroma += max - min;
        weight += 1;
    }
    weight > 16 && luma / weight < 60 && chroma / weight < 28
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_less_bitmaps_become_opaque() {
        let mut px = vec![10, 20, 30, 0, 0, 0, 0, 0];
        fix_alpha(&mut px);
        assert_eq!(px, vec![10, 20, 30, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn straight_alpha_is_premultiplied_and_premultiplied_is_kept() {
        let mut straight = vec![200, 100, 50, 128];
        fix_alpha(&mut straight);
        assert_eq!(straight, vec![100, 50, 25, 128]);
        let mut pre = vec![100, 50, 25, 128];
        fix_alpha(&mut pre);
        assert_eq!(pre, vec![100, 50, 25, 128]);
    }

    #[test]
    fn dark_glyphs_are_found() {
        let black: Vec<u8> = [12u8, 12, 12, 255].repeat(64);
        assert!(dark_mono(&black));
        let red: Vec<u8> = [10u8, 10, 200, 255].repeat(64);
        assert!(!dark_mono(&red));
        let white: Vec<u8> = [240u8, 240, 240, 255].repeat(64);
        assert!(!dark_mono(&white));
        assert!(!dark_mono(&[0, 0, 0, 255]));
    }

    #[test]
    fn fit_keeps_the_aspect() {
        assert_eq!(fit(256, 256, 64), (64, 64));
        assert_eq!(fit(200, 100, 64), (64, 32));
        assert_eq!(fit(100, 200, 64), (32, 64));
        assert_eq!(fit(0, 0, 64), (64, 64));
    }
}
