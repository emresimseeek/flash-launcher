//! Safe standard Linux system commands through `org.freedesktop.login1` / `org.freedesktop.UDisks2`
//! (system D-Bus), GIO, Hyprland DPMS, and installed screen lockers.

use std::collections::HashMap;
use std::env;
use std::path::Path;
use std::process::{Command, Stdio};

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::{FileEnumeratorExt, FileExt, ToVariant};

use crate::hypr_windows;
use crate::hyprland::{self, DispatchSyntax};

const DBUS_SYSTEM_TIMEOUT_MS: i32 = 3000;
const UDISKS_BUS_NAME: &str = "org.freedesktop.UDisks2";
const UDISKS_ROOT_PATH: &str = "/org/freedesktop/UDisks2";
const SCREEN_LOCKERS: &[&str] = &["hyprlock", "swaylock", "waylock", "gtklock"];

/// Describes which standard Linux interface executes a system command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemCall {
    LogindManager {
        method: &'static str,
        interactive: bool,
    },
    LogindSession {
        method: &'static str,
    },
    SleepDisplays,
    ScreenSaver,
    EmptyTrashGio,
    EjectAllUDisks2,
    ToggleDarkMode,
    Unsupported,
}

/// Maps a core `Action::System(name)` to its safe Linux D-Bus/GIO/compositor call.
pub fn plan_system_command(name: &str) -> SystemCall {
    match name {
        "lock" => SystemCall::LogindSession { method: "Lock" },
        "log_out" => SystemCall::LogindSession {
            method: "Terminate",
        },
        "sleep" => SystemCall::LogindManager {
            method: "Suspend",
            interactive: true,
        },
        "restart" => SystemCall::LogindManager {
            method: "Reboot",
            interactive: true,
        },
        "shut_down" => SystemCall::LogindManager {
            method: "PowerOff",
            interactive: true,
        },
        "sleep_displays" => SystemCall::SleepDisplays,
        "screen_saver" => SystemCall::ScreenSaver,
        "empty_trash" => SystemCall::EmptyTrashGio,
        "eject_all" => SystemCall::EjectAllUDisks2,
        "toggle_dark_mode" => SystemCall::ToggleDarkMode,
        _ => SystemCall::Unsupported,
    }
}

/// Formats the Hyprland command that puts displays to sleep via DPMS.
pub fn format_sleep_displays(syntax: DispatchSyntax) -> &'static str {
    match syntax {
        DispatchSyntax::Lua => "dispatch hl.dsp.dpms({ action = \"disable\" })",
        DispatchSyntax::Classic => "dispatch dpms off",
    }
}

/// Searches `PATH` for a supported Wayland screen locker.
pub fn find_installed_locker() -> Option<&'static str> {
    let path_var = env::var_os("PATH")?;
    for locker in SCREEN_LOCKERS {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(locker);
            if candidate.is_file() && is_executable(&candidate) {
                return Some(locker);
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Executes a system command on Linux. Returns `Ok(None)` to hide on success, `Ok(Some(msg))`
/// for a status message, or `Err(msg)` when unsupported or failed.
pub fn execute(name: &str) -> Result<Option<String>, String> {
    match plan_system_command(name) {
        SystemCall::LogindManager {
            method,
            interactive,
        } => {
            call_logind_manager(method, interactive)?;
            Ok(None)
        }
        SystemCall::LogindSession { method } => {
            call_logind_session(method)?;
            Ok(None)
        }
        SystemCall::SleepDisplays => {
            let sock = hyprland::socket_path()
                .ok_or_else(|| "Sleep Displays requires Hyprland.".to_owned())?;
            let syntax = hyprland::refresh_dispatch_syntax(&sock)?;
            let resp = hyprland::send_request(&sock, format_sleep_displays(syntax))?;
            if resp.trim() == "ok" {
                Ok(None)
            } else {
                Err(format!("Sleep Displays failed: {}", resp.trim()))
            }
        }
        SystemCall::ScreenSaver => {
            let locker = find_installed_locker().ok_or_else(|| {
                "No screen locker found (install hyprlock, swaylock, waylock, or gtklock)."
                    .to_owned()
            })?;
            let mut child = Command::new(locker)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Could not start {locker}: {e}"))?;
            std::thread::spawn(move || child.wait());
            Ok(None)
        }
        SystemCall::EmptyTrashGio => {
            let removed = empty_trash_gio()?;
            let msg = if removed == 0 {
                "Trash is already empty.".to_owned()
            } else {
                format!("Emptied Trash ({removed} items).")
            };
            Ok(Some(msg))
        }
        SystemCall::EjectAllUDisks2 => {
            let msg = eject_all_udisks2()?;
            Ok(Some(msg))
        }
        SystemCall::ToggleDarkMode => {
            let next = toggle_dark_mode_gsettings()?;
            Ok(Some(format!("Switched appearance to {next}.")))
        }
        SystemCall::Unsupported => Err(format!(
            "System command \"{name}\" is not available on Linux yet."
        )),
    }
}

/// Politely asks every open Hyprland window (excluding Flash's own windows) to close.
pub fn quit_all_apps_polite() -> Result<String, String> {
    let clients = hypr_windows::query_clients();
    let mut requested = 0usize;
    let mut failed = 0usize;
    for c in clients {
        if !c.mapped {
            continue;
        }
        if c.class.eq_ignore_ascii_case("app.flashlauncher.flash")
            || c.initial_class
                .eq_ignore_ascii_case("app.flashlauncher.flash")
        {
            continue;
        }
        match hypr_windows::close_window(&c.address) {
            Ok(()) => requested += 1,
            Err(_) => failed += 1,
        }
    }
    if requested == 0 && failed == 0 {
        Ok("No open apps to quit.".to_owned())
    } else if failed > 0 {
        Ok(format!(
            "Asked {requested} window(s) to close ({failed} failed)."
        ))
    } else {
        Ok(format!("Asked {requested} window(s) to close."))
    }
}

fn call_logind_manager(method: &str, interactive: bool) -> Result<(), String> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|e| format!("System D-Bus unavailable: {e}"))?;
    let params = (interactive,).to_variant();
    conn.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        method,
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        DBUS_SYSTEM_TIMEOUT_MS,
        gio::Cancellable::NONE,
    )
    .map_err(|e| format!("logind {method} failed: {e}"))?;
    Ok(())
}

