//! Benchmark verifying a 200-entry signed store index.
#![expect(clippy::expect_used, reason = "a bench fails loudly on a bad setup")]

use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use flash_types::signed_index::{TrustState, certify_key, sign_index, verify};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

const NOW: i64 = 1_750_000_000;

fn index_verify_200(c: &mut Criterion) {
    let rng = SystemRandom::new();
    let root_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("root key");
    let root = Ed25519KeyPair::from_pkcs8(root_pkcs8.as_ref()).expect("root parse");
    let online_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("online key");
    let online = Ed25519KeyPair::from_pkcs8(online_pkcs8.as_ref()).expect("online parse");
    let root_pub: [u8; 32] = root.public_key().as_ref().try_into().expect("32 bytes");
    let online_pub: [u8; 32] = online.public_key().as_ref().try_into().expect("32 bytes");

    let (cert_bytes, cert_sig) =
        certify_key(&root, 1, &online_pub, NOW + 86_400 * 30, NOW).expect("certify");
    let entries: Vec<String> = (0..200)
        .map(|i| {
            format!(
                r#"{{"id":"acme/plugin-{i}","name":"Plugin {i}","version":"1.0.0","build":1,"sha256":"{}"}}"#,
                "a".repeat(64)
            )
        })
        .collect();
    let index_json = format!(
        r#"{{"version":1,"expires":{},"plugins":[{}]}}"#,
        NOW + 86_400,
        entries.join(",")
    );
    let file = sign_index(&cert_bytes, &cert_sig, &online, index_json.as_bytes()).expect("sign");
    let state = TrustState::default();

    let mut group = c.benchmark_group("trust");
    group.bench_function("index_verify_200", |b| {
        b.iter(|| {
            let (verified, next) =
                verify(black_box(&file), black_box(&[root_pub]), &state, NOW).expect("verify");
            assert_eq!(verified.head.version, 1);
            black_box(next);
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().measurement_time(Duration::from_secs(3));
    targets = index_verify_200
}
criterion_main!(benches);
