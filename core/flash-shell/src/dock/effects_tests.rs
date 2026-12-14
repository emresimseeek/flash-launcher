use super::*;

const EPS: f32 = 1e-4;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < EPS
}

fn rest_like(p: &Pose) -> bool {
    near(p.scale_x, 1.0)
        && near(p.scale_y, 1.0)
        && near(p.lift, 0.0)
        && near(p.shift, 0.0)
        && near(
            p.rotation
                .rem_euclid(TAU)
                .min(TAU - p.rotation.rem_euclid(TAU)),
            0.0,
        )
        && near(p.opacity, 1.0)
}

#[test]
fn every_effect_starts_at_rest_and_ends() {
    for effect in Effect::ALL {
        let spec = Spec::new(effect, 0.5, 1.0, 2);
        if effect == Effect::None {
            assert!(pose(&spec, 0.0).is_none());
            continue;
        }
        let start = pose(&spec, 0.0).expect("an effect has a pose at its start");
        assert!(
            rest_like(&start),
            "{effect:?} starts away from rest: {start:?}"
        );
        assert!(pose(&spec, spec.total()).is_none(), "{effect:?} never ends");
        assert!(pose(&spec, -0.01).is_none());
        assert!(pose(&spec, f32::NAN).is_none());
    }
}

#[test]
fn every_effect_moves_in_its_middle() {
    for effect in Effect::ALL.into_iter().skip(1) {
        let spec = Spec::new(effect, 0.5, 1.0, 1);
        let moved = (1..10).any(|i| {
            #[expect(clippy::cast_precision_loss, reason = "small loop index")]
            let t = 0.05 * i as f32;
            pose(&spec, t).is_some_and(|p| !rest_like(&p))
        });
        assert!(moved, "{effect:?} never moves");
    }
}

// The pose table of each effect at a quarter of its round, strength 1.
#[test]
fn pose_table_at_a_quarter() {
    let at = |e| pose(&Spec::new(e, 1.0, 1.0, 1), 0.25).expect("running");
    assert!(near(at(Effect::Hop).lift, 0.22 * (PI / 4.0).sin()));
    assert!(near(at(Effect::Bounce).lift, 0.34 * 0.75 * 0.75));
    assert!(near(
        at(Effect::Pulse).scale_x,
        1.0 + 0.16 * (PI / 4.0).sin()
    ));
    assert!(near(at(Effect::Pulse).scale_y, at(Effect::Pulse).scale_x));
    assert!(near(at(Effect::Spin).rotation, TAU * ease_in_out(0.25)));
    let jelly = at(Effect::Jelly);
    assert!(
        near(jelly.scale_x - 1.0, 1.0 - jelly.scale_y),
        "jelly keeps its area"
    );
    // Three shakes per round: a full swing to the far side at a quarter.
    assert!(near(at(Effect::Shake).shift, -0.09 * 0.75));
    assert!(near(
        at(Effect::Blink).opacity,
        1.0 - 0.8 * (PI / 4.0).sin()
    ));
    assert!(at(Effect::Swing).rotation.abs() > 0.0);
}

#[test]
fn strength_scales_and_zero_strength_is_still() {
    let soft = pose(&Spec::new(Effect::Hop, 1.0, 0.5, 1), 0.5).expect("running");
    let full = pose(&Spec::new(Effect::Hop, 1.0, 1.0, 1), 0.5).expect("running");
    assert!(near(soft.lift * 2.0, full.lift));
    let still = pose(&Spec::new(Effect::Pulse, 1.0, 0.0, 1), 0.5).expect("running");
    assert!(rest_like(&still));
}

#[test]
fn repeat_plays_whole_rounds() {
    let spec = Spec::new(Effect::Hop, 0.4, 1.0, 3);
    assert!(near(spec.total(), 1.2));
    let first = pose(&spec, 0.2).expect("running");
    let third = pose(&spec, 1.0).expect("running");
    assert!(near(first.lift, third.lift));
}

#[test]
fn lift_never_passes_the_window_room() {
    for effect in Effect::ALL.into_iter().skip(1) {
        let spec = Spec::new(effect, 1.0, 2.0, 1);
        for i in 0..100 {
            #[expect(clippy::cast_precision_loss, reason = "small loop index")]
            let t = 0.01 * i as f32;
            if let Some(p) = pose(&spec, t) {
                assert!(p.lift <= MAX_LIFT + EPS, "{effect:?} lifts {}", p.lift);
                assert!((0.0..=1.0).contains(&p.opacity));
            }
        }
    }
}