fn call_logind_session(method: &str) -> Result<(), String> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|e| format!("System D-Bus unavailable: {e}"))?;
    conn.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
        method,
        None,
        None,
        gio::DBusCallFlags::NONE,
        DBUS_SYSTEM_TIMEOUT_MS,
        gio::Cancellable::NONE,
    )
    .map_err(|e| format!("logind {method} failed: {e}"))?;
    Ok(())
}

fn empty_trash_gio() -> Result<usize, String> {
    let trash = gio::File::for_uri("trash:///");
    let enumerator = trash
        .enumerate_children(
            "standard::name",
            gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("Could not read Trash: {e}"))?;
    let mut removed = 0usize;
    loop {
        match enumerator.next_file(gio::Cancellable::NONE) {
            Ok(Some(info)) => {
                let child = enumerator.child(&info);
                child
                    .delete(gio::Cancellable::NONE)
                    .map_err(|e| format!("Could not remove Trash item: {e}"))?;
                removed += 1;
            }
            Ok(None) => break,
            Err(e) => return Err(format!("Could not enumerate Trash: {e}")),
        }
    }
    Ok(removed)
}

fn eject_all_udisks2() -> Result<String, String> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|e| format!("System D-Bus unavailable: {e}"))?;
    let reply = conn
        .call_sync(
            Some(UDISKS_BUS_NAME),
            UDISKS_ROOT_PATH,
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            Some(glib::VariantTy::new("(a{oa{sa{sv}}})").expect("valid variant type")),
            gio::DBusCallFlags::NONE,
            DBUS_SYSTEM_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("UDisks2 unavailable: {e}"))?;

    let objects = reply.child_value(0);
    let mut removable_drives: Vec<String> = Vec::new();
    let mut mounted_by_drive: HashMap<String, Vec<String>> = HashMap::new();

    for i in 0..objects.n_children() {
        let entry = objects.child_value(i);
        let Some(obj_path) = entry.child_value(0).get::<String>() else {
            continue;
        };
        let ifaces = entry.child_value(1);
        let mut drive_of_block: Option<String> = None;
        let mut has_mount = false;
        for j in 0..ifaces.n_children() {
            let iface_entry = ifaces.child_value(j);
            let Some(iface) = iface_entry.child_value(0).get::<String>() else {
                continue;
            };
            let props = iface_entry.child_value(1);
            match iface.as_str() {
                "org.freedesktop.UDisks2.Drive" => {
                    let ejectable = lookup_bool_prop(&props, "Ejectable").unwrap_or(false);
                    let removable = lookup_bool_prop(&props, "Removable").unwrap_or(false);
                    if ejectable || removable {
                        removable_drives.push(obj_path.clone());
                    }
                }
                "org.freedesktop.UDisks2.Block" => {
                    drive_of_block = lookup_string_prop(&props, "Drive");
                }
                "org.freedesktop.UDisks2.Filesystem" => {
                    has_mount = lookup_mount_points_nonempty(&props);
                }
                _ => {}
            }
        }
        if has_mount
            && let Some(drive_path) = drive_of_block
            && drive_path != "/"
        {
            mounted_by_drive
                .entry(drive_path)
                .or_default()
                .push(obj_path);
        }
    }

    if removable_drives.is_empty() {
        return Ok("No removable drives to eject.".to_owned());
    }

    let empty_opts = glib::VariantDict::new(None).end();
    let mut ejected = 0usize;
    let mut failed = 0usize;

    for drive in removable_drives {
        let mut unmount_ok = true;
        if let Some(blocks) = mounted_by_drive.get(&drive) {
            for block_path in blocks {
                let res = conn.call_sync(
                    Some(UDISKS_BUS_NAME),
                    block_path,
                    "org.freedesktop.UDisks2.Filesystem",
                    "Unmount",
                    Some(&glib::Variant::tuple_from_iter([empty_opts.clone()])),
                    None,
                    gio::DBusCallFlags::NONE,
                    DBUS_SYSTEM_TIMEOUT_MS,
                    gio::Cancellable::NONE,
                );
                if res.is_err() {
                    unmount_ok = false;
                }
            }
        }
        if !unmount_ok {
            failed += 1;
            continue;
        }
        let res = conn.call_sync(
            Some(UDISKS_BUS_NAME),
            &drive,
            "org.freedesktop.UDisks2.Drive",
            "Eject",
            Some(&glib::Variant::tuple_from_iter([empty_opts.clone()])),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_SYSTEM_TIMEOUT_MS,
            gio::Cancellable::NONE,
        );
        if res.is_ok() {
            ejected += 1;
        } else {
            failed += 1;
        }
    }

    if failed > 0 {
        Err(format!(
            "Ejected {ejected} drive(s); {failed} could not be ejected."
        ))
    } else {
        Ok(format!("Ejected {ejected} drive(s)."))
    }
}

