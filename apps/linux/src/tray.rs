//! System tray icon via `org.kde.StatusNotifierItem` and `com.canonical.dbusmenu` on session D-Bus.
//! Fails gracefully when no StatusNotifierWatcher / tray host is running and re-registers
//! automatically if a host appears later.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use gtk4::gdk::prelude::{TextureExt, TextureExtManual};
use gtk4::gio::{self, prelude::*};
use gtk4::glib;

use crate::actions;
use crate::icons_machined;
use crate::input::ActiveScope;
use crate::panel::{self};
use crate::settings::{lists, toml_frag};

const SNI_WATCHER_BUS: &str = "org.kde.StatusNotifierWatcher";
const SNI_WATCHER_PATH: &str = "/StatusNotifierWatcher";
const SNI_WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
const SNI_ITEM_PATH: &str = "/StatusNotifierItem";
const DBUS_MENU_PATH: &str = "/StatusNotifierMenu";
const PIXMAP_SIZE: i32 = 22;

const REPO_URL: &str = "https://github.com/emresimseeek/flash-launcher";
const DOCS_URL: &str = "https://developers.flashlauncher.app";
const ISSUES_URL: &str = "https://github.com/emresimseeek/flash-launcher/issues";

const SNI_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <method name="ContextMenu"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="Activate"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="SecondaryActivate"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="Scroll"><arg name="delta" type="i" direction="in"/><arg name="orientation" type="s" direction="in"/></method>
    <signal name="NewIcon"/>
    <signal name="NewTitle"/>
    <signal name="NewStatus"><arg name="status" type="s"/></signal>
    <signal name="NewToolTip"/>
  </interface>
</node>
"#;

const DBUSMENU_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="updatesNeeded" type="ai" direction="out"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
  </interface>
</node>
"#;

const ITEM_OPEN: i32 = 1;
const ITEM_UP_NEXT: i32 = 16;
const ITEM_SEP1: i32 = 2;
const ITEM_CLIPBOARD: i32 = 3;
const ITEM_FILES: i32 = 4;
const ITEM_WINDOWS: i32 = 5;
const ITEM_QUICKLINKS: i32 = 6;
const ITEM_EXPAND: i32 = 7;
const ITEM_SEP2: i32 = 8;
const ITEM_STAR: i32 = 9;
const ITEM_DOCS: i32 = 10;
const ITEM_ISSUES: i32 = 11;
const ITEM_SEP3: i32 = 12;
const ITEM_SETTINGS: i32 = 13;
const ITEM_LOGS: i32 = 14;
const ITEM_QUIT: i32 = 15;

struct TrayInner {
    conn: gio::DBusConnection,
    bus_name: String,
    owner_id: Option<gio::OwnerId>,
    sni_reg_id: Option<gio::RegistrationId>,
    menu_reg_id: Option<gio::RegistrationId>,
    watcher_sub: Option<gio::SignalSubscription>,
    core: Arc<Core>,
    data_dir: PathBuf,
    dark: bool,
    revision: u32,
    visible: bool,
    monitor_line: Option<String>,
}

thread_local! {
    static TRAY_STATE: RefCell<Option<Rc<RefCell<TrayInner>>>> = const { RefCell::new(None) };
}

/// Starts the StatusNotifierItem tray service if enabled in `<data_dir>/tray.json`.
/// Never fails startup when no session bus or tray host is available.
pub fn init(core: Arc<Core>, data_dir: PathBuf, dark: bool) {
    let want_visible = is_enabled_in(&data_dir);
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    let bus_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let inner = Rc::new(RefCell::new(TrayInner {
        conn,
        bus_name,
        owner_id: None,
        sni_reg_id: None,
        menu_reg_id: None,
        watcher_sub: None,
        core,
        data_dir,
        dark,
        revision: 1,
        visible: false,
        monitor_line: None,
    }));
    TRAY_STATE.with(|slot| {
        *slot.borrow_mut() = Some(inner.clone());
    });
    if want_visible {
        register(&inner);
    }
}

/// Stops and unregisters the tray icon cleanly.
pub fn shutdown() {
    TRAY_STATE.with(|slot| {
        if let Some(inner) = slot.borrow_mut().take() {
            unregister(&inner);
        }
    });
}

