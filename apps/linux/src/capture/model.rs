//! Pure state machine, geometry, and toolbar layout for Quick Capture.
//! Every numeric constant names its macOS counterpart in `QuickCaptureMetrics.swift`
//! or `QuickCaptureToolbars.swift`. Coordinates use GTK4/Cairo top-left origin (`y` down).

use super::draw::{Point, Rect, Rgb};
use crate::settings::palette::ResolvedPalette;
use crate::tokens;

/// `QuickCaptureMetrics.swift`: `selectionMinSize` (8 pt).
pub const SELECTION_MIN_SIZE: f64 = 8.0;
/// `QuickCaptureMetrics.swift`: `selectionBorderWidth` (1.25 pt).
pub const SELECTION_BORDER_WIDTH: f64 = 1.25;
/// `QuickCaptureMetrics.swift`: `selectionBorderDash` ([5, 4]).
pub const SELECTION_BORDER_DASH: [f64; 2] = [5.0, 4.0];
/// `QuickCaptureMetrics.swift`: `scrimColor` alpha.
pub const SCRIM_ALPHA: f64 = 0.42;
/// `QuickCaptureMetrics.swift`: `handleSize` (8 pt), `handleHoverSize` (10.5 pt), `handleHitRadius` (11 pt).
pub const HANDLE_SIZE: f64 = 8.0;
pub const HANDLE_HOVER_SIZE: f64 = 10.5;
pub const HANDLE_CORNER_RADIUS: f64 = 2.0;
pub const HANDLE_HIT_RADIUS: f64 = 11.0;
pub const HANDLE_STROKE_WIDTH: f64 = 1.0;

/// `QuickCaptureMetrics.swift`: floating toolbar dimensions.
pub const TOOLBAR_CORNER_RADIUS: f64 = 10.0;
pub const TOOLBAR_PADDING: f64 = 5.0;
pub const TOOLBAR_GAP: f64 = 8.0;
pub const TOOLBAR_SCREEN_MARGIN: f64 = 10.0;
pub const TOOLBAR_BUTTON_SIZE: f64 = 30.0;
pub const TOOLBAR_BUTTON_SPACING: f64 = 3.0;
pub const TOOLBAR_BUTTON_CORNER_RADIUS: f64 = 7.0;
pub const TOOLBAR_DIVIDER_THICKNESS: f64 = 1.0;
pub const TOOLBAR_ACTION_HEIGHT: f64 = 28.0;
pub const TOOLBAR_ACTION_PAD_X: f64 = 9.0;
pub const TOOLBAR_ICON_POINT_SIZE: f64 = 13.5;
pub const TOOLBAR_ACTION_LABEL_SIZE: f64 = 11.5;
pub const TOOLBAR_BG_ALPHA: f64 = 0.94;
pub const TOOLBAR_BORDER_ALPHA: f64 = 0.12;
pub const TOOLBAR_DIVIDER_ALPHA: f64 = 0.10;
pub const TOOLBAR_ACTIVE_BG_ALPHA: f64 = 0.20;
pub const TOOLBAR_ACTIVE_BORDER_ALPHA: f64 = 0.44;
pub const SWATCH_DOT_SIZE: f64 = 14.0;
pub const SWATCH_RING_WIDTH: f64 = 1.5;
pub const SWATCH_POPOVER_PADDING: f64 = 6.0;
pub const SWATCH_POPOVER_SPACING: f64 = 6.0;

/// `QuickCaptureMetrics.swift`: badge & hint pills.
pub const BADGE_BG_ALPHA: f64 = 0.92;
pub const BADGE_BORDER_ALPHA: f64 = 0.14;
pub const BADGE_CORNER_RADIUS: f64 = 7.0;
pub const BADGE_PAD_X: f64 = 9.0;
pub const BADGE_PAD_Y: f64 = 4.0;
pub const BADGE_GAP: f64 = 8.0;
pub const BADGE_FONT_SIZE: f64 = 11.5;
pub const HINT_TOP_INSET: f64 = 34.0;
pub const HINT_CORNER_RADIUS: f64 = 10.0;
pub const HINT_PAD_X: f64 = 14.0;
pub const HINT_PAD_Y: f64 = 7.0;
pub const HINT_FONT_SIZE: f64 = 12.5;

