//! Side files: images as `images/<hex>.png`, rich formats as
//! `rich/<hex>.html|.rtf`, named by the content hash.
//!
//! The writer writes them before the batch that holds their row (to `<name>.tmp`, then a rename)
//! and deletes them after the row's removal committed, so a crash leaves at most an orphan file,
//! never a row without its file. The start-up sweep owns orphans. Logs carry counts only.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{ClipKind, FORMAT_HTML, FORMAT_PNG, FORMAT_RTF, hex, parse_hex};

/// Folder of image side files inside the data folder.
pub(crate) const IMAGES_DIR: &str = "images";
/// Folder of rich-format side files inside the data folder.
pub(crate) const RICH_DIR: &str = "rich";
const TMP_SUFFIX: &str = ".tmp";

/// Side-file table: `(format code, folder, extension)` for every side file kind.
const SIDE_FORMATS: [(u8, &str, &str); 3] = [
    (FORMAT_PNG, IMAGES_DIR, "png"),
    (FORMAT_HTML, RICH_DIR, "html"),
    (FORMAT_RTF, RICH_DIR, "rtf"),
];

/// One file a capture needs on disk before its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SideFile {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Vec<u8>,
    /// The format bit it backs; [`FORMAT_PNG`] for the PNG of an image.
    pub(crate) format: u8,
}

fn path_for_format(data_dir: &Path, hash: &[u8; 32], format: u8) -> PathBuf {
    let (_, dir, ext) = SIDE_FORMATS
        .iter()
        .find(|&&(f, _, _)| f == format)
        .copied()
        .unwrap_or((FORMAT_RTF, RICH_DIR, "rtf"));
    data_dir.join(dir).join(format!("{}.{ext}", hex(hash)))
}

/// `<data>/images/<hex>.png`.
pub(crate) fn image_path(data_dir: &Path, hash: &[u8; 32]) -> PathBuf {
    path_for_format(data_dir, hash, FORMAT_PNG)
}

/// `<data>/rich/<hex>.html` or `.rtf` for `format`.
pub(crate) fn rich_path(data_dir: &Path, hash: &[u8; 32], format: u8) -> PathBuf {
    path_for_format(data_dir, hash, format)
}

/// Every side-file path a clip of `(kind, formats)` can own, in table order.
pub(crate) fn side_paths(
    data_dir: &Path,
    hash: &[u8; 32],
    kind: ClipKind,
    formats: u8,
) -> Vec<(u8, PathBuf)> {
    SIDE_FORMATS
        .iter()
        .filter(|&&(format, _, _)| {
            if format == FORMAT_PNG {
                kind == ClipKind::Image
            } else {
                formats & format != 0
            }
        })
        .map(|&(format, dir, ext)| {
            (
                format,
                data_dir.join(dir).join(format!("{}.{ext}", hex(hash))),
            )
        })
        .collect()
}

/// Writes one side file unless it already exists (content-addressed, so an existing file is the
/// same content): `<name>.tmp` first, then a rename, so a reader never sees half a file.
pub(crate) fn write(file: &SideFile) -> std::io::Result<()> {
    if file.path.exists() {
        return Ok(());
    }
    if let Some(dir) = file.path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = file.path.clone().into_os_string();
    tmp.push(TMP_SUFFIX);
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, &file.bytes)?;
    std::fs::rename(&tmp, &file.path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Deletes one side file; a missing file is fine (the sweep or an earlier delete got it).
pub(crate) fn delete(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// What the sweep found, as counts.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Swept {
    pub(crate) tmp_files: u64,
    pub(crate) orphan_files: u64,
    pub(crate) failed_deletes: u64,
}

/// Classifies a non-tmp file in `dir`: `Some(true)` if it is an orphan we own, `Some(false)` if
/// a database row still backs it, or `None` if it is not our file or the lookup could not answer.
fn is_orphan(
    dir: &str,
    name: &str,
    lookup: &mut impl FnMut(&[u8; 32]) -> Option<Option<(u8, u8)>>,
) -> Option<bool> {
    let (stem, ext) = name.split_once('.')?;
    let hash = parse_hex(stem)?;
    let (wanted, _, _) = SIDE_FORMATS
        .iter()
        .find(|&&(_, d, e)| d == dir && e == ext)
        .copied()?;
    // `None` from the lookup means the database could not answer: keep the file.
    let row = lookup(&hash)?;
    let backed = row.is_some_and(|(kind, formats)| {
        if wanted == FORMAT_PNG {
            ClipKind::from_u8(kind) == Some(ClipKind::Image)
        } else {
            ClipKind::from_u8(kind) == Some(ClipKind::Text) && formats & wanted != 0
        }
    });
    Some(!backed)
}

/// Deletes every `*.tmp`, every side file whose hash has no row, and every rich file whose format
/// bit the row does not set. `lookup` gives `(kind, formats)` of a hash's row. Names that
/// are not ours are left alone.
pub(crate) fn sweep(
    data_dir: &Path,
    mut lookup: impl FnMut(&[u8; 32]) -> Option<Option<(u8, u8)>>,
) -> Swept {
    let mut swept = Swept::default();
    for dir in [IMAGES_DIR, RICH_DIR] {
        let Ok(entries) = std::fs::read_dir(data_dir.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let should_delete = if name.ends_with(TMP_SUFFIX) {
                swept.tmp_files += 1;
                true
            } else if is_orphan(dir, name, &mut lookup) == Some(true) {
                swept.orphan_files += 1;
                true
            } else {
                false
            };
            if should_delete && delete(&path).is_err() {
                swept.failed_deletes += 1;
            }
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{IMAGES_DIR, RICH_DIR, side_paths};
    use crate::plugins::clipboard::{ClipKind, FORMAT_HTML, FORMAT_PNG, FORMAT_RTF, hex};

    #[test]
    fn side_paths_builds_expected_paths_for_each_combination() {
        let data_dir = Path::new("data");
        let hash = [0xAB; 32];
        let name = hex(&hash);
        let png = data_dir.join(IMAGES_DIR).join(format!("{name}.png"));
        let html = data_dir.join(RICH_DIR).join(format!("{name}.html"));
        let rtf = data_dir.join(RICH_DIR).join(format!("{name}.rtf"));

        assert_eq!(
            side_paths(data_dir, &hash, ClipKind::Image, 0),
            vec![(FORMAT_PNG, png.clone())]
        );
        assert_eq!(
            side_paths(data_dir, &hash, ClipKind::Text, FORMAT_HTML),
            vec![(FORMAT_HTML, html.clone())]
        );
        assert_eq!(
            side_paths(data_dir, &hash, ClipKind::Text, FORMAT_RTF),
            vec![(FORMAT_RTF, rtf.clone())]
        );
        assert_eq!(
            side_paths(data_dir, &hash, ClipKind::Image, FORMAT_HTML | FORMAT_RTF),
            vec![(FORMAT_PNG, png), (FORMAT_HTML, html), (FORMAT_RTF, rtf)]
        );
    }
}
