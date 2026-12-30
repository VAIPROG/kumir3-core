// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! Интеграционные тесты компилятора

use kumir3_compiler::Compiler;
use std::process::Command;

#[test]
fn test_compile_and_run_simple_program() {
    let mut compiler = Compiler::new();
    let dir = std::env::temp_dir().join(format!("kumir-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    for entry in ["Главный", "main"] {
        let source = format!("алг {entry}\nнач\n    вывод \"Ответ=\", 6 * 7\nкон\n");
        compiler.compile_to_exe(&source, &exe).unwrap();
        let output = Command::new(&exe).output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "Ответ=42\n");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn test_compile_to_rust_code() {
    let mut compiler = Compiler::new();

    let source = r#"
алг Тест
нач
    цел x
    x := 10
    x := x + 1
    вывод x
кон
"#;

    let temp_dir = std::env::temp_dir();
    let output = temp_dir.join("test_kumir.rs");

    let result = compiler.compile_to_rust(source, &output);
    assert!(result.is_ok(), "Генерация Rust кода должна пройти успешно");

    // Проверяем что файл создан
    assert!(output.exists(), "Rust файл должен быть создан");

    // Читаем и проверяем содержимое
    let rust_code = std::fs::read_to_string(&output).unwrap();
    assert!(
        rust_code.contains("fn kumir_Тест("),
        "Должна быть функция Тест"
    );
    assert!(
        rust_code.contains("let mut v0: i64;"),
        "Для повторной записи нужна изменяемая переменная"
    );
    assert_native_output(
        "reassign",
        &source.replace("алг Тест", "алг Главный"),
        "11\n",
    );

    // Удаляем временный файл
    let _ = std::fs::remove_file(&output);
}

#[test]
fn test_compile_to_ir() {
    let mut compiler = Compiler::new();

    let source = r#"
алг Сумма
нач
    цел a, b, c
    a := 5
    b := 10
    c := a + b
    вывод c
кон
"#;

    let temp_dir = std::env::temp_dir();
    let output = temp_dir.join("test_kumir.ir");

    let result = compiler.compile_to_ir(source, &output);
    assert!(result.is_ok(), "Генерация IR должна пройти успешно");

    // Проверяем что файл создан
    assert!(output.exists(), "IR файл должен быть создан");

    // Читаем и проверяем содержимое
    let ir_code = std::fs::read_to_string(&output).unwrap();
    assert!(ir_code.contains("IrModule"), "Должен быть IrModule");
    assert!(ir_code.contains("functions"), "Должны быть функции");

    // Удаляем временный файл
    let _ = std::fs::remove_file(&output);
}

#[test]
fn invalid_loops_fail_before_writing_rust() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    for body in [
        "нц пока 1\nвывод 1\nкц",
        "нц 2.5 раз\nвывод 1\nкц",
        "прервать",
        "продолжить",
        "нц для i от 1 до 2.5\nвывод i\nкц",
        "нц 0 раз\nцел x := 7\nкц\nвывод x",
    ] {
        let source = format!("алг Главный\nнач\n{body}\nкон");
        let mut compiler = Compiler::new();
        compiler.check(&source).unwrap();
        assert!(
            compiler.compile_to_rust(&source, &path).is_err(),
            "{source}"
        );
        assert!(!path.exists());
    }
}

#[test]
fn native_loops_match_teaching_examples() {
    for (case, src, expected) in [
        (
            "forms",
            include_str!("../../examples/corpus/1-osnovy/cikly/shest-form.kum"),
            "сумма 12\nсчётчик 4\nё\nж\nготово\n",
        ),
        (
            "bounds",
            include_str!("../../examples/corpus/1-osnovy/cikly/granicy.kum"),
            "старт\n1\n2\n3\n4\nконец\n",
        ),
        (
            "unicode",
            include_str!("../../examples/corpus/1-osnovy/cikly/obhod-stroki.kum"),
            "Букв 6\n",
        ),
        (
            "limits",
            include_str!("../../examples/corpus/1-osnovy/cikly/granicy-cel.kum"),
            "9223372036854775807\n1\n-9223372036854775807\n",
        ),
        ("unnamed", "алг\nнач\nнц 2 раз\nвывод 7\nкц\nкон", "7\n7\n"),
    ] {
        assert_native_output(case, src, expected);
    }
}

#[test]
fn zero_loop_step_is_an_execution_error() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("step{}", std::env::consts::EXE_SUFFIX));
    Compiler::new()
        .compile_to_exe(
            "алг главный\nнач\nнц для i от 1 до 2 шаг 0\nвывод i\nкц\nкон",
            &exe,
        )
        .unwrap();
    let out = Command::new(exe).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Шаг цикла"));
}

