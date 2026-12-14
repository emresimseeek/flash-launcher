use std::time::Duration;

use super::*;
use crate::dock::effects::{APPEAR_SECONDS, Effect, VANISH_SECONDS};
use crate::dock::model::IconSource;

fn app(key: &str, running: bool) -> Item {
    Item {
        kind: ItemKind::App,
        key: key.to_owned(),
        target: key.to_owned(),
        label: key.to_owned(),
        pinned: true,
        windows: if running { vec![1] } else { Vec::new() },
        active: false,
        icon: IconSource::None,
    }
}

fn keys(s: &Shown) -> Vec<&str> {
    s.items.iter().map(|i| i.key.as_str()).collect()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn first_list_does_not_animate() {
    let mut a = Animator::default();
    let t = Instant::now();
    a.arrive(&[], &[app("a", false)], t);
    assert!(!a.busy());
}

#[test]
fn arrivals_grow_in_and_leavers_stay_as_ghosts_until_gone() {
    let mut a = Animator::default();
    let t = Instant::now();
    let old = vec![app("a", false), app("b", false), app("c", false)];
    let new = vec![app("a", false), app("c", false), app("d", false)];
    a.arrive(&old, &new, t);
    let shown = a.shown(&new);
    assert_eq!(keys(&shown), vec!["a", "b", "c", "d"]);
    assert_eq!(shown.ghost, vec![false, true, false, false]);
    let (born, w) = a.pose(&shown.items[3], 3, false, t);
    assert!(born.scale_x < 0.5 && w.abs() < 1e-6);
    let (gone, gw) = a.pose(&shown.items[1], 1, true, t + ms(10));
    assert!(gone.opacity < 1.0 && gw < 1.0);
    assert!(a.busy());
    let later = t + Duration::from_secs_f32(APPEAR_SECONDS.max(VANISH_SECONDS) + 0.01);
    assert!(a.prune(later), "the ghost left");
    assert_eq!(keys(&a.shown(&new)), vec!["a", "c", "d"]);
    assert!(!a.busy());
}

#[test]
fn a_returning_item_cancels_its_ghost() {
    let mut a = Animator::default();
    let t = Instant::now();
    let both = vec![app("a", false), app("b", false)];
    let one = vec![app("a", false)];
    a.arrive(&both, &one, t);
    a.arrive(&one, &both, t + ms(50));
    assert_eq!(keys(&a.shown(&both)), vec!["a", "b"]);
}

#[test]
fn poof_only_for_items_that_really_leave() {
    let mut a = Animator::default();
    let t = Instant::now();
    a.poof(&app("idle", false), 0, t);
    a.poof(&app("busy", true), 1, t);
    let shown = a.shown(&[app("busy", true)]);
    assert_eq!(keys(&shown), vec!["idle", "busy"]);
    let (p, _) = a.pose(&shown.items[0], 0, true, t + ms(100));
    assert!(p.scale_x > 1.0, "a puff grows as it fades");
    // A later model change that drops "idle" adds no second ghost.
    a.arrive(
        &[app("idle", false), app("busy", true)],
        &[app("busy", true)],
        t + ms(20),
    );
    assert_eq!(keys(&a.shown(&[app("busy", true)])), vec!["idle", "busy"]);
}

#[test]
fn hover_never_cuts_a_launch_short() {
    let mut a = Animator::default();
    let t = Instant::now();
    let bounce = Spec::new(Effect::Bounce, 0.6, 1.0, 1);
    let jelly = Spec::new(Effect::Jelly, 0.4, 1.0, 1);
    a.trigger("a", Trigger::Launch, bounce, t);
    a.trigger("a", Trigger::Mouseover, jelly, t + ms(100));
    let (p, _) = a.pose(&app("a", false), 0, false, t + ms(150));
    assert!(
        p.lift > 0.0 && (p.scale_x - 1.0).abs() < 1e-6,
        "still bouncing"
    );
    // Attention replaces a running hover.
    a.trigger("b", Trigger::Mouseover, jelly, t);
    a.trigger(
        "b",
        Trigger::Attention,
        Spec::new(Effect::Shake, 0.5, 1.0, 1),
        t + ms(10),
    );
    let (q, _) = a.pose(&app("b", false), 1, false, t + ms(60));
    assert!(q.shift.abs() > 0.0);
    a.trigger("c", Trigger::Launch, Spec::NONE, t);
    assert!(!a.running.contains_key("c"));
}

#[test]
fn customize_mode_jiggles_apps_but_not_dividers() {
    let mut a = Animator::default();
    let t = Instant::now();
    a.edit = Some(t);
    let later = t + ms(530);
    let (p, _) = a.pose(&app("a", false), 0, false, later);
    assert!(p.rotation.abs() > 0.0);
    let (d, _) = a.pose(&Item::divider(), 1, false, later);
    assert!(d.rotation.abs() < 1e-9);
    assert!(a.busy());
    a.clear();
    assert!(a.busy(), "clearing motion keeps customize mode");
}
