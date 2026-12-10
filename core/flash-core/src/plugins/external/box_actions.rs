//! Resolves plugin row actions and `run` follow-ups into core [`Action`]s, enforcing the
//! sandboxed plugin file policy and image magic-byte sniffing.

use std::path::{Path, PathBuf};

use flash_http::{WEB_CHECK_FLAG_NOT_SECURE, WebTargetKind, check_web_url};
use flash_plugin_capabilities::path::{resolve_no_links, validate_rel_path};
use flash_plugin_capabilities::sniff::{ImageCheckError, check_image_file};
use flash_plugin_protocol::row::{Action as PluginAction, FollowUp, OpenUrlTarget};

use super::service::{data_folder_name, data_root};
use crate::action::Action;
use crate::error::Error;

/// Resolves a relative path inside `<data_dir>/plugins/data/<id_>/` with no symlinks or reparse
/// points.
fn resolve_box_file(data_dir: &Path, plugin_id: &str, rel: &str) -> Result<PathBuf, Error> {
    let valid = validate_rel_path(rel).map_err(|_| Error::PluginRefused {
        reason: "box file path must be relative to the plugin folder".to_owned(),
    })?;
    let root = data_root(data_dir).join(data_folder_name(plugin_id));
    let resolved = resolve_no_links(&root, &valid).map_err(|_| Error::PluginRefused {
        reason: "box file path escapes the plugin folder or traverses a link".to_owned(),
    })?;
    Ok(resolved)
}

fn check_image(path: &Path, require_ext: bool) -> Result<&'static str, Error> {
    match check_image_file(path, require_ext) {
        Ok(kind) => Ok(kind.as_str()),
        Err(ImageCheckError::NotFound) => Err(Error::NotFound { what: "file" }),
        Err(ImageCheckError::Invalid) => Err(Error::PluginRefused {
            reason: "file is not a supported image".to_owned(),
        }),
    }
}

fn check_local_regular_file(path: &str) -> Result<(), Error> {
    let meta = std::fs::metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            Error::NotFound { what: "file" }
        } else {
            Error::InvalidArgument { what: "path" }
        }
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidArgument { what: "path" });
    }
    Ok(())
}

fn format_copy_image(kind: &str, path: &Path) -> Result<Action, Error> {
    let s = path
        .to_str()
        .ok_or(Error::InvalidArgument { what: "path" })?;
    Ok(Action::CopyImage(format!("{kind}\n{s}")))
}

fn path_string(path: &Path) -> Result<String, Error> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or(Error::InvalidArgument { what: "path" })
}

fn resolve_open_url(
    url: &str,
    target: OpenUrlTarget,
    is_box: bool,
    web_panel: bool,
) -> Result<Action, Error> {
    if target == OpenUrlTarget::Browser {
        return Ok(Action::OpenUrl(url.to_owned()));
    }
    let checked = check_web_url(url);
    if checked.target != WebTargetKind::Panel {
        return Err(Error::PluginRefused {
            reason: "web panel target requires an allowed web address".to_owned(),
        });
    }
    if is_box && checked.flags & WEB_CHECK_FLAG_NOT_SECURE != 0 {
        return Err(Error::PluginRefused {
            reason: "sandboxed plugins may open only https addresses in the web panel".to_owned(),
        });
    }
    if web_panel {
        Ok(Action::OpenWebPanel(url.to_owned()))
    } else {
        Ok(Action::OpenUrl(url.to_owned()))
    }
}

