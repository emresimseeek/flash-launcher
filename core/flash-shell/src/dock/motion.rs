//! Frame-rate independent motion: damped springs solved in closed form per step (so a long frame
//! never overshoots more than a short one) and the launch hop. Pure math, tested on every OS.

/// A damped spring toward `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// Where it is.
    pub value: f32,
    /// How fast it moves, per second.
    pub velocity: f32,
    /// Where it goes.
    pub target: f32,
    /// Natural frequency in rad/s (higher = faster).
    pub omega: f32,
    /// Damping ratio (1 = critical, below 1 bounces).
    pub zeta: f32,
    /// How close to the target (distance, speed) counts as at rest.
    pub eps: (f32, f32),
}

/// A quick, settled response for hover, press and the running marks.
pub const SNAPPY: (f32, f32) = (30.0_f32, 0.90);
/// A softer, slightly springy settle for reflow and leaving.
pub const FLUID: (f32, f32) = (26.0_f32, 0.86);
/// A slow fade.
pub const GENTLE: (f32, f32) = (16.0_f32, 1.0);
/// An icon growing toward the pointer: critically damped at sqrt(500) rad/s, so the wave glides
/// after the pointer instead of snapping to it.
pub const MAGNIFY: (f32, f32) = (22.360_68_f32, 1.0);
/// The cursor light following the pointer along the rim: fast enough to feel attached, settled in
/// about a tenth of a second.
pub const LIGHT_FOLLOW: (f32, f32) = (40.0_f32, 1.0);

/// Rest thresholds of the auto-hide slide (distance, speed), fine enough that the last
/// sub-pixel of a 72 DIP slide settles before the frame pump stops.
pub const SLIDE_EPS: (f32, f32) = (0.0008_f32, 0.005);

/// Rest thresholds of a slot's scale and of its running mark (distance, speed).
pub const SCALE_EPS: (f32, f32) = (0.004_f32, 0.02);
/// Rest thresholds of the cursor light's position in pixels (distance, speed).
pub const LIGHT_EPS: (f32, f32) = (0.05_f32, 1.0);

/// Closer than this to the target (and slower than [`REST_SPEED`]) counts as at rest.
pub const REST_DISTANCE: f32 = 0.001;
/// See [`REST_DISTANCE`].
pub const REST_SPEED: f32 = 0.01;

impl Spring {
    /// A spring at rest at `value`.
    #[must_use]
    pub fn new(value: f32, (omega, zeta): (f32, f32)) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            omega,
            zeta,
            eps: (REST_DISTANCE, REST_SPEED),
        }
    }

    /// A spring at rest at `value` whose rest thresholds are `eps` (distance, speed).
    #[must_use]
    pub fn with_eps(value: f32, feel: (f32, f32), eps: (f32, f32)) -> Self {
        Self {
            eps,
            ..Self::new(value, feel)
        }
    }

    /// Changes the feel without a jump.
    pub fn set_feel(&mut self, (omega, zeta): (f32, f32)) {
        self.omega = omega;
        self.zeta = zeta;
    }

    /// Jumps to `value` and stops.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    /// Whether it rests at its target.
    #[must_use]
    pub fn at_rest(&self) -> bool {
        (self.value - self.target).abs() < self.eps.0 && self.velocity.abs() < self.eps.1
    }

    /// Advances `dt` seconds; returns whether it still moves.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return !self.at_rest();
        }
        if self.at_rest() {
            self.snap(self.target);
            return false;
        }
        let w = self.omega.max(0.1);
        let z = self.zeta.clamp(0.05, 1.0);
        let c1 = self.value - self.target;
        let (x, v) = if z >= 0.999 {
            let c2 = self.velocity + w * c1;
            let e = (-w * dt).exp();
            ((c1 + c2 * dt) * e, (c2 - w * (c1 + c2 * dt)) * e)
        } else {
            let wd = w * (1.0 - z * z).sqrt();
            let c2 = (self.velocity + z * w * c1) / wd;
            let e = (-z * w * dt).exp();
            let (sin, cos) = (wd * dt).sin_cos();
            (
                e * (c1 * cos + c2 * sin),
                e * ((c2 * wd - z * w * c1) * cos - (c1 * wd + z * w * c2) * sin),
            )
        };
        self.value = self.target + x;
        self.velocity = v;
        if self.at_rest() {
            self.snap(self.target);
            return false;
        }
        true
    }
}

