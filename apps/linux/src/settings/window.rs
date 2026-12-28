//! Builds the Settings window: sidebar, traffic lights, history capsule and page host.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_window(
    app: &Application,
    core: Arc<Core>,
    icons_cache: Rc<IconCache>,
    initial_page: SettingsPage,
    monitor_name: Option<&str>,
    layer_host: bool,
    size_override: Option<(i32, i32)>,
    on_dark_changed: Option<ThemeChangedFn>,
    initial_target: Option<SettingsTarget>,
) -> Result<Rc<SettingsContext>, String> {
    let (host_w, host_h) = size_override.unwrap_or((css::WINDOW_WIDTH, css::WINDOW_HEIGHT));
    let window = Window::builder()
        .application(app)
        .title("Flash Settings")
        .decorated(false)
        .resizable(!layer_host)
        .default_width(host_w)
        .default_height(host_h)
        .css_classes(["flash-settings-window"])
        .build();

    if layer_host {
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("flash-settings-host"));
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);
        window.set_exclusive_zone(-1);
        if let Some(display) = gdk::Display::default() {
            let info = monitor::resolve_monitor(&display, monitor_name)?;
            window.set_monitor(Some(&info.monitor));
            window.set_default_size(info.out_width, info.out_height);
        }
    }

    let shell = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(0)
        // GTK4 includes CSS borders in width_request/height_request; match the exact outer size.
        .width_request(if layer_host {
            host_w
        } else {
            tokens::settings::WIDTH as i32
        })
        .height_request(if layer_host {
            host_h
        } else {
            tokens::settings::HEIGHT as i32
        })
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(["flash-settings-shell"])
        .build();
    if layer_host {
        shell.set_halign(Align::Center);
        shell.set_valign(Align::Center);
    }

    let overlay = Overlay::builder()
        .hexpand(!layer_host)
        .vexpand(!layer_host)
        .halign(if layer_host {
            Align::Center
        } else {
            Align::Fill
        })
        .valign(if layer_host {
            Align::Center
        } else {
            Align::Fill
        })
        .build();
    if layer_host {
        shell.set_hexpand(false);
        shell.set_vexpand(false);
        overlay.set_size_request(host_w, host_h);
    }
    overlay.set_child(Some(&shell));

    if layer_host {
        let backdrop = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        backdrop.append(&overlay);
        window.set_child(Some(&backdrop));
    } else {
        window.set_child(Some(&overlay));
    }

    let dark = theme::current_palette().dark;
    let sheets = SheetHost::new(overlay);

    // Sidebar
    let sidebar = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        // GTK4 includes CSS margin-left in width_request, so add SIDEBAR_INSET to keep the glass card 232 px wide.
        .width_request((css::SIDEBAR_WIDTH + css::SIDEBAR_INSET) as i32)
        .hexpand(false)
        .vexpand(true)
        .css_classes(["flash-settings-sidebar"])
        .build();

    // Traffic lights inside WindowHandle so dragging moves the window.
    let traffic_bar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::TRAFFIC_LIGHT_GAP as i32)
        .valign(Align::Center)
        .css_classes(["flash-traffic-bar"])
        .build();
    let close_btn = Button::builder()
        .tooltip_text("Close")
        .valign(Align::Center)
        .css_classes(["flash-traffic-btn", "close"])
        .build();
    let min_btn = Button::builder()
        .tooltip_text("Minimize")
        .valign(Align::Center)
        .css_classes(["flash-traffic-btn", "minimize"])
        .build();
    let max_btn = Button::builder()
        .tooltip_text("Maximize")
        .valign(Align::Center)
        .css_classes(["flash-traffic-btn", "maximize"])
        .build();
    {
        let w = window.clone();
        close_btn.connect_clicked(move |_| w.close());
    }
    {
        let w = window.clone();
        min_btn.connect_clicked(move |_| w.minimize());
    }
    {
        let w = window.clone();
        max_btn.connect_clicked(move |_| {
            if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        });
    }
    traffic_bar.append(&close_btn);
    traffic_bar.append(&min_btn);
    traffic_bar.append(&max_btn);
    let traffic_handle = WindowHandle::builder().child(&traffic_bar).build();
    sidebar.append(&traffic_handle);

    let sidebar_list = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(css::SIDEBAR_ROW_GAP as i32)
        .css_classes(["flash-sidebar-list"])
        .build();

    // Interactive Account header row (`SettingsSidebar.swift` accountRow -> SettingsPage::Account).
    let account_btn = Button::builder()
        .margin_bottom(css::ACCOUNT_BOTTOM_GAP as i32)
        .css_classes(if initial_page == SettingsPage::Account {
            vec!["flash-sidebar-row", "selected"]
        } else {
            vec!["flash-sidebar-row"]
        })
        .build();
    let account = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SIDEBAR_ICON_LABEL_GAP as i32)
        .valign(Align::Center)
        .css_classes(["flash-sidebar-account"])
        .build();
    let avatar = Image::builder()
        .pixel_size(css::ACCOUNT_AVATAR as i32)
        .width_request(css::ACCOUNT_AVATAR as i32)
        .height_request(css::ACCOUNT_AVATAR as i32)
        .valign(Align::Center)
        .build();
    if let Some(tex) = icons::avatar_orb_texture(css::ACCOUNT_AVATAR as i32) {
        avatar.set_paintable(Some(&tex));
    }
    let acc_text = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(1)
        .valign(Align::Center)
        .build();
    acc_text.append(
        &Label::builder()
            .label("Flash Account")
            .xalign(0.0)
            .css_classes(["flash-sidebar-account-name"])
            .build(),
    );
    acc_text.append(
        &Label::builder()
            .label("Account")
            .xalign(0.0)
            .css_classes(["flash-sidebar-account-sub"])
            .build(),
    );
    account.append(&avatar);
    account.append(&acc_text);
    account_btn.set_child(Some(&account));
    sidebar_list.append(&account_btn);

    let mut sidebar_rows: Vec<(SettingsPage, Button, Image)> =
        vec![(SettingsPage::Account, account_btn, avatar)];
    let add_sidebar_row =
        |page: SettingsPage, list: &GtkBox, rows: &mut Vec<(SettingsPage, Button, Image)>| {
            let btn = Button::builder()
                .css_classes(if page == initial_page {
                    vec!["flash-sidebar-row", "selected"]
                } else {
                    vec!["flash-sidebar-row"]
                })
                .build();
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(css::SIDEBAR_ICON_LABEL_GAP as i32)
                .valign(Align::Center)
                .hexpand(true)
                .build();
            let icon = sidebar_icon_widget(&icons_cache, page, dark, css::SIDEBAR_ICON_SIZE as i32);
            let lbl = Label::builder()
                .label(page.title())
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-sidebar-row-label"])
                .build();
            row.append(&icon);
            row.append(&lbl);
            btn.set_child(Some(&row));
            list.append(&btn);
            rows.push((page, btn, icon));
        };

    for &page in SettingsPage::CORE_PAGES {
        add_sidebar_row(page, &sidebar_list, &mut sidebar_rows);
    }
    let spacer = GtkBox::builder()
        .height_request((css::SIDEBAR_GROUP_GAP - css::SIDEBAR_ROW_GAP * 2.0) as i32)
        .build();
    sidebar_list.append(&spacer);
    for &page in SettingsPage::EXTENSION_PAGES {
        add_sidebar_row(page, &sidebar_list, &mut sidebar_rows);
    }

    let sidebar_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .overlay_scrolling(true)
        .vexpand(true)
        .css_classes(["flash-sidebar-scroll"])
        .child(&sidebar_list)
        .build();
    sidebar.append(&sidebar_scroll);
    shell.append(&sidebar);

    // Detail pane
    let detail = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();

    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .valign(Align::Center)
        .css_classes(["flash-settings-header"])
        .build();
    let capsule = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .valign(Align::Center)
        .css_classes(["flash-nav-capsule"])
        .build();
    let pal = theme::current_palette();
    let back_btn = Button::builder()
        .sensitive(false)
        .tooltip_text("Back")
        .css_classes(["flash-nav-btn"])
        .build();
    let back_img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("chevron-left", pal.text_primary, 1.0, 12) {
        back_img.set_paintable(Some(&tex));
    }
    back_btn.set_child(Some(&back_img));

    let sep = GtkBox::builder()
        .valign(Align::Center)
        .css_classes(["flash-nav-sep"])
        .build();

    let forward_btn = Button::builder()
        .sensitive(false)
        .tooltip_text("Forward")
        .css_classes(["flash-nav-btn"])
        .build();
    let fwd_img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = icons::ui_glyph_texture("chevron-right", pal.text_primary, 1.0, 12) {
        fwd_img.set_paintable(Some(&tex));
    }
    forward_btn.set_child(Some(&fwd_img));

    capsule.append(&back_btn);
    capsule.append(&sep);
    capsule.append(&forward_btn);
    header.append(&capsule);
    let header_drag = WindowHandle::builder().child(&header).hexpand(true).build();
    detail.append(&header_drag);

    let page_container = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .overflow(gtk4::Overflow::Hidden)
        .build();
    page_container.set_layout_manager(Some(kit::NoPropagateLayout::new()));
    detail.append(&page_container);
    shell.append(&detail);

    let store = SettingStore::new(Arc::clone(&core));
    let ctx = Rc::new(SettingsContext {
        core,
        store,
        icons: icons_cache,
        window: window.clone(),
        sheets,
        active_page: Cell::new(initial_page),
        pending_target: RefCell::new(initial_target),
        back_stack: RefCell::new(Vec::new()),
        forward_stack: RefCell::new(Vec::new()),
        page_container,
        back_btn: back_btn.clone(),
        forward_btn: forward_btn.clone(),
        sidebar_rows: RefCell::new(sidebar_rows),
        theme_changed_cb: RefCell::new(on_dark_changed),
        rebuilding: Cell::new(false),
    });

    // Connect sidebar buttons.
    for (page, btn, _) in ctx.sidebar_rows.borrow().iter() {
        let page = *page;
        let ctx_c = ctx.clone();
        btn.connect_clicked(move |_| ctx_c.navigate_to(page));
    }
    {
        let ctx_c = ctx.clone();
        back_btn.connect_clicked(move |_| ctx_c.go_back());
    }
    {
        let ctx_c = ctx.clone();
        forward_btn.connect_clicked(move |_| ctx_c.go_forward());
    }

    // Esc / Ctrl+W closes the window (or active sheet first).
    let key_ctrl = EventControllerKey::new();
    {
        let ctx_c = ctx.clone();
        let w = window.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            if keyval == gdk::Key::Escape {
                if ctx_c.sheets.is_open() {
                    ctx_c.sheets.dismiss();
                } else {
                    w.close();
                }
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == gdk::Key::w || keyval == gdk::Key::W) {
                w.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    window.connect_close_request(|_| {
        theme::clear_studio_preview();
        OPEN_SETTINGS.with(|slot| {
            *slot.borrow_mut() = None;
        });
        glib::Propagation::Proceed
    });

    ctx.rebuild_current_page();
    Ok(ctx)
}