/// Converts a row [`PluginAction`] (other than `Run`) to a core [`Action`].
pub(super) fn resolve_row_action(
    action: &PluginAction,
    is_box: bool,
    plugin_id: &str,
    data_dir: Option<&Path>,
    web_panel: bool,
) -> Result<Action, Error> {
    match action {
        PluginAction::OpenUrl { url, target, .. } => {
            resolve_open_url(url, *target, is_box, web_panel)
        }
        PluginAction::CopyText { text, .. } => Ok(Action::CopyText(text.clone())),
        PluginAction::PasteText { text, .. } => Ok(Action::PasteText(text.clone())),
        PluginAction::SetQuery { text, .. } => Ok(Action::SetQuery(text.clone())),
        PluginAction::OpenFile { path, .. } => {
            if is_box {
                return Err(Error::PluginRefused {
                    reason: "openFile is not allowed for sandboxed plugins".to_owned(),
                });
            }
            Ok(Action::OpenFile(path.clone()))
        }
        PluginAction::RevealFile { path, .. } => {
            if !is_box {
                return Ok(Action::RevealFile(path.clone()));
            }
            let dir = data_dir.ok_or(Error::ShuttingDown)?;
            let abs = resolve_box_file(dir, plugin_id, path)?;
            check_image(&abs, true)?;
            Ok(Action::RevealFile(path_string(&abs)?))
        }
        PluginAction::CopyFile { path, .. } => {
            if !is_box {
                check_local_regular_file(path)?;
                return Ok(Action::CopyFile(path.clone()));
            }
            let dir = data_dir.ok_or(Error::ShuttingDown)?;
            let abs = resolve_box_file(dir, plugin_id, path)?;
            check_image(&abs, true)?;
            Ok(Action::CopyFile(path_string(&abs)?))
        }
        PluginAction::CopyImage { path, .. } => {
            let abs = if is_box {
                let dir = data_dir.ok_or(Error::ShuttingDown)?;
                resolve_box_file(dir, plugin_id, path)?
            } else {
                PathBuf::from(path)
            };
            let kind = check_image(&abs, false)?;
            format_copy_image(kind, &abs)
        }
        PluginAction::Run { .. } | PluginAction::Push { .. } => Ok(Action::Pending),
        PluginAction::OpenSettings { .. } => Ok(Action::OpenPluginSettings(plugin_id.to_owned())),
        PluginAction::SaveFile { path, name, .. } => {
            let dir = data_dir.ok_or(Error::ShuttingDown)?;
            let plugin_data = data_root(dir).join(data_folder_name(plugin_id));
            super::pages::PageStore::resolve_save_file(&plugin_data, is_box, path, name)
        }
    }
}

/// Converts a `run` action's [`FollowUp`] to a core [`Action`], returning `None` if refused.
pub(super) fn resolve_follow_up(
    follow_up: FollowUp,
    is_box: bool,
    plugin_id: &str,
    data_dir: &Path,
    web_panel: bool,
) -> Option<Action> {
    match follow_up {
        FollowUp::OpenUrl { url, target } => resolve_open_url(&url, target, is_box, web_panel).ok(),
        FollowUp::CopyText { text } => Some(Action::CopyText(text)),
        FollowUp::PasteText { text } => Some(Action::PasteText(text)),
        FollowUp::SetQuery { text } => Some(Action::SetQuery(text)),
        FollowUp::OpenFile { path } => (!is_box).then_some(Action::OpenFile(path)),
        FollowUp::RevealFile { path } => {
            if !is_box {
                return Some(Action::RevealFile(path));
            }
            let abs = resolve_box_file(data_dir, plugin_id, &path).ok()?;
            check_image(&abs, true).ok()?;
            Some(Action::RevealFile(path_string(&abs).ok()?))
        }
        FollowUp::CopyFile { path } => {
            if !is_box {
                check_local_regular_file(&path).ok()?;
                return Some(Action::CopyFile(path));
            }
            let abs = resolve_box_file(data_dir, plugin_id, &path).ok()?;
            check_image(&abs, true).ok()?;
            Some(Action::CopyFile(path_string(&abs).ok()?))
        }
        FollowUp::CopyImage { path } => {
            let abs = if is_box {
                resolve_box_file(data_dir, plugin_id, &path).ok()?
            } else {
                PathBuf::from(path)
            };
            let kind = check_image(&abs, false).ok()?;
            format_copy_image(kind, &abs).ok()
        }
        FollowUp::OpenSettings => Some(Action::OpenPluginSettings(plugin_id.to_owned())),
        FollowUp::Close
        | FollowUp::Push { .. }
        | FollowUp::Replace { .. }
        | FollowUp::Pop
        | FollowUp::PopToRoot => None,
    }
}
