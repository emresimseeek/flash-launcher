//! Dynamic plugin menu-bar submenus rendered inside the StatusNotifierItem dbusmenu tray.

use flash_core::Core;
use flash_core::abi::{
    MenuItemKind, PLUGIN_FLAG_MENU_BAR, PLUGIN_FLAG_MENU_BAR_ON, PLUGIN_MENU_ITEM_FLAG_CHECKED,
    PLUGIN_MENU_ITEM_FLAG_DISABLED,
};
use gtk4::glib;
use gtk4::glib::prelude::ToVariant;

use crate::actions;
use crate::panel::{self, spawn_worker};
use crate::plugins_ui::decoders::{decode_plugin_menu, decode_plugins};

/// Base dbusmenu id for dynamic plugin submenus; leaves `1..=999` free for static tray items.
pub const PLUGIN_MENU_ID_BASE: i32 = 1000;
const PLUGIN_MENU_STRIDE: i32 = 256;
const MAX_TRAY_PLUGINS: usize = 32;
const MAX_ITEMS_PER_PLUGIN: usize = 250;

#[derive(Debug, Clone)]
pub struct TrayPluginEntry {
    pub menu_id: i32,
    pub plugin_id: String,
    pub label: String,
    pub items: Vec<TrayPluginMenuItem>,
}

#[derive(Debug, Clone)]
pub struct TrayPluginMenuItem {
    pub menu_id: i32,
    pub index: u32,
    pub snapshot: u32,
    pub kind: MenuItemKind,
    pub title: String,
    pub disabled: bool,
    pub checked: bool,
}

pub fn collect_entries(core: &Core) -> Vec<TrayPluginEntry> {
    let Ok(raw_plugins) = core.plugin_list() else {
        return Vec::new();
    };
    let plugins = decode_plugins(&raw_plugins);
    let mut out = Vec::new();
    for plugin in plugins {
        if out.len() >= MAX_TRAY_PLUGINS {
            break;
        }
        if !plugin.has_flag(PLUGIN_FLAG_MENU_BAR) || !plugin.has_flag(PLUGIN_FLAG_MENU_BAR_ON) {
            continue;
        }
        let slot = out.len() as i32;
        let base_id = PLUGIN_MENU_ID_BASE + slot * PLUGIN_MENU_STRIDE;
        let mut label = plugin.display_name().to_owned();
        let mut items = Vec::new();
        if let Ok(raw_menu) = core.plugin_menu(&plugin.id) {
            for (idx, item) in decode_plugin_menu(&raw_menu).into_iter().enumerate() {
                if idx == 0 && item.kind == MenuItemKind::Head {
                    if !item.title.trim().is_empty() {
                        label = item.title;
                    }
                    continue;
                }
                if items.len() >= MAX_ITEMS_PER_PLUGIN {
                    break;
                }
                let item_id = base_id + 1 + items.len() as i32;
                items.push(TrayPluginMenuItem {
                    menu_id: item_id,
                    index: idx as u32,
                    snapshot: item.snapshot,
                    kind: item.kind,
                    title: item.title,
                    disabled: item.flags & PLUGIN_MENU_ITEM_FLAG_DISABLED != 0,
                    checked: item.flags & PLUGIN_MENU_ITEM_FLAG_CHECKED != 0,
                });
            }
        }
        out.push(TrayPluginEntry {
            menu_id: base_id,
            plugin_id: plugin.id,
            label,
            items,
        });
    }
    out
}

pub fn build_dbusmenu_node(entry: &TrayPluginEntry) -> glib::Variant {
    let child_ty = glib::VariantTy::new("(ia{sv}av)").expect("valid child tuple type");
    let empty_av = glib::Variant::array_from_iter_with_type(
        glib::VariantTy::VARIANT,
        std::iter::empty::<glib::Variant>(),
    );
    let children: Vec<glib::Variant> = if entry.items.is_empty() {
        vec![
            glib::Variant::tuple_from_iter([
                (entry.menu_id + 255).to_variant(),
                props(&[
                    ("label", "Open Plugin".to_variant()),
                    ("enabled", true.to_variant()),
                ]),
                empty_av.clone(),
            ])
            .to_variant(),
        ]
    } else {
        entry
            .items
            .iter()
            .map(|item| {
                let p = match item.kind {
                    MenuItemKind::Separator => props(&[("type", "separator".to_variant())]),
                    MenuItemKind::Section => props(&[
                        ("label", item.title.as_str().to_variant()),
                        ("enabled", false.to_variant()),
                    ]),
                    _ => {
                        let mut kvs = vec![
                            ("label", item.title.as_str().to_variant()),
                            ("enabled", (!item.disabled).to_variant()),
                        ];
                        if item.checked {
                            kvs.push(("toggle-type", "checkmark".to_variant()));
                            kvs.push(("toggle-state", 1i32.to_variant()));
                        }
                        props(&kvs)
                    }
                };
                let tup = glib::Variant::tuple_from_iter([
                    item.menu_id.to_variant(),
                    p,
                    empty_av.clone(),
                ]);
                debug_assert_eq!(tup.type_(), child_ty);
                tup.to_variant()
            })
            .collect()
    };
    let children_av = glib::Variant::array_from_iter_with_type(glib::VariantTy::VARIANT, children);
    let sub_props = props(&[
        ("label", entry.label.as_str().to_variant()),
        ("enabled", true.to_variant()),
        ("children-display", "submenu".to_variant()),
    ]);
    glib::Variant::tuple_from_iter([entry.menu_id.to_variant(), sub_props, children_av])
}

pub fn is_plugin_menu_id(id: i32) -> bool {
    id >= PLUGIN_MENU_ID_BASE
}

pub fn on_about_to_show(core: &Core, id: i32) {
    if !is_plugin_menu_id(id) {
        return;
    }
    let entries = collect_entries(core);
    if let Some(entry) = entries.iter().find(|e| e.menu_id == id) {
        let _ = core.plugin_menu_opened(&entry.plugin_id);
    }
}

pub fn handle_click(core: std::sync::Arc<Core>, id: i32) -> bool {
    if !is_plugin_menu_id(id) {
        return false;
    }
    let entries = collect_entries(&core);
    for entry in entries {
        if id == entry.menu_id + 255 {
            let pid = entry.plugin_id;
            panel::with_app_state(move |st| {
                st.plugin_state.active_plugin_id = pid;
                if !st.is_visible {
                    let _ = st.show(None);
                }
                st.enter_scope(crate::input::ActiveScope::Plugin, "");
            });
            return true;
        }
        if let Some(item) = entry.items.iter().find(|it| it.menu_id == id) {
            if item.disabled {
                return true;
            }
            let pid = entry.plugin_id.clone();
            let snap = item.snapshot;
            let idx = item.index;
            spawn_worker("flash-plugin-menu-act", move || {
                match core.plugin_menu_activate(&pid, snap, idx) {
                    Ok(action) => {
                        glib::MainContext::default().invoke(move || {
                            panel::with_app_state(move |st| {
                                let display = gtk4::gdk::Display::default();
                                let outcome = actions::execute(action, display.as_ref());
                                st.apply_action_outcome(outcome, true);
                            });
                        });
                    }
                    Err(e) => panel::show_status_from_worker(format!("Menu action failed: {e}")),
                }
            });
            return true;
        }
    }
    false
}

fn props(entries: &[(&str, glib::Variant)]) -> glib::Variant {
    let builder = glib::VariantDict::new(None);
    for (k, v) in entries {
        builder.insert_value(k, v);
    }
    builder.end()
}
