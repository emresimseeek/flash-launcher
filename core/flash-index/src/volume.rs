//! Whether a root's volume is there: an absent volume (a stick pulled, a share down) keeps the
//! root's entries, a folder gone from a volume that is still mounted empties it.
//!
//! A root's volume is named by its anchor, the path of the volume's top. The anchor is read after
//! a walk ([`VolumeProbe::anchor_of`]) and stored by the core; before that the root's text gives
//! one ([`VolumeProbe::lexical_anchor`]). It is a path, never a device number, since whether a
//! device number survives a remount is not documented.

use std::fs;
use std::io::ErrorKind;

/// What one metadata call at a root says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootLook {
    /// A folder (a root link is followed).
    Folder,
    /// Something that is not a folder: a file root lists nothing.
    NotFolder,
    /// Not there: `NotFound` or `NotADirectory`.
    Gone,
    /// Any other error, which says nothing about whether the folder is there.
    Unreadable,
}

/// The disk calls that tell an absent volume from a gone folder, behind a trait so the core's
/// tests can play every answer without a real volume.
pub trait VolumeProbe: Send + Sync {
    /// One metadata call at `root`, following a root link.
    fn look(&self, root: &str) -> RootLook;
    /// True when `root` lists no entry; only the first entry is read, and an error reads as empty.
    fn is_empty_folder(&self, root: &str) -> bool;
    /// The top of the volume `root` lies on, read from the disk; meant for right after a walk.
    fn anchor_of(&self, root: &str) -> Option<String>;
    /// The top of the volume `root` names by its text alone.
    fn lexical_anchor(&self, root: &str) -> Option<String>;
    /// True when `anchor` is a mounted volume's top now.
    fn is_volume_top(&self, anchor: &str) -> bool;
}

/// Where a root is, by [`look_and_classify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It is there: walk it.
    Present,
    /// Its volume is not there: keep its entries and do not read it.
    Absent,
    /// Nothing is there on a mounted volume: it lists nothing.
    Missing,
}

/// Looks at `root` and classifies it with the stored anchor, or else its lexical one. A failed top
/// check reads as "not a top", so every look meets every answer, and callers can count a failed
/// look as a walk would without a second metadata call.
pub fn look_and_classify(
    probe: &dyn VolumeProbe,
    root: &str,
    stored: Option<&str>,
) -> (RootLook, Reach) {
    let look = probe.look(root);
    (look, reach_of(probe, root, stored, look))
}

fn reach_of(probe: &dyn VolumeProbe, root: &str, stored: Option<&str>, look: RootLook) -> Reach {
    if look == RootLook::NotFolder {
        return Reach::Missing;
    }
    let anchor = match stored {
        Some(a) if !a.is_empty() => Some(a.to_owned()),
        _ => probe.lexical_anchor(root),
    };
    let Some(anchor) = anchor else {
        return match look {
            RootLook::Folder => Reach::Present,
            RootLook::Gone => Reach::Missing,
            RootLook::NotFolder | RootLook::Unreadable => Reach::Absent,
        };
    };
    let top = probe.is_volume_top(&anchor);
    match (look, top) {
        (RootLook::Folder, true) => Reach::Present,
        // A mount folder left behind by its volume is empty; a folder with entries means the
        // stored anchor is stale, and the folder is read as it is.
        (RootLook::Folder, false) => {
            if probe.is_empty_folder(root) {
                Reach::Absent
            } else {
                Reach::Present
            }
        }
        (RootLook::Gone | RootLook::Unreadable | RootLook::NotFolder, true) => Reach::Missing,
        (RootLook::Gone | RootLook::Unreadable | RootLook::NotFolder, false) => Reach::Absent,
    }
}

/// The real disk calls.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemProbe;

impl VolumeProbe for SystemProbe {
    fn look(&self, root: &str) -> RootLook {
        match fs::metadata(root) {
            Ok(meta) if meta.is_dir() => RootLook::Folder,
            Ok(_) => RootLook::NotFolder,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                RootLook::Gone
            }
            Err(_) => RootLook::Unreadable,
        }
    }

    fn is_empty_folder(&self, root: &str) -> bool {
        // An error says nothing about what the folder holds; reading it as empty keeps the rows.
        match fs::read_dir(root) {
            Ok(mut entries) => !matches!(entries.next(), Some(Ok(_))),
            Err(_) => true,
        }
    }

    fn anchor_of(&self, root: &str) -> Option<String> {
        imp::anchor_of(root)
    }

    fn lexical_anchor(&self, root: &str) -> Option<String> {
        imp::lexical_anchor(root)
    }

    fn is_volume_top(&self, anchor: &str) -> bool {
        imp::is_volume_top(anchor)
    }
}