/// Updates the tray icon polarity when light/dark theme changes.
pub fn set_dark(dark: bool) {
    TRAY_STATE.with(|slot| {
        let Some(inner) = slot.borrow().clone() else {
            return;
        };
        let (conn, should_emit) = {
            let mut st = inner.borrow_mut();
            if st.dark == dark {
                return;
            }
            st.dark = dark;
            (st.conn.clone(), st.visible)
        };
        if should_emit {
            let _ = conn.emit_signal(
                None,
                SNI_ITEM_PATH,
                "org.kde.StatusNotifierItem",
                "NewIcon",
                None,
            );
        }
    });
}

/// Re-reads tray visibility preference and registers or unregisters accordingly.
pub fn sync_visibility() {
    TRAY_STATE.with(|slot| {
        let Some(inner) = slot.borrow().clone() else {
            return;
        };
        let (want, currently) = {
            let st = inner.borrow();
            (is_enabled_in(&st.data_dir), st.visible)
        };
        if want && !currently {
            register(&inner);
        } else if !want && currently {
            unregister(&inner);
        }
    });
}

/// Persists tray visibility in `<data_dir>/tray.json` and updates the live tray icon.
pub fn set_enabled(data_dir: &std::path::Path, enabled: bool) -> Result<(), String> {
    let path = data_dir.join("tray.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let monitor = is_monitor_enabled_in(data_dir);
    let body = serde_json::json!({ "visible": enabled, "monitor": monitor }).to_string();
    std::fs::write(&path, body).map_err(|e| format!("Could not save tray setting: {e}"))?;
    sync_visibility();
    Ok(())
}

/// Reads the persisted tray visibility preference (defaults to `true`).
pub fn is_enabled_in(data_dir: &std::path::Path) -> bool {
    let path = data_dir.join("tray.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return true;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("visible")?.as_bool())
        .unwrap_or(true)
}

/// Reads persisted tray System Monitor preference (defaults to `false`, zero idle cost).
pub fn is_monitor_enabled_in(data_dir: &std::path::Path) -> bool {
    let path = data_dir.join("tray.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("monitor")?.as_bool())
        .unwrap_or(false)
}

/// Persists tray System Monitor preference alongside `visible` in `<data_dir>/tray.json`.
pub fn set_monitor_enabled(data_dir: &std::path::Path, enabled: bool) -> Result<(), String> {
    let path = data_dir.join("tray.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let visible = is_enabled_in(data_dir);
    let body = serde_json::json!({ "visible": visible, "monitor": enabled }).to_string();
    std::fs::write(&path, body).map_err(|e| format!("Could not save tray monitor setting: {e}"))
}

/// Updates the SNI tray tooltip with a compact System Monitor summary (`None` clears it).
pub fn set_monitor_line(line: Option<String>) {
    TRAY_STATE.with(|slot| {
        let Some(inner) = slot.borrow().clone() else {
            return;
        };
        let (conn, should_emit) = {
            let mut st = inner.borrow_mut();
            if st.monitor_line == line {
                return;
            }
            st.monitor_line = line;
            (st.conn.clone(), st.visible)
        };
        if should_emit {
            let _ = conn.emit_signal(
                None,
                SNI_ITEM_PATH,
                "org.kde.StatusNotifierItem",
                "NewToolTip",
                None,
            );
        }
    });
}

/// Refreshes menu layout revision after hotkey or snippet setting changes.
pub fn bump_menu() {
    TRAY_STATE.with(|slot| {
        let Some(inner) = slot.borrow().clone() else {
            return;
        };
        let (conn, rev, visible) = {
            let mut st = inner.borrow_mut();
            st.revision = st.revision.wrapping_add(1).max(1);
            (st.conn.clone(), st.revision, st.visible)
        };
        if visible {
            let _ = conn.emit_signal(
                None,
                DBUS_MENU_PATH,
                "com.canonical.dbusmenu",
                "LayoutUpdated",
                Some(&(rev, 0i32).to_variant()),
            );
        }
    });
}

fn register(inner: &Rc<RefCell<TrayInner>>) {
    let (conn, bus_name) = {
        let st = inner.borrow();
        if st.visible {
            return;
        }
        (st.conn.clone(), st.bus_name.clone())
    };

    let Ok(sni_info) = gio::DBusNodeInfo::for_xml(SNI_INTROSPECTION_XML) else {
        return;
    };
    let Some(sni_iface) = sni_info.lookup_interface("org.kde.StatusNotifierItem") else {
        return;
    };
    let Ok(menu_info) = gio::DBusNodeInfo::for_xml(DBUSMENU_INTROSPECTION_XML) else {
        return;
    };
    let Some(menu_iface) = menu_info.lookup_interface("com.canonical.dbusmenu") else {
        return;
    };

    let inner_prop = inner.clone();
    let sni_reg = conn
        .register_object(SNI_ITEM_PATH, &sni_iface)
        .method_call(|_, _, _, _, method, _, inv| {
            match method {
                "Activate" => {
                    panel::with_app_state(|st| {
                        let _ = st.toggle(None);
                    });
                }
                "SecondaryActivate" => {
                    panel::with_app_state(|st| {
                        crate::calendar::up_next::toggle(&st.app, Arc::clone(&st.core));
                    });
                }
                _ => {}
            }
            inv.return_value(None);
        })
        .property(move |_, _, _, _, prop| {
            let dark = inner_prop.borrow().dark;
            match prop {
                "Category" => "ApplicationStatus".to_variant(),
                "Id" => "app.flashlauncher.flash".to_variant(),
                "Title" => "Flash".to_variant(),
                "Status" => "Active".to_variant(),
                "IconName" => "".to_variant(),
                "IconPixmap" => render_icon_pixmap(dark).to_variant(),
                "ItemIsMenu" => false.to_variant(),
                "Menu" => glib::variant::ObjectPath::try_from(DBUS_MENU_PATH)
                    .expect("valid object path")
                    .to_variant(),
                "ToolTip" => {
                    let body = inner_prop.borrow().monitor_line.clone().unwrap_or_default();
                    ("", Vec::<(i32, i32, Vec<u8>)>::new(), "Flash", body).to_variant()
                }
                _ => "".to_variant(),
            }
        })
        .build()
        .ok();

    let inner_menu_call = inner.clone();
    let menu_reg = conn
        .register_object(DBUS_MENU_PATH, &menu_iface)
        .method_call(move |_, _, _, _, method, params, inv| match method {
            "GetLayout" => {
                let (rev, layout) = {
                    let st = inner_menu_call.borrow();
                    (st.revision, build_menu_layout(&st.core))
                };
                let ret = glib::Variant::tuple_from_iter([rev.to_variant(), layout]);
                inv.return_value(Some(&ret));
            }
            "GetGroupProperties" => {
                let ids: Vec<i32> = params.child_value(0).get().unwrap_or_default();
                let st = inner_menu_call.borrow();
                let items = build_menu_items(&st.core);
                let out: Vec<(i32, glib::Variant)> = ids
                    .into_iter()
                    .filter_map(|id| {
                        items
                            .iter()
                            .find(|(item_id, _)| *item_id == id)
                            .map(|(item_id, props)| (*item_id, props.clone()))
                    })
                    .collect();
                let var = build_group_props_variant(&out);
                inv.return_value(Some(&glib::Variant::tuple_from_iter([var])));
            }
            "GetProperty" => {
                let id = params.child_value(0).get::<i32>().unwrap_or(0);
                let name = params.child_value(1).get::<String>().unwrap_or_default();
                let st = inner_menu_call.borrow();
                let val = item_property(&st.core, id, &name).unwrap_or_else(|| "".to_variant());
                inv.return_value(Some(&(val,).to_variant()));
            }
            "Event" => {
                let id = params.child_value(0).get::<i32>().unwrap_or(0);
                let event_id = params.child_value(1).get::<String>().unwrap_or_default();
                if event_id == "clicked" {
                    let (core, data_dir) = {
                        let st = inner_menu_call.borrow();
                        (Arc::clone(&st.core), st.data_dir.clone())
                    };
                    handle_menu_click(id, core, data_dir);
                }
                inv.return_value(None);
            }
            "EventGroup" => {
                let events = params.child_value(0);
                for i in 0..events.n_children() {
                    let ev = events.child_value(i);
                    let id = ev.child_value(0).get::<i32>().unwrap_or(0);
                    let event_id = ev.child_value(1).get::<String>().unwrap_or_default();
                    if event_id == "clicked" {
                        let (core, data_dir) = {
                            let st = inner_menu_call.borrow();
                            (Arc::clone(&st.core), st.data_dir.clone())
                        };
                        handle_menu_click(id, core, data_dir);
                    }
                }
                inv.return_value(Some(&(Vec::<i32>::new(),).to_variant()));
            }
            "AboutToShow" => {
                let id = params.child_value(0).get::<i32>().unwrap_or(0);
                let core = Arc::clone(&inner_menu_call.borrow().core);
                crate::plugins_ui::tray_plugins::on_about_to_show(&core, id);
                inv.return_value(Some(&(true,).to_variant()));
            }
            "AboutToShowGroup" => {
                let ids: Vec<i32> = params.child_value(0).get().unwrap_or_default();
                inv.return_value(Some(&(ids, Vec::<i32>::new()).to_variant()));
            }
            _ => inv.return_value(None),
        })
        .property(|_, _, _, _, prop| match prop {
            "Version" => 3u32.to_variant(),
            "TextDirection" => "ltr".to_variant(),
            "Status" => "normal".to_variant(),
            "IconThemePath" => Vec::<String>::new().to_variant(),
            _ => "".to_variant(),
        })
        .build()
        .ok();

    if sni_reg.is_none() || menu_reg.is_none() {
        if let Some(id) = sni_reg {
            let _ = conn.unregister_object(id);
        }
        if let Some(id) = menu_reg {
            let _ = conn.unregister_object(id);
        }
        return;
    }

    let name_for_cb = bus_name.clone();
    let owner_id = gio::bus_own_name_on_connection(
        &conn,
        &bus_name,
        gio::BusNameOwnerFlags::NONE,
        move |c, _| {
            register_with_watcher(&c, &name_for_cb);
        },
        |_, _| {},
    );

    let conn_watch = conn.clone();
    let bus_name_watch = bus_name.clone();
    let watcher_sub = conn.subscribe_to_signal(
        Some("org.freedesktop.DBus"),
        Some("org.freedesktop.DBus"),
        Some("NameOwnerChanged"),
        Some("/org/freedesktop/DBus"),
        Some(SNI_WATCHER_BUS),
        gio::DBusSignalFlags::NONE,
        move |sig| {
            let new_owner = sig
                .parameters
                .child_value(2)
                .get::<String>()
                .unwrap_or_default();
            if !new_owner.is_empty() {
                register_with_watcher(&conn_watch, &bus_name_watch);
            }
        },
    );

    let mut st = inner.borrow_mut();
    st.sni_reg_id = sni_reg;
    st.menu_reg_id = menu_reg;
    st.owner_id = Some(owner_id);
    st.watcher_sub = Some(watcher_sub);
    st.visible = true;
}

fn unregister(inner: &Rc<RefCell<TrayInner>>) {
    let mut st = inner.borrow_mut();
    drop(st.watcher_sub.take());
    if let Some(owner) = st.owner_id.take() {
        gio::bus_unown_name(owner);
    }
    if let Some(id) = st.sni_reg_id.take() {
        let _ = st.conn.unregister_object(id);
    }
    if let Some(id) = st.menu_reg_id.take() {
        let _ = st.conn.unregister_object(id);
    }
    st.visible = false;
}

fn register_with_watcher(conn: &gio::DBusConnection, bus_name: &str) {
    conn.call(
        Some(SNI_WATCHER_BUS),
        SNI_WATCHER_PATH,
        SNI_WATCHER_IFACE,
        "RegisterStatusNotifierItem",
        Some(&(bus_name,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
        |_| {
            // Silently ignore when no tray host/watcher is running.
        },
    );
}

fn open_label(core: &Core) -> String {
    let combo = core
        .setting_get("commands.launcher_hotkey")
        .ok()
        .and_then(|raw| toml_frag::decode_string(&raw))
        .unwrap_or_default();
    let tokens = lists::combo_tokens(&combo);
    if tokens.is_empty() {
        "Open Flash".to_owned()
    } else {
        format!("Open Flash ({})", tokens.join("+"))
    }
}

fn snippets_expand_on(core: &Core) -> bool {
    core.setting_get("snippets.expand")
        .ok()
        .and_then(|raw| toml_frag::decode_bool(&raw))
        .unwrap_or(true)
}

fn props_dict(entries: &[(&str, glib::Variant)]) -> glib::Variant {
    let ty = glib::VariantTy::new("a{sv}").expect("valid a{sv}");
    let builder = glib::VariantDict::new(None);
    for (k, v) in entries {
        builder.insert_value(k, v);
    }
    let dict = builder.end();
    debug_assert_eq!(dict.type_(), ty);
    dict
}

fn sep_props() -> glib::Variant {
    props_dict(&[("type", "separator".to_variant())])
}

fn label_props(label: &str) -> glib::Variant {
    props_dict(&[
        ("label", label.to_variant()),
        ("enabled", true.to_variant()),
    ])
}

fn build_menu_items(core: &Core) -> Vec<(i32, glib::Variant)> {
    let expand_on = snippets_expand_on(core);
    let up_next_label = crate::calendar::up_next::menu_summary_line(core)
        .unwrap_or_else(|| "Up Next\u{2026}".to_owned());
    vec![
        (ITEM_OPEN, label_props(&open_label(core))),
        (ITEM_UP_NEXT, label_props(&up_next_label)),
        (ITEM_SEP1, sep_props()),
        (ITEM_CLIPBOARD, label_props("Clipboard History")),
        (ITEM_FILES, label_props("Search Files")),
        (ITEM_WINDOWS, label_props("Switch Windows")),
        (ITEM_QUICKLINKS, label_props("Quicklinks")),
        (
            ITEM_EXPAND,
            props_dict(&[
                ("label", "Expand Snippets".to_variant()),
                ("toggle-type", "checkmark".to_variant()),
                (
                    "toggle-state",
                    if expand_on { 1i32 } else { 0i32 }.to_variant(),
                ),
                ("enabled", true.to_variant()),
            ]),
        ),
        (ITEM_SEP2, sep_props()),
        (ITEM_STAR, label_props("Star on GitHub")),
        (ITEM_DOCS, label_props("Documentation")),
        (ITEM_ISSUES, label_props("Report an Issue\u{2026}")),
        (ITEM_SEP3, sep_props()),
        (ITEM_SETTINGS, label_props("Settings\u{2026}")),
        (ITEM_LOGS, label_props("Reveal Logs")),
        (ITEM_QUIT, label_props("Quit Flash")),
    ]
}

fn item_property(core: &Core, id: i32, name: &str) -> Option<glib::Variant> {
    match (id, name) {
        (ITEM_OPEN, "label") => Some(open_label(core).to_variant()),
        (ITEM_EXPAND, "toggle-state") => {
            Some(if snippets_expand_on(core) { 1i32 } else { 0i32 }.to_variant())
        }
        (ITEM_SEP1 | ITEM_SEP2 | ITEM_SEP3, "type") => Some("separator".to_variant()),
        _ => None,
    }
}

fn build_menu_layout(core: &Core) -> glib::Variant {
    let root_props = props_dict(&[("children-display", "submenu".to_variant())]);
    let child_ty = glib::VariantTy::new("(ia{sv}av)").expect("valid child tuple type");
    let empty_av = glib::Variant::array_from_iter_with_type(
        glib::VariantTy::VARIANT,
        std::iter::empty::<glib::Variant>(),
    );
    let mut children: Vec<glib::Variant> = build_menu_items(core)
        .into_iter()
        .map(|(id, props)| {
            let item = glib::Variant::tuple_from_iter([id.to_variant(), props, empty_av.clone()]);
            debug_assert_eq!(item.type_(), child_ty);
            item.to_variant()
        })
        .collect();
    let plugin_entries = crate::plugins_ui::tray_plugins::collect_entries(core);
    if !plugin_entries.is_empty() {
        children.push(
            glib::Variant::tuple_from_iter([999i32.to_variant(), sep_props(), empty_av.clone()])
                .to_variant(),
        );
        for entry in &plugin_entries {
            children.push(crate::plugins_ui::tray_plugins::build_dbusmenu_node(entry).to_variant());
        }
    }
    let children_av = glib::Variant::array_from_iter_with_type(glib::VariantTy::VARIANT, children);
    glib::Variant::tuple_from_iter([0i32.to_variant(), root_props, children_av])
}

fn build_group_props_variant(items: &[(i32, glib::Variant)]) -> glib::Variant {
    let ty = glib::VariantTy::new("(ia{sv})").expect("valid (ia{sv})");
    let children: Vec<glib::Variant> = items
        .iter()
        .map(|(id, props)| {
            let item = glib::Variant::tuple_from_iter([id.to_variant(), props.clone()]);
            debug_assert_eq!(item.type_(), ty);
            item
        })
        .collect();
    glib::Variant::array_from_iter_with_type(ty, children)
}

fn handle_menu_click(id: i32, core: Arc<Core>, data_dir: PathBuf) {
    match id {
        ITEM_OPEN => panel::with_app_state(|st| {
            let _ = st.toggle(None);
        }),
        ITEM_UP_NEXT => panel::with_app_state(|st| {
            crate::calendar::up_next::toggle(&st.app, Arc::clone(&st.core));
        }),
        ITEM_CLIPBOARD => show_scope(ActiveScope::Clipboard),
        ITEM_FILES => show_scope(ActiveScope::Files),
        ITEM_WINDOWS => show_scope(ActiveScope::OpenWindows),
        ITEM_QUICKLINKS => show_scope(ActiveScope::Quicklinks),
        ITEM_EXPAND => {
            let next = !snippets_expand_on(&core);
            let _ = core.setting_set("snippets.expand", if next { "true" } else { "false" });
            bump_menu();
        }
        ITEM_STAR => {
            actions::spawn_xdg_open_url(REPO_URL);
        }
        ITEM_DOCS => {
            actions::spawn_xdg_open_url(DOCS_URL);
        }
        ITEM_ISSUES => {
            actions::spawn_xdg_open_url(ISSUES_URL);
        }
        ITEM_SETTINGS => panel::with_app_state(|st| st.open_settings()),
        ITEM_LOGS => {
            let path = data_dir.to_string_lossy().into_owned();
            actions::spawn_xdg_open_url(&path);
        }
        ITEM_QUIT => panel::with_app_state(|st| {
            st.shutdown_workers();
            st.app.quit();
        }),
        other => {
            let _ = crate::plugins_ui::tray_plugins::handle_click(core, other);
        }
    }
}

fn show_scope(scope: ActiveScope) {
    panel::with_app_state(move |st| {
        if !st.is_visible {
            let _ = st.show(None);
        }
        if scope == ActiveScope::OpenWindows {
            st.window_sync.sync();
        }
        st.enter_scope(scope, "");
    });
}

/// Renders the Flash mark into SNI `IconPixmap` format (`a(iiay)`, ARGB32 network byte order).
pub fn render_icon_pixmap(dark: bool) -> Vec<(i32, i32, Vec<u8>)> {
    let (rgb, alpha) = if dark {
        (0xF5F5F7u32, 0.92)
    } else {
        (0x1C1C1Eu32, 0.90)
    };
    let Some(tex) = icons_machined::render_flash_mark(rgb, alpha, PIXMAP_SIZE) else {
        return Vec::new();
    };
    let w = tex.width();
    let h = tex.height();
    let stride = (w * 4) as usize;
    let mut bgra = vec![0u8; stride * h as usize];
    tex.download(&mut bgra, stride);
    let mut argb_be = Vec::with_capacity(bgra.len());
    for &[b, g, r, a] in bgra.as_chunks::<4>().0 {
        argb_be.extend_from_slice(&[a, r, g, b]);
    }
    vec![(w, h, argb_be)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_menu_layout_matches_dbusmenu_signature() {
        let dir = std::env::temp_dir().join(format!("flash-tray-sig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = flash_core::Core::new(flash_core::CoreConfig {
            data_dir: dir.clone(),
            ..Default::default()
        })
        .unwrap();
        let ret = glib::Variant::tuple_from_iter([1u32.to_variant(), build_menu_layout(&core)]);
        assert_eq!(ret.type_().as_str(), "(u(ia{sv}av))");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renders_non_empty_argb_icon_for_light_and_dark() {
        let dark = render_icon_pixmap(true);
        let light = render_icon_pixmap(false);
        assert_eq!(dark.len(), 1);
        assert_eq!(light.len(), 1);
        let (w, h, bytes) = &dark[0];
        assert_eq!(bytes.len(), (*w * *h * 4) as usize);
        assert!(bytes.as_chunks::<4>().0.iter().any(|px| px[0] > 0));
    }
}
