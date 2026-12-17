//! The dock's side of the UI loop: commands from Flash.exe, window events, worker deliveries and
//! one frame of motion for every view.

use std::time::Instant;

use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};

use super::super::effects::Pose;
use super::super::fisheye::Goal;
use super::super::layout::{self, SlotKind};
use super::super::menu;
use super::super::model::{self, Item, ItemKind, Visibility};
use super::super::system;
use super::super::view::Scene;
use super::input::off_dock;
use super::{Dock, Painted, Popup, fault};
use crate::ui::{Command, Delivery, Event, Surfaces, Ui};
use crate::units::size;

impl Surfaces for Dock {
    fn command(&mut self, ui: &Ui, command: Command) -> bool {
        match command {
            Command::Config(next) => self.apply(ui, *next),
            Command::GameMode(on) => {
                self.game = on;
                self.check_overlap();
                self.sync_reserve(ui);
            }
            Command::Activity(_) => {}
            Command::Quit => {
                self.tear_down(ui);
                return false;
            }
        }
        true
    }

    fn event(&mut self, ui: &Ui, event: Event) {
        match event {
            Event::Mouse { hwnd, kind, x, y } => self.on_mouse(ui, hwnd, kind, x, y),
            Event::Leave(hwnd) => self.on_leave(ui, hwnd),
            Event::CaptureLost(hwnd) => self.on_capture_lost(ui, hwnd),
            Event::Drop(_, paths) => Self::on_drop(ui, paths),
            Event::Dpi(..) | Event::Display => {
                if self.views.is_empty() {
                    return;
                }
                // Settings broadcasts are frequent: rebuild only when a monitor, its work area or its
                // DPI changed (our own reserved strip does not count); a theme or transparency
                // change only restyles.
                let wanted = self.wanted_monitors();
                let same = wanted.len() == self.views.len()
                    && wanted
                        .iter()
                        .zip(&self.views)
                        .all(|(m, l)| *m == l.view.monitor);
                if !same {
                    self.rebuild_views(ui);
                    self.request_icons();
                }
                self.restyle(ui);
            }
            Event::Timer(_, id) => self.on_timer(ui, id),
            Event::Activate(hwnd, false) => {
                if let Some(p) = &self.popup {
                    let mine = match p {
                        Popup::Menu(m, ..) => m.hwnd == hwnd,
                        Popup::Preview(p) => p.hwnd == hwnd,
                    };
                    if mine {
                        self.popup = None;
                    }
                }
            }
            Event::Key(hwnd, vk) => {
                if let (Some(Popup::Menu(menu, vi, item)), Some(gfx)) = (&mut self.popup, &self.gfx)
                    && menu.hwnd == hwnd
                {
                    match menu.on_key(gfx, vk) {
                        menu::Outcome::Chose(id) => {
                            let (vi, item) = (*vi, *item);
                            self.popup = None;
                            self.run_menu(ui, vi, item, id);
                        }
                        menu::Outcome::Dismiss => self.popup = None,
                        menu::Outcome::Stay => {}
                    }
                } else if vk == 0x1B {
                    self.close_preview(ui);
                    self.popup = None;
                    self.anim.edit = None;
                }
            }
            Event::Shell(change) => self.on_shell(ui, change),
            Event::AppBar(hwnd, code) => self.bars.notified(ui, hwnd, code),
            Event::Activate(_, true) | Event::Close(_) => {}
        }
    }