/// `QuickCaptureMetrics.swift`: drawing geometry constants.
pub const DEFAULT_THICKNESS: f64 = 3.5;
pub const MIN_THICKNESS: f64 = 2.0;
pub const MAX_THICKNESS: f64 = 14.0;
pub const THICKNESS_STEP: f64 = 1.5;
pub const MARKER_WIDTH_MULTIPLIER: f64 = 4.2;
pub const MARKER_ALPHA: f64 = 0.36;
pub const ARROW_HEAD_LENGTH_MULTIPLIER: f64 = 4.2;
pub const ARROW_HEAD_MIN_LENGTH: f64 = 13.0;
pub const ARROW_HEAD_ANGLE_RAD: f64 = std::f64::consts::PI / 6.5;
pub const MIN_ARROW_VECTOR_LEN: f64 = 0.001;
pub const RECT_CORNER_RADIUS: f64 = 3.0;
pub const BLUR_BLOCK_SIZE_PX: usize = 14;
pub const BLUR_MIN_BLOCK_SIZE_PX: usize = 6;
pub const BLUR_PREVIEW_BORDER_ALPHA: f64 = 0.60;

/// `QuickCaptureMetrics.swift`: inline text annotation constants.
pub const TEXT_BASE_FONT_SIZE: f64 = 15.0;
pub const TEXT_THICKNESS_FONT_SCALE: f64 = 1.6;
pub const TEXT_EDITOR_MIN_WIDTH: f64 = 140.0;
pub const TEXT_EDITOR_HEIGHT: f64 = 28.0;
pub const TEXT_OUTLINE_WIDTH: f64 = 2.4;
pub const TEXT_OUTLINE_ALPHA: f64 = 0.78;

/// `QuickCaptureMetrics.swift`: nudge & RAM caps.
pub const NUDGE_SMALL_PT: f64 = 1.0;
pub const NUDGE_LARGE_PT: f64 = 10.0;
pub const MAX_ANNOTATIONS: usize = 400;
pub const MAX_POINTS_PER_STROKE: usize = 4_096;

/// Active tool inside the Quick Capture editor (`QuickCaptureTool` in `QuickCaptureModel.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickCaptureTool {
    Select,
    Pen,
    Line,
    Arrow,
    Rectangle,
    Marker,
    Text,
    Blur,
}

impl QuickCaptureTool {
    pub const DRAWING_TOOLS: [Self; 7] = [
        Self::Pen,
        Self::Line,
        Self::Arrow,
        Self::Rectangle,
        Self::Marker,
        Self::Text,
        Self::Blur,
    ];
}

/// Tokenized ink choices (`QuickCaptureInk` in `QuickCaptureModel.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickCaptureInk {
    Crimson,
    Amber,
    Emerald,
    Sky,
    Champagne,
    Black,
}

impl QuickCaptureInk {
    pub const ALL: [Self; 6] = [
        Self::Crimson,
        Self::Amber,
        Self::Emerald,
        Self::Sky,
        Self::Champagne,
        Self::Black,
    ];

    /// Resolves annotation ink strictly from design tokens (`accent_palette` / `ResolvedPalette`).
    pub fn rgb(self, p: &ResolvedPalette) -> Rgb {
        let raw = match self {
            Self::Crimson => tokens::color::accent_palette::red::FILL.rgb(true),
            Self::Amber => tokens::color::accent_palette::orange::FILL.rgb(true),
            Self::Emerald => tokens::color::accent_palette::green::FILL.rgb(true),
            Self::Sky => tokens::color::accent_palette::blue::FILL.rgb(true),
            Self::Champagne => p.highlight,
            Self::Black => p.shadow,
        };
        Rgb::from_u32(raw)
    }
}

