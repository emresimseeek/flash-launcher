//! Per-slot motion of one dock: every icon has its own spring for its magnified scale (so the wave
//! glides after the pointer and relaxes on its own when it leaves) and two for its running mark
//! (how far it has grown into the active capsule, and whether it shows at all). Springs are keyed
//! by item, so a reorder or a running/active flip never makes a slot jump. Pure, tested on every OS.

use super::motion::{self, Spring};

/// The motion of one slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotMotion {
    /// The icon's draw scale.
    pub scale: Spring,
    /// 0 for an idle running mark, 1 for the active capsule.
    pub active: Spring,
    /// 0 for no mark, 1 for a mark in full.
    pub presence: Spring,
}

/// What one slot heads for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Goal {
    /// The scale under the pointer (1 at rest).
    pub scale: f32,
    /// Whether the app is in front.
    pub active: bool,
    /// Whether the app runs.
    pub running: bool,
}

/// Every slot's springs, in item order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fisheye {
    slots: Vec<(String, SlotMotion)>,
}

fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

impl Fisheye {
    /// Lines the springs up with `keys`, aims them at `goals` and advances them `dt` seconds;
    /// `hovering` picks the critically damped glide toward the pointer, otherwise the slightly
    /// springy settle back to rest. Returns whether anything still moves.
    pub fn step(&mut self, keys: &[&str], goals: &[Goal], hovering: bool, dt: f32) -> bool {
        let first = self.slots.is_empty();
        let mut old = std::mem::take(&mut self.slots);
        let feel = if hovering {
            motion::MAGNIFY
        } else {
            motion::FLUID
        };
        let mut moving = false;
        for (i, key) in keys.iter().enumerate() {
            let goal = goals.get(i).copied().unwrap_or(Goal {
                scale: 1.0,
                active: false,
                running: false,
            });
            let mut m = match old.iter().position(|(k, _)| k == key) {
                Some(at) => old.swap_remove(at).1,
                None => SlotMotion {
                    scale: Spring::with_eps(1.0, feel, motion::SCALE_EPS),
                    active: Spring::with_eps(flag(goal.active), motion::SNAPPY, motion::SCALE_EPS),
                    // A mark that appears after the first frame grows in; the first frame shows
                    // what is already running as it is.
                    presence: Spring::with_eps(
                        if first { flag(goal.running) } else { 0.0 },
                        motion::SNAPPY,
                        motion::SCALE_EPS,
                    ),
                },
            };
            m.scale.set_feel(feel);
            m.scale.target = if goal.scale.is_finite() {
                goal.scale.max(0.0)
            } else {
                1.0
            };
            m.active.target = flag(goal.active);
            m.presence.target = flag(goal.running);
            for s in [&mut m.scale, &mut m.active, &mut m.presence] {
                moving |= s.step(dt);
            }
            self.slots.push(((*key).to_owned(), m));
        }
        moving
    }

    /// Every slot's scale now, in item order.
    #[must_use]
    pub fn scales(&self) -> Vec<f32> {
        self.slots.iter().map(|(_, m)| m.scale.value).collect()
    }

    /// Every slot's running mark now as (active share, presence), in item order.
    #[must_use]
    pub fn marks(&self) -> Vec<(f32, f32)> {
        self.slots
            .iter()
            .map(|(_, m)| {
                (
                    m.active.value.clamp(0.0, 1.0),
                    m.presence.value.clamp(0.0, 1.0),
                )
            })
            .collect()
    }

    /// Whether every spring rests.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.slots
            .iter()
            .all(|(_, m)| m.scale.at_rest() && m.active.at_rest() && m.presence.at_rest())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(scale: f32, active: bool) -> Goal {
        Goal {
            scale,
            active,
            running: true,
        }
    }

    fn run(f: &mut Fisheye, keys: &[&str], goals: &[Goal], hovering: bool) -> u32 {
        let mut frames = 0;
        while f.step(keys, goals, hovering, 1.0 / 144.0) {
            frames += 1;
            assert!(frames < 5_000, "never settled");
        }
        frames
    }

    #[test]
    fn scales_glide_to_their_goal_and_then_park() {
        let mut f = Fisheye::default();
        let keys = ["a", "b"];
        run(&mut f, &keys, &[goal(1.0, false), goal(1.0, true)], false);
        let first = f.step(
            &keys,
            &[goal(1.42, false), goal(1.2, true)],
            true,
            1.0 / 144.0,
        );
        assert!(first);
        // One frame in, the icon has only started to grow.
        assert!(f.scales()[0] > 1.0 && f.scales()[0] < 1.1);
        let frames = run(&mut f, &keys, &[goal(1.42, false), goal(1.2, true)], true);
        assert!(frames > 10);
        assert!((f.scales()[0] - 1.42).abs() < 1e-6);
        assert!(f.settled());
        // Settled springs report no motion: the frame pump can stop.
        assert!(!f.step(
            &keys,
            &[goal(1.42, false), goal(1.2, true)],
            true,
            1.0 / 144.0
        ));
    }

    #[test]
    fn the_active_mark_morphs_instead_of_snapping() {
        let mut f = Fisheye::default();
        let keys = ["a"];
        run(&mut f, &keys, &[goal(1.0, false)], false);
        assert!(f.marks()[0].0.abs() < 1e-6);
        f.step(&keys, &[goal(1.0, true)], false, 1.0 / 144.0);
        let (active, presence) = f.marks()[0];
        assert!(active > 0.0 && active < 0.5, "{active}");
        assert!((presence - 1.0).abs() < 1e-6);
        run(&mut f, &keys, &[goal(1.0, true)], false);
        assert!((f.marks()[0].0 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn springs_follow_their_item_through_a_reorder() {
        let mut f = Fisheye::default();
        run(
            &mut f,
            &["a", "b"],
            &[goal(1.0, false), goal(1.0, false)],
            false,
        );
        run(
            &mut f,
            &["a", "b"],
            &[goal(1.3, false), goal(1.0, false)],
            true,
        );
        f.step(
            &["b", "a"],
            &[goal(1.0, false), goal(1.3, false)],
            true,
            0.0,
        );
        assert!((f.scales()[1] - 1.3).abs() < 1e-6);
        assert!((f.scales()[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_new_running_app_grows_its_mark_in() {
        let mut f = Fisheye::default();
        run(&mut f, &["a"], &[goal(1.0, false)], false);
        f.step(
            &["a", "b"],
            &[goal(1.0, false), goal(1.0, false)],
            false,
            0.0,
        );
        assert!(f.marks()[1].1.abs() < 1e-6);
        assert!((f.marks()[0].1 - 1.0).abs() < 1e-6);
    }
}
