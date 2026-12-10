//! Shared OS paths, helper discovery, and `config.toml` edits for the `flash` CLI.

use std::fs;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, Item, Table, Value};

/// Maximum dev folders allowed by Flash's `[plugins] dev` schema.
pub const MAX_DEV_FOLDERS: usize = 8;

/// Returns the canonical path of the running `flash` executable, resolving symlinks so
/// `/usr/local/bin/flash -> Flash.app/Contents/Helpers/flash` locates sibling helpers.
pub(crate) fn canonical_current_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(fs::canonicalize(&exe).unwrap_or(exe))
}

/// Locates the sibling `flash-box` helper executable (or `FLASH_BOX_HELPER` override).
pub(crate) fn find_box_helper() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("FLASH_BOX_HELPER") {
        let path = PathBuf::from(env_path);
        if path.is_file() {
            return Some(path);
        }
    }
    let exe = canonical_current_exe()?;
    let sibling = exe.parent()?.join(if cfg!(windows) {
        "flash-box.exe"
    } else {
        "flash-box"
    });
    sibling.is_file().then_some(sibling)
}

/// Resolves the Flash data directory: explicit `--data-dir`, then `FLASH_DATA_DIR`, then OS default.
pub(crate) fn resolve_data_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        return Some(dir.to_path_buf());
    }
    if let Some(env_dir) = std::env::var_os("FLASH_DATA_DIR")
        && !env_dir.is_empty()
    {
        return Some(PathBuf::from(env_dir));
    }
    default_os_data_dir()
}

fn default_os_data_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME")?;
        return Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("flash"),
        );
    }
    if cfg!(windows) {
        let local_app_data = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let packages = local_app_data.join("Packages");
        if let Ok(entries) = fs::read_dir(&packages) {
            let mut matches: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("FlashLauncher.Flash_"))
                })
                .collect();
            matches.sort();
            if let Some(pkg) = matches.into_iter().next() {
                return Some(pkg.join("LocalState"));
            }
        }
        return Some(local_app_data.join("Flash"));
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("flash"));
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("flash"),
    )
}

/// Path to `config.toml` inside `data_dir`.
pub(crate) fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.toml")
}

/// Path to `logs/plugins` inside `data_dir`.
pub(crate) fn plugin_logs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("plugins")
}

/// File stem for a plugin's log file (`<id with / as _>`).
pub(crate) fn plugin_log_stem(plugin_id: &str) -> String {
    plugin_id.replace('/', "_")
}

/// Reads `[core] developer_mode` from `<data_dir>/config.toml` (false if missing or unreadable).
pub(crate) fn read_developer_mode(data_dir: &Path) -> bool {
    let Ok(text) = fs::read_to_string(config_path(data_dir)) else {
        return false;
    };
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return false;
    };
    doc.get("core")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get("developer_mode"))
        .and_then(Item::as_bool)
        .unwrap_or(false)
}

/// Outcome of registering a plugin folder for dev hot reload in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DevRegisterResult {
    /// True if the folder was newly added to `[plugins] dev`.
    pub added_to_dev: bool,
    /// Current `[core] developer_mode` value in `config.toml`.
    pub developer_mode: bool,
}

/// Registers `folder` (absolute path) with its BLAKE3 `pin` in `[plugins] local` and `[plugins] dev`
/// of `<data_dir>/config.toml`, preserving existing comments and formatting.
pub(crate) fn register_dev_folder(
    data_dir: &Path,
    folder: &Path,
    pin: &str,
) -> Result<DevRegisterResult, String> {
    let abs = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let folder_str = strip_windows_verbatim(&abs);
    if !Path::new(&folder_str).is_absolute() {
        return Err("plugin folder must be an absolute path".to_owned());
    }

    fs::create_dir_all(data_dir)
        .map_err(|err| format!("cannot create data directory {}: {err}", data_dir.display()))?;
    let cfg = config_path(data_dir);
    let existing = match fs::read_to_string(&cfg) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("cannot read {}: {err}", cfg.display())),
    };
    let mut doc = existing
        .parse::<DocumentMut>()
        .map_err(|err| format!("cannot parse {}: {err}", cfg.display()))?;

    let developer_mode = doc
        .get("core")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get("developer_mode"))
        .and_then(Item::as_bool)
        .unwrap_or(false);

    let plugins_table = ensure_table(&mut doc, "plugins")?;
    let local_table = ensure_subtable(plugins_table, "local")?;
    local_table.insert(&folder_str, Item::Value(Value::from(pin)));

    let added_to_dev = ensure_dev_entry(plugins_table, &folder_str)?;
    write_atomic(&cfg, &doc.to_string())?;

    Ok(DevRegisterResult {
        added_to_dev,
        developer_mode,
    })
}

/// Strips the Windows `\\?\` verbatim prefix from a canonicalized path string.
pub(crate) fn strip_windows_verbatim(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, key: &str) -> Result<&'a mut Table, String> {
    if !doc.contains_key(key) {
        doc.insert(key, Item::Table(Table::new()));
    }
    doc.get_mut(key)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("config.toml: [{key}] is not a table"))
}

fn ensure_subtable<'a>(parent: &'a mut Table, key: &str) -> Result<&'a mut Table, String> {
    if !parent.contains_key(key) {
        let mut table = Table::new();
        table.set_implicit(false);
        parent.insert(key, Item::Table(table));
    }
    if let Some(inline) = parent.get(key).and_then(Item::as_inline_table).cloned() {
        let mut expanded = Table::new();
        for (k, v) in &inline {
            expanded.insert(k, Item::Value(v.clone()));
        }
        parent.insert(key, Item::Table(expanded));
    }
    parent
        .get_mut(key)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("config.toml: [plugins.{key}] is not a table"))
}

fn ensure_dev_entry(plugins: &mut Table, folder: &str) -> Result<bool, String> {
    if !plugins.contains_key("dev") {
        plugins.insert("dev", Item::Value(Value::Array(Array::new())));
    }
    let arr = plugins
        .get_mut("dev")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| "config.toml: [plugins] dev is not an array".to_owned())?;
    let already = arr
        .iter()
        .any(|v| v.as_str().is_some_and(|s| folder_eq(s, folder)));
    if already {
        return Ok(false);
    }
    if arr.len() >= MAX_DEV_FOLDERS {
        return Err(format!(
            "config.toml: [plugins] dev already has {MAX_DEV_FOLDERS} folders (the maximum); remove an unused folder first"
        ));
    }
    arr.push(folder);
    Ok(true)
}

fn folder_eq(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    let tmp = path.with_extension(format!("toml.tmp.{}", std::process::id()));
    fs::write(&tmp, content).map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace {}: {err}", path.display()));
    }
    Ok(())
}

/// Checks whether a binary named `flash` (or `flash.exe` on Windows) exists on `PATH`.
pub(crate) fn find_on_path(bin_name: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let candidate = dir.join(bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
