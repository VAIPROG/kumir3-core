use std::process::{Command, Output};

fn run(source: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.kum");
    std::fs::write(&path, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"))
        .arg(path)
        .output()
        .unwrap()
}

fn output(source: &str) -> String {
    let result = run(source);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
        .trim()
        .to_owned()
}

#[test]
fn captures_at_spawn_and_waits_once() {
    assert_eq!(
        output(include_str!("../../examples/tasks/queue.kum")),
        "обе в очереди\nстарт 3\nстарт 4\n16\n9"
    );
}

#[test]
fn yield_and_nested_wait() {
    assert_eq!(
        output(include_str!("../../examples/tasks/nested.kum")),
        "начало\nотметка\nпосле уступки\nвнутри\n41"
    );
}

#[test]
fn old_entry_point_keeps_eager_spawn() {
    let source =
        include_str!("../../examples/tasks/queue.kum").replace("алг асинх главный", "алг главный");
    assert_eq!(output(&source), "старт 3\nстарт 4\nобе в очереди\n16\n9");
}

#[test]
fn child_failure_surfaces_only_at_wait() {
    let source = "алг цел ошибка_задачи(цел д)\nнач\nзнач := 10 / д\nкон\nалг асинх главный\nнач\nавто дело := запустить ошибка_задачи(0)\nвывод 42\nкон";
    assert_eq!(output(source), "42");
    let result = run(&source.replace("вывод 42", "ждать дело"));
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("ноль"),
        "{result:?}"
    );
}

#[test]
fn rejects_write_back_and_non_calls() {
    for call in ["менять(номер)", "42"] {
        let source = format!(
            "алг менять(аргрез цел х)\nнач\nх := 2\nкон\nалг асинх главный\nнач\nцел номер := 1\nавто дело := запустить {call}\nкон"
        );
        let result = run(&source);
        assert!(!result.status.success());
        let msg = String::from_utf8_lossy(&result.stderr);
        assert!(
            msg.contains("выходные параметры") || msg.contains("вызов алгоритма"),
            "{msg}"
        );
    }
}

#[test]
fn parallel_results_and_isolation() {
    let source = include_str!("../../examples/tasks/parallel.kum");
    assert_eq!(output(source), "50005000\n37502500");
    for effect in ["вывод итог", "итог := внешняя", "итог := другой(1)"]
    {
        let invalid = source.replace("знач := итог", &format!("{effect}\n    знач := итог"));
        let result = run(&invalid);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("изолированный"),
            "{result:?}"
        );
    }
}

#[test]
fn rejects_excessive_wait_depth() {
    let source = "алг асинх цел глубже(цел х)\nнач\nзнач := ждать глубже(х)\nкон\nалг асинх главный\nнач\nвывод ждать глубже(1)\nкон";
    let result = run(source);
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("глубина ожидания"),
        "{result:?}"
    );
}

#[test]
fn channel_cancel_and_poll() {
    assert_eq!(
        output(include_str!("../../examples/tasks/channels.kum")),
        "да\nнет\n42\nда\n42\nда"
    );
}