#[test]
fn cli_protects_source_before_any_write() {
    let dir = std::env::temp_dir().join(format!("kumir-path-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let source = "алг main\nнач\nвывод 42\nкон\n";
    let input = dir.join("program.ir");
    std::fs::write(&input, source).unwrap();
    let alias = dir.join("alias.rs");
    std::fs::hard_link(&input, &alias).unwrap();
    let rust = dir.join("program.rs");
    for output in [&input, &alias, &rust] {
        let result = Command::new(env!("CARGO_BIN_EXE_kumir3-compiler"))
            .arg(&input)
            .args(["-t", "rust", "--emit-ir", "-o"])
            .arg(output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("исходный файл"));
        assert_eq!(std::fs::read_to_string(&input).unwrap(), source);
        assert!(!rust.exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_boolean_output_preserves_integers() {
    let source = r#"алг Главный
нач
    лог x := 1 > 0
    лог y := нет
    вывод x, " / ", y, " / ", да, " / ", нет, " / ", 1, " / ", 0
    x := не x
    вывод x, " ", x или да, " ", да и y, " ", 2 < 1
кон
"#;
    assert_native_output(
        "bool",
        source,
        "да / нет / да / нет / 1 / 0\nнет да нет нет\n",
    );
}

#[test]
fn native_typed_parameters_result_and_defaults() {
    let source = r#"алг лог больше(цел x, цел y)
нач
    знач := x > y
кон
алг Главный
нач
    лог флаг
    авто ответ := больше(7, 5)
    вывод флаг, " ", ответ, " ", больше(0, 1)
кон
"#;
    assert_native_output("call", source, "нет да нет\n");
}

#[test]
fn invalid_typed_programs_do_not_write_rust() {
    let path = std::env::temp_dir().join(format!("kumir-invalid-{}.rs", std::process::id()));
    let mut compiler = Compiler::new();
    for (body, message) in [
        (
            "конст лог x := да\nx := нет",
            "Нельзя изменить константу 'x'",
        ),
        ("конст лог x := да\nввод x", "Нельзя изменить константу 'x'"),
        ("лог флаг := 1", "нельзя присвоить"),
        ("вывод не 1", "требует логического"),
        ("вывод x", "Неопределённая переменная: x"),
        ("вывод больше(да, 1)", "нельзя присвоить"),
        ("вывод больше(1)", "аргументов"),
    ] {
        let source = format!(
            "алг лог больше(цел x, цел y)\nнач\nзнач := x > y\nкон\nалг Главный\nнач\n{body}\nкон\n"
        );
        compiler.check(&source).unwrap();
        let err = compiler.compile_to_rust(&source, &path).unwrap_err();
        assert!(err.contains(message), "{body}: {err}");
        assert!(!path.exists());
    }
}

#[test]
fn native_short_circuit_matches_corpus() {
    let source = include_str!("../../examples/corpus/2-tipy/logicheskie/vyzovy-v-vyrazheniyah.kum");
    assert_native_output("lazy", source, "да\nнет\nвызов\nда\nвызов\nнет\n");
}

fn assert_native_output(case: &str, source: &str, expected: &str) {
    let dir = std::env::temp_dir().join(format!("kumir-{case}-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Compiler::new();
    for level in 0..=3 {
        compiler.set_opt_level(level);
        compiler.compile_to_exe(source, &exe).unwrap();
        let output = Command::new(&exe).output().unwrap();
        assert!(output.status.success(), "{case} -O {level}: {output:?}");
        assert!(output.stderr.is_empty(), "{case} -O {level}: {output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            expected,
            "{case} -O {level}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_nested_if_continues_after_merge() {
    assert_native_output(
        "nested",
        include_str!("../../examples/corpus/1-osnovy/vetvleniya/posle-vse.kum"),
        "7 42\n",
    );
}

#[test]
fn native_if_selects_only_one_path() {
    let source = r#"алг Главный
нач
    цел x := 0
    если 1 > 0 то
        вывод 1
    иначе
        вывод 2
    все
    если нет то
        вывод "ошибка"
    иначе
        x := 3
    все
    вывод x
кон
"#;
    assert_native_output("selection", source, "1\n3\n");
}

#[test]
fn unsafe_branch_bindings_are_rejected() {
    let path = std::env::temp_dir().join(format!("kumir-branch-{}.rs", std::process::id()));
    for (body, message) in [
        ("если да то\nцел x := 1\nвсе\nвывод x", "x"),
        ("если да то\nцел x := 1\nиначе\nвывод x\nвсе", "x"),
        (
            "если да то\nцел x := 1\nиначе\nлог x := да\nвсе\nвывод x",
            "тип",
        ),
        ("если 1 то\nвывод 2\nвсе", "логическ"),
    ] {
        let source = format!("алг Главный\nнач\n{body}\nкон\n");
        let err = Compiler::new().compile_to_rust(&source, &path).unwrap_err();
        assert!(err.contains(message), "{err}");
        assert!(!path.exists());
    }
}

#[test]
fn native_branch_result() {
    assert_native_output(
        "result",
        r#"алг цел получить(лог флаг)
нач
    если флаг то
        знач := 1
    иначе
        знач := 2
    все
    вывод "после"
кон
алг Главный
нач
    вывод получить(да)
    вывод получить(нет)
кон
"#,
        "после\n1\nпосле\n2\n",
    );
}

#[test]
fn native_branch_if_test() {
    assert_native_output(
        "if-test",
        r#"алг Главный
нач
    если нет то
        лог состояние := нет
    иначе
        лог состояние := да
    все
    вывод состояние
    состояние := не состояние
    вывод состояние
кон
"#,
        "да\nнет\n",
    );
}

#[test]
fn native_recursive_output_parameters() {
    assert_native_output(
        "factorial-count",
        include_str!("../../examples/corpus/3-oop-funkc/algoritmy/faktorial-schetchik.kum"),
        "120 за 5\n",
    );
}

#[test]
fn native_ordered_outputs_and_lazy_calls() {
    assert_native_output(
        "output-order",
        r#"алг заполнить_оба(рез цел x, рез цел y)
нач
    x := 41
    y := 42
кон
алг лог отметить(аргрез лит текст)
нач
    текст := текст + "!"
    знач := да
кон
алг главный
нач
    цел число := 1
    заполнить_оба(число, число)
    лит слово := "ёж"
    вывод нет и отметить(слово)
    вывод слово
    вывод да и отметить(слово)
    вывод число, слово
кон
"#,
        "нет\nёж\nда\n42ёж!\n",
    );
}

#[test]
fn reject_invalid_output_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    for (body, reason) in [
        ("изменить(1 + 2)", "переменной"),
        ("конст цел x := 1\nизменить(x)", "константу"),
        ("лит x := \"x\"\nизменить(x)", "изменить:"),
    ] {
        let source =
            format!("алг изменить(аргрез цел x)\nнач\nx := 2\nкон\nалг главный\nнач\n{body}\nкон");
        let error = Compiler::new().compile_to_rust(&source, &path).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(!path.exists());
    }
}

#[test]
fn native_mutual_recursion() {
    assert_native_output(
        "mutual",
        include_str!("../../examples/corpus/3-oop-funkc/algoritmy/vzaimnaya-rekursiya.kum"),
        "да нет\n",
    );
}

#[test]
fn builtin_collision_is_not_silently_compiled_as_a_user_function() {
    let dir = tempfile::tempdir().unwrap();
    let source = "алг пара(цел x, цел y)\nнач\nвывод x, y\nкон\nалг главный\nнач\nпара(1,2)\nкон";
    let err = Compiler::new()
        .compile_to_rust(source, &dir.path().join("invalid.rs"))
        .unwrap_err();
    assert!(err.contains("встроенной"), "{err}");
}

#[test]
fn native_nested_tables() {
    assert_native_output(
        "ragged",
        include_str!("../../examples/corpus/2-tipy/tablicy/stupenki.kum"),
        "[[10], [3, 4, 99], []]\n[[1, 2], [3, 4, 5], []]\n116\n",
    );
    assert_native_output(
        "cube",
        include_str!("../../examples/corpus/2-tipy/tablicy/kub.kum"),
        "77\n",
    );
}

#[test]
fn native_table_bounds_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("bounds{}", std::env::consts::EXE_SUFFIX));
    for body in ["m[0][-1] := 7", "вывод m[0][1]"] {
        let source = format!("алг главный\nнач\nтаб таб цел m := [[1]]\n{body}\nкон");
        Compiler::new().compile_to_exe(&source, &exe).unwrap();
        let result = Command::new(&exe).output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("вне границ"));
    }
}

#[test]
fn invalid_table_operations_fail_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    for body in [
        "таб цел m := [1, да]",
        "таб цел m := [1]\nвывод m.первая(2)",
        "таб цел m := [1]\nвывод m.сортировать(2)",
        "вывод сортировать(42)",
        "вывод уникальные(42)",
        "таб цел m := [1]\nвывод m.уникальные(1)",
        "таб цел m := [1]\nвывод m.вхождений(да)",
        "вывод вхождений(\"ёж\", 1)",
        "таб цел m := [1]\nвывод m.индекс()",
        "таб цел m := [1]\nm[0] := нет",
        "таб цел m := [1]\nвывод m[да]",
        "таб цел m := [1]\nm[0][0] := 1",
        "конст таб цел m := [1]\nm[0] := 1",
    ] {
        let source = format!("алг главный\nнач\n{body}\nкон");
        assert!(
            Compiler::new().compile_to_rust(&source, &path).is_err(),
            "{body}"
        );
        assert!(!path.exists());
    }
}

#[test]
fn native_kite16_string_functions() {
    assert_native_output(
        "kite16-strings",
        include_str!("../../examples/corpus/2-tipy/stroki/obrabotka-tegov.kum"),
        "ЁЖ🦀\n1071 4\nж 🦀\napi/web..\n",
    );
}

#[test]
fn native_string_and_array_methods() {
    assert_native_output(
        "method-chain",
        include_str!("../../examples/corpus/2-tipy/stroki/cepochka-metodov.kum"),
        "ПУТЬ api 2\nда нет\nда Путь → API\n6\n",
    );
}

#[test]
fn native_russian_collection_methods() {
    assert_native_output(
        "russian-collections",
        include_str!("../../examples/corpus/2-tipy/stroki/russkie-metody.kum"),
        "путь\napi\nда\napi/путь\n2 0 нет\nПИ ИП 2\nпуть api да\n6 3 да\n",
    );
}

#[test]
fn native_average_of_integer_and_real_tables() {
    assert_native_output(
        "average",
        include_str!("../../examples/corpus/2-tipy/tablicy/srednee.kum"),
        "3.5 3.5 3.5\n2 4\n",
    );
}

#[test]
fn native_sort_preserves_source_and_element_types() {
    assert_native_output(
        "sort",
        include_str!("../../examples/corpus/2-tipy/tablicy/sortirovka.kum"),
        "-3 2 2 10\n10 2 -3 2\nарбуз,дыня,яблоко\n1.5 2.5\n",
    );
}

#[test]
fn native_frequency_and_stable_unique() {
    assert_native_output(
        "frequency",
        include_str!("../../examples/corpus/2-tipy/tablicy/chastoty.kum"),
        "7 3 9\n3 0\n7 3 7 9 7\napi,web\n2 2\n1 3 1\n",
    );
}

#[test]
fn native_kite13_division() {
    assert_native_output(
        "kite13-div",
        include_str!("../../examples/corpus/1-osnovy/arifmetika/delenie-kite.kum"),
        "3.5 4 3\n-3 -3 -1 1\n7.5 3.25\n1\nда\n0\n",
    );
}

#[test]
fn arithmetic_errors_are_checked_at_execution() {
    let dir = std::env::temp_dir().join(format!("kumir-div-errors-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Compiler::new();
    compiler.set_opt_level(3);
    for (expr, expected) in [
        ("9223372036854775807 + 1", "Переполнение числа"),
        ("(-9223372036854775807 - 1) - 1", "Переполнение числа"),
        ("9223372036854775807 * 2", "Переполнение числа"),
        ("-(-9223372036854775807 - 1)", "Переполнение числа"),
        ("first(\"\")", "Строка пуста"),
        ("last(\"\")", "Строка пуста"),
        ("asin(2)", "диапазоне [-1, 1]"),
        ("arcsin(-2)", "диапазоне [-1, 1]"),
        ("acos(1.01)", "диапазоне [-1, 1]"),
        ("arccos(-1.01)", "диапазоне [-1, 1]"),
        ("asin(1 + 1 / 9007199254740992)", "диапазоне [-1, 1]"),
        ("7 / 0", "Деление на ноль"),
        ("7 див 0", "Деление на ноль"),
        ("7 мод 0", "Деление на ноль"),
        ("(-9223372036854775807 - 1) див (-1)", "Переполнение"),
    ] {
        let source = format!("алг главный\nнач\nвывод {expr}\nкон\n");
        compiler.compile_to_exe(&source, &exe).unwrap();
        let output = Command::new(&exe).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{expr}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{expr}: {output:?}"
        );
    }
    for stmt in ["цел x := 20 / 5", "вывод 3.5 див 2", "вывод 7 мод 2.5"] {
        let source = format!("алг главный\nнач\n{stmt}\nкон\n");
        assert!(
            compiler
                .compile_to_rust(&source, &dir.join("invalid.rs"))
                .is_err(),
            "{stmt}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_cascading_string_subtraction() {
    assert_native_output(
        "string-sub",
        include_str!("../../examples/corpus/2-tipy/stroki/vychitanie.kum"),
        "[] 1 aabb\nbna\nёж 3\n/api 2\nкот 0\n",
    );
}

#[test]
fn native_inverse_trig() {
    assert_native_output(
        "inverse-trig",
        include_str!("../../examples/corpus/4-biblioteki/matematika/obratnye.kum"),
        "0 0 да да\nда да да да\n",
    );
}

#[test]
fn native_kite16_collection_aliases() {
    assert_native_output(
        "collection-aliases",
        include_str!("../../examples/corpus/2-tipy/tablicy/kite16.kum"),
        "a🚀я a🚀я[]\n4,2,1,2 4,2,1,2 2\n5 6 7 4\nя a я a\nда да да да да да да\n",
    );
}

#[test]
fn native_powers_keep_the_fractional_part() {
    assert_native_output(
        "real-powers",
        "алг главный\nнач\nвывод 2 ** (-1), \" \", 2 ** 3, \" \", pow(-2, 3), \" \", степень(4, 0.5)\nвывод (-2) ** 0.5, \" \", pow(-2, 0.5)\nкон\n",
        "0.5 8 -8 2\nNaN NaN\n",
    );
}

#[test]
fn native_kite16_type_checks() {
    assert_native_output(
        "type-checks",
        include_str!("../../examples/set/type_checks.kum"),
        "да да нет\nда да нет\nда да нет\nтаб лит цел вещ лог сим\n",
    );
}

#[test]
fn native_type_checks_reject_missing_or_extra_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unused.rs");
    for call in ["это_число()", "is_array(1,2)", "is_string()", "тип(1,2)"] {
        let source = format!("алг главный\nнач\nвывод {call}\nкон");
        let error = Compiler::new().compile_to_rust(&source, &path).unwrap_err();
        assert!(
            error.contains("неподдерживаемые аргументы"),
            "{call}: {error}"
        );
    }
}

#[test]
fn kite16_search_boundaries_and_mutating_arguments() {
    assert_native_output(
        "search",
        include_str!("../../examples/set/search.kum"),
        "да да\nнет нет\nда да\nда 6\nда 1 0\n1 да 0\nнет 0 0\nда 99\nнет 8\n",
    );
}

#[test]
fn native_sized_numbers() {
    assert_native_output(
        "sized-numbers",
        include_str!("../../examples/set/widths.kum"),
        concat!(
            "-128 32767 2147483647 9223372036854775807 170141183460469231731687303715884105727\n",
            "255 65535 4294967295 18446744073709551615 340282366920938463463374607431768211455\n",
            "1.25 9007199254740993\n18446744073709551614 256 1\n-127\n",
            "-170141183460469231731687303715884105728 42 2.5 32767\n18446744073709551615 10 63\n"
        ),
    );
}

#[test]
fn native_sized_stores_check_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("bounds{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Compiler::new();
    compiler.set_opt_level(3);
    for (ty, value) in [
        ("цел_8", "128"),
        ("нат_16", "-1"),
        ("нат_64", "18446744073709551616"),
    ] {
        compiler
            .compile_to_exe(
                &format!("алг главный\nнач\n{ty} число := 0\nчисло := {value}\nвывод число\nкон\n"),
                &exe,
            )
            .unwrap();
        let out = Command::new(&exe).output().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("диапазона"));
    }
}

#[test]
fn qualified_system_imports() {
    assert_native_output(
        "qualified-imports",
        r#"
использовать сеть как веб
алг главный
нач
    вывод веб.json_цел("42", "", 0)
    вывод net.json_int("7", "", 0)
    вывод сеть.json_цел("8", "", 0)
    вывод json_int("9", "", 0)
кон
"#,
        "42\n7\n8\n9\n",
    );
}

#[test]
fn invalid_qualified_system_imports() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("invalid.rs");
    for prefix in ["чужой", "время"] {
        let program = format!(
            "использовать сеть как веб\nиспользовать время\nалг главный\nнач\nвывод {prefix}.json_int(\\\"42\\\", \\\"\\\", 0)\nкон\n"
        );
        assert!(Compiler::new().compile_to_rust(&program, &file).is_err());
        assert!(!file.exists());
    }
}

#[test]
fn invalid_kite16_callbacks_fail_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("invalid.rs");
    for expr in [
        "отобрать([1], x => x + 1)",
        "fold([1], 1, x => x)",
        "fold([1], 1, (a,x) => x > a)",
        "map(42, x => x)",
        "unwrap(42)",
        "sin()",
        "min()",
        "random(1,2,3)",
        "days_in_month(2024, \"x\")",
    ] {
        let program = format!("использовать время\nалг главный\nнач\nвывод {expr}\nкон\n");
        assert!(
            Compiler::new().compile_to_rust(&program, &file).is_err(),
            "{expr}"
        );
        assert!(!file.exists());
    }
}

#[test]
fn composed_closures_capture_operands_in_order() {
    assert_native_output(
        "composed-closures",
        include_str!("../../examples/compose.kum"),
        "4\n[8, 10]\n11\n[8, 10]\n",
    );
}

#[test]
fn local_closures_capture_by_value() {
    assert_native_output(
        "local-closures",
        include_str!("../../examples/local_closures.kum"),
        "15 24 [11, 12]\n12 14\n",
    );
}

#[test]
fn invalid_local_closures_fail_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("invalid.rs");
    for body in [
        "пусть f := x => x\nвывод f()",
        "пусть f := 7 >> abs\nвывод f(2)",
        "пусть x := 3\nпусть f := abs >> x\nвывод f(2)",
        "пусть f := x => x\nвывод f(1, 2)",
        "пусть f := x => x\nвывод f",
        "пусть f := x => x\nf := 1",
        "пусть f := x => x + a\nцел a := 4\nвывод f(2)",
        "пусть f := x => x\nвывод f(f)",
    ] {
        let source = format!("алг главный\nнач\n{body}\nкон\n");
        assert!(
            Compiler::new().compile_to_rust(&source, &file).is_err(),
            "{body}"
        );
        assert!(!file.exists());
    }
}

#[test]
fn named_function_binding_and_shadowing() {
    assert_native_output(
        "named-functions",
        include_str!("../../examples/named_functions.kum"),
        "25\n[2, 4, 6]\n7\n",
    );
}

#[test]
fn typed_functions_return_capture_and_select_named_algorithms() {
    assert_native_output(
        "function-values",
        include_str!("../../examples/function_values.kum"),
        "8\n10\n6\n[2, 4]\n11\n10\n18\n[8, 9]\n",
    );
}

#[test]
fn typed_functions_nested_string_captures() {
    assert_native_output(
        "nested-function-values",
        r#"
алг фабрика(лит n): (лит) -> (лит) -> лит
нач
    знач := x => (y => n + x + y)
кон
алг главный
нач
    пусть f := фабрика("ёж")
    пусть g := f(":")
    вывод g("а")
    вывод g("б")
кон
"#,
        "ёж:а\nёж:б\n",
    );
}

#[test]
fn invalid_function_values_fail_before_codegen() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("invalid.rs");
    for (body, call) in [
        ("5", "f(1)"),
        ("(x, y) => x + y", "f(1)"),
        ("x => \"ошибка\"", "f(1)"),
        ("x => 1", "f(\"ошибка\")"),
        ("x => x", "f()"),
        ("x => x", "f"),
        ("x => x", "[f]"),
        ("x => x", "f = f"),
        ("лямбда(лит x) -> 1", "f(1)"),
    ] {
        let source = format!(
            "алг фабрика: (цел) -> цел\nнач\nзнач := {body}\nкон\nалг главный\nнач\nпусть f := фабрика()\nвывод {call}\nкон\n"
        );
        assert!(
            Compiler::new().compile_to_rust(&source, &file).is_err(),
            "{source}"
        );
        assert!(!file.exists());
    }
}

#[test]
fn callback_factory_runs_once() {
    assert_native_output(
        "callback-factory",
        include_str!("../../examples/callback_factory.kum"),
        "создано\n[3, 4, 5]\n",
    );
}

#[test]
fn function_tables_preserve_captures_and_copy_on_assignment() {
    assert_native_output(
        "function-tables",
        include_str!("../../examples/function_tables.kum"),
        "13\n17\n[21, 22]\n",
    );
}

#[test]
fn invalid_function_tables_fail_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    for body in [
        "пусть t := [f, g]",
        "пусть t := [f, 42]",
        "пусть t := [[f], [g]]",
        "пусть t := [[f], []]",
        "пусть t := [[f]]\nt[0] := [g]",
        "пусть t := [[f]]\nt[0][0] := g",
        "пусть t := [f]\nt[0] := g",
        "пусть t := [f]\nвывод t",
        "пусть t := [f]\nвывод t = t",
        "пусть t := [f]\nпусть h := t[0]\nвывод h(да)",
    ] {
        let source = format!(
            "алг цел число(цел x)\nнач\nзнач := x\nкон\nалг лит текст(лит x)\nнач\nзнач := x\nкон\nалг главный\nнач\nпусть f := число\nпусть g := текст\n{body}\nкон"
        );
        let error = Compiler::new().compile_to_rust(&source, &path).unwrap_err();
        assert!(
            !error.to_string().contains("Ошибка разбора"),
            "{body}: {error}"
        );
        assert!(!path.exists());
    }
}

