//! Cairo rendering helpers for the Quick Capture overlay (split out of `overlay.rs` to stay
//! well under the 1,000-line file cap).

use gtk4::cairo;

use super::CaptureMode;
use super::draw::{
    Rect, Rgb, apply_pixelation_argb32, draw_arrow, draw_text_with_outline, rounded_rect_path,
    trace_smooth_path,
};
use super::model::{
    ARROW_HEAD_ANGLE_RAD, ARROW_HEAD_LENGTH_MULTIPLIER, ARROW_HEAD_MIN_LENGTH, AnnotationKind,
    BADGE_BG_ALPHA, BADGE_BORDER_ALPHA, BADGE_CORNER_RADIUS, BADGE_FONT_SIZE, BADGE_GAP,
    BADGE_PAD_X, BADGE_PAD_Y, BLUR_BLOCK_SIZE_PX, BLUR_MIN_BLOCK_SIZE_PX,
    BLUR_PREVIEW_BORDER_ALPHA, HANDLE_CORNER_RADIUS, HANDLE_HOVER_SIZE, HANDLE_SIZE,
    HANDLE_STROKE_WIDTH, HINT_CORNER_RADIUS, HINT_FONT_SIZE, HINT_PAD_X, HINT_PAD_Y,
    HINT_TOP_INSET, MARKER_ALPHA, MARKER_WIDTH_MULTIPLIER, MIN_ARROW_VECTOR_LEN,
    QuickCaptureActionButton, QuickCaptureAnnotation, QuickCaptureHandle, QuickCaptureTool,
    RECT_CORNER_RADIUS, SCRIM_ALPHA, SELECTION_BORDER_DASH, SELECTION_BORDER_WIDTH,
    SWATCH_DOT_SIZE, SWATCH_RING_WIDTH, TEXT_OUTLINE_ALPHA, TEXT_OUTLINE_WIDTH,
    TOOLBAR_ACTION_LABEL_SIZE, TOOLBAR_ACTIVE_BG_ALPHA, TOOLBAR_ACTIVE_BORDER_ALPHA,
    TOOLBAR_BG_ALPHA, TOOLBAR_BORDER_ALPHA, TOOLBAR_BUTTON_CORNER_RADIUS, TOOLBAR_CORNER_RADIUS,
    TOOLBAR_DIVIDER_ALPHA, TOOLBAR_DIVIDER_THICKNESS, TOOLBAR_ICON_POINT_SIZE, ToolbarLayout,
    ToolbarRole,
};
use super::overlay::OverlayState;
use crate::settings::palette::ResolvedPalette;

pub(super) fn ensure_blur_preview(s: &mut OverlayState) -> Option<cairo::ImageSurface> {
    let blur_count = s
        .model
        .annotations
        .iter()
        .filter(|a| matches!(a.kind, AnnotationKind::Blur(_)))
        .count();
    let has_active_blur = s
        .model
        .active_annotation
        .as_ref()
        .is_some_and(|a| matches!(a.kind, AnnotationKind::Blur(_)));
    if blur_count == 0 && !has_active_blur {
        return None;
    }
    if !has_active_blur
        && let Some((cached_count, ref surf)) = s.blur_cache
        && cached_count == blur_count
    {
        return Some(surf.clone());
    }
    let mut copy = cairo::ImageSurface::create(cairo::Format::ARgb32, s.img_w, s.img_h).ok()?;
    {
        let cr = cairo::Context::new(&copy).ok()?;
        let _ = cr.set_source_surface(&s.surface, 0.0, 0.0);
        let _ = cr.paint();
    }
    let scale_x = f64::from(s.img_w) / s.canvas_w.max(1.0);
    let scale_y = f64::from(s.img_h) / s.canvas_h.max(1.0);
    let block_px = ((BLUR_BLOCK_SIZE_PX as f64) * scale_x * 0.5)
        .round()
        .max(BLUR_MIN_BLOCK_SIZE_PX as f64) as usize;
    let stride = copy.stride() as usize;
    let full = Rect::new(0.0, 0.0, s.canvas_w, s.canvas_h);
    if let Ok(mut data) = copy.data() {
        for ann in s
            .model
            .annotations
            .iter()
            .chain(s.model.active_annotation.iter())
        {
            if let AnnotationKind::Blur(r) = ann.kind {
                apply_pixelation_argb32(
                    &mut data,
                    s.img_w as usize,
                    s.img_h as usize,
                    stride,
                    full,
                    r,
                    scale_x,
                    scale_y,
                    block_px,
                );
            }
        }
    }
    copy.mark_dirty();
    if !has_active_blur {
        s.blur_cache = Some((blur_count, copy.clone()));
    }
    Some(copy)
}

