//! Benchmark for URL parse, declared-host match, and globally-reachable address check.
#![expect(clippy::expect_used, reason = "a bench fails loudly on a bad setup")]

use std::hint::black_box;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use flash_http::addr::is_globally_reachable;
use flash_http::policy::validate_url;

fn net_policy_check(c: &mut Criterion) {
    let declared = vec![
        "api.example.com".to_owned(),
        "*.cdn.example.com".to_owned(),
        "media.tenor.com".to_owned(),
    ];
    let url = "https://img.cdn.example.com/v1/gifs/search?q=cats&limit=20";
    let ip = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));

    let mut group = c.benchmark_group("caps");
    group.bench_function("net_policy_check", |b| {
        b.iter(|| {
            let (uri, host) = validate_url(black_box(url), black_box(&declared)).expect("allowed");
            let ok = is_globally_reachable(black_box(ip));
            assert!(ok);
            black_box((uri, host));
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().measurement_time(Duration::from_secs(3));
    targets = net_policy_check
}
criterion_main!(benches);
