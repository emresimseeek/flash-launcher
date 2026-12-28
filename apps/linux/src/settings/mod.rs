//! Settings window shell: macOS-matched floating glass sidebar, custom traffic lights,
//! back/forward history capsule, live theme/accent updates, and external `config.toml` reload.

pub mod autostart;
mod core_config;
pub mod css;
pub mod icons;
pub mod kit;
pub mod lists;
pub mod pages;
pub mod palette;
pub mod portal;
pub mod routing;
pub mod store;
pub mod toml_frag;
mod window;

pub use self::core_config::new_core;
pub use self::routing::{SettingsFocus, SettingsPage, SettingsTarget};

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use flash_core::Core;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, EventControllerKey, Image, Label, Orientation,
    Overlay, PolicyType, ScrolledWindow, Widget, Window, WindowHandle,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use self::window::build_window;
use crate::icons::{CommandIcon, IconCache};
use crate::monitor;
use crate::settings::kit::SheetHost;
use crate::settings::store::SettingStore;
use crate::theme::{self, AccentChoice, ThemeChoice};
use crate::tokens;

type ThemeChangedFn = Box<dyn Fn(bool)>;

/// Shared state passed to every page builder.
pub struct SettingsContext {
    pub core: Arc<Core>,
    pub store: SettingStore,
    pub icons: Rc<IconCache>,
    pub window: Window,
    pub sheets: Rc<SheetHost>,
    pub active_page: Cell<SettingsPage>,
    pending_target: RefCell<Option<SettingsTarget>>,
    back_stack: RefCell<Vec<SettingsPage>>,
    forward_stack: RefCell<Vec<SettingsPage>>,
    page_container: GtkBox,
    back_btn: Button,
    forward_btn: Button,
    sidebar_rows: RefCell<Vec<(SettingsPage, Button, Image)>>,
    theme_changed_cb: RefCell<Option<ThemeChangedFn>>,
    rebuilding: Cell<bool>,
}

impl SettingsContext {
    pub fn take_pending_target(&self, page: SettingsPage) -> Option<SettingsTarget> {
        let mut slot = self.pending_target.borrow_mut();
        if slot.as_ref().is_some_and(|t| t.page == page) {
            slot.take()
        } else {
            None
        }
    }

    pub fn navigate_to(self: &Rc<Self>, page: SettingsPage) {
        let prev = self.active_page.get();
        if prev == page {
            return;
        }
        if prev == SettingsPage::ThemeStudio {
            theme::clear_studio_preview();
        }
        self.back_stack.borrow_mut().push(prev);
        self.forward_stack.borrow_mut().clear();
        self.active_page.set(page);
        self.refresh_chrome();
        self.rebuild_current_page();
    }

    pub fn go_back(self: &Rc<Self>) {
        let Some(target) = self.back_stack.borrow_mut().pop() else {
            return;
        };
        let prev = self.active_page.get();
        if prev == SettingsPage::ThemeStudio && target != SettingsPage::ThemeStudio {
            theme::clear_studio_preview();
        }
        self.forward_stack.borrow_mut().push(prev);
        self.active_page.set(target);
        self.refresh_chrome();
        self.rebuild_current_page();
    }

    pub fn go_forward(self: &Rc<Self>) {
        let Some(target) = self.forward_stack.borrow_mut().pop() else {
            return;
        };
        let prev = self.active_page.get();
        if prev == SettingsPage::ThemeStudio && target != SettingsPage::ThemeStudio {
            theme::clear_studio_preview();
        }
        self.back_stack.borrow_mut().push(prev);
        self.active_page.set(target);
        self.refresh_chrome();
        self.rebuild_current_page();
    }

    pub fn apply_theme(
        self: &Rc<Self>,
        choice: ThemeChoice,
        accent: AccentChoice,
        system_dark: bool,
    ) {
        let prev_dark = theme::current_palette().dark;
        let palette = theme::apply(choice, accent, system_dark);
        if palette.dark != prev_dark {
            self.refresh_sidebar_icons(palette.dark);
            self.refresh_nav_icons();
        }
        if let Some(cb) = self.theme_changed_cb.borrow().as_ref() {
            cb(palette.dark);
        }
    }