#[cfg(unix)]
mod imp {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    // The topmost ancestor-or-self on the root's own device: `canonicalize` follows a root link,
    // as the walk does, so the anchor is where the walk really read.
    pub(super) fn anchor_of(root: &str) -> Option<String> {
        let real = fs::canonicalize(root).ok()?;
        let dev = fs::metadata(&real).ok()?.dev();
        let mut anchor = real.as_path();
        while let Some(parent) = anchor.parent() {
            match fs::metadata(parent) {
                Ok(meta) if meta.dev() == dev => anchor = parent,
                _ => break,
            }
        }
        anchor.to_str().map(str::to_owned)
    }

    // A root at or below `/Volumes/<name>` belongs to that volume, unless the entry is the boot
    // volume's own link back to `/`; every other root lies on the boot volume.
    #[cfg(target_os = "macos")]
    pub(super) fn lexical_anchor(root: &str) -> Option<String> {
        use std::path::Component;
        let mut parts = Path::new(root).components();
        let volume = match (parts.next(), parts.next(), parts.next()) {
            (
                Some(Component::RootDir),
                Some(Component::Normal(v)),
                Some(Component::Normal(name)),
            ) if v == "Volumes" => Path::new("/Volumes").join(name),
            _ => return Some("/".to_owned()),
        };
        if fs::symlink_metadata(&volume).is_ok_and(|m| m.file_type().is_symlink()) {
            return Some("/".to_owned());
        }
        volume.to_str().map(str::to_owned)
    }

    #[cfg(not(target_os = "macos"))]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "matches the macOS and Windows lexical_anchor signature"
    )]
    pub(super) fn lexical_anchor(_root: &str) -> Option<String> {
        Some("/".to_owned())
    }

    pub(super) fn is_volume_top(anchor: &str) -> bool {
        let path = Path::new(anchor);
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if !meta.is_dir() {
            return false;
        }
        match path.parent() {
            None => true,
            Some(parent) => fs::metadata(parent).is_ok_and(|p| p.dev() != meta.dev()),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    mod sys {
        // Declared here rather than through a Windows crate: two calls do not justify one.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            pub(super) fn GetVolumePathNameW(
                file_name: *const u16,
                volume_path_name: *mut u16,
                buffer_length: u32,
            ) -> i32;
            pub(super) fn GetVolumeNameForVolumeMountPointW(
                volume_mount_point: *const u16,
                volume_name: *mut u16,
                buffer_length: u32,
            ) -> i32;
        }
    }

    // The volume GUID path is `\\?\Volume{GUID}\`; the page names 50 characters as enough.
    const VOLUME_NAME_LEN: usize = 50;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> Option<String> {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        std::ffi::OsString::from_wide(&buf[..end])
            .into_string()
            .ok()
    }

    pub(super) fn anchor_of(root: &str) -> Option<String> {
        // The volume functions do not work over SMB, so a share anchors at its text.
        if super::is_unc(root) {
            return super::prefix_root(root);
        }
        let input = wide(root);
        // One TCHAR short drops the trailing backslash, so the buffer holds the whole input and
        // two more; the volume path is a prefix of the path or a junction's shorter target.
        let mut out = vec![0_u16; input.len() + 2];
        let len = u32::try_from(out.len()).ok()?;
        // SAFETY: `input` is NUL-terminated and lives across the call; `out` is writable for
        // `len` UTF-16 units, the length passed.
        let ok = unsafe { sys::GetVolumePathNameW(input.as_ptr(), out.as_mut_ptr(), len) } != 0;
        match from_wide(&out) {
            Some(anchor) if ok && anchor.ends_with('\\') => Some(anchor),
            _ => super::prefix_root(root),
        }
    }

    pub(super) fn lexical_anchor(root: &str) -> Option<String> {
        super::prefix_root(root)
    }

    pub(super) fn is_volume_top(anchor: &str) -> bool {
        match super::top_rule(anchor) {
            super::TopRule::Metadata => fs::metadata(Path::new(anchor)).is_ok_and(|m| m.is_dir()),
            super::TopRule::MountPoint => {
                let mut point = anchor.to_owned();
                if !point.ends_with('\\') {
                    point.push('\\');
                }
                let input = wide(&point);
                let mut out = [0_u16; VOLUME_NAME_LEN];
                let len = u32::try_from(out.len()).unwrap_or(0);
                // SAFETY: `input` is NUL-terminated and lives across the call; `out` is writable
                // for `len` UTF-16 units, the length passed.
                unsafe {
                    sys::GetVolumeNameForVolumeMountPointW(input.as_ptr(), out.as_mut_ptr(), len)
                        != 0
                }
            }
        }
    }
}