/// Eight resize handles around the selection rectangle (`QuickCaptureHandle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickCaptureHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl QuickCaptureHandle {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    pub fn position(self, r: Rect) -> Point {
        match self {
            Self::TopLeft => Point::new(r.min_x(), r.min_y()),
            Self::Top => Point::new(r.mid_x(), r.min_y()),
            Self::TopRight => Point::new(r.max_x(), r.min_y()),
            Self::Right => Point::new(r.max_x(), r.mid_y()),
            Self::BottomRight => Point::new(r.max_x(), r.max_y()),
            Self::Bottom => Point::new(r.mid_x(), r.max_y()),
            Self::BottomLeft => Point::new(r.min_x(), r.max_y()),
            Self::Left => Point::new(r.min_x(), r.mid_y()),
        }
    }
}

/// One annotation in logical monitor-local top-left coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum AnnotationKind {
    Pen(Vec<Point>),
    Marker(Vec<Point>),
    Line {
        start: Point,
        end: Point,
    },
    Arrow {
        start: Point,
        end: Point,
    },
    Rectangle(Rect),
    Blur(Rect),
    Text {
        origin: Point,
        text: String,
        font_size: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuickCaptureAnnotation {
    pub kind: AnnotationKind,
    pub ink: QuickCaptureInk,
    pub thickness: f64,
}

/// Action buttons in the bottom horizontal toolbar (`QuickCaptureActionButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickCaptureActionButton {
    Copy,
    Save,
    Pin,
    Ocr,
    Close,
}

