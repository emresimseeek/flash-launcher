//! `cargo xtask sweep`: deletes the build output of the workspace crates that the last green
//! `just check` neither used nor wrote, so old copies stop piling up in `core/target`. Cargo never
//! removes a unit folder (`<profile>/build/<package>/<hash>`) whose flags, features or toolchain
//! changed, the incremental cache of such a unit, or an older copy of the static library.
//!
//! "Used" comes from cargo: right after a green gate, every cargo build the gate runs is asked
//! again with JSON messages (nothing compiles, so every unit reports itself fresh), and the unit
//! folders those messages name are kept. A unit's modification time alone cannot tell: cargo
//! leaves a fresh unit untouched, so a gate that rebuilt nothing would look as if it used nothing.
//! Anything written since the gate started is kept as well, and other packages' folders (the
//! registry crates) are never looked at.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What the last green check used, written by `--after-check` so a later `just sweep` can apply
/// the same rule: the gate's start, then one line per kept unit folder and kept top-level file.
pub const RECORD: &str = "flash-sweep-live.txt";

/// The static library's names in a profile folder (macOS and Linux, then Windows), the one
/// top-level artifact big enough to be worth sweeping (50 to 140 MB per copy).
const STATICLIBS: &[&str] = &["libflash_ffi.a", "flash_ffi.lib"];

/// The file cargo keeps in every profile folder it builds into; a folder without it is not a
/// cargo profile folder, whatever its name.
const PROFILE_MARKER: &str = ".cargo-lock";

/// The reason of the line `_sweep-units` prints after its last build. A list cut short (a build
/// that failed or was stopped, a broken pipe) would leave out units the gate uses, and the sweep
/// would delete them, so a list without it as its last line is refused.
const FINISHED_REASON: &str = "flash-sweep-complete";

/// The unit folders and top-level files the gate's builds use.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub units: BTreeSet<PathBuf>,
    pub files: BTreeSet<PathBuf>,
}

/// The gate's start and what it used.
#[derive(Debug, PartialEq, Eq)]
pub struct Record {
    pub since: SystemTime,
    pub live: Live,
}

/// What a sweep removed; `bytes` adds up the removed files' sizes, so a file with more than one
/// link counts each time and the space freed can be smaller.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Removed {
    pub units: usize,
    pub incremental: usize,
    pub staticlibs: usize,
    pub bytes: u64,
}