/// How a Windows anchor is judged a top: by its text alone, never by where it came from.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopRule {
    /// A drive or share root: a top when its metadata reads a folder. Mapped drives never reach
    /// the mount-point call, which SMB does not support.
    Metadata,
    /// A folder a volume is mounted at: a top when the mount-point call names a volume.
    MountPoint,
}

#[cfg(any(windows, test))]
fn top_rule(anchor: &str) -> TopRule {
    match prefix_root(anchor) {
        Some(root)
            if trim_backslashes(&root).to_lowercase()
                == trim_backslashes(anchor).to_lowercase() =>
        {
            TopRule::Metadata
        }
        _ => TopRule::MountPoint,
    }
}

#[cfg(any(windows, test))]
fn trim_backslashes(s: &str) -> &str {
    s.trim_end_matches(['\\', '/'])
}

/// The prefix of a Windows path with its root separator (`X:\`, `\\server\share\`), read from
/// its text; `None` for a path with no prefix.
#[cfg(windows)]
fn prefix_root(path: &str) -> Option<String> {
    use std::path::{Component, Path};
    match Path::new(path).components().next() {
        Some(Component::Prefix(prefix)) => {
            let mut root = prefix.as_os_str().to_str()?.to_owned();
            root.push('\\');
            Some(root)
        }
        _ => None,
    }
}

// The same text rule on any OS, so the Unix test run checks the decision too; std parses a
// prefix only on Windows.
#[cfg(all(test, not(windows)))]
fn prefix_root(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(format!("{}\\", &path[..2]));
    }
    let rest = path.strip_prefix("\\\\")?;
    let mut parts = rest.split('\\');
    let server = parts.next().filter(|s| !s.is_empty())?;
    let share = parts.next().filter(|s| !s.is_empty())?;
    Some(format!("\\\\{server}\\{share}\\"))
}

