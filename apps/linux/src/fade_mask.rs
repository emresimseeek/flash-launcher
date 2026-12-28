//! Alpha-masked container that fades scrolling list rows out before the floating footer capsule,
//! matching `BottomFadeMask` in `apps/mac/Flash/Sources/FlashKit/Launcher/PanelChrome.swift`.

use gtk4::gdk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;

use crate::theme::{BOTTOM_SCRIM_HEIGHT, CAPSULE_HEIGHT, CAPSULE_INSET_BOTTOM};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FadeMaskBox;

    #[glib::object_subclass]
    impl ObjectSubclass for FadeMaskBox {
        const NAME: &'static str = "FlashFadeMaskBox";
        type Type = super::FadeMaskBox;
        type ParentType = gtk4::Box;
    }

    impl ObjectImpl for FadeMaskBox {}

    impl WidgetImpl for FadeMaskBox {
        fn snapshot(&self, snapshot: &gtk4::Snapshot) {
            let widget = self.obj();
            let w = widget.width() as f32;
            let h = widget.height() as f32;
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            // Match macOS `PanelChromeMetrics.bottomScrimHeight` (68 pt), finishing at the
            // capsule's upper zone (`capsuleHeight + capsuleInsetBottom` = 44 pt) so no row text
            // remains legible behind the translucent floating footer capsule.
            let capsule_top = h - (CAPSULE_HEIGHT + CAPSULE_INSET_BOTTOM) as f32;
            let fade_bottom = capsule_top.max(1.0);
            let fade_top = (h - BOTTOM_SCRIM_HEIGHT as f32).clamp(0.0, fade_bottom - 1.0);
            let start_stop = (fade_top / h).clamp(0.0, 1.0);
            let end_stop = (fade_bottom / h).clamp(start_stop, 1.0);

            let bounds = graphene::Rect::new(0.0, 0.0, w, h);
            let opaque = gdk::RGBA::new(1.0, 1.0, 1.0, 1.0);
            let clear = gdk::RGBA::new(1.0, 1.0, 1.0, 0.0);
            let stops = [
                gsk::ColorStop::new(0.0, opaque),
                gsk::ColorStop::new(start_stop, opaque),
                gsk::ColorStop::new(end_stop, clear),
                gsk::ColorStop::new(1.0, clear),
            ];

            // GTK4 `push_mask` order: record mask first -> pop -> record source -> pop.
            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &bounds,
                &graphene::Point::new(0.0, 0.0),
                &graphene::Point::new(0.0, h),
                &stops,
            );
            snapshot.pop();
            let mut child = widget.first_child();
            while let Some(c) = child {
                widget.snapshot_child(&c, snapshot);
                child = c.next_sibling();
            }
            snapshot.pop();
        }
    }

    impl BoxImpl for FadeMaskBox {}
}

glib::wrapper! {
    /// A `gtk4::Box` that applies a vertical alpha fade mask to its children.
    pub struct FadeMaskBox(ObjectSubclass<imp::FadeMaskBox>)
        @extends gtk4::Box, gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget, gtk4::Orientable;
}

impl FadeMaskBox {
    pub fn new(child: &impl IsA<gtk4::Widget>) -> Self {
        let obj: Self = glib::Object::builder()
            .property("orientation", gtk4::Orientation::Vertical)
            .property("hexpand", true)
            .property("vexpand", true)
            .build();
        obj.append(child);
        obj
    }
}
