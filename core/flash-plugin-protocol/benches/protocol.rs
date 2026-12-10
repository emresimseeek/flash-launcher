//! One plugin reply at the row cap: the reader thread parses the envelope, decodes `result` as a
//! query result and checks every row and action, once per reply.
#![expect(clippy::expect_used, reason = "a bench fails loudly on a bad setup")]

use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use flash_plugin_protocol::base64;
use flash_plugin_protocol::decode::{Incoming, Line, Reply, decode_line, query_result};
use flash_plugin_protocol::limits::CAP_REPLY_BODY_BYTES;

/// A 500-row reply line with three actions per row, as a plugin at the row cap sends it.
fn reply_line() -> String {
    let rows: Vec<String> = (0..500)
        .map(|i| {
            format!(
                r#"{{"id":"r{i}","title":"rust-lang/rust {i}","subtitle":"Empowering everyone {i}","accessory":"98k","actions":[{{"kind":"openUrl","title":"Open in Browser","url":"https://github.com/rust-lang/rust/{i}"}},{{"kind":"copyText","title":"Copy URL","text":"https://github.com/rust-lang/rust/{i}"}},{{"kind":"run","title":"Star","id":"star","data":{{"repo":"rust-lang/rust"}}}}]}}"#
            )
        })
        .collect();
    format!(
        r#"{{"jsonrpc":"2.0","id":42,"result":{{"rows":[{}]}}}}"#,
        rows.join(",")
    )
}

fn parse_reply_500(c: &mut Criterion) {
    let line = reply_line();
    let mut group = c.benchmark_group("protocol");
    group.bench_function("parse_reply_500", |b| {
        b.iter(|| {
            let Ok(Line::Message(Incoming::Response(_, Reply::Result(raw)))) =
                decode_line(black_box(&line))
            else {
                panic!("a query reply");
            };
            let rows = query_result(raw).expect("rows");
            assert_eq!(rows.rows.len(), 500);
            black_box(rows);
        });
    });
    group.bench_function("base64_4mib", |b| {
        let raw: Vec<u8> = (0..CAP_REPLY_BODY_BYTES)
            .map(|i| u8::try_from(i & 0xFF).unwrap_or(0))
            .collect();
        b.iter(|| {
            let encoded = base64::encode(black_box(&raw));
            let decoded = base64::decode(black_box(&encoded)).expect("valid base64");
            assert_eq!(decoded.len(), raw.len());
            black_box(decoded);
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().measurement_time(Duration::from_secs(3));
    targets = parse_reply_500
}
criterion_main!(benches);