#[cfg(windows)]
fn is_unc(path: &str) -> bool {
    use std::path::{Component, Path, Prefix};
    matches!(
        Path::new(path).components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    /// Plays one answer per call and counts the calls.
    #[derive(Default)]
    struct Fake {
        look: Option<RootLook>,
        empty: bool,
        lexical: Option<String>,
        tops: HashMap<String, bool>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Fake {
        fn new(look: RootLook) -> Fake {
            Fake {
                look: Some(look),
                ..Fake::default()
            }
        }
        fn called(&self, what: &'static str) {
            self.calls.lock().unwrap().push(what);
        }
    }

    impl VolumeProbe for Fake {
        fn look(&self, _root: &str) -> RootLook {
            self.called("look");
            self.look.unwrap_or(RootLook::Folder)
        }
        fn is_empty_folder(&self, _root: &str) -> bool {
            self.called("empty");
            self.empty
        }
        fn anchor_of(&self, _root: &str) -> Option<String> {
            self.called("anchor");
            None
        }
        fn lexical_anchor(&self, _root: &str) -> Option<String> {
            self.called("lexical");
            self.lexical.clone()
        }
        fn is_volume_top(&self, anchor: &str) -> bool {
            self.called("top");
            self.tops.get(anchor).copied().unwrap_or(false)
        }
    }

    #[test]
    fn classification_follows_the_table() {
        use Reach::{Absent, Missing, Present};
        use RootLook::{Folder, Gone, NotFolder, Unreadable};
        // (look, top, empty folder, result)
        let rows = [
            (Folder, true, false, Present),
            (Folder, true, true, Present),
            (Folder, false, true, Absent),
            (Folder, false, false, Present),
            (NotFolder, true, false, Missing),
            (NotFolder, false, false, Missing),
            (Gone, true, false, Missing),
            (Gone, false, false, Absent),
            (Unreadable, true, false, Missing),
            (Unreadable, false, false, Absent),
        ];
        for (look, top, empty, want) in rows {
            for stored in [true, false] {
                let mut fake = Fake::new(look);
                fake.empty = empty;
                fake.tops.insert("A".to_owned(), top);
                if !stored {
                    fake.lexical = Some("A".to_owned());
                }
                let got = look_and_classify(&fake, "r", stored.then_some("A")).1;
                assert_eq!(
                    got, want,
                    "{look:?} top={top} empty={empty} stored={stored}"
                );
                let calls = fake.calls.lock().unwrap().clone();
                assert_eq!(
                    calls.contains(&"lexical"),
                    !stored && look != NotFolder,
                    "{calls:?}"
                );
                assert!(
                    !calls.contains(&"anchor"),
                    "a look never walks to the anchor"
                );
            }
        }
        // No anchor at all: the total default.
        for (look, want) in [
            (Folder, Present),
            (Gone, Missing),
            (Unreadable, Absent),
            (NotFolder, Missing),
        ] {
            assert_eq!(
                look_and_classify(&Fake::new(look), "r", None).1,
                want,
                "{look:?}"
            );
        }
        // An empty stored anchor counts as none.
        let mut fake = Fake::new(Gone);
        fake.lexical = Some("L".to_owned());
        assert_eq!(look_and_classify(&fake, "r", Some("")).1, Absent);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn lexical_anchors_follow_the_text() {
        let p = SystemProbe;
        let name = "flash-no-such-volume-7f3c";
        assert_eq!(
            p.lexical_anchor(&format!("/Volumes/{name}/x")).as_deref(),
            Some(format!("/Volumes/{name}").as_str())
        );
        assert_eq!(
            p.lexical_anchor(&format!("/Volumes/{name}")).as_deref(),
            Some(format!("/Volumes/{name}").as_str())
        );
        assert_eq!(p.lexical_anchor("/Users/x").as_deref(), Some("/"));
        assert_eq!(p.lexical_anchor("/").as_deref(), Some("/"));
        // The boot volume's own entry under /Volumes is a link to `/`.
        if let Some(link) = std::fs::read_dir("/Volumes").ok().and_then(|d| {
            d.flatten()
                .find(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
        }) {
            let root = link.path().join("Users");
            assert_eq!(
                p.lexical_anchor(root.to_str().unwrap()).as_deref(),
                Some("/")
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn lexical_anchors_follow_the_text() {
        let p = SystemProbe;
        assert_eq!(p.lexical_anchor(r"E:\x").as_deref(), Some(r"E:\"));
        assert_eq!(
            p.lexical_anchor(r"\\server\share\x").as_deref(),
            Some(r"\\server\share\")
        );
    }

    #[test]
    fn a_drive_or_share_anchor_is_judged_by_metadata() {
        for anchor in [r"E:\", r"Z:\", r"z:", r"\\server\share\", r"\\SERVER\share"] {
            assert_eq!(top_rule(anchor), TopRule::Metadata, "{anchor}");
        }
        for anchor in [
            r"C:\Mount\Stick\",
            r"C:\Mount\Stick",
            r"\\server\share\inner\",
        ] {
            assert_eq!(top_rule(anchor), TopRule::MountPoint, "{anchor}");
        }
    }

    fn scratch(name: &str) -> flash_testkit::Scratch {
        flash_testkit::Scratch::new("flash-index-volume", name)
    }

    fn folded(s: &str) -> String {
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s.to_owned()
        }
    }

    #[test]
    fn a_temp_folder_reads_present_under_a_volume_top() {
        let dir = scratch("present");
        let root = dir.path().to_str().unwrap();
        let p = SystemProbe;
        let anchor = p.anchor_of(root).expect("an anchor");
        // Unix anchors the real path (`/var` is `/private/var` on macOS); Windows the path as given.
        let real = if cfg!(windows) {
            folded(root)
        } else {
            std::fs::canonicalize(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        };
        assert!(
            real.starts_with(&folded(&anchor)),
            "the anchor is an ancestor-or-self of the folder"
        );
        assert!(p.is_volume_top(&anchor));
        assert_eq!(look_and_classify(&p, root, Some(&anchor)).1, Reach::Present);
        assert_eq!(look_and_classify(&p, root, None).1, Reach::Present);
    }

    #[test]
    fn a_plain_folder_is_not_a_volume_top() {
        let dir = scratch("plain");
        std::fs::create_dir_all(dir.path().join("inner")).unwrap();
        let inner = dir.path().join("inner");
        assert!(!SystemProbe.is_volume_top(inner.to_str().unwrap()));
    }

    #[test]
    fn a_deleted_temp_root_reads_missing() {
        let dir = scratch("deleted");
        let root = dir.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), b"").unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let root = root.to_str().unwrap().to_owned();
        let p = SystemProbe;
        let anchor = p.anchor_of(&root).expect("an anchor while present");
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(p.look(&root), RootLook::Gone);
        // A folder gone from the boot volume is never kept as if its volume were absent.
        assert_eq!(
            look_and_classify(&p, &root, Some(&anchor)).1,
            Reach::Missing
        );
        assert_eq!(look_and_classify(&p, &root, None).1, Reach::Missing);
    }

    #[test]
    fn a_file_root_reads_missing() {
        let dir = scratch("file");
        let file = dir.path().join("plain.txt");
        std::fs::write(&file, b"").unwrap();
        let p = SystemProbe;
        assert_eq!(p.look(file.to_str().unwrap()), RootLook::NotFolder);
        assert_eq!(
            look_and_classify(&p, file.to_str().unwrap(), None).1,
            Reach::Missing
        );
    }

    #[test]
    fn the_first_entry_decides_emptiness() {
        let dir = scratch("empty");
        let p = SystemProbe;
        let root = dir.path().join("mount");
        std::fs::create_dir_all(&root).unwrap();
        assert!(p.is_empty_folder(root.to_str().unwrap()));
        std::fs::write(root.join("a.txt"), b"").unwrap();
        assert!(!p.is_empty_folder(root.to_str().unwrap()));
        assert!(p.is_empty_folder(dir.path().join("gone").to_str().unwrap()));
    }

    #[cfg(unix)]
    #[test]
    fn the_root_folder_is_a_volume_top() {
        assert!(SystemProbe.is_volume_top("/"));
        assert_eq!(SystemProbe.anchor_of("/").as_deref(), Some("/"));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_listed_reads_empty() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("unlistable");
        let root = dir.path().join("locked");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), b"").unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o300)).unwrap();
        let listed = std::fs::read_dir(&root).is_ok();
        let empty = SystemProbe.is_empty_folder(root.to_str().unwrap());
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        if listed {
            // Running as root: the listing succeeds whatever the mode says.
            eprintln!("the folder could still be listed (root?); the error case is not checked");
            return;
        }
        assert!(empty, "an error says nothing about the contents");
    }

    #[cfg(windows)]
    #[test]
    fn an_unused_drive_letter_is_not_a_volume_top() {
        let Some(letter) = (b'D'..=b'Z').rev().map(char::from).find(|l| {
            std::fs::metadata(format!("{l}:\\"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        }) else {
            eprintln!("every drive letter is in use; nothing to check");
            return;
        };
        let anchor = format!("{letter}:\\");
        let p = SystemProbe;
        assert!(!p.is_volume_top(&anchor));
        let root = format!("{letter}:\\Docs");
        assert_eq!(p.look(&root), RootLook::Gone);
        assert_eq!(look_and_classify(&p, &root, Some(&anchor)).1, Reach::Absent);
    }

    #[cfg(windows)]
    #[test]
    fn a_unc_root_anchors_at_its_share() {
        assert_eq!(
            super::prefix_root(r"\\server\share\Docs\x").as_deref(),
            Some(r"\\server\share\")
        );
        assert!(super::is_unc(r"\\server\share\Docs"));
        assert!(!super::is_unc(r"C:\Docs"));
        assert_eq!(super::prefix_root(r"E:\Docs").as_deref(), Some(r"E:\"));
    }
}
