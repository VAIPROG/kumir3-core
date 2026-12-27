//! End-to-end benchmarks. Input generation and verification are outside timers.
mod http;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use wait4::Wait4;

fn report(name: &str, mut samples: Vec<Duration>, mut rss: Vec<u64>) {
    samples.sort_unstable();
    let percentile =
        |p: usize| samples[(p * samples.len()).div_ceil(100) - 1].as_secs_f64() * 1000.;
    let memory = if rss.is_empty() {
        String::new()
    } else {
        rss.sort_unstable();
        format!(" peak_rss={:.2}MiB", rss[rss.len() / 2] as f64 / 1048576.)
    };
    println!(
        "{name:24} n={} p50={:.3}ms p95={:.3}ms{memory}",
        samples.len(),
        percentile(50),
        percentile(95)
    );
}

fn programs(root: &Path) -> Vec<(&'static str, String, &'static str)> {
    let parallel = fs::read_to_string(root.join("examples/tasks/parallel.kum")).unwrap();
    let serial = parallel.replace("параллельно(", "(").replace("ждать ", "");
    let larger = |source: &str| {
        source
            .replace("1, 5000)", "1, 100000)")
            .replace("5001, 10000)", "100001, 200000)")
    };
    let mut cases = vec![
        (
            "tasks-large-serial",
            larger(&serial),
            "20000100000\n15000050000",
        ),
        (
            "tasks-large-pool",
            larger(&parallel),
            "20000100000\n15000050000",
        ),
        ("tasks-serial", serial, "50005000\n37502500"),
        ("tasks-pool", parallel, "50005000\n37502500"),
        (
            "calls",
            fs::read_to_string(root.join("examples/bench/calls.kum")).unwrap(),
            "4999050990",
        ),
        (
            "first-char",
            fs::read_to_string(root.join("examples/bench/first-char.kum")).unwrap(),
            "ё",
        ),
    ];
    let ones = vec![1; 4096];
    for (name, expr) in [
        (
            "methods",
            "м.длина() + м.первая() + м.последняя() + м.индекс(1)",
        ),
        (
            "functions",
            "длина(м) + первый(м) + последний(м) + индекс(м, 1)",
        ),
    ] {
        cases.push((name,format!("алг главный\nнач\nтаб цел м := {ones:?}\nцел итог := 0\nнц для i от 1 до 1000\nитог := итог + {expr}\nкц\nвывод итог\nкон\n"),"4099000"));
    }
    let matrix = vec![vec![1; 64]; 64];
    for (name, action, result, expected) in [
        ("read", "сумма := сумма + м[i][j]", "сумма", "4096"),
        ("write", "м[i][j] := i + j", "м[63][63]", "126"),
        (
            "computed",
            "м[63 - i][j] := м[63 - i][j] + i + j",
            "м[0][63]",
            "127",
        ),
    ] {
        cases.push((name,format!("алг главный\nнач\nтаб таб цел м := {matrix:?}\nцел сумма := 0\nнц для i от 0 до 63\nнц для j от 0 до 63\n{action}\nкц\nкц\nвывод {result}\nкон\n"),expected));
    }
    for (name, expr, expected) in [
        ("position", "позиция(текст, \"я\")", "0"),
        ("replace", "длина(заменить(текст, \"ё\", \"а\"))", "8000000"),
        ("right", "справа(текст, 2)", "ёж"),
        ("occurrences", "текст.вхождений(\"ёж\")", "4000000"),
    ] {
        cases.push((
            name,
            format!(
                "алг главный\nнач\nлит текст := повторить(\"ёж\", 4000000)\nвывод {expr}\nкон\n"
            ),
            expected,
        ));
    }
    for (name, expr, expected) in [
        ("split-join", "длина(соединить(части, \",\"))", "300000"),
        ("unique", "части.уникальные().длина()", "2"),
        ("sort", "части.сортировать().последняя()", "ёж"),
    ] {
        cases.push((name,format!("алг главный\nнач\nлит текст := повторить(\"ёж,\", 100000)\nтаб лит части := разделить(текст, \",\")\nвывод {expr}\nкон\n"),expected));
    }
    cases.push((
        "sort-full",
        "алг главный\nнач\nлит текст := повторить(\"ёж,\", 100000)\nтаб лит части := разделить(текст, \",\")\nтаб лит итог := части.сортировать()\nвывод итог.индекс(\"ёж\"), \" \", итог.длина()\nкон\n".into(),
        "2 100001",
    ));
    cases
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let bins: Vec<PathBuf> = env::args_os()
        .skip(1)
        .map(|p| fs::canonicalize(p).expect("kumir3-interpreter"))
        .collect();
    assert!(
        (1..=2).contains(&bins.len()),
        "kumir-bench CLI [SECOND_CLI]"
    );
    let dir = tempfile::tempdir().unwrap();
    let filter = env::var("KUMIR_BENCH_FILTER").unwrap_or_default();
    let runs: usize = env::var("KUMIR_BENCH_RUNS")
        .unwrap_or_else(|_| "7".into())
        .parse()
        .unwrap();
    assert!(runs > 0);
    let mut ran = false;
    for (name, source, expected) in programs(root) {
        if !name.contains(&filter) {
            continue;
        }
        ran = true;
        let path = dir.path().join(format!("{name}.kum"));
        fs::write(&path, source).unwrap();
        let mut results = vec![(Vec::new(), Vec::new()); bins.len()];
        for round in 0..=runs {
            for i in 0..bins.len() {
                let idx = (i + round) % bins.len();
                let mut cmd = Command::new(&bins[idx]);
                cmd.arg(&path).stdout(std::process::Stdio::piped());
                let start = Instant::now();
                let mut child = cmd.spawn().unwrap();
                let mut out = String::new();
                child
                    .stdout
                    .take()
                    .unwrap()
                    .read_to_string(&mut out)
                    .unwrap();
                let usage = child.wait4().unwrap();
                let elapsed = start.elapsed();
                assert!(usage.status.success(), "{name}: {}", usage.status);
                assert_eq!(out.trim_end(), expected, "{name}");
                if round > 0 {
                    results[idx].0.push(elapsed);
                    results[idx].1.push(usage.rusage.maxrss);
                }
            }
        }
        for (idx, (times, memory)) in results.into_iter().enumerate() {
            report(&format!("[{}] {name}", idx + 1), times, memory);
        }
    }
    if "http".contains(&filter) || filter == "https" {
        ran = true;
        for (i, bin) in bins.iter().enumerate() {
            http::bench(
                i + 1,
                bin,
                &root.join("examples/backend/api.kum"),
                runs * 10,
                filter == "https",
            );
        }
    }
    if "routes".contains(&filter) {
        ran = true;
        for (i, bin) in bins.iter().enumerate() {
            http::routes(
                i + 1,
                bin,
                &root.join("examples/backend/routes.kum"),
                runs * 10,
            );
        }
    }
    assert!(ran, "no matching benchmark");
}
