//! Desktop notifications via `org.freedesktop.Notifications` (session D-Bus).
//! Uses the Desktop Notifications Specification v1.2 `Notify(susssasa{sv}i) -> (u)` signature.

use std::collections::HashMap;

use gtk4::gio;
use gtk4::glib::{self, Variant};
use gtk4::prelude::*;

/// Icon theme name of the app; coloured, so it shows on light and dark notifications alike.
const APP_ICON: &str = "app.flashlauncher.flash";
const DBUS_TIMEOUT_MS: i32 = 3000;
const NOTIFY_SERVICE: &str = "org.freedesktop.Notifications";
const NOTIFY_PATH: &str = "/org/freedesktop/Notifications";
const NOTIFY_IFACE: &str = "org.freedesktop.Notifications";

/// Leaves the display time to the user's notification server and its configuration.
pub const EXPIRE_SERVER_DEFAULT: i32 = -1;
/// Stays on screen until the user closes it.
pub const EXPIRE_NEVER: i32 = 0;

/// Sends a notification via `org.freedesktop.Notifications.Notify`. Returns the notification ID.
pub fn send_notification(
    replaces_id: u32,
    summary: &str,
    body: &str,
    expire_timeout_ms: i32,
) -> Result<u32, String> {
    let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|e| format!("Session D-Bus unavailable: {e}"))?;
    let actions: Vec<&str> = Vec::new();
    let hints: HashMap<&str, Variant> = HashMap::new();
    let params = (
        "Flash",
        replaces_id,
        APP_ICON,
        summary,
        body,
        actions,
        hints,
        expire_timeout_ms,
    )
        .to_variant();
    let reply = conn
        .call_sync(
            Some(NOTIFY_SERVICE),
            NOTIFY_PATH,
            NOTIFY_IFACE,
            "Notify",
            Some(&params),
            Some(glib::VariantTy::new("(u)").unwrap()),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("Notification failed: {e}"))?;
    Ok(reply.child_value(0).get::<u32>().unwrap_or(0))
}
