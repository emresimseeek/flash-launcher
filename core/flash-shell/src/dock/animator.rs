//! The dock's running motion, kept apart from the window code so it is testable: event effects
//! per item, icons arriving and leaving (a leaving icon stays as a ghost slot until it has faded
//! and its gap has closed) and the customize-mode jiggle. Each frame asks for a [`Pose`] and a
//! slot weight per shown item.

use std::collections::HashMap;
use std::time::Instant;

use super::edit_mode;
use super::effects::{self, Pose, Spec, Trigger, Vanish};
use super::model::{Item, ItemKind};

/// A slot that is leaving.
#[derive(Debug, Clone)]
struct Ghost {
    item: Item,
    index: usize,
    at: Instant,
    kind: Vanish,
}

/// What a frame shows: the items with ghosts put back where they were, and which are ghosts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// The items in dock order.
    pub items: Vec<Item>,
    /// Per item, whether it is a leaving ghost (it takes no clicks).
    pub ghost: Vec<bool>,
}

/// The motion state.
#[derive(Debug, Default)]
pub struct Animator {
    running: HashMap<String, (Trigger, Spec, Instant)>,
    born: HashMap<String, Instant>,
    ghosts: Vec<Ghost>,
    /// When customize mode started, while it is on.
    pub edit: Option<Instant>,
}

fn secs(now: Instant, at: Instant) -> f32 {
    now.saturating_duration_since(at).as_secs_f32()
}

fn animated(item: &Item) -> bool {
    item.kind != ItemKind::Divider
}

impl Animator {
    /// Starts `spec` on the item keyed `key` for `trigger`. A hover never cuts another effect short;
    /// any other trigger replaces what runs.
    pub fn trigger(&mut self, key: &str, trigger: Trigger, spec: Spec, now: Instant) {
        if spec.total() <= 0.0 {
            return;
        }
        if let Some((t, s, at)) = self.running.get(key)
            && trigger == Trigger::Mouseover
            && (*t != Trigger::Mouseover || secs(now, *at) < s.total())
        {
            return;
        }
        self.running.insert(key.to_owned(), (trigger, spec, now));
    }

    /// Notes what arrived and what left between `old` and `new` (the model lists, ghosts not
    /// included). The first list a dock shows does not animate in.
    pub fn arrive(&mut self, old: &[Item], new: &[Item], now: Instant) {
        if old.is_empty() {
            return;
        }
        for item in new.iter().filter(|i| animated(i)) {
            if !old.iter().any(|o| o.key == item.key) {
                self.born.insert(item.key.clone(), now);
                self.ghosts.retain(|g| g.item.key != item.key);
            }
        }
        for (index, item) in old.iter().enumerate().filter(|(_, i)| animated(i)) {
            let still = new.iter().any(|n| n.key == item.key);
            let leaving = self.ghosts.iter().any(|g| g.item.key == item.key);
            if !still && !leaving {
                self.ghosts.push(Ghost {
                    item: item.clone(),
                    index,
                    at: now,
                    kind: Vanish::Shrink,
                });
            }
        }
    }

    /// Makes `item` (at `index`) leave with a puff, as when it is dragged off the dock. An item that
    /// keeps a slot anyway (an unpinned app that still runs) only shrinks back in place.
    pub fn poof(&mut self, item: &Item, index: usize, now: Instant) {
        if !item.windows.is_empty() {
            self.born.insert(item.key.clone(), now);
            return;
        }
        self.ghosts.retain(|g| g.item.key != item.key);
        self.ghosts.push(Ghost {
            item: item.clone(),
            index,
            at: now,
            kind: Vanish::Poof,
        });
    }

    /// The items to show: `base` with every ghost put back at its old place.
    #[must_use]
    pub fn shown(&self, base: &[Item]) -> Shown {
        let mut items = base.to_vec();
        let mut ghost = vec![false; items.len()];
        let mut ghosts: Vec<&Ghost> = self.ghosts.iter().collect();
        ghosts.sort_by_key(|g| g.index);
        for g in ghosts {
            if items
                .iter()
                .zip(&ghost)
                .any(|(i, &is)| !is && i.key == g.item.key)
            {
                continue;
            }
            let at = g.index.min(items.len());
            items.insert(at, g.item.clone());
            ghost.insert(at, true);
        }
        Shown { items, ghost }
    }

    /// The pose and slot weight of `item` at `index` in the shown list.
    #[must_use]
    pub fn pose(&self, item: &Item, index: usize, ghost: bool, now: Instant) -> (Pose, f32) {
        let mut pose = Pose::REST;
        let mut weight = 1.0;
        if ghost {
            if let Some(g) = self.ghosts.iter().find(|g| g.item.key == item.key) {
                match effects::vanish(g.kind, secs(now, g.at)) {
                    Some((p, w)) => {
                        pose = p;
                        weight = w;
                    }
                    None => {
                        return (
                            Pose {
                                opacity: 0.0,
                                ..Pose::REST
                            },
                            0.0,
                        );
                    }
                }
            }
            return (pose, weight);
        }
        if let Some(at) = self.born.get(&item.key)
            && let Some((p, w)) = effects::appear(secs(now, *at))
        {
            pose = pose.then(p);
            weight = w;
        }
        if let Some((_, spec, at)) = self.running.get(&item.key)
            && let Some(p) = effects::pose(spec, secs(now, *at))
        {
            pose = pose.then(p);
        }
        if let Some(since) = self.edit
            && matches!(item.kind, ItemKind::App | ItemKind::Stack)
        {
            pose.rotation += edit_mode::jiggle(secs(now, since), index);
        }
        (pose, weight)
    }

    /// Drops what has finished; true when a ghost left (the shown list changes).
    pub fn prune(&mut self, now: Instant) -> bool {
        self.running
            .retain(|_, (_, spec, at)| secs(now, *at) < spec.total());
        self.born
            .retain(|_, at| secs(now, *at) < effects::APPEAR_SECONDS);
        let before = self.ghosts.len();
        self.ghosts
            .retain(|g| secs(now, g.at) < effects::VANISH_SECONDS);
        before != self.ghosts.len()
    }

    /// Whether anything moves (another frame is needed).
    #[must_use]
    pub fn busy(&self) -> bool {
        self.edit.is_some()
            || !self.running.is_empty()
            || !self.born.is_empty()
            || !self.ghosts.is_empty()
    }

    /// Forgets every running motion (customize mode stays as it is).
    pub fn clear(&mut self) {
        self.running.clear();
        self.born.clear();
        self.ghosts.clear();
    }
}

#[cfg(test)]
#[path = "animator_tests.rs"]
mod tests;
