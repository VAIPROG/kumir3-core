use std::process::{Command, Output};

fn run(source: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tables.kum");
    std::fs::write(&path, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"))
        .arg(path)
        .output()
        .unwrap()
}

#[test]
fn indices_preserve_snapshots_borrows_and_unicode() {
    let output = run(r#"
алг цел выбрать(аргрез таб цел м)
нач
    м[0] := м[0] + 1
    знач := 0
кон
алг главный
нач
    таб цел м := [1]
    вывод м[выбрать(м)]
    вывод м[0]
    авто вид := заимствовать измен м
    вид[0] := 8
    вывод м[0]
    лит текст := "ё🦀a"
    вывод текст[1], текст[2], текст[3]
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "1\n2\n8\nё🦀a\n");
}

#[test]
fn in_place_updates_respect_read_only_bindings() {
    for (body, message) in [
        ("конст таб цел м := [1]\nм[0] := 7", "константу"),
        (
            "таб цел м := [1]\nавто вид := заимствовать м\nвид[0] := 7",
            "неизменяемую",
        ),
    ] {
        let output = run(&format!("алг главный\nнач\n{body}\nкон"));
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{output:?}"
        );
    }
}

#[test]
fn russian_collection_methods_reject_invalid_calls() {
    for body in [
        "таб цел m := [1]\nвывод m.первая(2)",
        "таб цел m := [1]\nвывод m.сортировать(2)",
        "вывод сортировать(42)",
        "таб цел m := [1]\nвывод m.индекс()",
        "лит т := \"\"\nвывод т.последняя()",
    ] {
        let output = run(&format!("алг главный\nнач\n{body}\nкон"));
        assert!(!output.status.success(), "{body}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
}

#[test]
fn collection_methods_preserve_receiver_before_mutating_arguments() {
    let output = run(r#"
алг цел изменить(аргрез таб цел м)
нач
    м[0] := м[0] + 1
    знач := 1
кон
алг главный
нач
    таб цел м := [1, 3]
    вывод м.содержит(изменить(м))
    вывод м.первая()
    вывод м.индекс(м[0])
    цел искомое := 3
    вывод м.содержит(искомое)
    вывод первый(м), длина(м), последний(м)
    вывод индекс(м, искомое), содержит(м, 2)
    вывод индекс(м, изменить(м)), первый(м)
    лит путь := "Ё/api"
    вывод путь.содержит("api"), путь.последняя()
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "да\n2\n1\nда\n223\n2да\n03\nдаi\n"
    );
}

#[test]
fn computed_indices_and_searches_preserve_evaluation_order() {
    let output = run(r#"
алг цел изменить(аргрез таб цел м)
нач
    м[0] := м[0] + 1
    знач := 0
кон
алг главный
нач
    таб цел м := [1, 3, 5]
    цел i := 2
    м[i - 1] := м[-i + 2] + 6
    вывод м[i - 1], индекс(м, 3 * i + 1), м.содержит(i + 3)
    вывод м[0 + изменить(м)], м[0]
    вывод м.индекс(2 + изменить(м)), м[0]
    вывод содержит(м, 3 + изменить(м)), м[0]
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "72да\n12\n13\nда4\n"
    );
}

#[test]
fn returned_tables_and_local_assignments_preserve_value_semantics() {
    let output = run(r#"
алг таб цел расширить(таб цел м, цел элемент)
нач
    знач := добавить(м, элемент)
кон
алг главный
нач
    таб цел м := [1, 2]
    таб цел другая := расширить(м, 3)
    другая[0] := 7
    вывод м[0], длина(м), другая[0], удалить_последний(другая), длина(другая)
    цел х := 1
    цел у := перемещение х
    х := у + 1
    авто вид := заимствовать измен х
    вид := 9
    вывод х, у
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "12733\n91\n");
}

#[test]
fn foreach_keeps_unicode_snapshot_when_body_changes_source() {
    let out = run(r#"алг главный
нач
    лит текст := "я🙂"
    нц для буква в текст
        текст := ""
        вывод буква
    кц
кон
"#);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "я\n🙂\n");
}

#[test]
fn empty_table_has_no_average() {
    let out = run("алг главный\nнач\nтаб цел а := []\nвывод а.среднее()\nкон");
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Массив пуст"),
        "{out:?}"
    );
}

#[test]
fn frequency_empty_table_and_invalid_calls() {
    let output =
        run("алг главный\nнач\nтаб цел а := []\nвывод а.уникальные().длина(), а.вхождений(7)\nкон");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "00\n");
    for expr in [
        "уникальные(42)",
        "а.уникальные(1)",
        "а.вхождений()",
        "вхождений(\"ёж\", 1)",
    ] {
        let output = run(&format!(
            "алг главный\nнач\nтаб цел а := [1]\nвывод {expr}\nкон"
        ));
        assert!(!output.status.success(), "{expr}: {output:?}");
    }
}

#[test]
fn string_functions_snapshot_before_side_effects() {
    let output = run(r#"
алг лит изменить(аргрез лит строка)
нач
    строка := "другая"
    знач := "ёж"
кон
алг главный
нач
    лит строка := "кот и ёж"
    вывод позиция(строка, изменить(строка))
    вывод строка
    таб лит части := ["ёж", "", "кот"]
    вывод соединить(части, "/")
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "7\nдругая\nёж//кот\n"
    );
}

#[test]
fn sorted_endpoints_match_materialized_order_and_preserve_input() {
    let output = run(r#"
алг главный
нач
    таб цел баллы := [100, 2, 9, 2]
    таб лит буквы := ["я", "Ё", "🙂", "я"]
    вывод баллы.сортировать().первая(), " ", баллы.sort().last()
    вывод буквы.sort().first(), " ", буквы.сортировать().последняя()
    вывод баллы.соединить(",")
    вывод буквы.сортировать().соединить(",")
кон
"#);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "2 100\nЁ 🙂\n100,2,9,2\nЁ,я,я,🙂\n"
    );
    for source in [
        "таб цел а := []\nвывод а.sort().first()",
        "таб цел а := [1]\nвывод а.sort(5).last()",
    ] {
        assert!(
            !run(&format!("алг главный\nнач\n{source}\nкон"))
                .status
                .success()
        );
    }
}

#[test]
fn kite16_type_checks() {
    let output = run(include_str!("../../examples/set/type_checks.kum"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "да да нет\nда да нет\nда да нет\nтаб лит цел вещ лог сим\n"
    );
    for call in ["это_число()", "is_array(1,2)", "is_string()", "тип(1,2)"] {
        let invalid = run(&format!("алг главный\nнач\nвывод {call}\nкон"));
        assert!(!invalid.status.success(), "{call}");
    }
}

#[test]
fn kite16_search_boundaries_and_mutating_arguments() {
    let output = run(include_str!("../../examples/set/search.kum"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "да да\nнет нет\nда да\nда 6\nда 1 0\n1 да 0\nнет 0 0\nда 99\nнет 8\n"
    );
}