#[test]
fn function_table_parameters_and_results() {
    assert_native_output(
        "function-table-params",
        include_str!("../../examples/function_table_params.kum"),
        "17\n[21, 22]\n[8, 9]\n",
    );
}

#[test]
fn function_table_signature_is_checked_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    let source = include_str!("../../examples/function_table_params.kum");
    for invalid in [
        source.replace("выбрать(набор, 1)", "выбрать([1, 2], 1)"),
        source.replace("знач := [сдвиг(n), сдвиг(n + 4)]", "знач := [1, 2]"),
    ] {
        let error = Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err();
        assert!(error.to_string().contains("таблиц"), "{error}");
        assert!(!path.exists());
    }
}

#[test]
fn nested_function_tables() {
    assert_native_output(
        "nested-function-tables",
        include_str!("../../examples/nested_function_tables.kum"),
        "14\n[21, 22]\n2\n25\n",
    );
}

#[test]
fn typed_function_table_literals() {
    assert_native_output(
        "function-table-literals",
        include_str!("../../examples/function_table_literals.kum"),
        "13\n17\n[1, 2]\n0\n",
    );
}

#[test]
fn typed_function_table_literal_rejects_wrong_arity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad-arity.rs");
    let source = include_str!("../../examples/function_table_literals.kum")
        .replace("x => x - n", "(x, y) => x - y");
    let error = Compiler::new().compile_to_rust(&source, &path).unwrap_err();
    assert!(error.to_string().contains("параметров"), "{error}");
    assert!(!path.exists());
}