    pub fn item_titles(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Ok(bytes) = self.core.command_list() {
            for cmd in lists::decode_commands(&bytes) {
                map.insert(cmd.item_key, cmd.title);
            }
        }
        if let Ok(links) = self.core.quicklinks() {
            for ql in links {
                map.insert(format!("quicklinks:{}", ql.id), ql.name);
            }
        }
        map
    }

    pub fn rebuild_current_page(self: &Rc<Self>) {
        if self.rebuilding.replace(true) {
            return;
        }
        self.sheets.dismiss();
        while let Some(child) = self.page_container.first_child() {
            self.page_container.remove(&child);
        }
        let page = self.active_page.get();
        let widget = build_page(self, page);
        self.page_container.append(&widget);
        self.rebuilding.set(false);
    }

    fn refresh_chrome(&self) {
        let active = self.active_page.get();
        for (page, btn, _) in self.sidebar_rows.borrow().iter() {
            if *page == active {
                btn.add_css_class("selected");
            } else {
                btn.remove_css_class("selected");
            }
        }
        self.back_btn
            .set_sensitive(!self.back_stack.borrow().is_empty());
        self.forward_btn
            .set_sensitive(!self.forward_stack.borrow().is_empty());
    }

    fn refresh_sidebar_icons(&self, dark: bool) {
        for (page, _, img) in self.sidebar_rows.borrow().iter() {
            if SettingsPage::CORE_PAGES.contains(page)
                && let Some(tex) =
                    icons::mono_sidebar_icon(page.slug(), dark, css::SIDEBAR_ICON_SIZE as i32)
            {
                img.set_paintable(Some(&tex));
            }
        }
    }

    fn refresh_nav_icons(&self) {
        let p = theme::current_palette();
        if let Some(img) = self
            .back_btn
            .child()
            .and_then(|c| c.downcast::<Image>().ok())
            && let Some(tex) = icons::ui_glyph_texture("chevron-left", p.text_primary, 1.0, 12)
        {
            img.set_paintable(Some(&tex));
        }
        if let Some(img) = self
            .forward_btn
            .child()
            .and_then(|c| c.downcast::<Image>().ok())
            && let Some(tex) = icons::ui_glyph_texture("chevron-right", p.text_primary, 1.0, 12)
        {
            img.set_paintable(Some(&tex));
        }
    }
}

fn build_page(ctx: &Rc<SettingsContext>, page: SettingsPage) -> Widget {
    match page {
        SettingsPage::Account => pages::account::build(ctx),
        SettingsPage::General => pages::general::build(ctx),
        SettingsPage::Shortcuts => pages::shortcuts::build(ctx),
        SettingsPage::Advanced => pages::advanced::build(ctx),
        SettingsPage::ImportExport => pages::import_export::build(ctx),
        SettingsPage::Search
        | SettingsPage::Clipboard
        | SettingsPage::Snippets
        | SettingsPage::Quicklinks
        | SettingsPage::Files
        | SettingsPage::WindowManagement
        | SettingsPage::Timers
        | SettingsPage::Calendar
        | SettingsPage::Widgets
        | SettingsPage::Dictation
        | SettingsPage::ThemeStudio
        | SettingsPage::Fallbacks
        | SettingsPage::Integrations
        | SettingsPage::AppActions
        | SettingsPage::Plugins
        | SettingsPage::Store => build_extension_page(ctx, page),
    }
}