/// Reads cargo's JSON messages (`--message-format=json`, one object per line) into the units and
/// files they name. A unit that was not fresh means the sweep's list of builds and the gate's
/// differ (or the tree changed), and a path outside `target` means the target folder is not the
/// one cargo used: both refuse, since a wrong live set would delete what the next build needs.
pub fn parse_messages(target: &Path, jsonl: &str) -> Result<Live, String> {
    let last = jsonl.lines().rev().find(|line| !line.trim().is_empty());
    let finished = last
        .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .is_some_and(|message| {
            message.get("reason").and_then(serde_json::Value::as_str) == Some(FINISHED_REASON)
        });
    if !finished {
        return Err(format!(
            "the list of the gate's builds did not finish (its last line is not the {FINISHED_REASON} line), so some units the gate uses may be missing from it"
        ));
    }
    let mut live = Live::default();
    for line in jsonl.lines().filter(|l| l.starts_with('{')) {
        let message: serde_json::Value =
            serde_json::from_str(line).map_err(|e| format!("a cargo message is not JSON: {e}"))?;
        let mut paths = Vec::new();
        match message.get("reason").and_then(serde_json::Value::as_str) {
            Some("compiler-artifact") => {
                if message.get("fresh").and_then(serde_json::Value::as_bool) == Some(false) {
                    let target_name = message
                        .pointer("/target/name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("?");
                    return Err(format!(
                        "{target_name} was rebuilt while the sweep listed the gate's builds: the gate built something else"
                    ));
                }
                paths.extend(strings(message.get("filenames")));
                paths.extend(strings(message.get("executable")));
            }
            Some("build-script-executed") => paths.extend(strings(message.get("out_dir"))),
            _ => {}
        }
        for path in paths {
            let relative = Path::new(path).strip_prefix(target).map_err(|_| {
                format!(
                    "{path} is outside {}, so the sweep would not see what cargo uses",
                    target.display()
                )
            })?;
            match unit_of(relative) {
                Some(unit) => live.units.insert(target.join(unit)),
                None => live.files.insert(target.join(relative)),
            };
        }
    }
    if live.units.is_empty() {
        return Err("cargo named no unit folder, so there is nothing to keep by".to_owned());
    }
    Ok(live)
}

fn strings(value: Option<&serde_json::Value>) -> Vec<&str> {
    match value {
        Some(serde_json::Value::String(s)) => vec![s.as_str()],
        Some(serde_json::Value::Array(items)) => {
            items.iter().filter_map(serde_json::Value::as_str).collect()
        }
        _ => Vec::new(),
    }
}

/// `<profile>/build/<package>/<hash>` (or `<triple>/<profile>/...`) for a path inside a unit
/// folder; `None` for a file the build put at the top of a profile folder.
fn unit_of(relative: &Path) -> Option<PathBuf> {
    let parts: Vec<_> = relative.components().collect();
    (1..=2)
        .find(|&at| parts.len() > at + 2 && parts[at].as_os_str() == "build")
        .map(|at| parts[..at + 3].iter().collect())
}

pub fn render_record(record: &Record) -> String {
    let secs = record
        .since
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut lines = vec![format!("since {secs}")];
    lines.extend(
        record
            .live
            .units
            .iter()
            .map(|unit| format!("unit {}", unit.display())),
    );
    lines.extend(
        record
            .live
            .files
            .iter()
            .map(|file| format!("file {}", file.display())),
    );
    lines.push(String::new());
    lines.join("\n")
}

pub fn parse_record(text: &str) -> Result<Record, String> {
    let mut lines = text.lines();
    let since = lines
        .next()
        .and_then(|l| l.strip_prefix("since "))
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or("the sweep record does not start with its time")?;
    let mut live = Live::default();
    for line in lines {
        if let Some(path) = line.strip_prefix("unit ") {
            live.units.insert(PathBuf::from(path));
        } else if let Some(path) = line.strip_prefix("file ") {
            live.files.insert(PathBuf::from(path));
        } else {
            return Err(format!("the sweep record has an unknown line: {line}"));
        }
    }
    Ok(Record {
        since: SystemTime::UNIX_EPOCH + Duration::from_secs(since),
        live,
    })
}

/// Removes, in every cargo profile folder under `target`: each unit folder of a workspace package
/// that is neither live nor written since `since`; each incremental folder that is not written
/// since then and whose files no live unit shares (on Unix, where the shared file is the same
/// inode; elsewhere incremental folders are left alone, as nothing tells a live one apart); and each
/// top-level copy of the static library that is neither live nor new.
pub fn sweep(target: &Path, packages: &[String], record: &Record) -> Result<Removed, String> {
    let mut removed = Removed::default();
    for profile in profile_dirs(target)? {
        let mut keep = record.live.units.clone();
        keep.extend(copy_owners(&profile, packages, &record.live.files)?);
        for package in packages {
            sweep_units(
                &profile.join("build").join(package),
                &keep,
                record.since,
                &mut removed,
            )?;
        }
        if let Some(shared) = live_inodes(&profile, packages, &keep)? {
            sweep_incremental(&profile.join("incremental"), &shared, record, &mut removed)?;
        }
        sweep_staticlibs(&profile, record, &mut removed)?;
    }
    Ok(removed)
}

/// The unit folders behind the live files at the top of `profile`. For a unit a command builds
/// directly (a binary, the static library) cargo's messages name only the copy it puts there, and
/// the copy keeps the name, size and modification time of the file in the unit's `out/`.
fn copy_owners(
    profile: &Path,
    packages: &[String],
    files: &BTreeSet<PathBuf>,
) -> Result<BTreeSet<PathBuf>, String> {
    let copies: Vec<(&std::ffi::OsStr, std::fs::Metadata)> = files
        .iter()
        .filter(|file| file.parent() == Some(profile))
        .filter_map(|file| {
            let meta = file
                .symlink_metadata()
                .ok()
                .filter(std::fs::Metadata::is_file)?;
            Some((file.file_name()?, meta))
        })
        .collect();
    let mut owners = BTreeSet::new();
    if copies.is_empty() {
        return Ok(owners);
    }
    for package in packages {
        for unit in real_dirs(&profile.join("build").join(package))? {
            if copies
                .iter()
                .any(|(name, copy)| is_copy_of(&unit.join("out").join(name), copy))
            {
                owners.insert(unit);
            }
        }
    }
    Ok(owners)
}

fn is_copy_of(original: &Path, copy: &std::fs::Metadata) -> bool {
    original.symlink_metadata().is_ok_and(|meta| {
        meta.is_file() && meta.len() == copy.len() && meta.modified().ok() == copy.modified().ok()
    })
}

fn sweep_units(
    package: &Path,
    keep: &BTreeSet<PathBuf>,
    since: SystemTime,
    removed: &mut Removed,
) -> Result<(), String> {
    for unit in real_dirs(package)? {
        if keep.contains(&unit) {
            continue;
        }
        if let Some(bytes) = remove_if_old(&unit, since)? {
            removed.units += 1;
            removed.bytes += bytes;
        }
    }
    Ok(())
}

fn sweep_incremental(
    incremental: &Path,
    shared: &BTreeSet<Inode>,
    record: &Record,
    removed: &mut Removed,
) -> Result<(), String> {
    for entry in real_dirs(incremental)? {
        if may_be_in_use(&entry, shared)? {
            continue;
        }
        if let Some(bytes) = remove_if_old(&entry, record.since)? {
            removed.incremental += 1;
            removed.bytes += bytes;
        }
    }
    Ok(())
}

fn sweep_staticlibs(profile: &Path, record: &Record, removed: &mut Removed) -> Result<(), String> {
    for name in STATICLIBS {
        let file = profile.join(name);
        if record.live.files.contains(&file) {
            continue;
        }
        let Ok(meta) = file.symlink_metadata() else {
            continue;
        };
        if meta.is_file() && modified(&file, &meta)? < record.since {
            std::fs::remove_file(&file).map_err(|e| io_message(&file, &e))?;
            removed.staticlibs += 1;
            removed.bytes += meta.len();
        }
    }
    Ok(())
}

/// `target/<profile>` and `target/<triple>/<profile>` folders that cargo builds into.
fn profile_dirs(target: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for top in real_dirs(target)? {
        if is_profile(&top) {
            found.push(top);
            continue;
        }
        for inner in real_dirs(&top)? {
            if is_profile(&inner) {
                found.push(inner);
            }
        }
    }
    Ok(found)
}

fn is_profile(dir: &Path) -> bool {
    dir.join(PROFILE_MARKER)
        .symlink_metadata()
        .is_ok_and(|m| m.is_file())
        && dir
            .join("build")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
}

/// The folders directly inside `dir`, symbolic links left out; none when `dir` does not exist or
/// is itself a link, since a linked package or incremental folder lives outside the target and
/// reading through it would sweep what it points to.
fn real_dirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    match dir.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Ok(Vec::new()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_message(dir, &e)),
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_message(dir, &e)),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_message(dir, &e))?;
        let kind = entry
            .file_type()
            .map_err(|e| io_message(&entry.path(), &e))?;
        if kind.is_dir() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Deletes `dir` when it holds files and none was written at or after `since`, and returns their