#[test]
fn typed_local_functions() {
    assert_native_output(
        "typed-local-functions",
        include_str!("../../examples/typed_local_functions.kum"),
        "7\n8\n7\n",
    );
}

#[test]
fn typed_local_functions_require_a_matching_initializer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-function.rs");
    for decl in ["(цел) -> цел f", "(цел) -> цел f := (x, y) => x + y"] {
        let source = format!("алг главный\nнач\n{decl}\nкон\n");
        assert!(Compiler::new().compile_to_rust(&source, &path).is_err());
        assert!(!path.exists());
    }
}

#[test]
fn kite4_globals() {
    assert_native_output(
        "kite4-table",
        r#"таб цел данные := массив(1, 2)
авто текст := "абв"
цел сумма
алг увеличить
нач
  данные[0] := данные[0] + 10
  сумма := данные[0] + длина(текст)
кон
алг главный
нач
  увеличить()
  вывод данные[0], " ", сумма
кон
"#,
        "11 14\n",
    );
    assert_native_output(
        "kite4-globals",
        include_str!("../../examples/globals.kum"),
        "3 старт\n7 старт!!\n100\n",
    );
    assert_native_output(
        "kite4-init",
        r#"цел вызовы
авто начало := увеличить()
цел итог := начало + увеличить()
алг цел увеличить
нач
  вызовы := вызовы + 1
  знач := вызовы
кон
алг печать_аргумента(цел вызовы)
нач
  вывод вызовы
кон
алг главный
нач
  печать_аргумента(10)
  вывод вызовы, " ", итог
  вывод увеличить() + вызовы
кон"#,
        "10\n2 3\n6\n",
    );
}

