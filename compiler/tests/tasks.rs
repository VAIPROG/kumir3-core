use kumir3_compiler::Compiler;

fn generate(source: &str, level: u8) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("task.rs");
    let mut compiler = Compiler::new();
    compiler.set_opt_level(level);
    compiler.compile_to_rust(source, &path)?;
    Ok(std::fs::read_to_string(path).unwrap())
}

#[test]
fn preserve_task_calls_at_every_optimization_level() {
    for level in 0..=3 {
        for source in [
            include_str!("../../examples/tasks/queue.kum"),
            include_str!("../../examples/tasks/nested.kum"),
            include_str!("../../examples/tasks/channels.kum"),
        ] {
            let code = generate(source, level).unwrap();
            assert!(code.contains("enqueue(move"));
            assert!(code.contains("wait_for(&v"));
        }
    }
}

#[test]
fn forbid_write_back_and_non_calls() {
    for call in ["менять(номер)", "42"] {
        let source = format!(
            "алг менять(аргрез цел х)\nнач\nх := 2\nкон\nалг асинх главный\nнач\nцел номер := 1\nавто дело := запустить {call}\nкон"
        );
        let msg = generate(&source, 3).unwrap_err();
        assert!(
            msg.contains("выходные параметры") || msg.contains("вызов алгоритма"),
            "{msg}"
        );
    }
}

#[test]
fn legacy_program_does_not_need_the_task_runtime() {
    let source =
        include_str!("../../examples/tasks/queue.kum").replace("алг асинх главный", "алг главный");
    assert!(!generate(&source, 3).unwrap().contains("enqueue(move"));
}

#[test]
fn check_isolation_before_generating_worker_calls() {
    let source = include_str!("../../examples/tasks/parallel.kum");
    for level in 0..=3 {
        assert!(generate(source, level).unwrap().contains("compute(move ||"));
    }
    for effect in ["вывод итог", "итог := внешняя", "итог := другой(1)"]
    {
        let invalid = source.replace("знач := итог", &format!("{effect}\n    знач := итог"));
        let err = generate(&invalid, 3).unwrap_err();
        let expected = if effect == "итог := внешняя" {
            "Неопределённая переменная: внешняя"
        } else {
            "изолированный"
        };
        assert!(err.contains(expected), "{err}");
    }
}

#[test]
fn preserve_routes_at_every_optimization_level() {
    for level in 0..=3 {
        let code = generate(include_str!("../../examples/backend/routes.kum"), level).unwrap();
        let dynamic = code.matches("router.add(").count();
        let literals = code.matches("router.add_literal_get(").count();
        let templates = code.matches("router.add_template_get(").count();
        assert_eq!(templates, 1);
        assert_eq!(dynamic + literals + templates, 13);
        assert_eq!(literals, 1);
        assert!(code.contains(r#"router.add_literal_get("/hello/team", &kumir_команда());"#));
        assert_eq!(code.matches("router.describe(").count(), 13);
    }
}
