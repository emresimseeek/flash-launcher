use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use jiff::Timestamp;

use crate::model::{MissPolicy, ScheduleKind};
use crate::schedule::{
    AutomationScheduler, MIN_INTERVAL_SECS, compute_next_run_ms, evaluate_due_schedule,
    failure_backoff_ms,
};

#[test]
fn schedule_computations_enforce_interval_floor_dst_and_miss_policy() {
    let now_ms: i64 = "2026-12-07T08:50:00Z"
        .parse::<Timestamp>()
        .unwrap()
        .as_millisecond();

    // Interval enforces 300s minimum
    assert!(compute_next_run_ms(&ScheduleKind::Interval { every_secs: 60 }, now_ms).is_err());
    let next_interval = compute_next_run_ms(
        &ScheduleKind::Interval {
            every_secs: MIN_INTERVAL_SECS,
        },
        now_ms,
    )
    .unwrap()
    .unwrap();
    assert_eq!(next_interval, now_ms + 300_000);

    // OneShot in future returns at_ms, in past returns None
    assert_eq!(
        compute_next_run_ms(
            &ScheduleKind::OneShot {
                run_at_ms: now_ms + 1_000
            },
            now_ms
        )
        .unwrap(),
        Some(now_ms + 1_000)
    );
    assert_eq!(
        compute_next_run_ms(
            &ScheduleKind::OneShot {
                run_at_ms: now_ms - 1
            },
            now_ms
        )
        .unwrap(),
        None
    );

    // Daily UTC at 09:00 fires 10 minutes after 08:50
    let daily_next = compute_next_run_ms(
        &ScheduleKind::Daily {
            hour: 9,
            minute: 0,
            tz: "UTC".to_owned(),
        },
        now_ms,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        daily_next,
        "2026-12-07T09:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_millisecond()
    );

    // Cron DST spring-forward in America/New_York skips nonexistent 02:30 -> 03:30
    let before_spring = "2026-03-08T01:00:00-05:00"
        .parse::<Timestamp>()
        .unwrap()
        .as_millisecond();
    let spring_next = compute_next_run_ms(
        &ScheduleKind::Cron {
            expr: "30 2,3 * * *".to_owned(),
            tz: "America/New_York".to_owned(),
        },
        before_spring,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        spring_next,
        "2026-03-08T03:30:00-04:00"
            .parse::<Timestamp>()
            .unwrap()
            .as_millisecond()
    );

    // MissPolicy: Skip ignores stale misses past grace window; RunOnce fires once
    let sched = ScheduleKind::Interval { every_secs: 3600 };
    let (fire_skip, next_skip) =
        evaluate_due_schedule(&sched, now_ms - 600_000, now_ms, MissPolicy::Skip, 60_000).unwrap();
    assert!(!fire_skip);
    assert_eq!(next_skip, Some(now_ms + 3_600_000));

    let (fire_once, _) = evaluate_due_schedule(
        &sched,
        now_ms - 600_000,
        now_ms,
        MissPolicy::RunOnce,
        60_000,
    )
    .unwrap();
    assert!(fire_once);

    // Exponential failure backoff auto-disables at 5 consecutive failures
    assert_eq!(failure_backoff_ms(1), Some(120_000));
    assert_eq!(failure_backoff_ms(2), Some(600_000));
    assert_eq!(failure_backoff_ms(3), Some(1_800_000));
    assert_eq!(failure_backoff_ms(4), Some(1_800_000));
    assert_eq!(failure_backoff_ms(5), None);
}

#[test]
fn lazy_scheduler_spawns_only_when_enabled_and_exits_at_zero() {
    let sched = AutomationScheduler::new();
    assert!(!sched.is_running());

    let ticks = Arc::new(AtomicUsize::new(0));
    let t = Arc::clone(&ticks);
    sched.sync_enabled(1, move || {
        t.fetch_add(1, Ordering::SeqCst);
        Some(Duration::from_millis(20))
    });

    for _ in 0..100 {
        if ticks.load(Ordering::SeqCst) >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ticks.load(Ordering::SeqCst) >= 2);
    assert!(sched.is_running());

    // Dropping enabled count to 0 cleanly stops and joins the worker thread (0 idle threads).
    sched.sync_enabled(0, || None);
    assert!(!sched.is_running());
}