#[test]
fn kite4_invalid_globals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.rs");
    for (decl, stmt) in [
        ("конст цел x := 1", "x := 2"),
        ("конст цел x := 1", "ввод x"),
        ("цел x\nлит x", "вывод x"),
        ("цел x := y\nцел y := 3", "вывод x"),
        ("цел x", "x := \"abc\""),
    ] {
        let source = format!("{decl}\nалг главный\nнач\n{stmt}\nкон\n");
        assert!(
            Compiler::new().compile_to_rust(&source, &path).is_err(),
            "{source}"
        );
        assert!(!path.exists());
    }
}

#[test]
fn kite13_lazy_fallback_and_safe_access() {
    assert_native_output(
        "kite13-guard",
        include_str!("../../examples/safe_access.kum"),
        "0\nнет\n[]\n5\n8\nЁЖ\n9\n42\n10\n1\n",
    );
}

#[test]
fn kite11_objects() {
    assert_native_output(
        "kite11-objects",
        include_str!("../../examples/objects.kum"),
        "счётчик времени 6\n5\nда\nда\nсчётчик\nсчётчик времени\nнет\n7 2\n",
    );
}

#[test]
fn kite11_reject_invalid_classes() {
    let indexed = include_str!("../../examples/objects.kum").replace(
        "вывод список[0].подпись()",
        "авто копии := массив(т, т)\n    вывод копии[0].число",
    );
    let path = std::env::temp_dir().join(format!("kumir-invalid-object-{}.rs", std::process::id()));
    let source = include_str!("../../examples/objects.kum");
    for (invalid, reason) in [
        (indexed, "закрыто"),
        (
            source.replacen("алг лит подпись", "алг цел подпись", 1),
            "сигнатурой",
        ),
        (source.replace("т.увеличить()", "т.число := 1"), "защищено"),
        (
            source.replace(
                "класс Счётчик реализует",
                "класс Счётчик расширяет Таймер реализует",
            ),
            "Цикл",
        ),
        (
            source.replace("класс Счётчик реализует", "финал класс Счётчик реализует"),
            "финал",
        ),
    ] {
        let err = Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err();
        assert!(err.contains(reason), "{err}");
    }
}

