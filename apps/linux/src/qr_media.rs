//! Pure-Rust QR rendering (`gdk::MemoryTexture` + RGBA PNG), decoding (`rqrr`), saving, and clipboard copy.

use std::fs;
use std::path::Path;

use flash_core::qr::QrCode;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;

use crate::panel::with_app_state;

/// `QRRenderer.quietZoneModules` (4) in `Clipboard/QRTools.swift`.
pub const QR_QUIET_MODULES: usize = 4;

/// Renders a `QrCode` matrix into an RGBA8 `gdk::MemoryTexture` with crisp nearest-neighbor scaling.
pub fn render_qr_texture(code: &QrCode, target_px: i32) -> gdk::MemoryTexture {
    let side = code.size as usize;
    let total_modules = side + QR_QUIET_MODULES * 2;
    let scale = (target_px.max(1) as usize / total_modules).max(1);
    let px_side = total_modules * scale;
    let mut rgba = vec![255u8; px_side * px_side * 4];
    let modules = code.modules.as_bytes();
    let fg = crate::tokens::color::qr::MODULE.rgb(true);
    let (fg_r, fg_g, fg_b) = (
        ((fg >> 16) & 0xFF) as u8,
        ((fg >> 8) & 0xFF) as u8,
        (fg & 0xFF) as u8,
    );
    for my in 0..side {
        for mx in 0..side {
            if modules.get(my * side + mx) == Some(&b'1') {
                let y0 = (my + QR_QUIET_MODULES) * scale;
                let x0 = (mx + QR_QUIET_MODULES) * scale;
                for dy in 0..scale {
                    let row_off = (y0 + dy) * px_side * 4;
                    for dx in 0..scale {
                        let off = row_off + (x0 + dx) * 4;
                        rgba[off] = fg_r;
                        rgba[off + 1] = fg_g;
                        rgba[off + 2] = fg_b;
                        rgba[off + 3] = 255;
                    }
                }
            }
        }
    }
    let bytes = glib::Bytes::from_owned(rgba);
    gdk::MemoryTexture::new(
        px_side as i32,
        px_side as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        px_side * 4,
    )
}

/// Encodes a `QrCode` matrix into a valid uncompressed RGBA PNG suitable for clipboard copy / saving.
pub fn render_qr_png(code: &QrCode, target_px: usize) -> Vec<u8> {
    let side = code.size as usize;
    let total_modules = side + QR_QUIET_MODULES * 2;
    let scale = (target_px / total_modules).max(4);
    let px_side = total_modules * scale;
    let mut raw = Vec::with_capacity((px_side * 4 + 1) * px_side);
    let modules = code.modules.as_bytes();
    let fg = crate::tokens::color::qr::MODULE.rgb(true);
    let (fg_r, fg_g, fg_b) = (
        ((fg >> 16) & 0xFF) as u8,
        ((fg >> 8) & 0xFF) as u8,
        (fg & 0xFF) as u8,
    );
    for py in 0..px_side {
        raw.push(0); // filter: None
        let my_opt = (py / scale)
            .checked_sub(QR_QUIET_MODULES)
            .filter(|&y| y < side);
        for px in 0..px_side {
            let dark = my_opt.is_some_and(|my| {
                (px / scale)
                    .checked_sub(QR_QUIET_MODULES)
                    .is_some_and(|mx| mx < side && modules.get(my * side + mx) == Some(&b'1'))
            });
            if dark {
                raw.extend_from_slice(&[fg_r, fg_g, fg_b, 255]);
            } else {
                raw.extend_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    encode_rgba_png(px_side as u32, px_side as u32, &raw)
}

/// Decodes all QR code payloads found in raw PNG bytes using `gdk::Texture` + pure-Rust `rqrr`.
pub fn decode_qr_from_png(png_bytes: &[u8]) -> Result<Vec<String>, String> {
    let bytes = glib::Bytes::from(png_bytes);
    let texture =
        gdk::Texture::from_bytes(&bytes).map_err(|e| format!("Could not decode image: {e}"))?;
    let w = texture.width() as usize;
    let h = texture.height() as usize;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("Image dimensions are unsupported for QR scanning.".to_owned());
    }
    let stride = w * 4;
    let mut rgba = vec![0u8; stride * h];
    texture.download(&mut rgba, stride);
    let mut gray = Vec::with_capacity(w * h);
    for px in rgba.as_chunks::<4>().0 {
        let luma =
            (u32::from(px[0]) * 299 + u32::from(px[1]) * 587 + u32::from(px[2]) * 114) / 1000;
        gray.push(luma as u8);
    }
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| gray[y * w + x]);
    let grids = img.detect_grids();
    let mut out = Vec::new();
    for grid in grids {
        if let Ok((_, content)) = grid.decode()
            && !content.is_empty()
        {
            out.push(content);
        }
    }
    Ok(out)
}

/// Reads raw image bytes from disk for QR scanning.
pub fn read_clip_image_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("Could not read clip image: {e}"))
}

/// Saves PNG bytes using GTK's native `FileDialog`.
pub fn prompt_save_png(parent: &gtk4::Window, png: Vec<u8>) {
    let dialog = gtk4::FileDialog::builder()
        .title("Save QR Code")
        .initial_name("qr-code.png")
        .modal(true)
        .build();
    let filter = gtk4::FileFilter::new();
    filter.add_mime_type("image/png");
    filter.set_name(Some("PNG Image"));
    let filters = gio::ListStore::new::<gtk4::FileFilter>();
    filters.append(&filter);
    dialog.set_filters(Some(&filters));

    dialog.save(Some(parent), gio::Cancellable::NONE, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path()
            && let Err(e) = fs::write(&path, &png)
        {
            let msg = format!("Could not save QR code: {e}");
            with_app_state(move |st| st.set_status(&msg));
        }
    });
}

/// Copies PNG bytes to the Wayland clipboard marked as Flash's own write.
pub fn copy_png_own(
    display: &gdk::Display,
    watcher: &crate::clipboard_watch::ClipboardWatcherHandle,
    png: glib::Bytes,
) {
    watcher.mark_own_write(None);
    let union = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_bytes("image/png", &png),
        gdk::ContentProvider::for_bytes(
            crate::clipboard_watch::OWN_MIME_TYPE,
            &glib::Bytes::from_static(b"1"),
        ),
    ]);
    let _ = display.clipboard().set_content(Some(&union));
}

pub(crate) fn encode_rgba_png(width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
    let mut idat = Vec::with_capacity(raw.len() + 64);
    idat.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(chunk) = chunks.next() {
        let last = u8::from(chunks.peek().is_none());
        let len = chunk.len() as u16;
        idat.push(last);
        idat.extend_from_slice(&len.to_le_bytes());
        idat.extend_from_slice(&(!len).to_le_bytes());
        idat.extend_from_slice(chunk);
    }
    idat.extend_from_slice(&adler32(raw).to_be_bytes());

    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &idat);
    push_chunk(&mut png, b"IEND", &[]);
    png
}

fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(chunk_type);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_qr_png_roundtrip() {
        let code = flash_core::qr::encode("https://example.org/flash").unwrap();
        let png = render_qr_png(&code, 256);
        let decoded = decode_qr_from_png(&png).unwrap();
        assert_eq!(decoded, vec!["https://example.org/flash".to_owned()]);
    }
}
