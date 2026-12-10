//! Combined Criterion bench runner for `flash-search` budgeted benchmarks (`search` and `typing`).

#[path = "support/mod.rs"]
#[expect(dead_code, reason = "shared corpus helpers used across bench modules")]
mod support;

#[path = "support/typing.rs"]
#[expect(dead_code, reason = "shared typing helpers used by typing bench")]
mod typing_support;

mod search;
mod typing;

criterion::criterion_main!(search::benches, typing::benches);
