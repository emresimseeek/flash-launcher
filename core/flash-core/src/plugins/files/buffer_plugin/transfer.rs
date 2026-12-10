//! Moving and copying the buffered items into a folder, never overwriting what is already there.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::super::buffer_state::{
    clean_path, is_dataless, is_protected_system_path, normalized_filename_key, normalized_key,
};
use super::file_name_of;
use crate::plugins::no_clobber::{copy_no_clobber, rename_no_clobber};

const MAX_COPY_DEPTH: usize = 32;

/// Validates and moves all `items` into `dest_dir` with conflict preflight and cross-device fallback.
pub(super) fn move_items_to_dir(
    items: &[PathBuf],
    dest_dir: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    flash_index::qos::with_materialization_off(|| move_items_to_dir_inner(items, dest_dir))
}

fn move_items_to_dir_inner(
    items: &[PathBuf],
    dest_dir: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let plan = plan_folder_transfer(items, dest_dir, true)?;
    let mut completed: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(plan.len());
    for (src, dst) in plan {
        if let Err(err) = rename_no_clobber(&src, &dst) {
            let failure = if err.kind() == io::ErrorKind::CrossesDevices {
                move_across_devices(&src, &dst)
                    .err()
                    .map(CrossMoveError::into_message)
            } else {
                Some(format!("could not move item: {err}"))
            };
            if let Some(failure) = failure {
                return Err(with_rollback_note(failure, &rollback_moves(&completed)));
            }
        }
        completed.push((src, dst));
    }
    Ok(completed)
}

/// What a copy did besides copying: the entries it left out, and each copied file's length and
/// modified time as they were right before its copy, by source path.
#[derive(Default)]
pub(super) struct CopyLog {
    pub(super) skipped: usize,
    copied: HashMap<PathBuf, (u64, Option<SystemTime>)>,
}

/// Why a move to another drive stopped.
pub(super) enum CrossMoveError {
    /// The source is where it was, and no whole copy is left at the destination.
    NotMoved(String),
    /// The copy at the destination is whole, but some of the source could not be removed.
    SourceLeft(String),
}

impl CrossMoveError {
    fn into_message(self) -> String {
        match self {
            Self::NotMoved(message) | Self::SourceLeft(message) => message,
        }
    }
}

/// Copies `src` to `dst` on another volume, then removes `src`. A folder copy leaves out links
/// and cloud-only files, so a folder holding any stays where it is and its partial copy goes.
pub(super) fn move_across_devices(src: &Path, dst: &Path) -> Result<(), CrossMoveError> {
    let mut log = CopyLog::default();
    copy_entry_safe(src, dst, 0, &mut log)
        .map_err(|err| CrossMoveError::NotMoved(format!("cross-device copy failed: {err}")))?;
    if log.skipped > 0 {
        let refusal = format!(
            "'{}' holds links or cloud-only files that cannot move to another drive",
            file_name_of(src)
        );
        return Err(CrossMoveError::NotMoved(take_back_copy(refusal, dst)));
    }
    let src_is_dir = fs::symlink_metadata(src).is_ok_and(|m| m.is_dir());
    let removed = if src_is_dir {
        remove_moved_tree(src, dst, &log, 0)
    } else {
        check_unchanged(src, dst, &log).and_then(|()| fs::remove_file(src))
    };
    match removed {
        Ok(()) => Ok(()),
        // A folder removal that stopped halfway already deleted part of the original, so the full
        // copy is the only whole one left and stays.
        Err(err) if src_is_dir => Err(CrossMoveError::SourceLeft(format!(
            "copied '{}' but could not remove the original: {err}",
            file_name_of(src)
        ))),
        Err(err) => Err(CrossMoveError::NotMoved(take_back_copy(
            format!("could not finish move: {err}"),
            dst,
        ))),
    }
}

/// Removes the copy at `dst` this call made, and says so in `failure` when part of it stays.
fn take_back_copy(failure: String, dst: &Path) -> String {
    match remove_path_best_effort(dst) {
        Ok(()) => failure,
        Err(err) => format!(
            "{failure}; a partial copy is left at '{}': {err}",
            dst.display()
        ),
    }
}