#[test]
fn kite11_failed_constructor() {
    let corpus = include_str!("../../examples/corpus/3-oop-funkc/klassy/metody.kum");
    let mut parts = corpus.split("| КЕЙС:");
    let source = format!(
        "{}\n| КЕЙС:{}",
        parts.next().unwrap(),
        parts.nth(1).unwrap()
    );
    assert_native_output(
        "kite11-constructor",
        &source,
        "S=6 P=10\nперехвачено: стороны прямоугольника должны быть положительны\nобъект не создан\n",
    );
}

#[test]
fn kite11_receiver_preserves_argument_effects() {
    assert_native_output(
        "kite11-object-args",
        include_str!("../../examples/object_arguments.kum"),
        "1\n1\n1\n1\n1 2 2\n1 1\n",
    );
}

#[test]
fn kite11_trait_defaults() {
    assert_native_output(
        "kite11-trait-defaults",
        include_str!("../../examples/trait_defaults.kum"),
        "Привет, Лена\nЗдравствуй, Олег!\n0 1\nда\nда\n",
    );
}

#[test]
fn kite11_trait_contracts() {
    let source = include_str!("../../examples/trait_defaults.kum");
    let path = std::env::temp_dir().join(format!("kumir-invalid-trait-{}.rs", std::process::id()));
    for (invalid, reason) in [
        (
            source.replacen("алг лит имя", "алг цел имя", 1),
            "сигнатурой",
        ),
        (
            source.replace("свойство Именованный", "свойство Именованный : Приветствие"),
            "Цикл наследования типажа",
        ),
        (
            source.replace("Приветствие : Именованный", "Приветствие : Отсутствующий"),
            "Неизвестный типаж",
        ),
    ] {
        let err = Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err();
        assert!(err.contains(reason), "{err}");
        assert!(!path.exists());
    }
}