/// size; `None` when it was kept. A folder without files frees nothing, and cargo makes an empty
/// unit folder for each library crate on every run, so deleting it would only be undone.
fn remove_if_old(dir: &Path, since: SystemTime) -> Result<Option<u64>, String> {
    let (Some(newest), bytes) = survey(dir)? else {
        return Ok(None);
    };
    if newest >= since {
        return Ok(None);
    }
    // remove_dir_all removes a symbolic link inside the tree, never what it points to.
    std::fs::remove_dir_all(dir).map_err(|e| io_message(dir, &e))?;
    Ok(Some(bytes))
}

/// The newest modification time of the files in `dir` (`None` without files) and their size.
/// Folder and link times are left out: a build that uses a unit writes its files, a folder's time
/// only says an entry was added or removed, and a link is never followed.
fn survey(dir: &Path) -> Result<(Option<SystemTime>, u64), String> {
    let mut newest: Option<SystemTime> = None;
    let mut bytes = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(next) = todo.pop() {
        for entry in std::fs::read_dir(&next).map_err(|e| io_message(&next, &e))? {
            let entry = entry.map_err(|e| io_message(&next, &e))?;
            let path = entry.path();
            let meta = path.symlink_metadata().map_err(|e| io_message(&path, &e))?;
            if meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                todo.push(path);
            } else {
                let time = modified(&path, &meta)?;
                newest = Some(newest.map_or(time, |seen| seen.max(time)));
                bytes += meta.len();
            }
        }
    }
    Ok((newest, bytes))
}