    fn deliver(&mut self, ui: &Ui, delivery: Delivery) {
        match delivery {
            Delivery::Icon(loaded) => match loaded.image {
                Some(image) => {
                    self.bitmaps.insert((loaded.source, loaded.px), image);
                }
                None => {
                    self.failed.insert(loaded.source);
                }
            },
            Delivery::Recycle(state) => {
                if state != self.recycle {
                    self.recycle = state;
                    self.rescan(ui);
                }
            }
            Delivery::Jump(app, entries) => self.jump_read(&app, entries),
            Delivery::Chips(_) | Delivery::Tray(_) | Delivery::OverflowFailed(_) => {}
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one frame: springs, effects, layout and every view"
    )]
    fn frame(&mut self, ui: &Ui, now: Instant) -> bool {
        let dt = now.duration_since(self.last).as_secs_f32().clamp(0.0, 0.05);
        self.last = now;
        if self.gfx.as_ref().is_some_and(|g| g.lost()) {
            ui.send(fault("gpu_lost"));
            let config = self.config.clone();
            self.tear_down(ui);
            self.apply(ui, config);
            return true;
        }
        let genie_done = self.genie.as_mut().is_some_and(|run| !run.step(now));
        if genie_done {
            self.finish_genie();
        }
        if self.anim.prune(now) {
            self.reshow();
        }
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return false;
        };
        let holding = self.holding();
        let magnification = self.config.dock.magnification;
        let kinds: Vec<SlotKind> = self.items.iter().map(Item::slot).collect();
        let keys: Vec<&str> = self.items.iter().map(|it| it.key.as_str()).collect();
        let mut moving = self.anim.busy() || self.genie.is_some();
        let off = self
            .drag
            .as_ref()
            .is_some_and(|d| self.views.get(d.view).is_some_and(|l| off_dock(l, d.cross)));
        let mut weights = Vec::with_capacity(self.items.len());
        let poses: Vec<Pose> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let ghost = self.ghost.get(i).copied().unwrap_or(false);
                let (mut pose, weight) = self.anim.pose(it, i, ghost, now);
                weights.push(weight);
                let pressed =
                    self.press.as_ref().is_some_and(|p| p.item == i) && self.drag.is_none();
                if pressed {
                    pose = pose.then(Pose::scaled(0.9));
                }
                if off && self.drag.as_ref().is_some_and(|d| d.item == i) {
                    pose = pose.then(Pose {
                        opacity: 0.45,
                        ..Pose::scaled(0.85)
                    });
                }
                pose
            })
            .collect();
        let badges: Option<Vec<bool>> = self.anim.edit.map(|_| {
            self.items
                .iter()
                .zip(&self.ghost)
                .map(|(it, &g)| !g && it.pinned && it.kind == ItemKind::App)
                .collect()
        });
        let big_px = self
            .views
            .first()
            .map_or(64, |l| size(l.view.metrics.icon * (1.0 + magnification)));
        let animating = moving;
        let mut broken = false;
        let mut drew = self.genie.is_some();
        for (vi, l) in self.views.iter_mut().enumerate() {
            // Game Mode clears the dock off the game's monitor only: the one in front or held
            // by a fullscreen window. Docks on other monitors stay. A native taskbar peek hides a
            // bottom dock so it never overlaps Explorer's taskbar.
            let game = self.game && (l.fullscreen || l.foreground_here);
            let peek_away =
                self.tray_peek && self.config.dock.edge == super::super::config::Edge::Bottom;
            let vis = Visibility {
                mode: self.config.dock.auto_hide,
                game: game || peek_away,
                fullscreen: l.fullscreen,
                overlapped: l.overlapped,
                pointer_inside: l.inside,
                pointer_at_edge: l.at_edge,
                holding,
            };
            let reveal = model::shows(vis);
            l.slide.target = if reveal { 0.0 } else { 1.0 };
            // It comes in on a lively spring and tucks away on a calm one.
            l.slide.set_feel(if reveal {
                super::super::motion::FLUID
            } else {
                super::super::motion::GENTLE
            });
            let dragging_here = self.drag.as_ref().is_some_and(|d| d.view == vi);
            l.glint.target = if l.inside { 1.0 } else { 0.0 };
            l.tag.target = if l.tag_item.is_some() && !holding {
                1.0
            } else {
                0.0
            };
            for s in [&mut l.slide, &mut l.glint, &mut l.tag] {
                moving |= s.step(dt);
            }
            // A game or a fullscreen app gets the screen: once the dock has slid away its window
            // is hidden outright, and it comes back before it slides in again.
            let away = peek_away || ((game || l.fullscreen) && l.slide.value > 0.98);
            l.view.set_away(away);
            if away {
                continue;
            }
            let rest = layout::lay_out_weighted(&kinds, &weights, &l.view.metrics, 0.0, None, 0.0);
            let o = l.view.origin(rest.rest_length);
            // Customize mode holds the row still so badges stay under the pointer.
            let hovering = (l.inside || dragging_here) && self.anim.edit.is_none();
            let pointer = l.pointer.map(|(main, _)| main - o).filter(|_| hovering);
            let targets =
                layout::targets(&kinds, &weights, &l.view.metrics, magnification, pointer);
            let goals: Vec<Goal> = self
                .items
                .iter()
                .zip(&targets)
                .map(|(it, &scale)| Goal {
                    scale,
                    active: it.active,
                    running: it.running(),
                })
                .collect();
            moving |= l.fisheye.step(&keys, &goals, hovering, dt);
            l.layout = layout::lay_out_scaled(
                &kinds,
                &weights,
                &l.view.metrics,
                &l.fisheye.scales(),
                magnification,
            );
            let marks = l.fisheye.marks();
            // The rim light follows the pointer on a spring; it jumps there when it was dark.
            if let Some((main, cross)) = l.pointer {
                let (x, y) = l.view.local(main, cross);
                if l.glint.value <= 0.001 {
                    l.light.0.snap(x);
                    l.light.1.snap(y);
                }
                l.light.0.target = x;
                l.light.1.target = y;
            }
            moving |= l.light.0.step(dt);
            moving |= l.light.1.step(dt);
            let light = (l.glint.value > 0.0 || l.pointer.is_some()).then_some((
                l.light.0.value,
                l.light.1.value,
                l.glint.value,
            ));
            let dragged = self
                .drag
                .as_ref()
                .filter(|d| d.view == vi)
                .map(|d| (d.item, d.main));
            // Window moves, foreground changes and idle wakes often leave the dock exactly as
            // it was drawn: then nothing is set on the visuals and nothing is committed.
            let key = Painted {
                items: self.items_gen,
                animating,
                layout: l.layout.clone(),
                poses: poses.clone(),
                marks: marks.clone(),
                slide: l.slide.value,
                tag: (l.tag_item, l.tag.value),
                light,
                dragged,
                badges: badges.clone(),
                icons: (self.bitmaps.len(), self.failed.len(), big_px),
            };
            if l.painted.as_ref() == Some(&key) {
                continue;
            }
            l.painted = Some(key);
            drew = true;
            let synced = l
                .view
                .sync(gfx, &self.items, &self.bitmaps, &self.failed, big_px);
            let scene = Scene {
                items: &self.items,
                layout: &l.layout,
                poses: &poses,
                marks: &marks,
                slide: l.slide.value,
                tag: l
                    .tag_item
                    .or(if l.tag.value > 0.01 { l.tag_item } else { None })
                    .map(|i| (i, l.tag.value)),
                light,
                hovered: l.inside || l.pointer.is_some(),
                dragged,
                animating,
                badges: badges.as_deref(),
            };
            if synced
                .and_then(|()| l.view.render(gfx, host, &scene))
                .is_err()
            {
                broken = true;
            }
        }
        if drew {
            // SAFETY: one commit per frame for every view's foreground and the genie overlay.
            let _ = unsafe { gfx.dcomp.Commit() };
        }
        if broken && !self.render_fault {
            self.render_fault = true;
            ui.send(fault("render_failed"));
        }
        moving || self.drag.is_some()
    }
}

impl Dock {
    // Another topmost window (a game overlay, a tool) may have come in front; the dock goes back
    // on top, without taking focus, whenever the foreground changes.
    pub(super) fn keep_on_top(&self) {
        // Only a topmost window can cover ours; an ordinary activation needs nothing.
        if !system::foreground_topmost() {
            return;
        }
        if self.game
            || (self.tray_peek && self.config.dock.edge == super::super::config::Edge::Bottom)
        {
            return;
        }
        for l in self
            .views
            .iter()
            .filter(|l| !l.view.away() && !l.fullscreen)
        {
            // SAFETY: re-ordering our own window without moving, sizing or activating it.
            let _ = unsafe {
                SetWindowPos(
                    l.view.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
    }
}