pub(super) fn render_overlay(s: &mut OverlayState, cr: &cairo::Context) {
    let w = s.canvas_w;
    let h = s.canvas_h;
    let bg_surface = ensure_blur_preview(s).unwrap_or_else(|| s.surface.clone());
    let sx = w / f64::from(s.img_w.max(1));
    let sy = h / f64::from(s.img_h.max(1));
    let _ = cr.save();
    cr.scale(sx, sy);
    let _ = cr.set_source_surface(&bg_surface, 0.0, 0.0);
    let _ = cr.paint();
    let _ = cr.restore();

    let p = s.palette;
    let shadow = Rgb::from_u32(p.shadow);
    let hi = Rgb::from_u32(p.highlight);
    let accent = Rgb::from_u32(p.accent_fill);
    let bg_elev = Rgb::from_u32(p.bg_window);

    let cutout = s.model.selection.or(s.hovered_window);

    // Dim outside the selection (even-odd fill).
    cr.set_source_rgba(shadow.r, shadow.g, shadow.b, SCRIM_ALPHA);
    cr.new_path();
    cr.rectangle(0.0, 0.0, w, h);
    if let Some(sel) = cutout {
        cr.rectangle(sel.x, sel.y, sel.width, sel.height);
    }
    cr.set_fill_rule(cairo::FillRule::EvenOdd);
    let _ = cr.fill();
    cr.set_fill_rule(cairo::FillRule::Winding);

    // Vector annotations clipped to selection (or full canvas).
    if let Some(sel) = s.model.selection {
        let _ = cr.save();
        cr.rectangle(sel.x, sel.y, sel.width, sel.height);
        cr.clip();
        for ann in s
            .model
            .annotations
            .iter()
            .chain(s.model.active_annotation.iter())
        {
            draw_annotation(cr, ann, &p);
        }
        let _ = cr.restore();

        // Dashed white selection border (`QuickCaptureMetrics.selectionBorderDash`).
        cr.set_source_rgba(hi.r, hi.g, hi.b, 0.94);
        cr.set_line_width(SELECTION_BORDER_WIDTH);
        cr.set_dash(&SELECTION_BORDER_DASH, 0.0);
        cr.rectangle(sel.x, sel.y, sel.width, sel.height);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);

        // Resize handles when in Select tool.
        if s.model.tool == QuickCaptureTool::Select
            && !matches!(s.mode, CaptureMode::Copy | CaptureMode::Text)
        {
            for handle in QuickCaptureHandle::ALL {
                let pos = handle.position(sel);
                let hovered = s.hovered_handle == Some(handle);
                let sz = if hovered {
                    HANDLE_HOVER_SIZE
                } else {
                    HANDLE_SIZE
                };
                let hr = Rect::new(pos.x - sz * 0.5, pos.y - sz * 0.5, sz, sz);
                let fill = if hovered { accent } else { hi };
                rounded_rect_path(cr, hr, HANDLE_CORNER_RADIUS);
                cr.set_source_rgb(fill.r, fill.g, fill.b);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(bg_elev.r, bg_elev.g, bg_elev.b, 0.92);
                cr.set_line_width(HANDLE_STROKE_WIDTH);
                let _ = cr.stroke();
            }
        }

        // Dimensions badge above selection.
        let dim_text = format!(
            "{} \u{00D7} {}",
            sel.width.round() as i32,
            sel.height.round() as i32
        );
        draw_pill_label(
            cr,
            &dim_text,
            sel.x,
            (sel.y - BADGE_GAP - 22.0).max(8.0),
            BADGE_FONT_SIZE,
            BADGE_PAD_X,
            BADGE_PAD_Y,
            BADGE_CORNER_RADIUS,
            bg_elev,
            BADGE_BG_ALPHA,
            hi,
            BADGE_BORDER_ALPHA,
            hi,
        );

        // Interactive toolbars (hidden during instant copy / OCR drag).
        if !matches!(s.mode, CaptureMode::Copy | CaptureMode::Text) {
            let layout = ToolbarLayout::compute(
                sel,
                w,
                h,
                !s.model.annotations.is_empty(),
                !s.model.redo_stack.is_empty(),
                s.model.show_color_picker,
            );
            draw_toolbars(cr, &layout, s);
            s.last_layout = Some(layout);
        } else {
            s.last_layout = None;
        }
    } else {
        s.last_layout = None;
        if let Some(win_r) = s.hovered_window {
            cr.set_source_rgba(accent.r, accent.g, accent.b, 0.94);
            cr.set_line_width(SELECTION_BORDER_WIDTH * 1.5);
            cr.rectangle(win_r.x, win_r.y, win_r.width, win_r.height);
            let _ = cr.stroke();
        }
        let hint = match s.mode {
            CaptureMode::Copy => "Drag to copy an area \u{00B7} Esc to cancel",
            CaptureMode::Window => "Click a window to capture \u{00B7} Esc to cancel",
            CaptureMode::Text => "Drag over text to copy via OCR \u{00B7} Esc to cancel",
            _ => "Drag to select an area \u{00B7} Ctrl+A full screen \u{00B7} Esc to cancel",
        };
        cr.select_font_face(
            "sans-serif",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(HINT_FONT_SIZE);
        let tw = cr.text_extents(hint).map(|e| e.width()).unwrap_or(260.0);
        let hx = (w - (tw + HINT_PAD_X * 2.0)) * 0.5;
        draw_pill_label(
            cr,
            hint,
            hx,
            HINT_TOP_INSET,
            HINT_FONT_SIZE,
            HINT_PAD_X,
            HINT_PAD_Y,
            HINT_CORNER_RADIUS,
            bg_elev,
            BADGE_BG_ALPHA,
            hi,
            BADGE_BORDER_ALPHA,
            hi,
        );
    }
}

