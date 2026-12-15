//! The icon a packaged app (MSIX) draws for itself on the taskbar: its manifest's
//! `Square44x44Logo`, in the `targetsize-N_altform-unplated` form, which is the bare artwork
//! without the coloured plate the Start menu puts behind it. The app id is an AUMID
//! (`PackageFamilyName!AppId`); the package folder comes from `GetPackagesByPackageFamily` and
//! `GetPackagePathByFullName`, and the asset is picked from the files next to the logo.

#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;

#[cfg(windows)]
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
#[cfg(windows)]
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};
#[cfg(windows)]
use windows::core::{HSTRING, PWSTR};

/// The best unplated logo file of the app `aumid` for `px` pixels, if the app is packaged and
/// ships one.
#[must_use]
pub fn unplated_logo(aumid: &str, px: u32) -> Option<PathBuf> {
    let (family, app) = aumid.split_once('!')?;
    let root = package_root(family)?;
    let manifest = std::fs::read_to_string(root.join("AppxManifest.xml")).ok()?;
    let logo = square44_logo(&manifest, app)?;
    let logo = root.join(logo.replace('\\', "/"));
    let dir = logo.parent()?;
    let stem = logo.file_stem()?.to_str()?;
    let ext = logo.extension()?.to_str()?;
    let names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    pick(&names, stem, ext, px).map(|name| dir.join(name))
}

/// The `Square44x44Logo` of the `<Application Id="app">` element in `manifest`.
#[must_use]
pub fn square44_logo(manifest: &str, app: &str) -> Option<String> {
    let mut from = 0;
    while let Some(at) = manifest[from..].find("<Application ") {
        let start = from + at;
        let end = manifest[start..]
            .find("</Application>")
            .map_or(manifest.len(), |e| start + e);
        let element = &manifest[start..end];
        let tag_end = element.find('>').unwrap_or(element.len());
        if attribute(&element[..tag_end], "Id").as_deref() == Some(app) {
            return attribute(element, "Square44x44Logo");
        }
        from = end;
    }
    None
}

fn attribute(text: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = text.find(&key)? + key.len();
    let len = text[at..].find('"')?;
    Some(text[at..at + len].to_owned())
}

/// Among `names`, the `stem.targetsize-N_altform-unplated.ext` asset for `px`: the smallest `N`
/// at least `px`, else the largest.
#[must_use]
pub fn pick(names: &[String], stem: &str, ext: &str, px: u32) -> Option<String> {
    let prefix = format!("{stem}.").to_ascii_lowercase();
    let suffix = format!(".{ext}").to_ascii_lowercase();
    let mut sizes: Vec<(u32, &String)> = names
        .iter()
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            let qualifiers = lower.strip_prefix(&prefix)?.strip_suffix(&suffix)?;
            let parts: Vec<&str> = qualifiers.split('_').collect();
            if !parts.contains(&"altform-unplated") {
                return None;
            }
            let size = parts
                .iter()
                .find_map(|p| p.strip_prefix("targetsize-")?.parse::<u32>().ok())?;
            Some((size, name))
        })
        .collect();
    sizes.sort_by_key(|(size, _)| *size);
    sizes
        .iter()
        .find(|(size, _)| *size >= px)
        .or_else(|| sizes.last())
        .map(|(_, name)| (*name).clone())
}

// Package folders exist only on Windows; elsewhere no app is packaged, so there is no logo.
#[cfg(not(windows))]
const fn package_root(_family: &str) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn package_root(family: &str) -> Option<PathBuf> {
    let family = HSTRING::from(family);
    let (mut count, mut chars) = (0u32, 0u32);
    // SAFETY: the first call only reports the sizes the second one needs.
    let first =
        unsafe { GetPackagesByPackageFamily(&family, &raw mut count, None, &raw mut chars, None) };
    if (first != ERROR_SUCCESS && first != ERROR_INSUFFICIENT_BUFFER) || count == 0 {
        return None;
    }
    let mut names = vec![PWSTR::null(); count as usize];
    let mut buffer = vec![0u16; chars as usize];
    // SAFETY: both buffers are sized from the first call and outlive this one.
    let second = unsafe {
        GetPackagesByPackageFamily(
            &family,
            &raw mut count,
            Some(names.as_mut_ptr()),
            &raw mut chars,
            Some(PWSTR(buffer.as_mut_ptr())),
        )
    };
    if second != ERROR_SUCCESS {
        return None;
    }
    // SAFETY: each entry points into `buffer`, nul-terminated, written by the call above.
    let full = unsafe { names.first()?.to_string().ok()? };
    path_of(&full)
}

#[cfg(windows)]
fn path_of(full_name: &str) -> Option<PathBuf> {
    let name = HSTRING::from(full_name);
    let mut len = 0u32;
    // SAFETY: the first call only reports the length.
    let first = unsafe { GetPackagePathByFullName(&name, &raw mut len, None) };
    if first != ERROR_INSUFFICIENT_BUFFER && first != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds `len` characters, the length the first call asked for.
    let second =
        unsafe { GetPackagePathByFullName(&name, &raw mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    if second != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
    Path::new(&path).is_dir().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"<Package><Applications>
<Application Id="Other" Executable="o.exe"><uap:VisualElements Square44x44Logo="Assets\Other.png"/></Application>
<Application Id="App" Executable="a.exe">
  <uap:VisualElements DisplayName="A" Square150x150Logo="Assets\Big.png" Square44x44Logo="Assets\Small.png"/>
</Application></Applications></Package>"#;

    #[test]
    fn the_logo_of_the_right_application_is_read() {
        assert_eq!(
            square44_logo(MANIFEST, "App").as_deref(),
            Some("Assets\\Small.png")
        );
        assert_eq!(
            square44_logo(MANIFEST, "Other").as_deref(),
            Some("Assets\\Other.png")
        );
        assert_eq!(square44_logo(MANIFEST, "Missing"), None);
    }

    #[test]
    fn the_unplated_asset_closest_above_the_size_is_picked() {
        let names: Vec<String> = [
            "Small.png",
            "Small.scale-200.png",
            "Small.targetsize-32.png",
            "Small.targetsize-32_altform-unplated.png",
            "Small.targetsize-48_altform-unplated.png",
            "Small.targetsize-256_altform-unplated.png",
            "Small.targetsize-48_altform-lightunplated.png",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(
            pick(&names, "Small", "png", 40).as_deref(),
            Some("Small.targetsize-48_altform-unplated.png")
        );
        assert_eq!(
            pick(&names, "Small", "png", 300).as_deref(),
            Some("Small.targetsize-256_altform-unplated.png")
        );
        assert_eq!(pick(&names[..2], "Small", "png", 40), None);
    }
}
