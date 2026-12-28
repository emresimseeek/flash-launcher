//! Fullscreen layer-shell Quick Capture overlay supporting area, instant-copy, window, screen,
//! and OCR text modes with vector annotations, pixelation redaction, undo/redo, copy, save, and pin.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    DrawingArea, Entry, EventControllerKey, EventControllerMotion, Fixed, GestureClick,
    GestureDrag, Overlay, Window,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use super::CaptureMode;
use super::draw::{Point, Rect, apply_pixelation_argb32, encode_surface_png};
use super::model::{
    AnnotationKind, BLUR_BLOCK_SIZE_PX, BLUR_MIN_BLOCK_SIZE_PX, NUDGE_LARGE_PT, NUDGE_SMALL_PT,
    QuickCaptureActionButton, QuickCaptureHandle, QuickCaptureModel, QuickCaptureTool,
    TEXT_EDITOR_HEIGHT, TEXT_EDITOR_MIN_WIDTH, THICKNESS_STEP, ToolbarLayout, ToolbarRole,
};
use super::overlay_render::{draw_annotation, render_overlay};
use crate::panel::{show_status_from_worker, spawn_worker, with_app_state};
use crate::settings::palette::ResolvedPalette;
use crate::theme;

#[derive(Clone, Copy)]
enum DragMode {
    None,
    Select,
    Move,
    Resize,
    Annotate,
}

pub(super) struct OverlayState {
    window: Window,
    area: DrawingArea,
    fixed: Fixed,
    text_entry: Entry,
    pending_text_origin: Option<Point>,
    pub(super) mode: CaptureMode,
    pub(super) palette: ResolvedPalette,
    pub(super) surface: cairo::ImageSurface,
    pub(super) img_w: i32,
    pub(super) img_h: i32,
    pub(super) canvas_w: f64,
    pub(super) canvas_h: f64,
    pub(super) model: QuickCaptureModel,
    window_rects: Vec<Rect>,
    pub(super) hovered_window: Option<Rect>,
    pub(super) hovered_handle: Option<QuickCaptureHandle>,
    pub(super) hovered_target: Option<ToolbarRole>,
    cursor: Point,
    drag_mode: DragMode,
    drag_start: Point,
    pub(super) last_layout: Option<ToolbarLayout>,
    pub(super) blur_cache: Option<(usize, cairo::ImageSurface)>,
}

/// Keeps a reference to the active Quick Capture overlay window so it can be closed on quit.
#[derive(Clone)]
pub struct QuickCaptureHandleGuard {
    window: Window,
}

impl QuickCaptureHandleGuard {
    pub fn close(&self) {
        self.window.close();
    }
}

