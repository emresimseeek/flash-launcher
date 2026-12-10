//! The calculator on its own: a mix of real calculations through parse and both
//! formats, and the words it must refuse while the user types a name. Budgeted in tests/budgets/budgets.toml.

use std::hint::black_box;

use criterion::{Criterion, criterion_group};
use flash_core::plugins::calculator::{
    DEFAULT_REM_PX, evaluate, evaluate_at, first_zone_offset, precheck,
};
use flash_core::{DecimalSeparator, HourCycle, Locale};

const MIX: [&str; 10] = [
    "5/2",
    "2+3*4",
    "(2+3)*4",
    "2^3^2",
    "50 + 10%",
    "200 - 25%",
    "1/3",
    "1234567*10",
    "10^15",
    "  7 * 6  ",
];

const WORDS: [&str; 10] = [
    "gc",
    "7-zip",
    "notepad++",
    "slack",
    "1password",
    "c++",
    "42",
    "vs code",
    "saf",
    "(2+",
];

const UNITS_MIX: [&str; 10] = [
    "5 km in mi",
    "100 f to c",
    "5 GB in MB",
    "1 GiB in MB",
    "2rem in px",
    "0xff",
    "255 in hex",
    "15% of 85",
    "20% off 80 kg",
    "5 ft + 3 in",
];

const WORDS_2: [&str; 10] = [
    "3d builder",
    "1 password",
    "4k video downloader",
    "7 days to die",
    "2 in 1 laptop",
    "5k player",
    "0x",
    "10x",
    "3d",
    "x86",
];

const TIME_MIX: [&str; 10] = [
    "time in Tokyo",
    "5pm ldn in sf",
    "17:00 in tokyo",
    "days until 2026-12-25",
    "today + 30 days",
    "2026-01-31 + 1 month",
    "week number",
    "week 44 2026",
    "unix time",
    "1700000000 to date",
];

const WORDS_3: [&str; 10] = [
    "time machine",
    "today",
    "tomorrow",
    "notion",
    "teams",
    "terminal",
    "tokyo",
    "weather",
    "unix",
    "now playing",
];

const BENCH_NOW_MS: i64 = 1_796_103_120_000;

fn calc(c: &mut Criterion) {
    let mut group = c.benchmark_group("calc");
    group.bench_function("eval_mix", |b| {
        b.iter(|| {
            for text in MIX {
                black_box(evaluate(black_box(text), DecimalSeparator::Dot));
            }
        });
    });
    // What the calculator plugin costs a keystroke that is not a calculation.
    group.bench_function("reject_words", |b| {
        b.iter(|| {
            for text in WORDS {
                let sep = DecimalSeparator::Dot;
                black_box(precheck(black_box(text), sep) && evaluate(text, sep).is_some());
            }
        });
    });
    group.bench_function("eval_units", |b| {
        b.iter(|| {
            for text in UNITS_MIX {
                black_box(evaluate(black_box(text), DecimalSeparator::Dot));
            }
        });
    });
    group.bench_function("reject_words_2", |b| {
        b.iter(|| {
            for text in WORDS_2 {
                let sep = DecimalSeparator::Dot;
                black_box(precheck(black_box(text), sep) && evaluate(text, sep).is_some());
            }
        });
    });
    let locale = Locale {
        time_zone: Some("Europe/Istanbul".to_owned()),
        hour_cycle: HourCycle::TwentyFour,
        currency: None,
    };
    // Warm up the zones used in TIME_MIX before benchmarking steady-state evaluation.
    for text in TIME_MIX {
        let _ = evaluate_at(
            text,
            DecimalSeparator::Dot,
            DEFAULT_REM_PX,
            BENCH_NOW_MS,
            &locale,
        );
    }
    group.bench_function("eval_time", |b| {
        b.iter(|| {
            for text in TIME_MIX {
                black_box(evaluate_at(
                    black_box(text),
                    DecimalSeparator::Dot,
                    DEFAULT_REM_PX,
                    BENCH_NOW_MS,
                    &locale,
                ));
            }
        });
    });
    group.bench_function("reject_words_3", |b| {
        b.iter(|| {
            for text in WORDS_3 {
                let sep = DecimalSeparator::Dot;
                black_box(
                    precheck(black_box(text), sep)
                        && evaluate_at(text, sep, DEFAULT_REM_PX, BENCH_NOW_MS, &locale).is_some(),
                );
            }
        });
    });
    group.bench_function("first_zone", |b| {
        b.iter(|| {
            black_box(first_zone_offset(
                black_box("Asia/Tokyo"),
                BENCH_NOW_MS / 1000,
            ))
        });
    });
    group.finish();
}

criterion_group!(benches, calc);