#[test]
fn kite11_static_members() {
    assert_native_output(
        "kite11-static",
        include_str!("../../examples/static_members.kum"),
        "0\nА101 102 999\n2 2\n",
    );
    assert_native_output(
        "kite11-factory",
        include_str!("../../examples/static_factory.kum"),
        "21\n",
    );
}

#[test]
fn kite11_member_access() {
    let source = include_str!("../../examples/static_members.kum");
    let path = std::env::temp_dir().join(format!("kite11-access-{}.rs", std::process::id()));
    for (statement, reason) in [
        ("дубликат.серия := \"Б\"", "поле-константу"),
        ("Билет.начало := 42", "поле-константу"),
        ("вывод Билет.следующий(1)", "закрыт"),
        ("вывод Льготный.счётчик", "закрыто"),
        ("вывод первый.выдано()", "выдано"),
        ("дубликат.номер := \"ошибка\"", "номер"),
    ] {
        let invalid = source.replace("дубликат.номер := 999", statement);
        let err = Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err();
        assert!(err.contains(reason), "{err}");
        assert!(!path.exists());
    }
    let invalid = include_str!("../../examples/static_factory.kum")
        .replace("Товар.выпустить(20)", "новый Товар(20)");
    assert!(
        Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err()
            .contains("закрыт")
    );
}

#[test]
fn kite11_constructor_chain() {
    assert_native_output(
        "kite11-chain",
        include_str!("../../examples/constructor_chain.kum"),
        "отрицательный номер\nоснова 7\nзапись 12\nкарточка 3\n7 12\n",
    );
}

#[test]
fn kite11_invalid_parent_calls() {
    let source = include_str!("../../examples/constructor_chain.kum");
    let path = std::env::temp_dir().join(format!("invalid-parent-{}.rs", std::process::id()));
    for (invalid, reason) in [
        (source.replace("защищённый", "закрытый"), "закрыт"),
        (
            source.replace("предок(номер + 1)", "предок()"),
            "нет конструктора",
        ),
        (source.replace("предок(номер + 1)", "предок"), "("),
        (source.replace(" расширяет Основа", ""), "нет предка"),
        (
            source.replace("новый Карточка(3)", "новый Карточка(3, 5)"),
            "Нет конструктора",
        ),
    ] {
        let err = Compiler::new()
            .compile_to_rust(&invalid, &path)
            .unwrap_err();
        assert!(err.contains(reason), "{err}");
        assert!(!path.exists());
    }
}

#[test]
fn kite11_properties() {
    assert_native_output(
        "kite11-properties",
        include_str!("../../examples/properties.kum"),
        "10 25 50\nЦена не может быть отрицательной\n25\n",
    );
}

#[test]
fn kite11_invalid_properties() {
    let source = include_str!("../../examples/properties.kum");
    let path = std::env::temp_dir().join(format!("invalid-property-{}.rs", std::process::id()));
    for (a, b, reason) in [
        ("набор.цена := 25", "набор.итог := 25", "только для чтения"),
        ("запись алг", "закрытый запись алг", "закрыт"),
        (
            "чтение алг цел цена",
            "чтение алг цел цена(цел число)",
            "не принимает",
        ),
        ("цена(цел сумма)", "цена(лит сумма)", "Несовместимые типы"),
        ("цена(цел сумма)", "цена(рез цел сумма)", "один входной"),
        (
            "закрытый цел стоимость",
            "цел цена\n    закрытый цел стоимость",
            "занято полем",
        ),
        (
            "чтение алг цел цена",
            "статический чтение алг цел цена",
            "Статическое свойство",
        ),
    ] {
        let err = Compiler::new()
            .compile_to_rust(&source.replace(a, b), &path)
            .unwrap_err();
        assert!(err.contains(reason), "{err}");
        assert!(!path.exists());
    }
}

#[test]
fn kite11_operators() {
    assert_native_output(
        "kite11-operators",
        include_str!("../../examples/operators.kum"),
        "19 5 1.5\nда да нет\nда да да\n",
    );
}