fn build_extension_page(ctx: &Rc<SettingsContext>, page: SettingsPage) -> Widget {
    let wrap = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::CARD_GAP as i32)
        .hexpand(true)
        .vexpand(true)
        .build();

    // Matches `StitchExtensionsTab`: Plugins uses a split master-detail layout without the top banner.
    if page != SettingsPage::Plugins {
        let dark = theme::current_palette().dark;
        let icon = sidebar_icon_widget(&ctx.icons, page, dark, css::MODULE_ICON_BOX);
        let header_card = kit::module_header_card(&icon, page.title(), page.description());

        let head_wrap = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .hexpand(true)
            .halign(Align::Center)
            .margin_start(css::DETAIL_PAD_H as i32)
            .margin_end(css::DETAIL_PAD_H as i32)
            .build();
        head_wrap.append(&kit::capped_box(css::GENERAL_MAX_WIDTH, &header_card));
        wrap.append(&head_wrap);
    }

    let body = match page {
        SettingsPage::Search => pages::search::build(ctx),
        SettingsPage::Clipboard => pages::clipboard::build(ctx),
        SettingsPage::Snippets => pages::snippets::build(ctx),
        SettingsPage::Quicklinks => pages::quicklinks::build(ctx),
        SettingsPage::Files => pages::files::build(ctx),
        SettingsPage::WindowManagement => pages::window_management::build(ctx),
        SettingsPage::Timers => pages::timers::build(ctx),
        SettingsPage::Calendar => pages::calendar::build(ctx),
        SettingsPage::Widgets => pages::widgets::build(ctx),
        SettingsPage::Dictation => crate::dictation::settings::build(ctx),
        SettingsPage::ThemeStudio => pages::theme_studio::build(ctx),
        SettingsPage::Fallbacks => pages::fallbacks::build(ctx),
        SettingsPage::Integrations => crate::integrations::settings_page::build(ctx),
        SettingsPage::AppActions => pages::app_actions::build(ctx),
        SettingsPage::Plugins => pages::plugins::build(ctx),
        SettingsPage::Store => pages::store::build(ctx),
        _ => unreachable!(),
    };
    body.set_vexpand(true);
    wrap.append(&body);
    wrap.upcast()
}

/// Builds sidebar icon texture for any active page.
pub fn sidebar_icon_widget(
    icons_cache: &IconCache,
    page: SettingsPage,
    dark: bool,
    size: i32,
) -> Image {
    let img = Image::builder()
        .pixel_size(size)
        .width_request(size)
        .height_request(size)
        .valign(Align::Center)
        .build();
    let tex = match page {
        SettingsPage::Account => icons::avatar_orb_texture(size),
        SettingsPage::General
        | SettingsPage::Shortcuts
        | SettingsPage::Advanced
        | SettingsPage::ImportExport => icons::mono_sidebar_icon(page.slug(), dark, size),
        SettingsPage::Search => icons::search_tile_texture(size),
        SettingsPage::Clipboard => icons_cache.command_texture(CommandIcon::Clipboard, size),
        SettingsPage::Snippets => icons_cache.command_texture(CommandIcon::Snippets, size),
        SettingsPage::Quicklinks => icons_cache.command_texture(CommandIcon::Quicklinks, size),
        SettingsPage::Files => icons_cache.command_texture(CommandIcon::Files, size),
        SettingsPage::WindowManagement => icons_cache.command_texture(CommandIcon::Windows, size),
        SettingsPage::Timers => icons_cache.command_texture(CommandIcon::Timers, size),
        SettingsPage::Calendar => icons_cache.command_texture(CommandIcon::Calendar, size),
        SettingsPage::Widgets => icons::widgets_tile_texture(size),
        SettingsPage::Dictation => icons::waveform_tile_texture(size),
        SettingsPage::ThemeStudio => icons::theme_studio_tile_texture(size),
        SettingsPage::Fallbacks => icons::fallbacks_tile_texture(size),
        SettingsPage::Integrations => icons::integrations_tile_texture(size),
        SettingsPage::AppActions => icons::app_actions_tile_texture(size),
        SettingsPage::Plugins | SettingsPage::Store => {
            icons_cache.command_texture(CommandIcon::Store, size)
        }
    };
    if let Some(t) = tex {
        img.set_paintable(Some(&t));
    }
    img
}

thread_local! {
    static OPEN_SETTINGS: RefCell<Option<Rc<SettingsContext>>> = const { RefCell::new(None) };
    static PORTAL_WATCHED: Cell<bool> = const { Cell::new(false) };
}

/// Initializes display theme from core (or explicit polarity in screenshot mode).
pub fn install_panel_theme(core: &Arc<Core>, fallback_dark: bool, screenshot_mode: bool) -> bool {
    if let Some(display) = gdk::Display::default() {
        let blurred = screenshot_mode || theme::has_background_blur(&display);
        if screenshot_mode {
            theme::install(&display, fallback_dark, blurred);
        } else {
            init_theme_from_core(&display, core, blurred, |d| {
                crate::tray::set_dark(d);
                crate::panel::APP_STATE.with(|s| {
                    if let Some(rc) = s.borrow().clone()
                        && let Ok(st) = rc.try_borrow()
                    {
                        refresh_search_mark(&st.panel, &st.icons, d);
                    }
                });
            });
        }
    }
    theme::current_palette().dark
}