pub(super) fn draw_annotation(
    cr: &cairo::Context,
    ann: &QuickCaptureAnnotation,
    p: &ResolvedPalette,
) {
    let color = ann.ink.rgb(p);
    let outline = Rgb::from_u32(p.shadow);
    let _ = cr.save();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    match &ann.kind {
        AnnotationKind::Pen(pts) => {
            cr.set_source_rgb(color.r, color.g, color.b);
            cr.set_line_width(ann.thickness);
            trace_smooth_path(cr, pts);
            let _ = cr.stroke();
        }
        AnnotationKind::Marker(pts) => {
            cr.set_source_rgba(color.r, color.g, color.b, MARKER_ALPHA);
            cr.set_line_width(ann.thickness * MARKER_WIDTH_MULTIPLIER);
            cr.set_line_cap(cairo::LineCap::Square);
            trace_smooth_path(cr, pts);
            let _ = cr.stroke();
        }
        AnnotationKind::Line { start, end } => {
            cr.set_source_rgb(color.r, color.g, color.b);
            cr.set_line_width(ann.thickness);
            cr.move_to(start.x, start.y);
            cr.line_to(end.x, end.y);
            let _ = cr.stroke();
        }
        AnnotationKind::Arrow { start, end } => {
            let head_len =
                (ann.thickness * ARROW_HEAD_LENGTH_MULTIPLIER).max(ARROW_HEAD_MIN_LENGTH);
            draw_arrow(
                cr,
                *start,
                *end,
                color,
                1.0,
                ann.thickness,
                head_len,
                ARROW_HEAD_ANGLE_RAD,
                MIN_ARROW_VECTOR_LEN,
            );
        }
        AnnotationKind::Rectangle(rect) => {
            cr.set_source_rgb(color.r, color.g, color.b);
            cr.set_line_width(ann.thickness);
            rounded_rect_path(cr, *rect, RECT_CORNER_RADIUS);
            let _ = cr.stroke();
        }
        AnnotationKind::Blur(rect) => {
            let hi = Rgb::from_u32(p.highlight);
            cr.set_source_rgba(hi.r, hi.g, hi.b, BLUR_PREVIEW_BORDER_ALPHA);
            cr.set_line_width(1.0);
            cr.set_dash(&SELECTION_BORDER_DASH, 0.0);
            cr.rectangle(rect.x, rect.y, rect.width, rect.height);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
        }
        AnnotationKind::Text {
            origin,
            text,
            font_size,
        } => {
            draw_text_with_outline(
                cr,
                text,
                *origin,
                *font_size,
                color,
                outline,
                TEXT_OUTLINE_ALPHA,
                TEXT_OUTLINE_WIDTH,
            );
        }
    }
    let _ = cr.restore();
}