impl QuickCaptureActionButton {
    pub const ALL: [Self; 5] = [Self::Copy, Self::Save, Self::Pin, Self::Ocr, Self::Close];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Save => "Save",
            Self::Pin => "Pin",
            Self::Ocr => "OCR",
            Self::Close => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarRole {
    Tool(QuickCaptureTool),
    ToggleColorPicker,
    PickInk(QuickCaptureInk),
    Undo,
    Redo,
    Action(QuickCaptureActionButton),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolbarHitTarget {
    pub rect: Rect,
    pub role: ToolbarRole,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarLayout {
    pub tools_bar: Rect,
    pub actions_bar: Rect,
    pub color_popover: Option<Rect>,
    pub targets: Vec<ToolbarHitTarget>,
}

impl ToolbarLayout {
    pub fn hit_test(&self, pt: Point) -> Option<ToolbarHitTarget> {
        self.targets.iter().copied().find(|t| t.rect.contains(pt))
    }

    pub fn contains(&self, pt: Point) -> bool {
        self.tools_bar.contains(pt)
            || self.actions_bar.contains(pt)
            || self.color_popover.is_some_and(|p| p.contains(pt))
    }

    /// Ports `QuickCaptureToolbarLayout.compute` to top-left origin coordinates.
    pub fn compute(
        selection: Rect,
        canvas_w: f64,
        canvas_h: f64,
        can_undo: bool,
        can_redo: bool,
        show_color_picker: bool,
    ) -> Self {
        let pad = TOOLBAR_PADDING;
        let btn = TOOLBAR_BUTTON_SIZE;
        let gap = TOOLBAR_BUTTON_SPACING;
        let div_space = TOOLBAR_DIVIDER_THICKNESS + gap + gap;
        let margin = TOOLBAR_SCREEN_MARGIN;
        let bar_gap = TOOLBAR_GAP;

        // Vertical tools strip: 7 tools + divider + color + undo + redo.
        let tools_count = QuickCaptureTool::DRAWING_TOOLS.len() as f64;
        let util_count = 3.0;
        let tools_h = pad * 2.0
            + tools_count * btn
            + (tools_count - 1.0) * gap
            + div_space
            + util_count * btn
            + (util_count - 1.0) * gap;
        let tools_w = pad * 2.0 + btn;

        let right_candidate = selection.max_x() + bar_gap;
        let left_candidate = selection.min_x() - bar_gap - tools_w;
        let tools_x = if right_candidate + tools_w <= canvas_w - margin {
            right_candidate
        } else if left_candidate >= margin {
            left_candidate
        } else {
            (selection.max_x() - tools_w - bar_gap)
                .clamp(margin, (canvas_w - margin - tools_w).max(margin))
        };
        let ideal_tools_y = selection.max_y() - tools_h;
        let tools_y = ideal_tools_y.clamp(margin, (canvas_h - margin - tools_h).max(margin));
        let mut tools_bar = Rect::new(tools_x, tools_y, tools_w, tools_h).rounded();

        // Horizontal actions strip: Copy, Save, Pin, OCR | Close.
        let action_widths: Vec<f64> = QuickCaptureActionButton::ALL
            .iter()
            .map(|&a| action_width(a))
            .collect();
        let total_w: f64 = action_widths.iter().sum();
        let actions_w = pad * 2.0
            + total_w
            + (QuickCaptureActionButton::ALL.len() as f64 - 1.0) * gap
            + div_space;
        let actions_h = pad * 2.0 + TOOLBAR_ACTION_HEIGHT;

        let below_candidate = selection.max_y() + bar_gap;
        let above_candidate = selection.min_y() - bar_gap - actions_h;
        let actions_y = if below_candidate + actions_h <= canvas_h - margin {
            below_candidate
        } else if above_candidate >= margin {
            above_candidate
        } else {
            (selection.max_y() - bar_gap - actions_h)
                .clamp(margin, (canvas_h - margin - actions_h).max(margin))
        };
        let actions_x = (selection.max_x() - actions_w)
            .clamp(margin, (canvas_w - margin - actions_w).max(margin));
        let mut actions_bar = Rect::new(actions_x, actions_y, actions_w, actions_h).rounded();

        // When both strips tuck inside a full-screen selection, keep them from overlapping in the corner.
        let padded_tools = Rect::new(
            tools_bar.x - bar_gap,
            tools_bar.y - bar_gap,
            tools_bar.width + bar_gap * 2.0,
            tools_bar.height + bar_gap * 2.0,
        );
        if rects_overlap(padded_tools, actions_bar) {
            let above_actions_y = actions_bar.y - bar_gap - tools_bar.height;
            if above_actions_y >= margin {
                tools_bar.y = above_actions_y.round();
            } else {
                let left_of_tools_x = tools_bar.x - bar_gap - actions_bar.width;
                if left_of_tools_x >= margin {
                    actions_bar.x = left_of_tools_x.round();
                }
            }
        }

        let mut targets = Vec::with_capacity(22);

        // Tools strip targets top-to-bottom.
        let mut cursor_y = tools_bar.y + pad;
        let col_x = tools_bar.x + pad;
        for tool in QuickCaptureTool::DRAWING_TOOLS {
            targets.push(ToolbarHitTarget {
                rect: Rect::new(col_x, cursor_y, btn, btn),
                role: ToolbarRole::Tool(tool),
                enabled: true,
            });
            cursor_y += btn + gap;
        }
        cursor_y += TOOLBAR_DIVIDER_THICKNESS + gap;
        let color_btn_rect = Rect::new(col_x, cursor_y, btn, btn);
        targets.push(ToolbarHitTarget {
            rect: color_btn_rect,
            role: ToolbarRole::ToggleColorPicker,
            enabled: true,
        });
        cursor_y += btn + gap;
        targets.push(ToolbarHitTarget {
            rect: Rect::new(col_x, cursor_y, btn, btn),
            role: ToolbarRole::Undo,
            enabled: can_undo,
        });
        cursor_y += btn + gap;
        targets.push(ToolbarHitTarget {
            rect: Rect::new(col_x, cursor_y, btn, btn),
            role: ToolbarRole::Redo,
            enabled: can_redo,
        });

        // Optional horizontal color popover beside swatch button.
        let mut color_popover = None;
        if show_color_picker {
            let pop_pad = SWATCH_POPOVER_PADDING;
            let pop_gap = SWATCH_POPOVER_SPACING;
            let n = QuickCaptureInk::ALL.len() as f64;
            let pop_w = pop_pad * 2.0 + n * btn + (n - 1.0) * pop_gap;
            let pop_h = pop_pad * 2.0 + btn;
            let left_of_bar = tools_bar.x - bar_gap - pop_w;
            let right_of_bar = tools_bar.max_x() + bar_gap;
            let pop_x = if left_of_bar >= margin {
                left_of_bar
            } else {
                right_of_bar.min((canvas_w - margin - pop_w).max(margin))
            };
            let pop_y = (color_btn_rect.mid_y() - pop_h * 0.5)
                .clamp(margin, (canvas_h - margin - pop_h).max(margin));
            let pop_rect = Rect::new(pop_x, pop_y, pop_w, pop_h).rounded();
            color_popover = Some(pop_rect);
            let mut sx = pop_rect.x + pop_pad;
            for ink in QuickCaptureInk::ALL {
                targets.push(ToolbarHitTarget {
                    rect: Rect::new(sx, pop_rect.y + pop_pad, btn, btn),
                    role: ToolbarRole::PickInk(ink),
                    enabled: true,
                });
                sx += btn + pop_gap;
            }
        }

        // Actions strip targets left-to-right.
        let mut cursor_x = actions_bar.x + pad;
        let row_y = actions_bar.y + pad;
        for (idx, action) in QuickCaptureActionButton::ALL.into_iter().enumerate() {
            if action == QuickCaptureActionButton::Close {
                cursor_x += TOOLBAR_DIVIDER_THICKNESS + gap;
            }
            let w = action_widths[idx];
            targets.push(ToolbarHitTarget {
                rect: Rect::new(cursor_x, row_y, w, TOOLBAR_ACTION_HEIGHT),
                role: ToolbarRole::Action(action),
                enabled: true,
            });
            cursor_x += w + gap;
        }

        Self {
            tools_bar,
            actions_bar,
            color_popover,
            targets,
        }
    }
}

fn action_width(action: QuickCaptureActionButton) -> f64 {
    if action.title().is_empty() {
        return TOOLBAR_ACTION_HEIGHT;
    }
    // Conservative character width matching macOS 11.5pt medium sans-serif without needing Pango here.
    let text_w = (action.title().len() as f64 * (TOOLBAR_ACTION_LABEL_SIZE * 0.62)).ceil();
    TOOLBAR_ACTION_PAD_X + TOOLBAR_ICON_POINT_SIZE + TOOLBAR_PADDING + text_w + TOOLBAR_ACTION_PAD_X
}

/// Pure Quick Capture state machine matching `QuickCaptureModel.swift`.
pub struct QuickCaptureModel {
    pub canvas_w: f64,
    pub canvas_h: f64,
    pub selection: Option<Rect>,
    pub tool: QuickCaptureTool,
    pub ink: QuickCaptureInk,
    pub thickness: f64,
    pub annotations: Vec<QuickCaptureAnnotation>,
    pub redo_stack: Vec<QuickCaptureAnnotation>,
    pub active_annotation: Option<QuickCaptureAnnotation>,
    pub show_color_picker: bool,
    drag_origin: Option<Point>,
    move_origin: Option<(Point, Rect)>,
    resize_origin: Option<(QuickCaptureHandle, Rect)>,
    stroke_start: Option<Point>,
}

impl QuickCaptureModel {
    pub fn new(canvas_w: f64, canvas_h: f64) -> Self {
        Self {
            canvas_w,
            canvas_h,
            selection: None,
            tool: QuickCaptureTool::Select,
            ink: QuickCaptureInk::Crimson,
            thickness: DEFAULT_THICKNESS,
            annotations: Vec::new(),
            redo_stack: Vec::new(),
            active_annotation: None,
            show_color_picker: false,
            drag_origin: None,
            move_origin: None,
            resize_origin: None,
            stroke_start: None,
        }
    }

    pub fn clamp_point(&self, pt: Point) -> Point {
        Point::new(
            pt.x.clamp(0.0, self.canvas_w.max(0.0)),
            pt.y.clamp(0.0, self.canvas_h.max(0.0)),
        )
    }

    pub fn begin_selection(&mut self, pt: Point) {
        let p = self.clamp_point(pt);
        self.drag_origin = Some(p);
        self.selection = Some(Rect::new(p.x, p.y, 0.0, 0.0));
        self.show_color_picker = false;
    }

    pub fn update_selection(&mut self, pt: Point) {
        if let Some(origin) = self.drag_origin {
            let p = self.clamp_point(pt);
            self.selection = Some(Rect::from_points(origin, p));
        }
    }

    pub fn end_selection(&mut self) -> bool {
        self.drag_origin = None;
        match self.selection {
            Some(r) if r.width >= SELECTION_MIN_SIZE && r.height >= SELECTION_MIN_SIZE => {
                self.selection = Some(r.clamp_inside(self.canvas_w, self.canvas_h));
                true
            }
            _ => {
                self.selection = None;
                false
            }
        }
    }

    pub fn select_full_screen(&mut self) {
        if self.canvas_w > 0.0 && self.canvas_h > 0.0 {
            self.selection = Some(Rect::new(0.0, 0.0, self.canvas_w, self.canvas_h));
            self.show_color_picker = false;
        }
    }

    pub fn set_selection(&mut self, rect: Rect) {
        let clamped = rect.clamp_inside(self.canvas_w, self.canvas_h);
        if clamped.width >= SELECTION_MIN_SIZE && clamped.height >= SELECTION_MIN_SIZE {
            self.selection = Some(clamped);
            self.show_color_picker = false;
        }
    }

    pub fn hit_test_handle(&self, pt: Point) -> Option<QuickCaptureHandle> {
        let sel = self.selection?;
        for handle in QuickCaptureHandle::ALL {
            let pos = handle.position(sel);
            if (pt.x - pos.x).hypot(pt.y - pos.y) <= HANDLE_HIT_RADIUS {
                return Some(handle);
            }
        }
        None
    }

    pub fn begin_move(&mut self, pt: Point) {
        if let Some(sel) = self.selection {
            self.move_origin = Some((self.clamp_point(pt), sel));
        }
    }

    pub fn update_move(&mut self, pt: Point) {
        if let Some((start, orig)) = self.move_origin {
            let p = self.clamp_point(pt);
            let moved = Rect::new(
                orig.x + (p.x - start.x),
                orig.y + (p.y - start.y),
                orig.width,
                orig.height,
            );
            self.selection = Some(moved.clamp_inside(self.canvas_w, self.canvas_h));
        }
    }

    pub fn end_move(&mut self) {
        self.move_origin = None;
    }

    pub fn begin_resize(&mut self, handle: QuickCaptureHandle) {
        if let Some(sel) = self.selection {
            self.resize_origin = Some((handle, sel));
        }
    }

    pub fn update_resize(&mut self, pt: Point) {
        let Some((handle, orig)) = self.resize_origin else {
            return;
        };
        let p = self.clamp_point(pt);
        let (mut left, mut top, mut right, mut bottom) =
            (orig.min_x(), orig.min_y(), orig.max_x(), orig.max_y());
        match handle {
            QuickCaptureHandle::TopLeft => {
                left = p.x.min(right - SELECTION_MIN_SIZE);
                top = p.y.min(bottom - SELECTION_MIN_SIZE);
            }
            QuickCaptureHandle::Top => top = p.y.min(bottom - SELECTION_MIN_SIZE),
            QuickCaptureHandle::TopRight => {
                right = p.x.max(left + SELECTION_MIN_SIZE);
                top = p.y.min(bottom - SELECTION_MIN_SIZE);
            }
            QuickCaptureHandle::Right => right = p.x.max(left + SELECTION_MIN_SIZE),
            QuickCaptureHandle::BottomRight => {
                right = p.x.max(left + SELECTION_MIN_SIZE);
                bottom = p.y.max(top + SELECTION_MIN_SIZE);
            }
            QuickCaptureHandle::Bottom => bottom = p.y.max(top + SELECTION_MIN_SIZE),
            QuickCaptureHandle::BottomLeft => {
                left = p.x.min(right - SELECTION_MIN_SIZE);
                bottom = p.y.max(top + SELECTION_MIN_SIZE);
            }
            QuickCaptureHandle::Left => left = p.x.min(right - SELECTION_MIN_SIZE),
        }
        self.selection = Some(
            Rect::new(left, top, right - left, bottom - top)
                .clamp_inside(self.canvas_w, self.canvas_h),
        );
    }

    pub fn end_resize(&mut self) {
        self.resize_origin = None;
    }

    pub fn nudge_selection(&mut self, dx: f64, dy: f64) {
        if let Some(sel) = self.selection {
            self.selection = Some(
                Rect::new(sel.x + dx, sel.y + dy, sel.width, sel.height)
                    .clamp_inside(self.canvas_w, self.canvas_h),
            );
        }
    }

    pub fn select_tool(&mut self, tool: QuickCaptureTool) {
        self.tool = tool;
        self.active_annotation = None;
        self.stroke_start = None;
        self.show_color_picker = false;
    }

    pub fn adjust_thickness(&mut self, delta: f64) {
        self.thickness = (self.thickness + delta).clamp(MIN_THICKNESS, MAX_THICKNESS);
    }

    pub fn text_font_size(&self) -> f64 {
        TEXT_BASE_FONT_SIZE + self.thickness * TEXT_THICKNESS_FONT_SCALE
    }

    pub fn begin_annotation(&mut self, pt: Point) {
        let p = self.clamp_point(pt);
        self.stroke_start = Some(p);
        let kind = match self.tool {
            QuickCaptureTool::Pen => AnnotationKind::Pen(vec![p]),
            QuickCaptureTool::Marker => AnnotationKind::Marker(vec![p]),
            QuickCaptureTool::Line => AnnotationKind::Line { start: p, end: p },
            QuickCaptureTool::Arrow => AnnotationKind::Arrow { start: p, end: p },
            QuickCaptureTool::Rectangle => AnnotationKind::Rectangle(Rect::new(p.x, p.y, 0.0, 0.0)),
            QuickCaptureTool::Blur => AnnotationKind::Blur(Rect::new(p.x, p.y, 0.0, 0.0)),
            QuickCaptureTool::Select | QuickCaptureTool::Text => return,
        };
        self.active_annotation = Some(QuickCaptureAnnotation {
            kind,
            ink: self.ink,
            thickness: self.thickness,
        });
    }

    pub fn continue_annotation(&mut self, pt: Point) {
        let p = self.clamp_point(pt);
        let Some(start) = self.stroke_start else {
            return;
        };
        let Some(active) = self.active_annotation.as_mut() else {
            return;
        };
        match &mut active.kind {
            AnnotationKind::Pen(pts) | AnnotationKind::Marker(pts) => {
                if pts.len() < MAX_POINTS_PER_STROKE {
                    pts.push(p);
                }
            }
            AnnotationKind::Line { end, .. } | AnnotationKind::Arrow { end, .. } => {
                *end = p;
            }
            AnnotationKind::Rectangle(r) | AnnotationKind::Blur(r) => {
                *r = Rect::from_points(start, p);
            }
            AnnotationKind::Text { .. } => {}
        }
    }

    pub fn end_annotation(&mut self) {
        self.stroke_start = None;
        let Some(item) = self.active_annotation.take() else {
            return;
        };
        let keep = match &item.kind {
            AnnotationKind::Pen(pts) | AnnotationKind::Marker(pts) => !pts.is_empty(),
            AnnotationKind::Line { start, end } | AnnotationKind::Arrow { start, end } => {
                (end.x - start.x).hypot(end.y - start.y) >= 2.0
            }
            AnnotationKind::Rectangle(r) | AnnotationKind::Blur(r) => {
                r.width >= 2.0 && r.height >= 2.0
            }
            AnnotationKind::Text { text, .. } => !text.trim().is_empty(),
        };
        if keep {
            self.push_annotation(item);
        }
    }

    pub fn commit_text(&mut self, origin: Point, text: String) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let item = QuickCaptureAnnotation {
            kind: AnnotationKind::Text {
                origin: self.clamp_point(origin),
                text: trimmed.to_owned(),
                font_size: self.text_font_size(),
            },
            ink: self.ink,
            thickness: self.thickness,
        };
        self.push_annotation(item);
    }

    fn push_annotation(&mut self, item: QuickCaptureAnnotation) {
        if self.annotations.len() >= MAX_ANNOTATIONS {
            self.annotations.remove(0);
        }
        self.annotations.push(item);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some(last) = self.annotations.pop() {
            self.redo_stack.push(last);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(item) = self.redo_stack.pop() {
            self.annotations.push(item);
            true
        } else {
            false
        }
    }
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.max_x() && a.max_x() > b.x && a.y < b.max_y() && a.max_y() > b.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_respects_min_size_and_clamps_to_canvas() {
        let mut model = QuickCaptureModel::new(1000.0, 600.0);
        model.begin_selection(Point::new(10.0, 10.0));
        model.update_selection(Point::new(13.0, 12.0));
        assert!(!model.end_selection());
        assert!(model.selection.is_none());

        model.begin_selection(Point::new(200.0, 150.0));
        model.update_selection(Point::new(100.0, 50.0));
        assert!(model.end_selection());
        assert_eq!(model.selection, Some(Rect::new(100.0, 50.0, 100.0, 100.0)));

        model.nudge_selection(-500.0, 1000.0);
        assert_eq!(model.selection, Some(Rect::new(0.0, 500.0, 100.0, 100.0)));
    }

    #[test]
    fn resize_and_undo_redo_behave_deterministically() {
        let mut model = QuickCaptureModel::new(800.0, 600.0);
        model.set_selection(Rect::new(100.0, 100.0, 200.0, 150.0));
        model.begin_resize(QuickCaptureHandle::BottomRight);
        model.update_resize(Point::new(400.0, 350.0));
        model.end_resize();
        assert_eq!(model.selection, Some(Rect::new(100.0, 100.0, 300.0, 250.0)));

        model.select_tool(QuickCaptureTool::Arrow);
        model.begin_annotation(Point::new(110.0, 110.0));
        model.continue_annotation(Point::new(210.0, 190.0));
        model.end_annotation();
        assert_eq!(model.annotations.len(), 1);
        assert!(model.undo());
        assert!(model.annotations.is_empty());
        assert!(model.redo());
        assert_eq!(model.annotations.len(), 1);
    }

    #[test]
    fn toolbar_flips_inside_canvas_near_edges() {
        let sel = Rect::new(1800.0, 1000.0, 110.0, 70.0);
        let layout = ToolbarLayout::compute(sel, 1920.0, 1080.0, true, false, true);
        assert!(layout.tools_bar.max_x() <= 1920.0 - TOOLBAR_SCREEN_MARGIN);
        assert!(
            layout.tools_bar.x < sel.min_x(),
            "tools strip flips left near right edge"
        );
        assert!(layout.actions_bar.max_y() <= 1080.0 - TOOLBAR_SCREEN_MARGIN);
        assert!(
            layout.actions_bar.y < sel.min_y(),
            "actions strip flips above near bottom edge"
        );
        if let Some(pop) = layout.color_popover {
            assert!(
                pop.x >= TOOLBAR_SCREEN_MARGIN && pop.max_x() <= 1920.0 - TOOLBAR_SCREEN_MARGIN
            );
        }
    }

    #[test]
    fn toolbar_does_not_overlap_on_fullscreen_selection() {
        let sel = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let layout = ToolbarLayout::compute(sel, 1920.0, 1080.0, true, true, false);
        assert!(
            !rects_overlap(layout.tools_bar, layout.actions_bar),
            "tools {:?} overlaps actions {:?}",
            layout.tools_bar,
            layout.actions_bar
        );
        assert!(layout.tools_bar.y >= TOOLBAR_SCREEN_MARGIN);
        assert!(layout.tools_bar.max_y() <= 1080.0 - TOOLBAR_SCREEN_MARGIN);
        assert!(layout.actions_bar.x >= TOOLBAR_SCREEN_MARGIN);
        assert!(layout.actions_bar.max_x() <= 1920.0 - TOOLBAR_SCREEN_MARGIN);
    }
}