#[test]
fn kite11_operator_contracts() {
    let source = include_str!("../../examples/operators.kum");
    let path = std::env::temp_dir().join(format!("bad-operator-{}.rs", std::process::id()));
    for (from, to, reason) in [
        ("цел сравнить", "лог сравнить", "должен возвращать цел"),
        ("цел множитель", "рез цел множитель", "одним входным"),
    ] {
        let error = Compiler::new()
            .compile_to_rust(&source.replace(from, to), &path)
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn kite11_generic_pair() {
    assert_native_output(
        "kite11-generic-pair",
        include_str!("../../examples/generic_pair.kum"),
        "8 семь\nпять 5\n9\n",
    );
}

#[test]
fn kite11_generic_errors() {
    let source = include_str!("../../examples/generic_pair.kum");
    let path = std::env::temp_dir().join(format!("bad-pair-{}.rs", std::process::id()));
    for (from, to) in [
        ("Пара<A, B>", "Пара<A, A>"),
        ("Пара<цел, лит>", "Пара<цел>"),
        ("Пара<лит, цел>", "Пара<лит, цел, лог>"),
        ("заменить(8)", "заменить(\"нет\")"),
        ("(7, \"семь\")", "(\"семь\", 7)"),
    ] {
        assert!(
            Compiler::new()
                .compile_to_rust(&source.replace(from, to), &path)
                .is_err(),
            "{to}"
        );
    }
}

#[test]
fn kite11_destructors() {
    assert_native_output(
        "kite11-destructors",
        include_str!("../../examples/destructors.kum"),
        "канал\nресурс 7\nнет да\nканал\nресурс 7\n",
    );
}

#[test]
fn kite11_destructor_errors() {
    let source = include_str!("../../examples/destructors.kum");
    let path = std::env::temp_dir().join(format!("invalid-destructor-{}.rs", std::process::id()));
    for (from, to, why) in [
        ("защищённый", "закрытый", "закрыт"),
        (
            "канал1.деструктор()",
            "канал1.деструктор(1)",
            "без аргументов",
        ),
        (
            "защищённый деструктор",
            "статический деструктор",
            "видимости",
        ),
        (
            "защищённый деструктор",
            "деструктор\n нач\n кон\n деструктор",
            "Повторный",
        ),
    ] {
        let err = Compiler::new()
            .compile_to_rust(&source.replace(from, to), &path)
            .unwrap_err();
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn script_imports_distinguish_paths_from_system_libraries() {
    let mut compiler = Compiler::new();
    let dir = tempfile::tempdir().unwrap();
    let ir = dir.path().join("program.ir");
    for path in ["моя библиотека/src/lib.kum", "./моя библиотека", "нет.kum"]
    {
        let script = format!("использовать \"{path}\"\nвывод удвоить(21)\n");
        compiler.check(&script).unwrap();
        let error = compiler.compile_to_ir(&script, &ir).unwrap_err();
        assert!(
            error.contains("не найден") && error.contains(path),
            "{error}"
        );
        assert!(!ir.exists());
    }
    let error = compiler
        .compile_to_ir("подключить Неизвестная\nвывод 7\n", &ir)
        .unwrap_err();
    assert!(
        error.contains("Неизвестная системная библиотека"),
        "{error}"
    );
    compiler
        .compile_to_ir(
            "использовать сеть как веб\nподключить время\nвывод веб.json_int(\"42\", \"\", 0)\n",
            &ir,
        )
        .unwrap();
    assert!(ir.is_file());
}

#[test]
fn native_import_is_relative_to_script_and_loaded_once() {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let package = app.join("моя библиотека");
    fs::create_dir_all(&package).unwrap();
    let manifest = package.join("kumir.toml");
    fs::write(&manifest, "[package]\nname='demo'\nmain='ответ.kum'\n").unwrap();
    let library = package.join("ответ.kum");
    let body = "алг цел удвоить(цел x)\nнач\nзнач := x * 2\nкон\n";
    fs::write(&library, body).unwrap();
    let script = app.join("main.kum");
    fs::write(&script, "использовать \"моя библиотека\"\nподключить \"./моя библиотека/ответ.kum\"\nвывод удвоить(21)\n").unwrap();
    let exe = temp
        .path()
        .join(format!("demo{}", std::env::consts::EXE_SUFFIX));
    let compile = |dest: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_kumir3-compiler"))
            .current_dir(temp.path())
            .arg("app/main.kum")
            .arg("-o")
            .arg(dest)
            .output()
            .unwrap()
    };
    let alias = temp.path().join("alias");
    fs::hard_link(&library, &alias).unwrap();
    for file in [&alias, &manifest] {
        let run = compile(file);
        assert!(!run.status.success());
        assert!(String::from_utf8_lossy(&run.stderr).contains("исходный файл"));
    }
    let result = compile(&exe);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success() && run.stderr.is_empty());
    assert_eq!(run.stdout, b"42\n");
}

#[test]
fn native_import_rejects_ambiguous_names_and_unsupported_modules() {
    let dir = tempfile::tempdir().unwrap();
    let mut compiler = Compiler::new();
    compiler.set_base_dir(dir.path());
    let ir = dir.path().join("out.ir");
    let body = "алг цел ответ\nнач\nзнач := 42\nкон\n";
    for file in ["a.kum", "b.kum"] {
        std::fs::write(dir.path().join(file), body).unwrap();
    }
    for (imports, diagnostic) in [
        (
            "подключить \"a.kum\"\nподключить \"b.kum\"",
            "конфликт имени",
        ),
        (
            "использовать \"a.kum\" как Демо\nиспользовать \"b.kum\" как Демо",
            "псевдонима",
        ),
    ] {
        let err = compiler
            .compile_to_ir(&format!("{imports}\nвывод 1\n"), &ir)
            .unwrap_err();
        assert!(err.contains(diagnostic), "{err}");
        assert!(!ir.exists());
    }
}

#[test]
fn import_outputs_are_checked_before_writing_and_stable_across_rebuilds() {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = root.join("lib.kum");
    let body = "алг цел lib_triple(цел x)\nнач\nзнач := x * 3\nкон\nалг цел lib_double(цел x)\nнач\nзнач := x * 2\nкон\n";
    fs::write(&library, body).unwrap();
    let alias = root.join("result.ir");
    fs::hard_link(&library, &alias).unwrap();
    let source = "подключить \"lib.kum\"\nвывод lib_double(lib_triple(7))\n";
    let script = root.join("main.kum");
    fs::write(&script, source).unwrap();
    let output = root.join("result.rs");
    fs::write(&output, "previous").unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_kumir3-compiler"))
        .arg(&script)
        .args(["-t", "rust", "--emit-ir", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("исходный файл"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous");

    let mut compiler = Compiler::new();
    compiler.set_base_dir(root);
    assert!(compiler.compile_to_ir(source, &alias).is_err());
    compiler.compile_to_rust(source, &output).unwrap();
    let first = fs::read_to_string(&output).unwrap();
    assert!(
        first.find("fn kumir_lib_double(").unwrap() < first.find("fn kumir_lib_triple(").unwrap()
    );
    assert!(compiler.emit_rust(&alias).is_err());
    assert!(compiler.emit_ir(&library).is_err());
    assert_eq!(fs::read_to_string(&library).unwrap(), body);
    compiler.compile_to_rust(source, &output).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), first);
}
