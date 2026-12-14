//! Icon effects: what an icon does when the pointer reaches it, when its app launches, when a
//! window of it comes back from the taskbar and when one asks for attention, plus how icons enter
//! and leave the dock. Every effect is a pure function of time that returns a [`Pose`]; the view
//! folds the pose into the icon's transform and opacity, so effects cost no repaint.

use std::f32::consts::{PI, TAU};

/// The motion an event plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Effect {
    /// Nothing.
    #[default]
    None,
    /// One soft arc up and back.
    Hop,
    /// Arcs that lose height, like a ball settling.
    Bounce,
    /// Grows and shrinks once.
    Pulse,
    /// Rocks around its centre and settles.
    Swing,
    /// One full turn.
    Spin,
    /// Squashes and stretches.
    Jelly,
    /// Quick sideways shakes.
    Shake,
    /// Fades out and back in.
    Blink,
}

impl Effect {
    /// Every effect, in settings order.
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Hop,
        Self::Bounce,
        Self::Pulse,
        Self::Swing,
        Self::Spin,
        Self::Jelly,
        Self::Shake,
        Self::Blink,
    ];

    /// The effect named `name` (as the settings file writes it).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "None" => Self::None,
            "Hop" => Self::Hop,
            "Bounce" => Self::Bounce,
            "Pulse" => Self::Pulse,
            "Swing" => Self::Swing,
            "Spin" => Self::Spin,
            "Jelly" => Self::Jelly,
            "Shake" => Self::Shake,
            "Blink" => Self::Blink,
            _ => return None,
        })
    }
}

/// What set an effect off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// The pointer reached the icon.
    Mouseover,
    /// The app was started from the dock.
    Launch,
    /// A minimized window of the app came back.
    Restore,
    /// A window of the app flashed for attention.
    Attention,
}

impl Trigger {
    /// Every trigger.
    pub const ALL: [Self; 4] = [
        Self::Mouseover,
        Self::Launch,
        Self::Restore,
        Self::Attention,
    ];
}

/// One configured effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// The motion.
    pub effect: Effect,
    /// Seconds one round lasts.
    pub seconds: f32,
    /// How strong it is: 1 is the designed amount, 0..2.
    pub strength: f32,
    /// How many rounds play, 1..5.
    pub repeat: u8,
}

impl Spec {
    /// No effect.
    pub const NONE: Self = Self {
        effect: Effect::None,
        seconds: 0.0,
        strength: 0.0,
        repeat: 1,
    };

    /// An effect with every number inside its range.
    #[must_use]
    pub fn new(effect: Effect, seconds: f32, strength: f32, repeat: u8) -> Self {
        Self {
            effect,
            seconds: if seconds.is_finite() {
                seconds.clamp(0.08, 3.0)
            } else {
                0.5
            },
            strength: if strength.is_finite() {
                strength.clamp(0.0, 2.0)
            } else {
                1.0
            },
            repeat: repeat.clamp(1, 5),
        }
    }

    /// The whole length in seconds (0 for no effect).
    #[must_use]
    pub fn total(&self) -> f32 {
        if self.effect == Effect::None {
            0.0
        } else {
            self.seconds * f32::from(self.repeat)
        }
    }
}

/// The named sets of effects the settings offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    /// Short, low hops; nothing on hover.
    #[default]
    Subtle,
    /// Livelier motion on every event.
    Playful,
    /// No effects at all.
    Off,
}

impl Preset {
    /// The effect this preset plays for `trigger`.
    #[must_use]
    pub fn spec(self, trigger: Trigger) -> Spec {
        match (self, trigger) {
            (Self::Off, _) | (Self::Subtle, Trigger::Mouseover) => Spec::NONE,
            (Self::Subtle, Trigger::Launch) => Spec::new(Effect::Bounce, 0.68, 1.0, 1),
            (Self::Subtle, Trigger::Restore) => Spec::new(Effect::Hop, 0.26, 0.7, 1),
            (Self::Subtle, Trigger::Attention) => Spec::new(Effect::Hop, 0.55, 1.0, 3),
            (Self::Playful, Trigger::Mouseover) => Spec::new(Effect::Jelly, 0.42, 0.8, 1),
            (Self::Playful, Trigger::Launch) => Spec::new(Effect::Bounce, 0.72, 1.25, 1),
            (Self::Playful, Trigger::Restore) => Spec::new(Effect::Pulse, 0.34, 1.0, 1),
            (Self::Playful, Trigger::Attention) => Spec::new(Effect::Shake, 0.5, 1.0, 3),
        }
    }
}

/// An icon's offset from rest: sizes and lengths are shares of the icon size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Width factor.
    pub scale_x: f32,
    /// Height factor.
    pub scale_y: f32,
    /// Lift away from the screen edge, in icon sizes.
    pub lift: f32,
    /// Shift along the dock, in icon sizes.
    pub shift: f32,
    /// Turn in radians, clockwise on screen.
    pub rotation: f32,
    /// Opacity factor, 0..1.
    pub opacity: f32,
}

/// The highest an effect lifts an icon, in icon sizes; the dock window keeps this much room.
pub const MAX_LIFT: f32 = 0.45;

