//! Tracks the desktop's preferred colour scheme through `org.freedesktop.portal.Settings`.

use std::cell::RefCell;

use gtk4::gio::{self, prelude::*};
use gtk4::glib;

const PORTAL_BUS_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS_IFACE: &str = "org.freedesktop.portal.Settings";
const APPEARANCE_NS: &str = "org.freedesktop.appearance";
const COLOR_SCHEME_KEY: &str = "color-scheme";

thread_local! {
    static PORTAL_PROXY: RefCell<Option<gio::DBusProxy>> = const { RefCell::new(None) };
}

/// Reads `org.freedesktop.appearance` `color-scheme`.
/// Per the XDG Settings Portal spec: `1` = prefer dark, `2` = prefer light, `0` = no preference.
/// Returns `Some(true)` for dark, `Some(false)` for light, or `None` when unavailable / undecided.
pub fn query_prefer_dark() -> Option<bool> {
    let proxy = get_or_create_proxy()?;
    let reply = proxy
        .call_sync(
            "ReadOne",
            Some(&(APPEARANCE_NS, COLOR_SCHEME_KEY).to_variant()),
            gio::DBusCallFlags::NONE,
            250,
            gio::Cancellable::NONE,
        )
        .or_else(|_| {
            proxy.call_sync(
                "Read",
                Some(&(APPEARANCE_NS, COLOR_SCHEME_KEY).to_variant()),
                gio::DBusCallFlags::NONE,
                250,
                gio::Cancellable::NONE,
            )
        })
        .ok()?;
    parse_portal_color_scheme(&reply)
}

/// Subscribes to `SettingChanged` for `org.freedesktop.appearance` / `color-scheme`.
/// Idempotent: replaces any previous subscription only once per process.
pub fn watch(on_change: impl Fn(bool) + 'static) {
    let Some(proxy) = get_or_create_proxy() else {
        return;
    };
    proxy.connect_local("g-signal", false, move |values| {
        let signal_name = values.get(2).and_then(|v| v.get::<String>().ok());
        if signal_name.as_deref() != Some("SettingChanged") {
            return None;
        }
        let params = values.get(3).and_then(|v| v.get::<glib::Variant>().ok())?;
        if params.n_children() < 3 {
            return None;
        }
        let ns = params.child_value(0).get::<String>()?;
        let key = params.child_value(1).get::<String>()?;
        if ns != APPEARANCE_NS || key != COLOR_SCHEME_KEY {
            return None;
        }
        let val_var = params.child_value(2);
        if let Some(dark) = extract_scheme_uint(&val_var).and_then(scheme_to_dark) {
            on_change(dark);
        }
        None
    });
}

fn get_or_create_proxy() -> Option<gio::DBusProxy> {
    PORTAL_PROXY.with(|slot| {
        if let Some(proxy) = slot.borrow().as_ref() {
            return Some(proxy.clone());
        }
        let proxy = gio::DBusProxy::for_bus_sync(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
            None,
            PORTAL_BUS_NAME,
            PORTAL_OBJECT_PATH,
            PORTAL_SETTINGS_IFACE,
            gio::Cancellable::NONE,
        )
        .ok()?;
        *slot.borrow_mut() = Some(proxy.clone());
        Some(proxy)
    })
}

fn parse_portal_color_scheme(reply: &glib::Variant) -> Option<bool> {
    let code = extract_scheme_uint(reply)?;
    scheme_to_dark(code)
}

fn extract_scheme_uint(variant: &glib::Variant) -> Option<u32> {
    if let Some(v) = variant.get::<u32>() {
        return Some(v);
    }
    if variant.type_() == glib::VariantTy::VARIANT
        && let Some(inner) = variant.get::<glib::Variant>()
    {
        return extract_scheme_uint(&inner);
    }
    if variant.is_container() && variant.n_children() > 0 {
        return extract_scheme_uint(&variant.child_value(0));
    }
    None
}

fn scheme_to_dark(code: u32) -> Option<bool> {
    match code {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}