/// Opens the frozen-screen Quick Capture overlay on `monitor` (in logical dimensions `out_w x out_h`).
#[allow(clippy::too_many_arguments)]
pub fn open_overlay(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    out_w: i32,
    out_h: i32,
    mode: CaptureMode,
    surface: cairo::ImageSurface,
    window_rects: Vec<Rect>,
) -> QuickCaptureHandleGuard {
    let img_w = surface.width();
    let img_h = surface.height();
    let canvas_w = f64::from(out_w.max(1));
    let canvas_h = f64::from(out_h.max(1));
    let palette = theme::current_palette();

    let window = Window::builder()
        .application(app)
        .title("Flash Quick Capture")
        .decorated(false)
        .resizable(false)
        .css_classes(["flash-capture-window"])
        .build();

    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("flash-capture"));
    window.set_monitor(Some(monitor));
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Left, true);
    window.set_anchor(Edge::Right, true);
    window.set_exclusive_zone(-1);
    window.set_default_size(out_w.max(1), out_h.max(1));

    let root = Overlay::new();
    let area = DrawingArea::builder()
        .content_width(out_w.max(1))
        .content_height(out_h.max(1))
        .hexpand(true)
        .vexpand(true)
        .can_focus(true)
        .build();
    root.set_child(Some(&area));

    let fixed = Fixed::new();
    let text_entry = Entry::builder()
        .width_request(TEXT_EDITOR_MIN_WIDTH as i32)
        .height_request(TEXT_EDITOR_HEIGHT as i32)
        .css_classes(["flash-capture-text-entry"])
        .visible(false)
        .build();
    fixed.put(&text_entry, 0.0, 0.0);
    root.add_overlay(&fixed);
    root.set_measure_overlay(&fixed, false);

    window.set_child(Some(&root));

    let mut model = QuickCaptureModel::new(canvas_w, canvas_h);
    if mode == CaptureMode::Screen {
        model.select_full_screen();
    }

    let state = Rc::new(RefCell::new(OverlayState {
        window: window.clone(),
        area: area.clone(),
        fixed,
        text_entry: text_entry.clone(),
        pending_text_origin: None,
        mode,
        palette,
        surface,
        img_w,
        img_h,
        canvas_w,
        canvas_h,
        model,
        window_rects,
        hovered_window: None,
        hovered_handle: None,
        hovered_target: None,
        cursor: Point::new(canvas_w * 0.5, canvas_h * 0.5),
        drag_mode: DragMode::None,
        drag_start: Point::new(0.0, 0.0),
        last_layout: None,
        blur_cache: None,
    }));

    // Drawing handler.
    {
        let st = Rc::clone(&state);
        area.set_draw_func(move |_, cr, w, h| {
            let mut s = st.borrow_mut();
            s.canvas_w = f64::from(w.max(1));
            s.canvas_h = f64::from(h.max(1));
            s.model.canvas_w = s.canvas_w;
            s.model.canvas_h = s.canvas_h;
            render_overlay(&mut s, cr);
        });
    }

    // Motion tracking for window hover, resize handle hover, and toolbar hover.
    {
        let st = Rc::clone(&state);
        let motion = EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            let mut s = st.borrow_mut();
            let pt = Point::new(x, y);
            s.cursor = pt;
            if matches!(s.drag_mode, DragMode::None) {
                s.hovered_handle = s.model.hit_test_handle(pt);
                s.hovered_target = s
                    .last_layout
                    .as_ref()
                    .and_then(|l| l.hit_test(pt))
                    .map(|t| t.role);
                if s.mode == CaptureMode::Window && s.model.selection.is_none() {
                    s.hovered_window = s.window_rects.iter().copied().find(|r| r.contains(pt));
                }
                s.area.queue_draw();
            }
        });
        area.add_controller(motion);
    }

    // Drag gesture for selection, move, resize, and vector annotations.
    {
        let st = Rc::clone(&state);
        let drag = GestureDrag::new();
        drag.set_button(1);
        let st_begin = Rc::clone(&st);
        drag.connect_drag_begin(move |_, x, y| {
            let pt = Point::new(x, y);
            let action = {
                let mut s = st_begin.borrow_mut();
                if s.pending_text_origin.is_some() {
                    commit_pending_text(&mut s);
                }
                s.drag_start = pt;
                if let Some(target) = s.last_layout.as_ref().and_then(|l| l.hit_test(pt)) {
                    if target.enabled {
                        Some(target.role)
                    } else {
                        None
                    }
                } else if s.mode == CaptureMode::Window && s.model.selection.is_none() {
                    if let Some(rect) = s.hovered_window {
                        s.model.set_selection(rect);
                        s.hovered_window = None;
                    }
                    s.area.queue_draw();
                    None
                } else if s.model.selection.is_some() {
                    if s.model.tool == QuickCaptureTool::Text {
                        show_text_entry(&mut s, pt);
                        None
                    } else if s.model.tool == QuickCaptureTool::Select {
                        if let Some(h) = s.model.hit_test_handle(pt) {
                            s.drag_mode = DragMode::Resize;
                            s.model.begin_resize(h);
                        } else if s.model.selection.is_some_and(|r| r.contains(pt)) {
                            s.drag_mode = DragMode::Move;
                            s.model.begin_move(pt);
                        } else {
                            s.drag_mode = DragMode::Select;
                            s.model.begin_selection(pt);
                        }
                        s.area.queue_draw();
                        None
                    } else {
                        s.drag_mode = DragMode::Annotate;
                        s.model.begin_annotation(pt);
                        s.area.queue_draw();
                        None
                    }
                } else {
                    s.drag_mode = DragMode::Select;
                    s.model.begin_selection(pt);
                    s.area.queue_draw();
                    None
                }
            };
            if let Some(role) = action {
                handle_toolbar_role(&st_begin, role);
            }
        });

        let st_upd = Rc::clone(&st);
        drag.connect_drag_update(move |_, dx, dy| {
            let mut s = st_upd.borrow_mut();
            let pt = Point::new(s.drag_start.x + dx, s.drag_start.y + dy);
            s.cursor = pt;
            match s.drag_mode {
                DragMode::Select => s.model.update_selection(pt),
                DragMode::Move => s.model.update_move(pt),
                DragMode::Resize => s.model.update_resize(pt),
                DragMode::Annotate => s.model.continue_annotation(pt),
                DragMode::None => return,
            }
            s.area.queue_draw();
        });

        let st_end = Rc::clone(&st);
        drag.connect_drag_end(move |_, _, _| {
            let finish_mode = {
                let mut s = st_end.borrow_mut();
                let dm = s.drag_mode;
                s.drag_mode = DragMode::None;
                match dm {
                    DragMode::Select => {
                        let ok = s.model.end_selection();
                        if ok && matches!(s.mode, CaptureMode::Copy | CaptureMode::Text) {
                            Some(s.mode)
                        } else {
                            s.area.queue_draw();
                            None
                        }
                    }
                    DragMode::Move => {
                        s.model.end_move();
                        s.area.queue_draw();
                        None
                    }
                    DragMode::Resize => {
                        s.model.end_resize();
                        s.area.queue_draw();
                        None
                    }
                    DragMode::Annotate => {
                        s.model.end_annotation();
                        s.blur_cache = None;
                        s.area.queue_draw();
                        None
                    }
                    DragMode::None => None,
                }
            };
            match finish_mode {
                Some(CaptureMode::Copy) => perform_copy(&st_end),
                Some(CaptureMode::Text) => perform_ocr(&st_end),
                _ => {}
            }
        });
        area.add_controller(drag);
    }

    // Double-click inside selection copies immediately (matches QuickCaptureMetrics.doubleClickCount).
    {
        let st = Rc::clone(&state);
        let click = GestureClick::new();
        click.set_button(1);
        click.connect_pressed(move |_, n_press, x, y| {
            if n_press == 2 {
                let inside = {
                    let s = st.borrow();
                    let pt = Point::new(x, y);
                    s.model.tool == QuickCaptureTool::Select
                        && s.model.selection.is_some_and(|r| r.contains(pt))
                        && s.last_layout.as_ref().is_none_or(|l| !l.contains(pt))
                };
                if inside {
                    perform_copy(&st);
                }
            }
        });
        area.add_controller(click);
    }

    // Right-click cancels.
    {
        let st = Rc::clone(&state);
        let rclick = GestureClick::new();
        rclick.set_button(3);
        rclick.connect_pressed(move |_, _, _, _| close_overlay(&st));
        area.add_controller(rclick);
    }

    // Inline text entry handlers.
    {
        let st = Rc::clone(&state);
        text_entry.connect_activate(move |_| {
            let mut s = st.borrow_mut();
            commit_pending_text(&mut s);
            s.area.queue_draw();
        });
    }
    {
        let st = Rc::clone(&state);
        let key = EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                let mut s = st.borrow_mut();
                s.pending_text_origin = None;
                s.text_entry.set_visible(false);
                s.text_entry.set_text("");
                s.area.grab_focus();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        text_entry.add_controller(key);
    }

    // Keyboard shortcuts matching macOS Quick Capture.
    {
        let st = Rc::clone(&state);
        let key = EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(move |_, keyval, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK)
                || mods.contains(gdk::ModifierType::SUPER_MASK);
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);

            if st.borrow().pending_text_origin.is_some() {
                return glib::Propagation::Proceed;
            }

            if keyval == gdk::Key::Escape {
                close_overlay(&st);
                return glib::Propagation::Stop;
            }
            if ctrl {
                match keyval {
                    gdk::Key::c | gdk::Key::C => {
                        perform_copy(&st);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::s | gdk::Key::S => {
                        perform_save(&st);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::p | gdk::Key::P => {
                        perform_pin(&st);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::o | gdk::Key::O => {
                        perform_ocr(&st);
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::a | gdk::Key::A => {
                        let mut s = st.borrow_mut();
                        s.model.select_full_screen();
                        s.area.queue_draw();
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::z | gdk::Key::Z => {
                        let mut s = st.borrow_mut();
                        if shift {
                            s.model.redo();
                        } else {
                            s.model.undo();
                        }
                        s.blur_cache = None;
                        s.area.queue_draw();
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::y | gdk::Key::Y => {
                        let mut s = st.borrow_mut();
                        s.model.redo();
                        s.blur_cache = None;
                        s.area.queue_draw();
                        return glib::Propagation::Stop;
                    }
                    _ => {}
                }
            } else {
                let mut handled = true;
                let mut copy_now = false;
                {
                    let mut s = st.borrow_mut();
                    match keyval {
                        gdk::Key::Return | gdk::Key::KP_Enter => {
                            copy_now = s.model.selection.is_some();
                        }
                        gdk::Key::_0 | gdk::Key::v | gdk::Key::V => {
                            s.model.select_tool(QuickCaptureTool::Select);
                        }
                        gdk::Key::_1 => s.model.select_tool(QuickCaptureTool::Pen),
                        gdk::Key::_2 => s.model.select_tool(QuickCaptureTool::Line),
                        gdk::Key::_3 => s.model.select_tool(QuickCaptureTool::Arrow),
                        gdk::Key::_4 => s.model.select_tool(QuickCaptureTool::Rectangle),
                        gdk::Key::_5 => s.model.select_tool(QuickCaptureTool::Marker),
                        gdk::Key::_6 => s.model.select_tool(QuickCaptureTool::Text),
                        gdk::Key::_7 => s.model.select_tool(QuickCaptureTool::Blur),
                        gdk::Key::bracketleft => s.model.adjust_thickness(-THICKNESS_STEP),
                        gdk::Key::bracketright => s.model.adjust_thickness(THICKNESS_STEP),
                        gdk::Key::Left | gdk::Key::KP_Left => {
                            let step = if shift {
                                NUDGE_LARGE_PT
                            } else {
                                NUDGE_SMALL_PT
                            };
                            s.model.nudge_selection(-step, 0.0);
                        }
                        gdk::Key::Right | gdk::Key::KP_Right => {
                            let step = if shift {
                                NUDGE_LARGE_PT
                            } else {
                                NUDGE_SMALL_PT
                            };
                            s.model.nudge_selection(step, 0.0);
                        }
                        gdk::Key::Up | gdk::Key::KP_Up => {
                            let step = if shift {
                                NUDGE_LARGE_PT
                            } else {
                                NUDGE_SMALL_PT
                            };
                            s.model.nudge_selection(0.0, -step);
                        }
                        gdk::Key::Down | gdk::Key::KP_Down => {
                            let step = if shift {
                                NUDGE_LARGE_PT
                            } else {
                                NUDGE_SMALL_PT
                            };
                            s.model.nudge_selection(0.0, step);
                        }
                        _ => handled = false,
                    }
                    if handled {
                        s.area.queue_draw();
                    }
                }
                if copy_now {
                    perform_copy(&st);
                    return glib::Propagation::Stop;
                }
                if handled {
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        window.add_controller(key);
    }

    // Clear state reference when closed.
    window.connect_close_request(|_| {
        with_app_state(|st| {
            st.capture.active_overlay = None;
        });
        glib::Propagation::Proceed
    });

    window.present();
    area.grab_focus();
    QuickCaptureHandleGuard { window }
}

fn show_text_entry(s: &mut OverlayState, pt: Point) {
    s.pending_text_origin = Some(pt);
    s.fixed.move_(&s.text_entry, pt.x, pt.y);
    s.text_entry.set_text("");
    s.text_entry.set_visible(true);
    s.text_entry.grab_focus();
}

fn commit_pending_text(s: &mut OverlayState) {
    if let Some(origin) = s.pending_text_origin.take() {
        let txt = s.text_entry.text().to_string();
        s.model.commit_text(origin, txt);
    }
    s.text_entry.set_visible(false);
    s.text_entry.set_text("");
    s.area.grab_focus();
}

fn close_overlay(st: &Rc<RefCell<OverlayState>>) {
    let win = st.borrow().window.clone();
    win.close();
}

fn handle_toolbar_role(st: &Rc<RefCell<OverlayState>>, role: ToolbarRole) {
    match role {
        ToolbarRole::Tool(tool) => {
            let mut s = st.borrow_mut();
            let next = if s.model.tool == tool {
                QuickCaptureTool::Select
            } else {
                tool
            };
            s.model.select_tool(next);
            s.area.queue_draw();
        }
        ToolbarRole::ToggleColorPicker => {
            let mut s = st.borrow_mut();
            s.model.show_color_picker = !s.model.show_color_picker;
            s.area.queue_draw();
        }
        ToolbarRole::PickInk(ink) => {
            let mut s = st.borrow_mut();
            s.model.ink = ink;
            s.model.show_color_picker = false;
            s.area.queue_draw();
        }
        ToolbarRole::Undo => {
            let mut s = st.borrow_mut();
            s.model.undo();
            s.blur_cache = None;
            s.area.queue_draw();
        }
        ToolbarRole::Redo => {
            let mut s = st.borrow_mut();
            s.model.redo();
            s.blur_cache = None;
            s.area.queue_draw();
        }
        ToolbarRole::Action(QuickCaptureActionButton::Copy) => perform_copy(st),
        ToolbarRole::Action(QuickCaptureActionButton::Save) => perform_save(st),
        ToolbarRole::Action(QuickCaptureActionButton::Pin) => perform_pin(st),
        ToolbarRole::Action(QuickCaptureActionButton::Ocr) => perform_ocr(st),
        ToolbarRole::Action(QuickCaptureActionButton::Close) => close_overlay(st),
    }
}

fn render_export_png(st: &Rc<RefCell<OverlayState>>) -> Result<Vec<u8>, String> {
    let mut s = st.borrow_mut();
    if s.pending_text_origin.is_some() {
        commit_pending_text(&mut s);
    }
    let selection = s
        .model
        .selection
        .ok_or_else(|| "Select a region first.".to_owned())?;
    let scale_x = f64::from(s.img_w) / s.canvas_w.max(1.0);
    let scale_y = f64::from(s.img_h) / s.canvas_h.max(1.0);
    let crop_x = (selection.min_x() * scale_x).floor().max(0.0) as i32;
    let crop_y = (selection.min_y() * scale_y).floor().max(0.0) as i32;
    let crop_w = ((selection.width * scale_x).round() as i32).clamp(1, (s.img_w - crop_x).max(1));
    let crop_h = ((selection.height * scale_y).round() as i32).clamp(1, (s.img_h - crop_y).max(1));

    let mut out = cairo::ImageSurface::create(cairo::Format::ARgb32, crop_w, crop_h)
        .map_err(|e| format!("Could not allocate export surface: {e}"))?;
    {
        let cr = cairo::Context::new(&out).map_err(|e| format!("Cairo context failed: {e}"))?;
        let _ = cr.set_source_surface(&s.surface, f64::from(-crop_x), f64::from(-crop_y));
        let _ = cr.paint();
    }
    let block_px = ((BLUR_BLOCK_SIZE_PX as f64) * scale_x * 0.5)
        .round()
        .max(BLUR_MIN_BLOCK_SIZE_PX as f64) as usize;
    let stride = out.stride() as usize;
    {
        let mut data = out
            .data()
            .map_err(|e| format!("Could not map export surface: {e}"))?;
        for ann in &s.model.annotations {
            if let AnnotationKind::Blur(rect) = ann.kind {
                apply_pixelation_argb32(
                    &mut data,
                    crop_w as usize,
                    crop_h as usize,
                    stride,
                    selection,
                    rect,
                    scale_x,
                    scale_y,
                    block_px,
                );
            }
        }
    }
    out.mark_dirty();

    let cr = cairo::Context::new(&out).map_err(|e| format!("Cairo context failed: {e}"))?;
    cr.scale(scale_x, scale_y);
    cr.translate(-selection.min_x(), -selection.min_y());
    for ann in &s.model.annotations {
        if !matches!(ann.kind, AnnotationKind::Blur(_)) {
            draw_annotation(&cr, ann, &s.palette);
        }
    }
    drop(cr);
    encode_surface_png(&out)
}

fn perform_copy(st: &Rc<RefCell<OverlayState>>) {
    match render_export_png(st) {
        Ok(png) => {
            close_overlay(st);
            let bytes = glib::Bytes::from_owned(png);
            with_app_state(move |app| {
                app.copy_png_own(bytes);
                app.set_status("Screenshot copied to clipboard.");
            });
        }
        Err(msg) => show_status_from_worker(msg),
    }
}

fn perform_save(st: &Rc<RefCell<OverlayState>>) {
    match render_export_png(st) {
        Ok(png) => {
            close_overlay(st);
            super::prompt_save_png(png);
        }
        Err(msg) => show_status_from_worker(msg),
    }
}

fn perform_pin(st: &Rc<RefCell<OverlayState>>) {
    match render_export_png(st) {
        Ok(png) => {
            close_overlay(st);
            with_app_state(move |app| {
                if let Err(err) = app.capture.pins.pin_png_bytes(&app.app, &png) {
                    app.set_status(&err);
                } else {
                    app.set_status("Pinned image to screen.");
                }
            });
        }
        Err(msg) => show_status_from_worker(msg),
    }
}

fn perform_ocr(st: &Rc<RefCell<OverlayState>>) {
    let png = match render_export_png(st) {
        Ok(bytes) => bytes,
        Err(msg) => {
            show_status_from_worker(msg);
            return;
        }
    };
    close_overlay(st);
    let capture_dir = gtk4::glib::tmp_dir().join("flash-capture");
    spawn_worker("flash-capture-ocr", move || {
        if let Err(e) = std::fs::create_dir_all(&capture_dir) {
            show_status_from_worker(format!("Could not prepare temporary capture folder: {e}"));
            return;
        }
        let path = capture_dir.join(format!("ocr-{}.png", std::process::id()));
        if let Err(e) = std::fs::write(&path, &png) {
            show_status_from_worker(format!("Could not write temporary capture image: {e}"));
            return;
        }
        let res = super::ocr::recognize_file(&path, false);
        let _ = std::fs::remove_file(&path);
        match res {
            Ok(text) if text.is_empty() => {
                show_status_from_worker("No text found in that area.".to_owned());
            }
            Ok(text) => {
                glib::MainContext::default().invoke(move || {
                    with_app_state(move |app| {
                        app.copy_text_own(&text);
                        app.set_status("Copied text from screen.");
                    });
                });
            }
            Err(msg) => show_status_from_worker(msg),
        }
    });
}