/// Removes the source folder of a finished copy entry by entry, deleting only files that are
/// still as they were copied. A file added or saved during the copy is kept, and `remove_dir`
/// refuses a folder that still holds anything, so neither is lost.
pub(super) fn remove_moved_tree(
    src: &Path,
    dst: &Path,
    log: &CopyLog,
    depth: usize,
) -> io::Result<()> {
    if depth > MAX_COPY_DEPTH {
        return Err(io::Error::other("directory nesting exceeds limit"));
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let child_src = entry.path();
        let child_dst = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&child_src)?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            remove_moved_tree(&child_src, &child_dst, log, depth + 1)?;
        } else {
            check_unchanged(&child_src, &child_dst, log)?;
            fs::remove_file(&child_src)?;
        }
    }
    remove_empty_dir(src)
}

/// Refuses a source file the copy never saw, or one whose length or modified time moved since
/// right before its copy, or whose copy differs in length. Comparing the file with itself, not
/// with this PC's clock, keeps files dated ahead (camera cards, zips, a server clock) movable.
fn check_unchanged(src: &Path, dst: &Path, log: &CopyLog) -> io::Result<()> {
    let Some(&(len, modified)) = log.copied.get(src) else {
        return Err(io::Error::other(format!(
            "'{}' appeared during the move",
            file_name_of(src)
        )));
    };
    let now = fs::symlink_metadata(src)?;
    let copy_len = fs::symlink_metadata(dst)?.len();
    if now.len() != len || now.modified().ok() != modified || copy_len != len {
        return Err(io::Error::other(format!(
            "'{}' changed during the move",
            file_name_of(src)
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn remove_empty_dir(dir: &Path) -> io::Result<()> {
    fs::remove_dir(dir)
}

/// Explorer marks a folder with a custom icon read-only, and Windows refuses to remove such a
/// folder even when it is empty, so the mark comes off first.
#[cfg(windows)]
fn remove_empty_dir(dir: &Path) -> io::Result<()> {
    match fs::remove_dir(dir) {
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            let mut permissions = fs::metadata(dir)?.permissions();
            if !permissions.readonly() {
                return Err(err);
            }
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "on Windows this only clears the folder's read-only attribute"
            )]
            permissions.set_readonly(false);
            fs::set_permissions(dir, permissions)?;
            fs::remove_dir(dir)
        }
        other => other,
    }
}

/// Validates and copies all `items` into `dest_dir` without overwriting existing entries.
pub(super) fn copy_items_to_dir(items: &[PathBuf], dest_dir: &Path) -> Result<usize, String> {
    flash_index::qos::with_materialization_off(|| copy_items_to_dir_inner(items, dest_dir))
}

fn copy_items_to_dir_inner(items: &[PathBuf], dest_dir: &Path) -> Result<usize, String> {
    let plan = plan_folder_transfer(items, dest_dir, false)?;
    let mut copied = 0_usize;
    for (src, dst) in plan {
        copy_entry_safe(&src, &dst, 0, &mut CopyLog::default())
            .map_err(|err| format!("copy failed: {err}"))?;
        copied += 1;
    }
    Ok(copied)
}

fn plan_folder_transfer(
    items: &[PathBuf],
    dest_dir: &Path,
    is_move: bool,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if items.is_empty() {
        return Err("File Buffer is empty".to_owned());
    }
    let clean_dest = clean_path(dest_dir);
    if is_protected_system_path(&clean_dest) {
        return Err("destination is a protected system folder".to_owned());
    }
    let dest_meta =
        fs::symlink_metadata(&clean_dest).map_err(|_| "destination folder not found".to_owned())?;
    if !dest_meta.is_dir() || dest_meta.file_type().is_symlink() {
        return Err("destination is not a folder".to_owned());
    }

    let mut plan = Vec::with_capacity(items.len());
    let mut seen_names = HashSet::new();
    for src in items {
        if is_protected_system_path(src) {
            return Err("buffer contains a protected system path".to_owned());
        }
        let meta = fs::symlink_metadata(src)
            .map_err(|_| format!("missing file '{}'", file_name_of(src)))?;
        if is_dataless(&meta) {
            return Err(format!(
                "cloud-only file '{}' is not downloaded",
                file_name_of(src)
            ));
        }
        if meta.is_dir() && path_is_ancestor_or_eq(src, &clean_dest) {
            return Err(format!(
                "cannot {} '{}' into itself",
                if is_move { "move" } else { "copy" },
                file_name_of(src)
            ));
        }
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| "invalid file name".to_owned())?;
        if !seen_names.insert(normalized_filename_key(name)) {
            return Err(format!("duplicate target name '{name}'"));
        }
        let dst = clean_dest.join(name);
        if normalized_key(src) == normalized_key(&dst) {
            return Err(format!("'{name}' is already in destination folder"));
        }
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(format!("'{name}' already exists in destination folder"));
        }
        plan.push((src.clone(), dst));
    }
    Ok(plan)
}

