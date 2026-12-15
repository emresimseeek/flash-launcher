use super::*;

#[test]
fn cpu_load_counts_kernel_without_idle_plus_user() {
    let a = Times {
        idle: 100,
        kernel: 200,
        user: 100,
    };
    let b = Times {
        idle: 150,
        kernel: 300,
        user: 200,
    };
    // 50 idle of 200 total: 75 % busy.
    let load = cpu_load(a, b).unwrap();
    assert!((load - 0.75).abs() < 1e-6);
}

#[test]
fn cpu_load_needs_time_to_pass_forwards() {
    let a = Times {
        idle: 10,
        kernel: 10,
        user: 10,
    };
    assert_eq!(cpu_load(a, a), None);
    let back = Times { idle: 5, ..a };
    assert_eq!(cpu_load(a, back), None);
}

#[test]
fn the_meter_turns_counters_into_rates() {
    let mut m = Meter::default();
    assert_eq!(m.feed(1_000, 500, 1000), Rates::default());
    let r = m.feed(3_000, 1_500, 2000);
    assert_eq!(r, Rates { rx: 1000, tx: 500 });
}

#[test]
fn a_reset_counter_reads_as_zero_not_a_spike() {
    let mut m = Meter::default();
    let _ = m.feed(10_000, 10_000, 1000);
    assert_eq!(m.feed(5, 5, 1000), Rates::default());
    assert_eq!(m.feed(1_005, 5, 1000), Rates { rx: 1000, tx: 0 });
}
