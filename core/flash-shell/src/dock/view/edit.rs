//! Customize mode on screen: a remove badge on each pin and a Done button past the pill's end.

use windows::core::Result;
use windows_numerics::Matrix3x2;

use super::super::edit_mode::{self, BADGE};
use super::super::effects::Pose;
use super::super::{glyphs, paint};
use super::{Scene, View, art};
use crate::gfx::Gfx;

impl View {
    /// Places (or hides) the badges and the Done button; `origin` is the resting pill start and
    /// `pill_end` where the pill ends now, both on the main axis.
    pub(super) fn render_edit(
        &mut self,
        gfx: &Gfx,
        scene: &Scene,
        origin: f32,
        pill_end: f32,
    ) -> Result<()> {
        let Some(badges) = scene.badges else {
            for slot in &self.slots {
                slot.badge.show(false)?;
            }
            self.done_at = None;
            return self.done.show(false);
        };
        let m = self.metrics;
        let dark = self.dark();
        let d = (m.icon * BADGE).round();
        if self.badge_art.is_none() {
            let a = art(gfx, d, d, |dc| glyphs::badge(dc, d, dark))?;
            self.badge_art = Some(a);
        }
        for (i, slot) in self.slots.iter().enumerate() {
            let show = badges.get(i).copied().unwrap_or(false) && !slot.divider;
            let (Some(a), Some(placed)) = (&self.badge_art, scene.layout.slots.get(i)) else {
                slot.badge.show(false)?;
                continue;
            };
            if !show {
                slot.badge.show(false)?;
                continue;
            }
            let pose = scene.poses.get(i).copied().unwrap_or(Pose::REST);
            let draw = m.icon * placed.scale;
            let main = origin + placed.center + pose.shift * m.icon;
            let (bm, bc) =
                edit_mode::badge_center(main, m.margin + m.pad + pose.lift * m.icon, draw);
            let (x, y) = self.local(bm, bc);
            slot.badge.content(Some(&a.surface))?;
            slot.badge.place(&Matrix3x2::translation(
                (x - a.w / 2.0).round(),
                (y - a.h / 2.0).round(),
            ))?;
            slot.badge.opacity(pose.opacity)?;
            slot.badge.show(true)?;
        }
        if self.done_art.is_none() {
            let label = paint::label(&gfx.dwrite, "Done", self.scale)?;
            let h = (label.height + 12.0 * self.scale).round();
            let w = (label.width + 28.0 * self.scale).round().max(h * 1.8);
            let s = self.scale;
            let a = art(gfx, w, h, |dc| paint::tag(dc, &label, w, h, s, dark))?;
            self.done.content(Some(&a.surface))?;
            self.done_art = Some(a);
        }
        let Some(a) = &self.done_art else {
            return Ok(());
        };
        // Along the dock its long side runs with the main axis on a bottom dock and across it on
        // a side dock.
        let (along, across) = if self.edge.horizontal() {
            (a.w, a.h)
        } else {
            (a.h, a.w)
        };
        let limit = self.span - along / 2.0 - 4.0;
        let main = (pill_end + 10.0 * self.scale + along / 2.0).min(limit);
        let cross = m.margin + m.thickness / 2.0;
        let (cx, cy) = self.local(main, cross);
        self.done.place(&Matrix3x2::translation(
            (cx - a.w / 2.0).round(),
            (cy - a.h / 2.0).round(),
        ))?;
        self.done.opacity(1.0)?;
        self.done_at = Some((main, cross, along, across));
        self.done.show(true)
    }
}