impl Pose {
    /// At rest.
    pub const REST: Self = Self {
        scale_x: 1.0,
        scale_y: 1.0,
        lift: 0.0,
        shift: 0.0,
        rotation: 0.0,
        opacity: 1.0,
    };

    /// A uniform scale.
    #[must_use]
    pub fn scaled(k: f32) -> Self {
        Self {
            scale_x: k,
            scale_y: k,
            ..Self::REST
        }
    }

    /// Both poses at once: scales and opacity multiply, offsets and turns add.
    #[must_use]
    pub fn then(self, o: Self) -> Self {
        Self {
            scale_x: self.scale_x * o.scale_x,
            scale_y: self.scale_y * o.scale_y,
            lift: (self.lift + o.lift).min(MAX_LIFT),
            shift: self.shift + o.shift,
            rotation: self.rotation + o.rotation,
            opacity: (self.opacity * o.opacity).clamp(0.0, 1.0),
        }
    }

    /// Whether it differs from rest.
    #[must_use]
    pub fn moving(&self) -> bool {
        *self != Self::REST
    }
}

fn ease_in_out(p: f32) -> f32 {
    p * p * (3.0 - 2.0 * p)
}

fn ease_out_back(p: f32) -> f32 {
    let c = 1.6_f32;
    let q = p - 1.0;
    1.0 + (c + 1.0) * q * q * q + c * q * q
}

/// The pose of `spec` at `t` seconds after it started; `None` once it is over.
#[must_use]
pub fn pose(spec: &Spec, t: f32) -> Option<Pose> {
    let total = spec.total();
    if !t.is_finite() || t < 0.0 || t >= total {
        return None;
    }
    let p = (t / spec.seconds).fract();
    let s = spec.strength;
    let fade = 1.0 - p;
    let mut out = Pose::REST;
    match spec.effect {
        Effect::None => return None,
        Effect::Hop => out.lift = 0.22 * s * (PI * p).sin(),
        Effect::Bounce => out.lift = 0.34 * s * (TAU * p).sin().abs() * fade * fade,
        Effect::Pulse => out = Pose::scaled(1.0 + 0.16 * s * (PI * p).sin()),
        Effect::Swing => out.rotation = 0.28 * s * (TAU * 1.5 * p).sin() * fade,
        Effect::Spin => out.rotation = TAU * ease_in_out(p),
        Effect::Jelly => {
            let k = 0.16 * s * (TAU * 1.5 * p).sin() * fade;
            out.scale_x = 1.0 + k;
            out.scale_y = 1.0 - k;
        }
        Effect::Shake => out.shift = 0.09 * s * (TAU * 3.0 * p).sin() * fade,
        Effect::Blink => out.opacity = 1.0 - (0.8 * s).min(1.0) * (PI * p).sin(),
    }
    out.lift = out.lift.min(MAX_LIFT);
    Some(out)
}

/// Seconds an icon takes to arrive.
pub const APPEAR_SECONDS: f32 = 0.34;
/// Seconds an icon takes to leave.
pub const VANISH_SECONDS: f32 = 0.26;

/// How an icon leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vanish {
    /// Shrinks and fades in place (an app closed).
    Shrink,
    /// Puffs up and fades (dragged off the dock).
    Poof,
}

/// The pose of an arriving icon at `t` seconds, and the share of its slot it takes (0..1);
/// `None` once it has arrived.
#[must_use]
pub fn appear(t: f32) -> Option<(Pose, f32)> {
    if !t.is_finite() || !(0.0..APPEAR_SECONDS).contains(&t) {
        return None;
    }
    let p = t / APPEAR_SECONDS;
    let grow = ease_out_back(p).max(0.0);
    let pose = Pose {
        lift: -0.18 * (1.0 - p),
        opacity: (p * 1.8).min(1.0),
        ..Pose::scaled(0.4 + 0.6 * grow)
    };
    Some((pose, ease_in_out(p)))
}

/// The pose of a leaving icon at `t` seconds, and the share of its slot it still takes;
/// `None` once it is gone.
#[must_use]
pub fn vanish(kind: Vanish, t: f32) -> Option<(Pose, f32)> {
    if !t.is_finite() || !(0.0..VANISH_SECONDS).contains(&t) {
        return None;
    }
    let p = t / VANISH_SECONDS;
    let scale = match kind {
        Vanish::Shrink => 1.0 - 0.7 * ease_in_out(p),
        Vanish::Poof => 1.0 + 0.45 * p,
    };
    let pose = Pose {
        opacity: 1.0 - ease_in_out(p),
        ..Pose::scaled(scale)
    };
    Some((pose, 1.0 - ease_in_out(p)))
}

/// The 2D transform (row-vector form `M11 M12 M21 M22 M31 M32`) that draws art whose centre is
/// `from` at `to`, scaled by `(sx, sy)` and then turned by `rotation` around that centre.
#[must_use]
pub fn affine(sx: f32, sy: f32, rotation: f32, from: (f32, f32), to: (f32, f32)) -> [f32; 6] {
    let (sin, cos) = rotation.sin_cos();
    let (m11, m12, m21, m22) = (sx * cos, sx * sin, -sy * sin, sy * cos);
    [
        m11,
        m12,
        m21,
        m22,
        to.0 - (from.0 * m11 + from.1 * m21),
        to.1 - (from.0 * m12 + from.1 * m22),
    ]
}

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;