fn draw_toolbars(cr: &cairo::Context, layout: &ToolbarLayout, s: &OverlayState) {
    let p = s.palette;
    let bg = Rgb::from_u32(p.bg_window);
    let hi = Rgb::from_u32(p.highlight);
    let fg = Rgb::from_u32(p.text_primary);
    let muted = Rgb::from_u32(p.text_tertiary);
    let accent = Rgb::from_u32(p.accent_fill);
    let on_accent = Rgb::from_u32(p.accent_on_fill);

    for bar in [layout.tools_bar, layout.actions_bar]
        .into_iter()
        .chain(layout.color_popover)
    {
        rounded_rect_path(cr, bar, TOOLBAR_CORNER_RADIUS);
        cr.set_source_rgba(bg.r, bg.g, bg.b, TOOLBAR_BG_ALPHA);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(hi.r, hi.g, hi.b, TOOLBAR_BORDER_ALPHA);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    }

    // Divider inside vertical toolbar.
    let tools_div_y = layout.tools_bar.y + 5.0 + 7.0 * 30.0 + 6.0 * 3.0 + 3.0;
    cr.set_source_rgba(hi.r, hi.g, hi.b, TOOLBAR_DIVIDER_ALPHA);
    cr.rectangle(
        layout.tools_bar.x + 5.0,
        tools_div_y,
        layout.tools_bar.width - 10.0,
        TOOLBAR_DIVIDER_THICKNESS,
    );
    let _ = cr.fill();

    for target in &layout.targets {
        let hovered = s.hovered_target == Some(target.role);
        let is_active = matches!(target.role, ToolbarRole::Tool(t) if t == s.model.tool)
            || matches!(target.role, ToolbarRole::ToggleColorPicker if s.model.show_color_picker);
        let is_primary = matches!(
            target.role,
            ToolbarRole::Action(QuickCaptureActionButton::Copy)
        );

        rounded_rect_path(cr, target.rect, TOOLBAR_BUTTON_CORNER_RADIUS);
        if is_primary {
            cr.set_source_rgb(accent.r, accent.g, accent.b);
            let _ = cr.fill();
        } else if is_active {
            cr.set_source_rgba(accent.r, accent.g, accent.b, TOOLBAR_ACTIVE_BG_ALPHA);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(accent.r, accent.g, accent.b, TOOLBAR_ACTIVE_BORDER_ALPHA);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        } else if hovered && target.enabled {
            cr.set_source_rgba(hi.r, hi.g, hi.b, 0.08);
            let _ = cr.fill();
        }

        let ink_rgb = if is_primary {
            on_accent
        } else if target.enabled {
            fg
        } else {
            muted
        };

        match target.role {
            ToolbarRole::Tool(tool) => {
                let glyph = match tool {
                    QuickCaptureTool::Pen => "\u{270E}",
                    QuickCaptureTool::Line => "/",
                    QuickCaptureTool::Arrow => "\u{2197}",
                    QuickCaptureTool::Rectangle => "\u{25A2}",
                    QuickCaptureTool::Marker => "\u{25AE}",
                    QuickCaptureTool::Text => "T",
                    QuickCaptureTool::Blur => "\u{25A6}",
                    QuickCaptureTool::Select => "\u{2196}",
                };
                draw_centered_text(cr, glyph, target.rect, TOOLBAR_ICON_POINT_SIZE, ink_rgb);
            }
            ToolbarRole::ToggleColorPicker => {
                let swatch = s.model.ink.rgb(&p);
                let cx = target.rect.mid_x();
                let cy = target.rect.mid_y();
                cr.new_path();
                cr.arc(cx, cy, SWATCH_DOT_SIZE * 0.5, 0.0, std::f64::consts::TAU);
                cr.set_source_rgb(swatch.r, swatch.g, swatch.b);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(hi.r, hi.g, hi.b, 0.85);
                cr.set_line_width(SWATCH_RING_WIDTH);
                let _ = cr.stroke();
            }
            ToolbarRole::PickInk(ink) => {
                let swatch = ink.rgb(&p);
                let cx = target.rect.mid_x();
                let cy = target.rect.mid_y();
                cr.new_path();
                cr.arc(cx, cy, SWATCH_DOT_SIZE * 0.5, 0.0, std::f64::consts::TAU);
                cr.set_source_rgb(swatch.r, swatch.g, swatch.b);
                let _ = cr.fill_preserve();
                if s.model.ink == ink {
                    cr.set_source_rgb(hi.r, hi.g, hi.b);
                    cr.set_line_width(SWATCH_RING_WIDTH + 0.5);
                } else {
                    cr.set_source_rgba(hi.r, hi.g, hi.b, 0.35);
                    cr.set_line_width(1.0);
                }
                let _ = cr.stroke();
            }
            ToolbarRole::Undo => {
                draw_centered_text(
                    cr,
                    "\u{21B6}",
                    target.rect,
                    TOOLBAR_ICON_POINT_SIZE,
                    ink_rgb,
                );
            }
            ToolbarRole::Redo => {
                draw_centered_text(
                    cr,
                    "\u{21B7}",
                    target.rect,
                    TOOLBAR_ICON_POINT_SIZE,
                    ink_rgb,
                );
            }
            ToolbarRole::Action(QuickCaptureActionButton::Close) => {
                draw_centered_text(
                    cr,
                    "\u{2715}",
                    target.rect,
                    TOOLBAR_ICON_POINT_SIZE,
                    ink_rgb,
                );
            }
            ToolbarRole::Action(act) => {
                draw_centered_text(
                    cr,
                    act.title(),
                    target.rect,
                    TOOLBAR_ACTION_LABEL_SIZE,
                    ink_rgb,
                );
            }
        }
    }
}