#[test]
fn specs_are_clamped() {
    let s = Spec::new(Effect::Hop, 99.0, -3.0, 0);
    assert!(near(s.seconds, 3.0));
    assert!(near(s.strength, 0.0));
    assert_eq!(s.repeat, 1);
    let n = Spec::new(Effect::Hop, f32::NAN, f32::INFINITY, 9);
    assert!(near(n.seconds, 0.5));
    assert!(near(n.strength, 1.0));
    assert_eq!(n.repeat, 5);
}

#[test]
fn presets_cover_every_trigger() {
    for t in Trigger::ALL {
        assert_eq!(Preset::Off.spec(t).effect, Effect::None);
        assert_ne!(Preset::Playful.spec(t).effect, Effect::None);
    }
    assert_eq!(Preset::Subtle.spec(Trigger::Mouseover).effect, Effect::None);
    let launch = Preset::Subtle.spec(Trigger::Launch);
    assert_eq!(launch.effect, Effect::Bounce);
    assert!(near(launch.seconds, 0.68));
    assert_eq!(Preset::Subtle.spec(Trigger::Attention).repeat, 3);
}

#[test]
fn effect_names_round_trip() {
    for e in Effect::ALL {
        assert_eq!(Effect::parse(&format!("{e:?}")), Some(e));
    }
    assert_eq!(Effect::parse("hop"), None);
}

#[test]
fn appear_grows_from_small_to_full() {
    let (first, share) = appear(0.0).expect("arriving");
    assert!(first.scale_x < 0.5 && near(first.opacity, 0.0) && near(share, 0.0));
    let (late, late_share) = appear(APPEAR_SECONDS * 0.99).expect("arriving");
    assert!((late.scale_x - 1.0).abs() < 0.05 && late_share > 0.95);
    assert!(appear(APPEAR_SECONDS).is_none());
    assert!(appear(-1.0).is_none());
}

#[test]
fn vanish_fades_and_frees_the_slot() {
    for kind in [Vanish::Shrink, Vanish::Poof] {
        let (start, share) = vanish(kind, 0.0).expect("leaving");
        assert!(rest_like(&start) && near(share, 1.0));
        let (end, end_share) = vanish(kind, VANISH_SECONDS * 0.99).expect("leaving");
        assert!(end.opacity < 0.05 && end_share < 0.05);
        assert!(vanish(kind, VANISH_SECONDS).is_none());
    }
    let poof = vanish(Vanish::Poof, VANISH_SECONDS * 0.5).expect("leaving");
    let shrink = vanish(Vanish::Shrink, VANISH_SECONDS * 0.5).expect("leaving");
    assert!(poof.0.scale_x > 1.0 && shrink.0.scale_x < 1.0);
}

#[test]
fn poses_combine() {
    let a = Pose {
        lift: 0.3,
        ..Pose::scaled(1.2)
    };
    let b = Pose {
        lift: 0.3,
        opacity: 0.5,
        rotation: 0.1,
        ..Pose::scaled(0.5)
    };
    let c = a.then(b);
    assert!(near(c.scale_x, 0.6) && near(c.opacity, 0.5) && near(c.rotation, 0.1));
    assert!(near(c.lift, MAX_LIFT));
    assert!(!Pose::REST.moving() && c.moving());
}

#[test]
fn affine_keeps_the_centre_and_turns_around_it() {
    let (from, to) = ([10.0_f32; 2], [100.0_f32, 50.0]);
    let m = affine(2.0, 2.0, PI / 2.0, (from[0], from[1]), (to[0], to[1]));
    let map = |x: f32, y: f32| (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
    let (cx, cy) = map(10.0, 10.0);
    assert!(near(cx, 100.0) && near(cy, 50.0));
    // A point right of the centre ends up below it, twice as far (clockwise on screen).
    let (rx, ry) = map(11.0, 10.0);
    assert!(near(rx, 100.0) && near(ry, 52.0));
    let same = (3.0_f32, 4.0_f32);
    let id = affine(1.0, 1.0, 0.0, same, same);
    assert!(near(id[0], 1.0) && near(id[3], 1.0) && near(id[4], 0.0) && near(id[5], 0.0));
}