fn modified(path: &Path, meta: &std::fs::Metadata) -> Result<SystemTime, String> {
    meta.modified().map_err(|e| io_message(path, &e))
}

fn io_message(path: &Path, err: &std::io::Error) -> String {
    format!("{}: {err}", path.display())
}

/// A file's identity across its links.
type Inode = (u64, u64);

/// The inodes of the files in the kept units' `out/` folders of this profile. Rustc links each
/// compiled object and the metadata file from the unit's incremental session into `out/`, so an
/// incremental folder that holds one of them belongs to a kept unit. `None` where the platform
/// gives no stable file identity.
#[cfg(unix)]
fn live_inodes(
    profile: &Path,
    packages: &[String],
    keep: &BTreeSet<PathBuf>,
) -> Result<Option<BTreeSet<Inode>>, String> {
    let roots: Vec<PathBuf> = packages
        .iter()
        .map(|package| profile.join("build").join(package))
        .collect();
    let mut inodes = BTreeSet::new();
    for unit in keep
        .iter()
        .filter(|unit| roots.iter().any(|root| unit.starts_with(root)))
    {
        inodes.extend(
            file_inodes(&unit.join("out"))?
                .into_iter()
                .map(|(_, inode)| inode),
        );
    }
    Ok(Some(inodes))
}

/// The names and inodes of the regular files directly in `dir`; none when it does not exist.
#[cfg(unix)]
fn file_inodes(dir: &Path) -> Result<Vec<(std::ffi::OsString, Inode)>, String> {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_message(dir, &e))?;
        let path = entry.path();
        let meta = path.symlink_metadata().map_err(|e| io_message(&path, &e))?;
        if meta.is_file() {
            files.push((entry.file_name(), (meta.dev(), meta.ino())));
        }
    }
    Ok(files)
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "matches the unix signature")]
fn live_inodes(
    _profile: &Path,
    _packages: &[String],
    _keep: &BTreeSet<PathBuf>,
) -> Result<Option<BTreeSet<Inode>>, String> {
    Ok(None)
}

/// Whether the incremental folder `dir` may belong to a kept unit: a file of its sessions (one
/// level down) is one of `shared`, or no session holds a file rustc links into a unit's `out/` (an
/// object or the metadata file), so nothing could prove it unused. A check-mode test target's
/// session holds rustc's query caches alone, and its unit's metadata file is a separate empty one.
#[cfg(unix)]
fn may_be_in_use(dir: &Path, shared: &BTreeSet<Inode>) -> Result<bool, String> {
    let mut has_linkable = false;
    for session in real_dirs(dir)? {
        for (name, inode) in file_inodes(&session)? {
            if shared.contains(&inode) {
                return Ok(true);
            }
            has_linkable |= is_linked_into_units(&name);
        }
    }
    Ok(!has_linkable)
}

