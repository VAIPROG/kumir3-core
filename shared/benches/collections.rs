//! Measure materialization independently of parsing, process startup and I/O.
use shared::{collections::sorted, types::Value};
use std::{hint::black_box, time::Instant};

fn run(label: &str, values: Vec<Value>) {
    let mut reference: Vec<_> = values.iter().collect();
    reference.sort();
    let mut times = Vec::new();
    for i in 0..=21 {
        let start = Instant::now();
        let output = black_box(sorted(black_box(&values)));
        let elapsed = start.elapsed();
        let Value::Array(actual) = output else {
            unreachable!()
        };
        assert!(actual.iter().eq(reference.iter().copied()));
        if i > 0 {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    println!(
        "sort/{label} n={} p50={:.3}ms p95={:.3}ms",
        values.len(),
        times[10].as_secs_f64() * 1000.,
        times[19].as_secs_f64() * 1000.
    );
}

fn main() {
    subtraction(
        "ascii",
        "abcde".repeat(200_000),
        "b",
        &"acde".repeat(200_000),
    );
    subtraction(
        "unicode",
        "ёжик".repeat(125_000),
        "ёж",
        &"ик".repeat(125_000),
    );
    subtraction(
        "cascade",
        "a".repeat(500_000) + &"b".repeat(500_000),
        "ab",
        "",
    );
    let absent = "0123456789".repeat(100_000);
    subtraction("absent", absent.clone(), "xyz", &absent);
    run(
        "repeated",
        "ёж,"
            .repeat(100_000)
            .split(',')
            .map(|s| Value::String(s.into()))
            .collect(),
    );
    // Fixed permutation, independent of the platform RNG.
    let mut indices: Vec<i64> = (0..100_001).collect();
    let mut state = 12345u64;
    for i in (1..indices.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        indices.swap(i, (state % (i + 1) as u64) as usize);
    }
    run(
        "shuffled-strings",
        indices
            .iter()
            .map(|i| Value::String(format!("код-{i:06}")))
            .collect(),
    );
    run(
        "shuffled-integers",
        indices.into_iter().map(Value::from).collect(),
    );
}

fn subtraction(label: &str, text: String, pattern: &str, expected: &str) {
    let mut times = Vec::new();
    for _ in 0..31 {
        let input = text.clone();
        let start = Instant::now();
        let output = black_box(shared::math::MathOperators::remove_all_substring_bytes(
            input,
            black_box(pattern),
        ));
        times.push(start.elapsed());
        assert_eq!(output, expected);
    }
    times.sort_unstable();
    println!(
        "subtract/{label} bytes={} p50={:.3}ms p95={:.3}ms",
        text.len(),
        times[15].as_secs_f64() * 1000.,
        times[29].as_secs_f64() * 1000.
    );
}