fn draw_centered_text(cr: &cairo::Context, text: &str, rect: Rect, font_size: f64, color: Rgb) {
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(font_size);
    if let Ok(ext) = cr.text_extents(text) {
        let tx = rect.mid_x() - (ext.width() * 0.5 + ext.x_bearing());
        let ty = rect.mid_y() - (ext.height() * 0.5 + ext.y_bearing());
        cr.set_source_rgb(color.r, color.g, color.b);
        cr.move_to(tx, ty);
        let _ = cr.show_text(text);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_label(
    cr: &cairo::Context,
    text: &str,
    x: f64,
    y: f64,
    font_size: f64,
    pad_x: f64,
    pad_y: f64,
    radius: f64,
    bg: Rgb,
    bg_alpha: f64,
    border: Rgb,
    border_alpha: f64,
    fg: Rgb,
) {
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size(font_size);
    let Ok(ext) = cr.text_extents(text) else {
        return;
    };
    let rect = Rect::new(x, y, ext.width() + pad_x * 2.0, ext.height() + pad_y * 2.0);
    rounded_rect_path(cr, rect, radius);
    cr.set_source_rgba(bg.r, bg.g, bg.b, bg_alpha);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(border.r, border.g, border.b, border_alpha);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    cr.set_source_rgb(fg.r, fg.g, fg.b);
    cr.move_to(
        rect.x + pad_x - ext.x_bearing(),
        rect.y + pad_y - ext.y_bearing(),
    );
    let _ = cr.show_text(text);
}