#[cfg(unix)]
fn is_linked_into_units(name: &std::ffi::OsStr) -> bool {
    name == "metadata.rmeta" || Path::new(name).extension().is_some_and(|ext| ext == "o")
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "matches the unix signature")]
fn may_be_in_use(_dir: &Path, _shared: &BTreeSet<Inode>) -> Result<bool, String> {
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs::OpenOptions;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use super::{
        Live, PROFILE_MARKER, Record, Removed, parse_messages, parse_record, render_record, sweep,
    };

    fn scratch(name: &str) -> PathBuf {
        flash_testkit::held("xtask-sweep", name)
    }

    /// The gate's start in these tests, fixed in the past: "old" files sit before it and files
    /// written now after it without any waiting, and two files of the same age get the very same
    /// time, as a top-level copy and its unit's file do.
    fn since() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    fn file(path: &Path, bytes: usize, age: Duration) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![b'x'; bytes]).unwrap();
        stamp(path, age);
    }

    /// Sets a file's modification time to `age` before the gate's start, or to now when `age` is
    /// zero. Opened for writing, which Windows needs to change the time.
    fn stamp(path: &Path, age: Duration) {
        let time = if age.is_zero() {
            SystemTime::now()
        } else {
            since() - age
        };
        OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    const OLD: Duration = Duration::from_hours(24);
    const NEW: Duration = Duration::ZERO;

    /// A unit folder with a fingerprint and an `out/` file, both `age` old.
    fn unit(dir: &Path, age: Duration) {
        file(&dir.join("fingerprint/lib-x"), 10, age);
        file(&dir.join("out/libx.rlib"), 100, age);
    }

    fn profile(dir: &Path) {
        file(&dir.join(PROFILE_MARKER), 0, OLD);
        std::fs::create_dir_all(dir.join("build")).unwrap();
    }

    fn record(live: Live) -> Record {
        Record {
            since: since(),
            live,
        }
    }

    fn packages() -> Vec<String> {
        vec!["flash-core".to_owned(), "flash-ffi".to_owned()]
    }

    #[test]
    fn old_unused_units_of_workspace_packages_go_and_the_rest_stay() {
        let target = scratch("units");
        let debug = target.join("debug");
        profile(&debug);
        let live = debug.join("build/flash-core/live");
        let stale = debug.join("build/flash-core/stale");
        let rebuilt = debug.join("build/flash-core/rebuilt");
        let registry = debug.join("build/frizbee/old");
        unit(&live, OLD);
        unit(&stale, OLD);
        unit(&rebuilt, OLD);
        // Rebuilt during the gate: only its fingerprint is new.
        stamp(&rebuilt.join("fingerprint/lib-x"), NEW);
        unit(&registry, OLD);

        let removed = sweep(
            &target,
            &packages(),
            &record(Live {
                units: [live.clone()].into(),
                files: BTreeSet::new(),
            }),
        )
        .unwrap();

        assert_eq!(
            removed,
            Removed {
                units: 1,
                incremental: 0,
                staticlibs: 0,
                bytes: 110
            }
        );
        assert!(live.exists() && rebuilt.exists() && registry.exists());
        assert!(!stale.exists());
    }

    #[test]
    fn a_unit_folder_without_files_stays_since_it_frees_nothing() {
        let target = scratch("empty");
        let debug = target.join("debug");
        profile(&debug);
        // Cargo makes such a folder for every library crate on each run.
        let empty = debug.join("build/flash-core/empty");
        std::fs::create_dir_all(empty.join("out")).unwrap();

        let removed = sweep(&target, &packages(), &record(Live::default())).unwrap();

        assert_eq!(removed, Removed::default());
        assert!(empty.exists());
    }

    #[test]
    fn cross_target_profiles_are_swept_and_folders_without_the_marker_are_not() {
        let target = scratch("profiles");
        let release = target.join("aarch64-apple-darwin/release");
        profile(&release);
        let stale = release.join("build/flash-ffi/stale");
        unit(&stale, OLD);
        // A folder shaped like a profile but not one cargo builds into (no lock file).
        let lookalike = target.join("test-tmp/build/flash-core/stale");
        unit(&lookalike, OLD);

        let removed = sweep(&target, &packages(), &record(Live::default())).unwrap();

        assert_eq!(removed.units, 1);
        assert!(!stale.exists());
        assert!(lookalike.exists());
    }

    #[test]
    fn a_unit_whose_file_cargo_copied_to_the_top_stays_while_its_old_variants_go() {
        let target = scratch("owners");
        let release = target.join("aarch64-apple-darwin/release");
        profile(&release);
        // Cargo names only the top-level copy of a unit a command builds directly (the static
        // library, a binary); the copy keeps the name, size and time of the unit's own file.
        let owner = release.join("build/flash-ffi/owner");
        file(&owner.join("out/libflash_ffi.a"), 1000, OLD);
        file(&release.join("libflash_ffi.a"), 1000, OLD);
        let older = release.join("build/flash-ffi/older");
        file(
            &older.join("out/libflash_ffi.a"),
            1000,
            OLD + Duration::from_hours(1),
        );
        let resized = release.join("build/flash-ffi/resized");
        file(&resized.join("out/libflash_ffi.a"), 999, OLD);

        let removed = sweep(
            &target,
            &packages(),
            &record(Live {
                units: BTreeSet::new(),
                files: [release.join("libflash_ffi.a")].into(),
            }),
        )
        .unwrap();

        assert_eq!(removed.units, 2);
        assert!(owner.exists());
        assert!(!older.exists() && !resized.exists());
        assert!(release.join("libflash_ffi.a").exists());
    }

    #[test]
    fn old_static_library_copies_go_unless_live_or_new() {
        let target = scratch("staticlib");
        let release = target.join("release");
        let cross = target.join("aarch64-apple-darwin/release");
        let debug = target.join("debug");
        for dir in [&release, &cross, &debug] {
            profile(dir);
        }
        file(&release.join("libflash_ffi.a"), 1000, OLD);
        file(&cross.join("libflash_ffi.a"), 1000, OLD);
        file(&debug.join("libflash_ffi.a"), 1000, NEW);
        file(&release.join("libflash_core.rlib"), 1000, OLD);

        let removed = sweep(
            &target,
            &packages(),
            &record(Live {
                units: BTreeSet::new(),
                files: [cross.join("libflash_ffi.a")].into(),
            }),
        )
        .unwrap();

        assert_eq!(removed.staticlibs, 1);
        assert_eq!(removed.bytes, 1000);
        assert!(!release.join("libflash_ffi.a").exists());
        assert!(cross.join("libflash_ffi.a").exists());
        assert!(debug.join("libflash_ffi.a").exists());
        assert!(release.join("libflash_core.rlib").exists());
    }

    #[cfg(unix)]
    #[test]
    fn incremental_folders_of_live_units_stay_and_unused_old_ones_go() {
        let target = scratch("incremental");
        let debug = target.join("debug");
        profile(&debug);
        let live = debug.join("build/flash-core/live");
        unit(&live, OLD);
        let used = debug.join("incremental/flash_core-used");
        let session = used.join("s-1-abc");
        file(&session.join("cgu.o"), 50, OLD);
        // Rustc links the session's object into the unit's out folder.
        std::fs::hard_link(
            session.join("cgu.o"),
            live.join("out/flash_core.cgu.rcgu.o"),
        )
        .unwrap();
        let unused = debug.join("incremental/flash_core-unused");
        file(&unused.join("s-2-def/cgu.o"), 70, OLD);
        let fresh = debug.join("incremental/flash_core-fresh");
        file(&fresh.join("s-3-ghi/cgu.o"), 30, NEW);

        let removed = sweep(
            &target,
            &packages(),
            &record(Live {
                units: [live.clone()].into(),
                files: BTreeSet::new(),
            }),
        )
        .unwrap();

        assert_eq!(removed.incremental, 1);
        assert_eq!(removed.bytes, 70);
        assert!(used.exists() && fresh.exists());
        assert!(!unused.exists());
    }

    #[cfg(not(unix))]
    #[test]
    fn incremental_folders_stay_where_no_inode_tells_a_live_one_apart() {
        let target = scratch("incremental");
        let debug = target.join("debug");
        profile(&debug);
        let unused = debug.join("incremental/flash_core-unused");
        file(&unused.join("s-2-def/cgu.o"), 70, OLD);

        let removed = sweep(&target, &packages(), &record(Live::default())).unwrap();

        assert_eq!(removed.incremental, 0);
        assert!(unused.exists());
    }

    #[test]
    fn an_incremental_folder_with_no_object_or_metadata_file_stays() {
        let target = scratch("incremental-check");
        let debug = target.join("debug");
        profile(&debug);
        // What `cargo clippy --all-targets` leaves for a test target: the unit's metadata file is
        // empty and has one link, and its incremental session holds only rustc's query caches,
        // so no file ties the session to the unit.
        let live = debug.join("build/flash-core/check-tests");
        file(&live.join("out/libflash_core-c.rmeta"), 0, OLD);
        file(&live.join("out/flash_core-c.d"), 40, OLD);
        let session = debug.join("incremental/flash_core-check/s-4-jkl");
        for name in ["dep-graph.bin", "query-cache.bin", "work-products.bin"] {
            file(&session.join(name), 30, OLD);
        }

        let removed = sweep(
            &target,
            &packages(),
            &record(Live {
                units: [live].into(),
                files: BTreeSet::new(),
            }),
        )
        .unwrap();

        assert_eq!(removed.incremental, 0);
        assert!(session.join("dep-graph.bin").exists());
    }

    /// A folder link: Unix needs no rights for one, Windows needs Developer Mode, which the
    /// Windows machine already has for the app's development registration.
    fn link_dir(original: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(original, link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(original, link).unwrap();
    }

    #[test]
    fn a_link_in_a_unit_is_removed_and_what_it_points_to_kept() {
        let target = scratch("symlink");
        let debug = target.join("debug");
        profile(&debug);
        // Old folders outside the target, shaped like a unit and an incremental folder: a sweep
        // that followed a link would take them for its own.
        let outside = scratch("symlink-outside");
        file(&outside.join("keep.txt"), 5, OLD);
        unit(&outside.join("old-unit"), OLD);
        let outside_incremental = scratch("symlink-outside-incremental");
        file(
            &outside_incremental.join("flash_core-old/s-1-abc/cgu.o"),
            50,
            OLD,
        );
        let stale = debug.join("build/flash-core/stale");
        unit(&stale, OLD);
        link_dir(&outside, &stale.join("out/link"));
        // A linked package folder or incremental folder is not walked at all.
        link_dir(&outside, &debug.join("build/flash-ffi"));
        link_dir(&outside_incremental, &debug.join("incremental"));

        let removed = sweep(&target, &packages(), &record(Live::default())).unwrap();

        assert_eq!(removed.units, 1);
        assert_eq!(removed.incremental, 0);
        assert!(!stale.exists());
        assert!(outside.join("keep.txt").exists());
        assert!(outside.join("old-unit/out/libx.rlib").exists());
        assert!(
            outside_incremental
                .join("flash_core-old/s-1-abc/cgu.o")
                .exists()
        );
        assert!(debug.join("build/flash-ffi").symlink_metadata().is_ok());
    }

    fn artifact(target: &Path, files: &[&Path], fresh: bool) -> String {
        let names: Vec<String> = files
            .iter()
            .map(|f| target.join(f).display().to_string())
            .collect();
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "flash_core" },
            "filenames": names,
            "executable": null,
            "fresh": fresh,
        })
        .to_string()
    }

    #[test]
    fn cargo_messages_name_the_live_units_and_files() {
        let target = PathBuf::from("/t");
        let jsonl = [
            artifact(
                &target,
                &[
                    Path::new("debug/libflash_core.rlib"),
                    Path::new("debug/build/flash-core/aa11/out/libflash_core-aa11.rmeta"),
                ],
                true,
            ),
            artifact(
                &target,
                &[Path::new(
                    "aarch64-apple-darwin/release/build/flash-ffi/bb22/out/libflash_ffi.a",
                )],
                true,
            ),
            serde_json::json!({
                "reason": "build-script-executed",
                "out_dir": target.join("debug/build/rusqlite-sys/cc33/out").display().to_string(),
            })
            .to_string(),
            "{\"reason\":\"build-finished\",\"success\":true}".to_owned(),
            "   Compiling noise that is not JSON".to_owned(),
            FINISHED.to_owned(),
        ]
        .join("\n");

        let live = parse_messages(&target, &jsonl).unwrap();

        assert_eq!(
            live.units,
            [
                target.join("debug/build/flash-core/aa11"),
                target.join("aarch64-apple-darwin/release/build/flash-ffi/bb22"),
                target.join("debug/build/rusqlite-sys/cc33"),
            ]
            .into()
        );
        assert_eq!(live.files, [target.join("debug/libflash_core.rlib")].into());
    }

    #[test]
    fn a_rebuilt_unit_or_a_path_outside_the_target_refuses_the_sweep() {
        let target = PathBuf::from("/t");
        let rebuilt = artifact(
            &target,
            &[Path::new("debug/build/flash-core/aa11/out/x.rmeta")],
            false,
        );
        let err = parse_messages(&target, &format!("{rebuilt}\n{FINISHED}")).unwrap_err();
        assert!(err.contains("flash_core was rebuilt"), "{err}");

        let elsewhere = artifact(
            Path::new("/other"),
            &[Path::new("debug/build/flash-core/aa11/out/x.rmeta")],
            true,
        );
        let err = parse_messages(&target, &format!("{elsewhere}\n{FINISHED}")).unwrap_err();
        assert!(err.contains("is outside /t"), "{err}");

        let err = parse_messages(
            &target,
            &format!("{{\"reason\":\"build-finished\"}}\n{FINISHED}"),
        )
        .unwrap_err();
        assert!(err.contains("no unit folder"), "{err}");
    }

    /// The line `_sweep-units` prints after its last build.
    const FINISHED: &str = "{\"reason\":\"flash-sweep-complete\"}";

    #[test]
    fn a_stream_cut_before_its_closing_line_refuses_the_sweep() {
        let target = PathBuf::from("/t");
        let first = artifact(
            &target,
            &[Path::new("debug/build/flash-core/aa11/out/x.rmeta")],
            true,
        );
        let second = artifact(
            &target,
            &[Path::new("debug/build/flash-ffi/bb22/out/y.rmeta")],
            true,
        );
        let whole = format!("{first}\n{second}\n{FINISHED}\n");
        assert_eq!(parse_messages(&target, &whole).unwrap().units.len(), 2);

        // Cut after a whole message, inside one, and with the closing line not last.
        for cut in [
            format!("{first}\n"),
            format!("{first}\n{}", &second[..second.len() / 2]),
            format!("{first}\n{FINISHED}\n{second}\n"),
        ] {
            let err = parse_messages(&target, &cut).unwrap_err();
            assert!(err.contains("did not finish"), "{err}");
        }
    }

    #[test]
    fn the_record_round_trips_to_the_second() {
        let record = Record {
            since: SystemTime::UNIX_EPOCH + Duration::from_secs(1_795_983_639),
            live: Live {
                units: [PathBuf::from("/t/debug/build/flash-core/aa11")].into(),
                files: [PathBuf::from("/t/debug/libflash_ffi.a")].into(),
            },
        };
        let text = render_record(&record);
        assert_eq!(
            text,
            "since 1795983639\nunit /t/debug/build/flash-core/aa11\nfile /t/debug/libflash_ffi.a\n"
        );
        assert_eq!(parse_record(&text).unwrap(), record);
        assert!(parse_record("unit /x\n").is_err());
        assert!(parse_record("since 1\nother /x\n").is_err());
    }
}