/// How long the launch hop lasts, in seconds.
pub const HOP_SECONDS: f32 = 0.68;
/// How many hops a launch makes.
pub const HOP_COUNT: f32 = 2.0;

/// The launch hop height as a share of the icon size at `t` seconds after the click (0 after the end).
#[must_use]
pub fn hop(t: f32) -> f32 {
    if !(0.0..HOP_SECONDS).contains(&t) {
        return 0.0;
    }
    let p = t / HOP_SECONDS;
    let decay = (1.0 - p) * (1.0 - p);
    (std::f32::consts::PI * HOP_COUNT * p).sin().abs() * decay * 0.34
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(mut s: Spring, dt: f32) -> (Spring, u32, f32) {
        let mut frames = 0;
        let mut peak = s.value;
        while s.step(dt) {
            frames += 1;
            peak = peak.max(s.value);
            assert!(frames < 10_000, "never settled");
        }
        (s, frames, peak)
    }

    #[test]
    fn critical_spring_settles_without_overshoot() {
        let mut s = Spring::new(0.0, LIGHT_FOLLOW);
        s.target = 1.0;
        let (s, frames, peak) = settle(s, 1.0 / 120.0);
        assert!((s.value - 1.0).abs() < f32::EPSILON);
        assert!(peak <= 1.0 + 1e-4, "overshoot {peak}");
        // Under half a second at 120 Hz.
        assert!(frames < 60, "{frames} frames");
    }

    #[test]
    fn underdamped_spring_overshoots_a_little_then_settles() {
        let mut s = Spring::new(0.0, FLUID);
        s.target = 1.0;
        let (s, _, peak) = settle(s, 1.0 / 144.0);
        assert!((s.value - 1.0).abs() < f32::EPSILON);
        assert!(peak > 1.0 && peak < 1.05, "peak {peak}");
    }

    #[test]
    fn frame_rate_does_not_change_the_path() {
        let mut a = Spring::new(0.0, FLUID);
        let mut b = a;
        a.target = 1.0;
        b.target = 1.0;
        for _ in 0..12 {
            a.step(1.0 / 120.0);
        }
        for _ in 0..3 {
            b.step(1.0 / 30.0);
        }
        assert!((a.value - b.value).abs() < 1e-4);
    }

    #[test]
    fn bad_steps_change_nothing() {
        let mut s = Spring::new(0.5, GENTLE);
        s.target = 1.0;
        assert!(s.step(f32::NAN));
        assert!(s.step(-1.0));
        assert!((s.value - 0.5).abs() < f32::EPSILON);
        let mut rest = Spring::new(2.0, GENTLE);
        assert!(!rest.step(0.016));
    }

    #[test]
    fn magnify_spring_glides_and_rests_at_its_own_threshold() {
        let mut s = Spring::with_eps(1.0, MAGNIFY, SCALE_EPS);
        s.target = 1.42;
        let (s, frames, peak) = settle(s, 1.0 / 144.0);
        assert!((s.value - 1.42).abs() < f32::EPSILON);
        assert!(peak <= 1.42 + 1e-4, "overshoot {peak}");
        // Gliding, not snapping: more than a tenth of a second, less than half a second.
        assert!((15..72).contains(&frames), "{frames} frames");
    }

    #[test]
    fn hop_starts_and_ends_on_the_ground() {
        assert!(hop(0.0).abs() < 1e-6);
        assert!(hop(HOP_SECONDS).abs() < 1e-6);
        assert!(hop(-1.0).abs() < 1e-6);
        assert!(hop(HOP_SECONDS * 0.25) > 0.1);
        assert!(hop(HOP_SECONDS * 0.75) < hop(HOP_SECONDS * 0.25));
    }
}