/// Copies `src` to `dst` without overwriting anything. Links and cloud-only files inside a folder
/// are left out and counted in `log`.
pub(super) fn copy_entry_safe(
    src: &Path,
    dst: &Path,
    depth: usize,
    log: &mut CopyLog,
) -> Result<(), String> {
    if depth > MAX_COPY_DEPTH {
        return Err("directory nesting exceeds limit".to_owned());
    }
    let meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err("symlinks are not copied".to_owned());
    }
    if is_dataless(&meta) {
        return Err("cloud-only file is not downloaded".to_owned());
    }
    if meta.is_file() {
        log.copied
            .insert(src.to_path_buf(), (meta.len(), meta.modified().ok()));
        copy_no_clobber(src, dst).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir(dst).map_err(|e| e.to_string())?;
        let filled = copy_dir_children(src, dst, depth, log);
        // The folder at `dst` is the one this call just created, so a copy that stopped partway
        // takes it back instead of leaving half a tree behind.
        if depth == 0
            && let Err(err) = filled
        {
            return Err(take_back_copy(err, dst));
        }
        return filled;
    }
    Err("unsupported file type".to_owned())
}

fn copy_dir_children(
    src: &Path,
    dst: &Path,
    depth: usize,
    log: &mut CopyLog,
) -> Result<(), String> {
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let child_src = entry.path();
        let child_dst = dst.join(entry.file_name());
        let child_meta = fs::symlink_metadata(&child_src).map_err(|e| e.to_string())?;
        if child_meta.file_type().is_symlink() || is_dataless(&child_meta) {
            log.skipped += 1;
            continue;
        }
        copy_entry_safe(&child_src, &child_dst, depth + 1, log)?;
    }
    Ok(())
}

/// The items a rollback could not put back.
#[derive(Default)]
pub(super) struct Rollback {
    /// Still in the destination folder only.
    pub(super) stuck: Vec<String>,
    /// Back in place, with part of them still in the destination folder.
    pub(super) split: Vec<String>,
}

/// Puts the already moved items back, newest first. An item that went to another drive comes
/// back the same way.
pub(super) fn rollback_moves(completed: &[(PathBuf, PathBuf)]) -> Rollback {
    let mut rollback = Rollback::default();
    for (src, dst) in completed.iter().rev() {
        match rename_no_clobber(dst, src) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
                match move_across_devices(dst, src) {
                    Ok(()) => {}
                    Err(CrossMoveError::SourceLeft(_)) => rollback.split.push(file_name_of(src)),
                    Err(CrossMoveError::NotMoved(_)) => rollback.stuck.push(file_name_of(src)),
                }
            }
            Err(_) => rollback.stuck.push(file_name_of(src)),
        }
    }
    rollback
}

fn with_rollback_note(failure: String, rollback: &Rollback) -> String {
    let mut message = failure;
    if !rollback.stuck.is_empty() {
        message = format!(
            "{message}; these stay in the destination folder: {}",
            rollback.stuck.join(", ")
        );
    }
    if !rollback.split.is_empty() {
        message = format!(
            "{message}; these are back in place, but part of them is still in the destination \
             folder: {}",
            rollback.split.join(", ")
        );
    }
    message
}

fn remove_path_best_effort(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn path_is_ancestor_or_eq(ancestor: &Path, candidate: &Path) -> bool {
    let anc_key = normalized_key(ancestor);
    let mut cur = Some(candidate);
    while let Some(p) = cur {
        if normalized_key(p) == anc_key {
            return true;
        }
        cur = p.parent();
    }
    false
}