/// Opens Settings wired to update the launcher panel's search mark on theme polarity changes.
pub fn open_with_panel(app: &Application, core: &Arc<Core>) {
    open_with_panel_at(
        app,
        core,
        SettingsTarget {
            page: SettingsPage::General,
            item: None,
            focus: SettingsFocus::None,
        },
    );
}

/// Opens Settings on `target.page` and selects or opens the requested item editor.
pub fn open_with_panel_at(app: &Application, core: &Arc<Core>, target: SettingsTarget) {
    let icons = Rc::new(IconCache::new());
    open(app, Arc::clone(core), icons, Some(target), |d| {
        crate::panel::APP_STATE.with(|s| {
            if let Some(rc) = s.borrow().clone()
                && let Ok(st) = rc.try_borrow()
            {
                refresh_search_mark(&st.panel, &st.icons, d);
            }
        });
    });
}

/// Rebuilds an open Settings window when an external subsystem (`plugins`, `store`, `account`) changes.
pub fn notify_external_change(topic: &'static str) {
    glib::idle_add_local_once(move || {
        OPEN_SETTINGS.with(|slot| {
            if let Some(ctx) = slot.borrow().clone() {
                let page = ctx.active_page.get();
                let should_reload = match topic {
                    "plugins" => page == SettingsPage::Plugins,
                    "store" => page == SettingsPage::Store,
                    "account" => page == SettingsPage::Account,
                    "dictation" => page == SettingsPage::Dictation,
                    "studio" => matches!(
                        page,
                        SettingsPage::ThemeStudio | SettingsPage::Widgets | SettingsPage::Account
                    ),
                    _ => false,
                };
                if should_reload {
                    ctx.rebuild_current_page();
                }
            }
        });
    });
}

/// Refreshes theme and open settings page after a `config.toml` change event.
/// Defers widget rebuild to idle so GTK signals cannot re-enter the caller's panel borrow.
pub fn on_settings_changed(section: &str, core: &Arc<Core>, panel: &GtkBox, icons: &IconCache) {
    if section == "ui" {
        let store = SettingStore::new(Arc::clone(core));
        let choice = ThemeChoice::from_setting(&store.get_string("ui.theme"));
        let accent = AccentChoice::from_setting(&store.get_string("ui.accent"));
        let (_, _, sys_dark) = theme::current_choice();
        let prev_dark = theme::current_palette().dark;
        let palette = theme::apply(choice, accent, sys_dark);
        if palette.dark != prev_dark {
            refresh_search_mark(panel, icons, palette.dark);
            crate::tray::set_dark(palette.dark);
            crate::plugins_ui::sync_plugin_env(core, palette.dark);
        }
    }
    glib::idle_add_local_once(|| {
        OPEN_SETTINGS.with(|slot| {
            if let Some(ctx) = slot.borrow().clone() {
                let palette = theme::current_palette();
                ctx.refresh_sidebar_icons(palette.dark);
                ctx.refresh_nav_icons();
                ctx.rebuild_current_page();
            }
        });
    });
}

fn refresh_search_mark(panel: &GtkBox, icons: &IconCache, dark: bool) {
    let sz = tokens::launcher::SEARCH_ICON_SIZE as i32;
    if let Some(img) = panel
        .first_child()
        .and_then(|r| r.first_child())
        .and_then(|w| w.downcast::<Image>().ok())
        && let Some(tex) = icons.search_mark_texture(dark, sz)
    {
        img.set_paintable(Some(&tex));
    }
}