fn lookup_variant_prop(props: &glib::Variant, key: &str) -> Option<glib::Variant> {
    for i in 0..props.n_children() {
        let kv = props.child_value(i);
        if kv.child_value(0).get::<String>().as_deref() == Some(key) {
            let v = kv.child_value(1);
            return if v.type_() == glib::VariantTy::VARIANT {
                v.get::<glib::Variant>()
            } else {
                Some(v)
            };
        }
    }
    None
}

fn lookup_bool_prop(props: &glib::Variant, key: &str) -> Option<bool> {
    lookup_variant_prop(props, key)?.get::<bool>()
}

fn lookup_string_prop(props: &glib::Variant, key: &str) -> Option<String> {
    lookup_variant_prop(props, key)?.get::<String>()
}

fn lookup_mount_points_nonempty(props: &glib::Variant) -> bool {
    lookup_variant_prop(props, "MountPoints").is_some_and(|v| v.n_children() > 0)
}

fn toggle_dark_mode_gsettings() -> Result<&'static str, String> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .map_err(|e| format!("gsettings unavailable: {e}"))?;
    let current = String::from_utf8_lossy(&out.stdout);
    let (value, label) = if current.contains("prefer-dark") {
        ("prefer-light", "Light")
    } else {
        ("prefer-dark", "Dark")
    };
    let status = std::process::Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "color-scheme", value])
        .status()
        .map_err(|e| format!("Could not set color-scheme: {e}"))?;
    if !status.success() {
        return Err(format!("gsettings failed with status {status}."));
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_supported_system_commands_and_rejects_others() {
        assert_eq!(
            plan_system_command("lock"),
            SystemCall::LogindSession { method: "Lock" }
        );
        assert_eq!(
            plan_system_command("log_out"),
            SystemCall::LogindSession {
                method: "Terminate"
            }
        );
        assert_eq!(
            plan_system_command("sleep"),
            SystemCall::LogindManager {
                method: "Suspend",
                interactive: true
            }
        );
        assert_eq!(
            plan_system_command("restart"),
            SystemCall::LogindManager {
                method: "Reboot",
                interactive: true
            }
        );
        assert_eq!(
            plan_system_command("shut_down"),
            SystemCall::LogindManager {
                method: "PowerOff",
                interactive: true
            }
        );
        assert_eq!(
            plan_system_command("sleep_displays"),
            SystemCall::SleepDisplays
        );
        assert_eq!(plan_system_command("screen_saver"), SystemCall::ScreenSaver);
        assert_eq!(
            plan_system_command("empty_trash"),
            SystemCall::EmptyTrashGio
        );
        assert_eq!(
            plan_system_command("eject_all"),
            SystemCall::EjectAllUDisks2
        );
        assert_eq!(
            plan_system_command("clean_keyboard"),
            SystemCall::Unsupported
        );
    }

    #[test]
    fn formats_dpms_for_lua_and_classic() {
        assert_eq!(
            format_sleep_displays(DispatchSyntax::Lua),
            "dispatch hl.dsp.dpms({ action = \"disable\" })"
        );
        assert_eq!(
            format_sleep_displays(DispatchSyntax::Classic),
            "dispatch dpms off"
        );
    }
}