/// Loads `[ui] theme` and `[ui] accent` from `core` and applies them immediately, subscribing
/// once to `org.freedesktop.appearance` `color-scheme` changes through the settings portal.
pub fn init_theme_from_core(
    display: &gdk::Display,
    core: &Arc<Core>,
    blurred: bool,
    on_dark_changed: impl Fn(bool) + 'static,
) {
    let store = SettingStore::new(Arc::clone(core));
    let choice = ThemeChoice::from_setting(&store.get_string("ui.theme"));
    let accent = AccentChoice::from_setting(&store.get_string("ui.accent"));
    let system_dark = portal::query_prefer_dark().unwrap_or(true);
    theme::install_choice(display, choice, accent, system_dark, blurred);
    sync_studio_theme_from_core(core);

    if !PORTAL_WATCHED.replace(true) {
        let on_dark_rc = Rc::new(on_dark_changed);
        let on_dark_cb = on_dark_rc.clone();
        portal::watch(move |new_sys_dark| {
            let (cur_theme, cur_accent, _) = theme::current_choice();
            let prev_dark = theme::current_palette().dark;
            let palette = theme::apply(cur_theme, cur_accent, new_sys_dark);
            if palette.dark != prev_dark {
                on_dark_cb(palette.dark);
            }
            OPEN_SETTINGS.with(|slot| {
                if let Some(ctx) = slot.borrow().clone() {
                    if palette.dark != prev_dark {
                        ctx.refresh_sidebar_icons(palette.dark);
                        ctx.refresh_nav_icons();
                    }
                    if cur_theme == ThemeChoice::System {
                        ctx.rebuild_current_page();
                    }
                }
            });
        });
    }
}

/// Loads and applies the persisted active custom `.flashtheme` from `core.studio_state_json()`.
pub fn sync_studio_theme_from_core(core: &Arc<Core>) {
    let studio = core
        .studio_state_json()
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| v.get("themes")?.get("active_resolved").cloned())
        .and_then(|r| theme::StudioPalette::from_json(&r));
    let prev_dark = theme::current_palette().dark;
    let next = theme::apply_studio_active(studio);
    if next.dark != prev_dark {
        crate::tray::set_dark(next.dark);
        crate::plugins_ui::sync_plugin_env(core, next.dark);
    }
}

/// Opens the Settings window (or brings the existing one to the front), optionally navigating
/// to `target`.
pub fn open(
    app: &Application,
    core: Arc<Core>,
    icons_cache: Rc<IconCache>,
    target: Option<SettingsTarget>,
    on_dark_changed: impl Fn(bool) + 'static,
) {
    let existing = OPEN_SETTINGS.with(|slot| slot.borrow().clone());
    if let Some(ctx) = existing {
        if let Some(t) = target {
            let target_page = t.page;
            *ctx.pending_target.borrow_mut() = Some(t);
            if ctx.active_page.get() == target_page {
                ctx.rebuild_current_page();
            } else {
                ctx.navigate_to(target_page);
            }
        }
        ctx.window.present();
        return;
    }
    let initial_page = target.as_ref().map_or(SettingsPage::General, |t| t.page);
    let ctx = build_window(
        app,
        core,
        icons_cache,
        initial_page,
        None,
        false,
        None,
        Some(Box::new(on_dark_changed)),
        target,
    );
    match ctx {
        Ok(ctx) => {
            ctx.window.present();
            OPEN_SETTINGS.with(|slot| {
                *slot.borrow_mut() = Some(ctx);
            });
        }
        Err(e) => {
            eprintln!("flash-linux: failed to open settings window: {e}");
        }
    }
}

/// Opens Settings in a layer-shell host window on a named monitor (development/screenshot only).
pub fn run_host(
    app: &Application,
    core: Arc<Core>,
    monitor_name: &str,
    page: SettingsPage,
    dark_override: Option<bool>,
    accent_override: Option<AccentChoice>,
    size_override: Option<(i32, i32)>,
) -> Result<(), String> {
    if let Some(display) = gdk::Display::default() {
        let choice = match dark_override {
            Some(true) => ThemeChoice::Default,
            Some(false) => ThemeChoice::Light,
            None => {
                let s = SettingStore::new(Arc::clone(&core));
                ThemeChoice::from_setting(&s.get_string("ui.theme"))
            }
        };
        let accent = accent_override.unwrap_or_else(|| {
            let s = SettingStore::new(Arc::clone(&core));
            AccentChoice::from_setting(&s.get_string("ui.accent"))
        });
        let sys_dark = portal::query_prefer_dark().unwrap_or(true);
        let blurred = theme::has_background_blur(&display);
        theme::install_choice(&display, choice, accent, sys_dark, blurred);
    }

    let icons_cache = Rc::new(IconCache::new());
    let ctx = build_window(
        app,
        core,
        icons_cache,
        page,
        Some(monitor_name),
        true,
        size_override,
        None,
        None,
    )?;
    ctx.window.present();
    OPEN_SETTINGS.with(|slot| {
        *slot.borrow_mut() = Some(ctx);
    });
    Ok(())
}
