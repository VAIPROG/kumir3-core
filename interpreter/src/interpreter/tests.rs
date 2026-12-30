// =============================================================================
//                       МОДУЛЬ: ТЕСТЫ ИНТЕРПРЕТАТОРА
// =============================================================================
// Интеграционные тесты публичного API `Interpreter`: базовые выражения,
// управляющие конструкции, алгоритмы, ООП (KITE-0011), диапазоны (KITE-0002),
// модули (KITE-0015), лямбды и композиция (KITE-0013), строгий режим [W0].
use super::*;
use shared::types::Value;

#[test]
fn test_simple_output() {
    let source = r#"
алг Тест
нач
    вывод 42
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("42"));
}

#[test]
fn test_arithmetic() {
    let mut interpreter = Interpreter::new();

    assert_eq!(
        interpreter.eval("2 + 3").unwrap(),
        Value::Number(shared::types::Number::I64(5))
    );
    assert_eq!(
        interpreter.eval("10 - 4").unwrap(),
        Value::Number(shared::types::Number::I64(6))
    );
    assert_eq!(
        interpreter.eval("3 * 4").unwrap(),
        Value::Number(shared::types::Number::I64(12))
    );

    // Деление возвращает F128 (вещественное деление)
    let div_result = interpreter.eval("15 / 3").unwrap();
    match div_result {
        Value::Number(n) => {
            let f_val = match n {
                shared::types::Number::F128(f) => f.to_f64(),
                shared::types::Number::F64(f) => f,
                shared::types::Number::I64(i) => i as f64,
                _ => panic!("Unexpected number type"),
            };
            assert!((f_val - 5.0).abs() < 0.0001, "Expected ~5.0, got {}", f_val);
        }
        _ => panic!("Expected Number"),
    }

    // Возведение в степень также может вернуть F128
    let pow_result = interpreter.eval("2 ** 3").unwrap();
    match pow_result {
        Value::Number(n) => {
            let f_val = match n {
                shared::types::Number::F128(f) => f.to_f64(),
                shared::types::Number::F64(f) => f,
                shared::types::Number::I64(i) => i as f64,
                _ => panic!("Unexpected number type"),
            };
            assert!((f_val - 8.0).abs() < 0.0001, "Expected ~8.0, got {}", f_val);
        }
        _ => panic!("Expected Number"),
    }
}

#[test]
fn test_comparison() {
    let mut interpreter = Interpreter::new();

    assert_eq!(interpreter.eval("5 > 3").unwrap(), Value::Boolean(true));
    assert_eq!(interpreter.eval("5 < 3").unwrap(), Value::Boolean(false));
    assert_eq!(interpreter.eval("5 = 5").unwrap(), Value::Boolean(true));
    assert_eq!(interpreter.eval("5 <> 3").unwrap(), Value::Boolean(true));
}

#[test]
fn test_logical() {
    let mut interpreter = Interpreter::new();

    assert_eq!(interpreter.eval("да и да").unwrap(), Value::Boolean(true));
    assert_eq!(interpreter.eval("да и нет").unwrap(), Value::Boolean(false));
    assert_eq!(
        interpreter.eval("да или нет").unwrap(),
        Value::Boolean(true)
    );
    assert_eq!(interpreter.eval("не да").unwrap(), Value::Boolean(false));
}

#[test]
fn test_variables() {
    let source = r#"
алг Тест
нач
    цел x := 10
    цел y := 20
    вывод x + y
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("30"));
}

#[test]
fn test_if_statement() {
    let source = r#"
алг Тест
нач
    цел x := 5
    если x > 0 то
        вывод "положительное"
    иначе
        вывод "неположительное"
    все
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("положительное"));
}

#[test]
fn test_for_loop() {
    let source = r#"
алг Тест
нач
    цел сумма := 0
    нц для i от 1 до 5
        сумма := сумма + i
    кц
    вывод сумма
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("15"));
}

#[test]
fn test_while_loop() {
    let source = r#"
алг Тест
нач
    цел n := 5
    цел факт := 1
    нц пока n > 0
        факт := факт * n
        n := n - 1
    кц
    вывод факт
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("120"));
}

#[test]
fn test_algorithm_call() {
    let source = r#"
алг цел Квадрат(арг цел x)
нач
    знач := x * x
кон

алг Тест
нач
    вывод Квадрат(5)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("25"));
}

#[test]
fn test_recursion() {
    let source = r#"
алг цел Фиб(арг цел n)
нач
    если n <= 1 то
        знач := n
    иначе
        знач := Фиб(n - 1) + Фиб(n - 2)
    все
кон

алг Тест
нач
    вывод Фиб(10)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("55"));
}

#[test]
fn test_inheritance_method_dispatch() {
    // [KITE 11] Унаследованный метод должен находиться по иерархии (Кот → Животное).
    let source = r#"
класс Животное
алг лит звук()
нач
    знач := "животное"
кон
кон

класс Кот расширяет Животное
конструктор()
нач
кон
кон

алг Тест
нач
    к := новый Кот()
    вывод к.звук()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("животное"));
}

#[test]
fn test_method_override_polymorphism() {
    // [KITE 11] Переопределённый метод подкласса должен выигрывать у родителя
    // — это работает только при корректной идентичности объекта (type_id).
    let source = r#"
класс Животное
алг лит звук()
нач
    знач := "животное"
кон
кон

класс Собака расширяет Животное
конструктор()
нач
кон
алг лит звук()
нач
    знач := "гав"
кон
кон

алг Тест
нач
    с := новый Собака()
    вывод с.звук()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    let out = interpreter.get_output();
    assert!(
        out.contains("гав"),
        "ожидали переопределённый метод, вывод: {}",
        out
    );
}

#[test]
fn test_super_method_call() {
    // [KITE 11] предок.метод() вызывает реализацию родителя, обходя переопределение.
    let source = r#"
класс Животное
алг лит звук()
нач
    знач := "животное"
кон
кон

класс Собака расширяет Животное
конструктор()
нач
кон
алг лит звук()
нач
    знач := предок.звук() + "-гав"
кон
кон

алг Тест
нач
    с := новый Собака()
    вывод с.звук()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    let out = interpreter.get_output();
    assert!(out.contains("животное-гав"), "вывод: {}", out);
}

#[test]
fn test_abstract_cannot_instantiate() {
    // [KITE 11] Создание экземпляра абстрактного класса запрещено.
    let source = r#"
абстрактный класс Фигура
конструктор()
нач
кон
кон

алг Тест
нач
    ф := новый Фигура()
кон
"#;
    let mut interpreter = Interpreter::new();
    assert!(
        interpreter.run(source).is_err(),
        "абстрактный класс не должен создаваться"
    );
}

#[test]
fn test_final_method_cannot_be_overridden() {
    // [KITE 11] Переопределение `финал`-метода запрещено.
    let source = r#"
класс Основа
финал алг лит метка()
нач
    знач := "основа"
кон
кон

класс Потомок расширяет Основа
алг лит метка()
нач
    знач := "потомок"
кон
кон

алг Тест
нач
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains("переопредел"),
        "сообщение: {}",
        err.message
    );
}

#[test]
fn test_abstract_method_must_be_implemented() {
    // [KITE 11] Неабстрактный класс обязан реализовать абстрактный метод предка.
    let source = r#"
абстрактный класс Фигура
абстрактный алг вещ площадь()
кон

класс Круг расширяет Фигура
конструктор()
нач
кон
кон

алг Тест
нач
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains("реализовать"),
        "сообщение: {}",
        err.message
    );
}

#[test]
fn test_impl_method_dispatch() {
    // [KITE 11, шаг 4] Метод из impl-блока (`реализация Тип`) должен диспетчеризоваться.
    let source = r#"
класс Точка
конструктор()
нач
кон
кон

реализация Точка
алг лит показать()
нач
    знач := "точка!"
кон
кон

алг Тест
нач
    т := новый Точка()
    вывод т.показать()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    let out = interpreter.get_output();
    assert!(out.contains("точка!"), "вывод: {}", out);
}

#[test]
fn test_private_field_access_denied() {
    // [KITE 11, шаг 5] Доступ к закрытому полю извне класса запрещён.
    let source = r#"
класс Счёт
закрытый:
цел баланс
открытый:
конструктор()
нач
кон
кон

алг Тест
нач
    с := новый Счёт()
    вывод с.баланс
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(err.message.contains("закрыт"), "сообщение: {}", err.message);
}

#[test]
fn test_public_field_access_allowed() {
    // [KITE 11, шаг 5] Открытое поле доступно извне.
    let source = r#"
класс Точка2
открытый:
цел x
конструктор()
нач
кон
кон

алг Тест
нач
    т := новый Точка2()
    вывод т.x
кон
"#;
    let mut interpreter = Interpreter::new();
    assert!(
        interpreter.run(source).is_ok(),
        "открытое поле должно быть доступно"
    );
}

#[test]
fn test_kumir_toml_library_dir() {
    // [KITE 5] Библиотека-проект (директория с kumir.toml): её функции вызываемы.
    use std::fs;
    let dir = std::env::temp_dir().join(format!("kumir_lib_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("kumir.toml"),
        "[package]\nname = \"л\"\nmain = \"src/lib.kum\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src").join("lib.kum"),
        "алг цел дв(цел x)\nнач\n  знач := x * 2\nкон\n",
    )
    .unwrap();

    let parent = dir.parent().unwrap().to_path_buf();
    let libname = dir.file_name().unwrap().to_string_lossy().to_string();

    let mut interp = Interpreter::new();
    interp.set_base_dir(&parent);
    let src = format!(
        "использовать \"{}\"\nалг Тест\nнач\n    вывод дв(21)\nкон\n",
        libname
    );
    interp.run(&src).unwrap();
    assert!(
        interp.get_output().contains("42"),
        "вывод: {}",
        interp.get_output()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_bytes_type() {
    // [KITE 2] Тип байты: создание из строки, длина, обратное преобразование.
    let source = r#"
алг Тест
нач
    б := байты("AB")
    вывод длина(б)
    вывод строка_из_байт(б)
кон
"#;
    let mut interp = Interpreter::new();
    interp.run(source).unwrap();
    let out = interp.get_output();
    assert!(out.contains("2"), "длина байтов: {}", out);
    assert!(out.contains("AB"), "обратное преобразование: {}", out);
}

#[test]
fn test_range_value_display() {
    // [KITE 2] Диапазон как значение печатается как 1..10 / 1..=10.
    let mut interpreter = Interpreter::new();
    interpreter
        .run("алг Тест\nнач\n    д := 1..10\n    вывод д\nкон\n")
        .unwrap();
    assert!(
        interpreter.get_output().contains("1..10"),
        "вывод: {}",
        interpreter.get_output()
    );

    let mut i2 = Interpreter::new();
    i2.run("алг Тест\nнач\n    д := 1..=10\n    вывод д\nкон\n")
        .unwrap();
    assert!(
        i2.get_output().contains("1..=10"),
        "вывод: {}",
        i2.get_output()
    );
}

#[test]
fn test_range_loop_iteration() {
    // [KITE 2/4] Итерация по диапазону в `нц для … в …`.
    let source = r#"
алг Тест
нач
    цел сумма
    сумма := 0
    нц для к в 1..=5
        сумма := сумма + к
    кц
    вывод сумма
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("15"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_range_value_display_with_step() {
    // [KITE-0002] Диапазон со шагом печатается как 1..10 шаг 2.
    let mut interpreter = Interpreter::new();
    interpreter
        .run("алг Тест\nнач\n    д := 1..10 шаг 2\n    вывод д\nкон\n")
        .unwrap();
    let out = interpreter.get_output();
    assert!(out.contains("1..10 шаг 2"), "вывод: {}", out);
}

#[test]
fn test_range_loop_iteration_with_step() {
    // [KITE-0002] Итерация по диапазону со шагом: 1+3+5+7+9 = 25.
    let source = r#"
алг Тест
нач
    цел сумма
    сумма := 0
    нц для к в 1..10 шаг 2
        сумма := сумма + к
    кц
    вывод сумма
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("25"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_range_inclusive_loop_iteration_with_step() {
    // [KITE-0002] Включительный диапазон со шагом: 1+4+7+10 = 22.
    let source = r#"
алг Тест
нач
    цел сумма
    сумма := 0
    нц для к в 1..=10 шаг 3
        сумма := сумма + к
    кц
    вывод сумма
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("22"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_range_pattern_match_with_step() {
    // [KITE-0002] Сопоставление с образцом диапазона со шагом.
    let source = r#"
алг Тест
нач
    цел x
    x := 7
    совпадение x
        при 1..10 шаг 2 => вывод "yes"
        при _ => вывод "no"
    все
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("yes"),
        "вывод: {}",
        interpreter.get_output()
    );

    let source_no = r#"
алг Тест
нач
    цел x
    x := 8
    совпадение x
        при 1..10 шаг 2 => вывод "yes"
        при _ => вывод "no"
    все
кон
"#;
    let mut i2 = Interpreter::new();
    i2.run(source_no).unwrap();
    assert!(i2.get_output().contains("no"), "вывод: {}", i2.get_output());
}

#[test]
fn test_builtin_functions() {
    let mut interpreter = Interpreter::new();

    // Математика
    assert_eq!(
        interpreter.eval("abs(-5)").unwrap(),
        Value::Number(shared::types::Number::I64(5))
    );
    assert_eq!(
        interpreter.eval("min(3, 7)").unwrap(),
        Value::Number(shared::types::Number::I64(3))
    );
    assert_eq!(
        interpreter.eval("max(3, 7)").unwrap(),
        Value::Number(shared::types::Number::I64(7))
    );

    // Строки
    assert_eq!(
        interpreter.eval("длина(\"привет\")").unwrap(),
        Value::Number(shared::types::Number::I64(6))
    );
}

#[test]
fn test_string_operations() {
    let source = r#"
алг Тест
нач
    лит s := "Привет, мир!"
    вывод длина(s)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("12"));
}

#[test]
fn test_array() {
    let _source = r#"
алг Тест
нач
    таб цел[] arr := таб(1, 2, 3, 4, 5)
    вывод сумма(arr)
кон
"#;
    // Примечание: синтаксис массивов может отличаться
    // Этот тест показывает концепцию
}

#[test]
fn test_conditional_expression() {
    let mut interpreter = Interpreter::new();

    let result = interpreter.eval("если 5 > 3 то 1 иначе 0 все").unwrap();
    assert_eq!(result, Value::Number(shared::types::Number::I64(1)));
}

#[test]
fn test_try_catch() {
    let source = r#"
алг Тест
нач
    попытка
        бросить "ошибка"
    перехват e
        вывод "перехвачено"
    кон
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("перехвачено"));
}

#[test]
fn test_type_alias_statement() {
    let source = r#"
алг Тест
нач
    type MyInt = цел
    вывод 42
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("42"));
}

#[test]
fn test_coalesce_operator() {
    let mut interpreter = Interpreter::new();

    assert_eq!(
        interpreter.eval("ничего ?? 42").unwrap(),
        Value::Number(shared::types::Number::I64(42))
    );
    assert_eq!(
        interpreter.eval("некоторое(5) ?? 42").unwrap(),
        Value::Number(shared::types::Number::I64(5))
    );
}

#[test]
fn test_coalesce_with_regular_value() {
    let mut interpreter = Interpreter::new();

    assert_eq!(
        interpreter.eval("10 ?? 42").unwrap(),
        Value::Number(shared::types::Number::I64(10))
    );
}

#[test]
fn named_function_binding_and_shadowing() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/named_functions.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "25\n[2, 4, 6]\n7");
}

#[test]
fn typed_functions_return_capture_and_select_named_algorithms() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/function_values.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "8\n10\n6\n[2, 4]\n11\n10\n18\n[8, 9]"
    );
}

#[test]
fn typed_function_boundaries_reject_invalid_values() {
    for (body, call) in [
        ("5", "f(1)"),
        ("(x, y) => x + y", "f(1)"),
        ("x => \"ошибка\"", "f(1)"),
        ("x => 1", "f(\"ошибка\")"),
    ] {
        let source = format!(
            "алг фабрика: (цел) -> цел\nнач\nзнач := {body}\nкон\nалг главный\nнач\nпусть f := фабрика()\nвывод {call}\nкон\n"
        );
        let error = Interpreter::new().run(&source).unwrap_err();
        assert!(
            error.to_string().contains("Несоответствие типов"),
            "{source}: {error}"
        );
    }
}

#[test]
fn test_lambda_execution() {
    let source = r#"
алг Тест
нач
    пусть f := лямбда(x) -> x + 1
    вывод f(5)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("6"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_short_lambda() {
    let source = r#"
алг Тест
нач
    пусть f := x => x * 2
    вывод f(7)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("14"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_short_lambda_multi_param() {
    let source = r#"
алг Тест
нач
    пусть f := (x, y) => x + y
    вывод f(3, 4)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("7"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn composed_closures_capture_operands_in_order() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/compose.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "4\n[8, 10]\n11\n[8, 10]"
    );
}

#[test]
fn local_closures_capture_by_value() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/local_closures.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "15 24 [11, 12]\n12 14");
}

#[test]
fn test_lambda_capture() {
    let source = r#"
алг Тест
нач
    пусть a := 10
    пусть f := x => x + a
    вывод f(5)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("15"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_safe_field_on_null() {
    let source = r#"
класс Контейнер
открытый:
цел value
конструктор()
нач
кон
кон

алг Тест
нач
    пусть c := ничего
    вывод c?.value
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("пусто"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_safe_field_on_object() {
    let source = r#"
класс Контейнер
открытый:
цел value := 42
конструктор()
нач
кон
кон

алг Тест
нач
    пусть c := новый Контейнер()
    вывод c?.value
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("42"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_safe_method_on_null() {
    let source = r#"
класс Счёт
открытый:
алг цел получить()
нач
    знач := 100
кон
кон

алг Тест
нач
    пусть c := ничего
    вывод c?.получить()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("пусто"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_safe_method_on_object() {
    let source = r#"
класс Счёт
открытый:
алг цел получить()
нач
    знач := 100
кон
кон

алг Тест
нач
    пусть c := новый Счёт()
    вывод c?.получить()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("100"),
        "вывод: {}",
        interpreter.get_output()
    );
}

// =========================================================================
//         [W0] Диагностика необъявленных переменных + строгий режим
// =========================================================================

#[test]
fn test_undeclared_lenient_default_unchanged_but_warns() {
    // Мягкий режим (по умолчанию): присваивание необъявленной переменной
    // ПРЕЖНЕЕ поведение — переменная создаётся, вывод не меняется, но в
    // коллекторе предупреждений появляется запись с её именем.
    let source = r#"
алг Тест
нач
    хyz := 5
    вывод хyz
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("5"),
        "вывод должен остаться прежним: {}",
        interpreter.get_output()
    );
    let warnings = interpreter.warnings();
    assert_eq!(warnings.len(), 1, "ожидалось ровно одно предупреждение");
    assert!(
        warnings[0].contains("хyz"),
        "предупреждение должно называть переменную: {}",
        warnings[0]
    );
}

#[test]
fn test_declared_variable_no_warning() {
    // Объявленная переменная (`цел x`) с последующим присваиванием —
    // никаких предупреждений.
    let source = r#"
алг Тест
нач
    цел x
    x := 5
    вывод x
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("5"));
    assert_eq!(
        interpreter.warnings().len(),
        0,
        "объявленная переменная не должна давать предупреждений: {:?}",
        interpreter.warnings()
    );
}

#[test]
fn test_loop_var_and_result_no_warning() {
    // Переменная цикла `для i` и возврат через `знач` — легитимные неявные
    // имена, не должны считаться необъявленными.
    let source = r#"
алг цел Сумма
нач
    цел с
    с := 0
    нц для i от 1 до 3
        с := с + i
    кц
    знач := с
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(
        interpreter.warnings().len(),
        0,
        "переменная цикла и знач не должны предупреждать: {:?}",
        interpreter.warnings()
    );
}

#[test]
fn test_strict_mode_errors_on_undeclared() {
    // Строгий режим: присваивание необъявленной переменной — ошибка (Err),
    // а не паника и не молчаливое создание.
    let source = r#"
алг Тест
нач
    хyz := 5
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.set_strict(true);
    let err = interpreter.run(source).unwrap_err();
    assert_eq!(err.kind, RuntimeErrorKind::UndefinedVariable);
    assert!(
        err.message.contains("хyz"),
        "ошибка должна называть переменную: {}",
        err.message
    );
}

#[test]
fn test_strict_mode_ok_for_declared() {
    // Строгий режим не мешает объявленным переменным и параметрам.
    let source = r#"
алг цел Квадрат(арг цел x)
нач
    цел r
    r := x * x
    знач := r
кон

алг Тест
нач
    вывод Квадрат(6)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.set_strict(true);
    interpreter.run(source).unwrap();
    assert!(interpreter.get_output().contains("36"));
    assert_eq!(interpreter.warnings().len(), 0);
}

#[test]
fn test_safe_chain() {
    let source = r#"
класс Внутренний
открытый:
цел y := 7
конструктор()
нач
кон
кон

класс Внешний
открытый:
Внутренний inner := ничего
конструктор()
нач
кон
кон

алг Тест
нач
    пусть o := новый Внешний()
    вывод o?.inner?.y
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("пусто"),
        "вывод: {}",
        interpreter.get_output()
    );
}

// =====================================================================
//   [W0] «Разбирается, но ничего не делает» — закрытие пробелов
// =====================================================================

#[test]
fn test_module_access_double_colon_call() {
    // [KITE-0015] `Модуль::алг(...)` разрешается так же, как `Модуль.алг(...)`.
    let source = r#"
модуль Математика
    алг цел Удвоить(арг цел x)
    нач
        знач := x * 2
    кон
кон

алг Тест
нач
    вывод Математика::Удвоить(21)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("42"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_module_access_dot_call_still_works() {
    // Точечная форма не должна пострадать.
    let source = r#"
модуль Математика
    алг цел Удвоить(арг цел x)
    нач
        знач := x * 2
    кон
кон

алг Тест
нач
    вывод Математика.Удвоить(21)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("42"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_module_access_unknown_member_error() {
    // Несуществующий член модуля — ясная ошибка, называющая модуль и член.
    let source = r#"
модуль Математика
    алг цел Удвоить(арг цел x)
    нач
        знач := x * 2
    кон
кон

алг Тест
нач
    вывод Математика::Утроить(21)
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains("Математика") && err.message.contains("Утроить"),
        "ошибка должна называть модуль и член: {}",
        err.message
    );
}

#[test]
fn test_enum_variant_double_colon() {
    // `Перечисление::Вариант` — значение перечисления (тоже идёт через `::`).
    let source = r#"
перечисление Цвет
Красный
Зелёный
Синий
кон

алг Тест
нач
    ц := Цвет::Зелёный
    вывод ц
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("Зелёный"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_module_access_bare_algorithm_is_clear_error() {
    // Голая ссылка `Модуль::алг` без вызова — не значение: ясная ошибка.
    let source = r#"
модуль Математика
    алг цел Удвоить(арг цел x)
    нач
        знач := x * 2
    кон
кон

алг Тест
нач
    ф := Математика::Удвоить
    вывод ф
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains("Удвоить") && err.message.contains("("),
        "ошибка должна подсказывать вызов: {}",
        err.message
    );
}

#[test]
fn test_bare_super_ref_is_clear_error() {
    // [KITE-0011] Голый `предок` — не значение; ясная ошибка с подсказкой.
    let source = r#"
класс Базовый
открытый:
конструктор()
нач
кон
алг цел Значение
нач
    знач := 1
кон
кон

класс Производный расширяет Базовый
открытый:
конструктор()
нач
кон
алг цел Значение
нач
    знач := предок
кон
кон

алг Тест
нач
    пусть o := новый Производный()
    вывод o.Значение()
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains("предок.метод"),
        "ошибка должна подсказывать форму вызова: {}",
        err.message
    );
}

#[test]
fn test_destructor_declaration_warns() {
    // [KITE-0011] Деструкторы не исполняются автоматически (детерминированной точки
    // разрушения в текущей объектной модели нет) — но молчать нельзя.
    let source = r#"
класс Ресурс
открытый:
конструктор()
нач
кон
деструктор
нач
    вывод "закрыто"
кон
кон

алг Тест
нач
    пусть r := новый Ресурс()
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter
            .warnings()
            .iter()
            .any(|w| w.contains("деструктор") && w.contains("Ресурс")),
        "ожидалось предупреждение о деструкторе: {:?}",
        interpreter.warnings()
    );
    // Без явного вызова тело деструктора не исполняется.
    assert!(
        !interpreter.get_output().contains("закрыто"),
        "деструктор не должен исполняться: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_compose_operator() {
    // [KITE-0013] `f >> g` — композиция: сначала f, затем g.
    let source = r#"
алг цел Удвоить(арг цел x)
нач
    знач := x * 2
кон

алг цел Плюс1(арг цел x)
нач
    знач := x + 1
кон

алг Тест
нач
    ф := Удвоить >> Плюс1
    вывод ф(5)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("11"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_compose_operator_with_lambdas() {
    let source = r#"
алг Тест
нач
    ф := лямбда(x) -> x * 2
    г := лямбда(x) -> x + 1
    к := ф >> г
    вывод к(5)
кон
"#;
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert!(
        interpreter.get_output().contains("11"),
        "вывод: {}",
        interpreter.get_output()
    );
}

#[test]
fn test_compose_operator_rejects_non_function() {
    let source = r#"
алг Тест
нач
    ц := 5
    ф := ц >> ц
    вывод ф(1)
кон
"#;
    let mut interpreter = Interpreter::new();
    let err = interpreter.run(source).unwrap_err();
    assert!(
        err.message.contains(">>"),
        "ошибка должна называть оператор: {}",
        err.message
    );
}

#[test]
fn nested_arguments_run_once_in_source_order() {
    let source = r#"
использовать сеть
алг лит метка(лит текст)
нач
    вывод текст
    знач := текст
кон
алг Главный
нач
    вывод base64_encode(метка("a"))
    вывод длина(метка("ёж"))
    вывод метка(метка("b"))
    вывод заменить(метка("x"), метка("x"), метка("y"))
кон
"#;
    let mut interp = Interpreter::new();
    interp.run(source).unwrap();
    assert_eq!(
        interp.get_output().lines().collect::<Vec<_>>(),
        ["a", "YQ==", "ёж", "2", "b", "b", "b", "x", "x", "y", "y"]
    );
}

#[test]
fn callback_factory_runs_once() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/callback_factory.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "создано\n[3, 4, 5]");
}

#[test]
fn named_function_reassignment_checks_signature() {
    let source = include_str!("../../../examples/named_functions.kum")
        .replace("f := квадрат", "f := (x, y) => x + y");
    let error = Interpreter::new().run(&source).unwrap_err();
    assert!(
        error.to_string().contains("Несоответствие типов"),
        "{error}"
    );
}

#[test]
fn function_tables_preserve_captures_and_copy_on_assignment() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/function_tables.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "13\n17\n[21, 22]");
}

#[test]
fn function_table_parameters_and_results() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/function_table_params.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "17\n[21, 22]\n[8, 9]");
}

#[test]
fn function_table_checks_unused_elements() {
    let source = include_str!("../../../examples/function_table_params.kum")
        .replace("выбрать(набор, 1)", "выбрать([1, сдвиг(7)], 1)");
    let error = Interpreter::new().run(&source).unwrap_err();
    assert!(
        error.to_string().contains("Несоответствие типов"),
        "{error}"
    );
}

#[test]
fn nested_function_tables() {
    let source = include_str!("../../../examples/nested_function_tables.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "14\n[21, 22]\n2\n25");
    let bad = source.replace("[сдвиг(n + 2)]", "[1]");
    let error = Interpreter::new().run(&bad).unwrap_err();
    assert!(
        error.to_string().contains("Несоответствие типов"),
        "{error}"
    );
}

#[test]
fn typed_function_table_literals() {
    let source = include_str!("../../../examples/function_table_literals.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "13\n17\n[1, 2]\n0");
}

#[test]
fn typed_function_table_literal_rejects_wrong_arity() {
    let source = include_str!("../../../examples/function_table_literals.kum")
        .replace("x => x - n", "(x, y) => x - y");
    let error = Interpreter::new().run(&source).unwrap_err();
    assert!(
        error.to_string().contains("Несоответствие типов"),
        "{error}"
    );
}

#[test]
fn typed_local_functions() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/typed_local_functions.kum"))
        .unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "7\n8\n7");
}

#[test]
fn typed_local_functions_require_a_matching_initializer() {
    for (decl, message) in [
        ("(цел) -> цел f", "начальное значение"),
        ("(цел) -> цел f := (x, y) => x + y", "Несоответствие типов"),
    ] {
        let source = format!("алг главный\nнач\n{decl}\nкон\n");
        let error = Interpreter::new().run(&source).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
    }
}

#[test]
fn kite4_globals() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/globals.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "3 старт\n7 старт!!\n100"
    );
}

#[test]
fn kite13_lazy_fallback_and_safe_access() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/safe_access.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "0\nнет\n[]\n5\n8\nЁЖ\n9\n42\n10\n1"
    );
}

#[test]
fn kite11_objects() {
    let source = include_str!("../../../examples/objects.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "счётчик времени 6\n5\nда\nда\nсчётчик\nсчётчик времени\nнет\n7 2"
    );
    for (invalid, reason) in [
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
        let err = Interpreter::new().run(&invalid).unwrap_err();
        assert!(err.to_string().contains(reason), "{err}");
    }
}

#[test]
fn kite11_receiver_preserves_argument_effects() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/object_arguments.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "1\n1\n1\n1\n1 2 2\n1 1"
    );
}

#[test]
fn kite11_trait_defaults() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/trait_defaults.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "Привет, Лена\nЗдравствуй, Олег!\n0 1\nда\nда"
    );
}

#[test]
fn kite11_trait_repl() {
    let mut repl = Interpreter::new();
    repl.run_interactive("свойство Числовой\nалг цел число\nнач\nзнач := 42\nкон\nкон\n")
        .unwrap();
    repl.run_interactive("класс Ответ\nнач\nкон\n").unwrap();
    repl.run_interactive("реализация Числовой для Ответ\nкон\n")
        .unwrap();
    repl.run_interactive("авто ответ := новый Ответ()\n")
        .unwrap();
    repl.run_interactive("вывод ответ.число()\n").unwrap();
    assert_eq!(repl.get_output().trim_end(), "42");
}

#[test]
fn kite11_static_members() {
    for (source, expected) in [
        (
            include_str!("../../../examples/static_members.kum"),
            "0\nА101 102 999\n2 2",
        ),
        (include_str!("../../../examples/static_factory.kum"), "21"),
    ] {
        let mut interpreter = Interpreter::new();
        interpreter.run(source).unwrap();
        assert_eq!(interpreter.get_output().trim_end(), expected);
    }
}

#[test]
fn kite11_static_repl() {
    let mut repl = Interpreter::new();
    repl.run_interactive("класс Итоги\nнач\nстатический цел сумма := 10\nкон\n")
        .unwrap();
    repl.run_interactive("Итоги.сумма := Итоги.сумма + 5\n")
        .unwrap();
    repl.run_interactive("класс Другой\nнач\nкон\n").unwrap();
    repl.run_interactive("вывод Итоги.сумма\n").unwrap();
    assert_eq!(repl.get_output().trim_end(), "15");
}

#[test]
fn kite11_constructor_chain() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/constructor_chain.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "отрицательный номер\nоснова 7\nзапись 12\nкарточка 3\n7 12"
    );
    assert_eq!(interpreter.env.call_depth(), 0);
}

#[test]
fn kite11_properties() {
    let mut interpreter = Interpreter::new();
    interpreter
        .run(include_str!("../../../examples/properties.kum"))
        .unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "10 25 50\nЦена не может быть отрицательной\n25"
    );
}

#[test]
fn kite11_properties_repl() {
    let mut repl = Interpreter::new();
    repl.run_interactive("класс Куб\nнач\nцел ребро := 2\nчтение алг цел объём\nнач\nзнач := это.ребро * это.ребро * это.ребро\nкон\nкон\n").unwrap();
    repl.run_interactive("авто фигура := новый Куб()\n")
        .unwrap();
    repl.run_interactive("вывод фигура.объём\n").unwrap();
    assert!(repl.run_interactive("фигура.объём := 1\n").is_err());
    repl.run_interactive("фигура.ребро := 3\n").unwrap();
    repl.run_interactive("вывод фигура.объём\n").unwrap();
    assert_eq!(repl.get_output().trim_end(), "8\n27");
}

#[test]
fn kite11_operators() {
    let source = include_str!("../../../examples/operators.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "19 5 1.5\nда да нет\nда да да"
    );
    for invalid in [
        source.replace("цел сравнить", "лог сравнить"),
        source.replace("цел множитель", "рез цел множитель"),
        source.replace("малая + большая * 2", "малая + 2"),
    ] {
        assert!(Interpreter::new().run(&invalid).is_err());
    }
}

#[test]
fn kite11_generic_pair() {
    let source = include_str!("../../../examples/generic_pair.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(interpreter.get_output().trim_end(), "8 семь\nпять 5\n9");
    for invalid in [
        source.replace("Пара<A, B>", "Пара<A, A>"),
        source.replace("Пара<цел, лит>", "Пара<цел>"),
        source
            .replace("это.первое := новое", "это.первое := это.первое")
            .replace("заменить(8)", "заменить(\"нет\")"),
        source
            .replace("это.первое := левое", "это.первое := это.первое")
            .replace("(7, \"семь\")", "(\"семь\", \"семь\")"),
    ] {
        assert!(Interpreter::new().run(&invalid).is_err());
    }
}

#[test]
fn kite11_destructors() {
    let source = include_str!("../../../examples/destructors.kum");
    let mut interpreter = Interpreter::new();
    interpreter.run(source).unwrap();
    assert_eq!(
        interpreter.get_output().trim_end(),
        "канал\nресурс 7\nнет да\nканал\nресурс 7"
    );
    for invalid in [
        source.replace("защищённый", "закрытый"),
        source.replace("канал1.деструктор()", "канал1.деструктор(1)"),
        source.replace(
            "защищённый деструктор",
            "деструктор\n нач\n кон\n деструктор",
        ),
    ] {
        assert!(Interpreter::new().run(&invalid).is_err());
    }
}

#[test]
fn library_imports_in_scripts_and_repl() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("моя библиотека");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("kumir.toml"),
        "[package]\nname = 'demo'\nmain = 'src/lib.kum'\n",
    )
    .unwrap();
    std::fs::write(
        project.join("src/lib.kum"),
        "алг цел удвоить(цел x)\nнач\nзнач := x * 2\nкон\n",
    )
    .unwrap();

    for path in ["моя библиотека/src/lib.kum", "./моя библиотека"] {
        for keyword in ["подключить", "использовать"] {
            let import = format!("{keyword} \"{path}\"\n");
            let call = "вывод удвоить(21)\n";
            let mut script = Interpreter::new();
            script.set_base_dir(root.path());
            script.run(&format!("| пример\n{import}{call}")).unwrap();
            assert_eq!(script.get_output().trim(), "42");

            let mut repl = Interpreter::new();
            repl.set_base_dir(root.path());
            repl.run_interactive(&import).unwrap();
            repl.run_interactive(call).unwrap();
            assert_eq!(repl.get_output().trim(), "42");
        }
    }
    let mut repl = Interpreter::new();
    repl.set_base_dir(root.path());
    let err = repl
        .run_interactive("подключить \"нет.kum\"\n")
        .unwrap_err();
    assert!(err.to_string().contains("нет.kum"), "{err}");
    repl.run_interactive("вывод 7\n").unwrap();
    assert_eq!(repl.get_output().trim(), "7");
}

#[test]
fn script_library_precedes_search_path_and_bad_manifest_is_reported() {
    let base = tempfile::tempdir().unwrap();
    let extra = tempfile::tempdir().unwrap();
    for (dir, value) in [(base.path(), 42), (extra.path(), 7)] {
        std::fs::write(
            dir.join("lib.kum"),
            format!("алг цел ответ\nнач\nзнач := {value}\nкон\n"),
        )
        .unwrap();
    }
    let mut script = Interpreter::new();
    script.set_base_dir(base.path());
    script.add_module_path(extra.path());
    script
        .run("подключить \"lib.kum\"\nвывод ответ()\n")
        .unwrap();
    assert_eq!(script.get_output().trim(), "42");

    std::fs::write(base.path().join("kumir.toml"), "[package").unwrap();
    let error = script.run_interactive("подключить \"./\"\n").unwrap_err();
    assert!(error.to_string().contains("kumir.toml"), "{error}");
}

#[test]
fn repl_retries_a_failed_import_graph_without_partial_registration() {
    let root = tempfile::tempdir().unwrap();
    let mut repl = Interpreter::new();
    repl.set_base_dir(root.path());
    let parent = root.path().join("parent.kum");
    std::fs::write(
        &parent,
        "подключить \"child.kum\"\nалг цел итог\nнач\nзнач := основа()\nкон\n",
    )
    .unwrap();
    let import = "подключить \"parent.kum\"\n";
    let error = repl.run_interactive(import).unwrap_err();
    assert!(error.to_string().contains("child.kum"));
    assert!(!repl.env.has_algorithm("итог"));
    assert_eq!(
        repl.file_importer.read().unwrap().loaded_modules().count(),
        0
    );
    std::fs::write(
        root.path().join("child.kum"),
        "алг цел основа\nнач\nзнач := 42\nкон\n",
    )
    .unwrap();
    repl.run_interactive(import).unwrap();
    repl.run_interactive("вывод итог()\n").unwrap();
    assert_eq!(repl.get_output().trim(), "42");
}

#[test]
fn repl_import_keeps_helpers_private_and_legacy_files_public() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("kumir.toml"),
        "[package]\nexports=['итог']\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("lib.kum"), "алг цел помощник(цел n)\nнач\nзнач := n+1\nкон\nалг цел итог\nнач\nзнач := помощник(41)\nкон\n").unwrap();
    let mut repl = Interpreter::new();
    repl.set_base_dir(dir.path());
    repl.run_interactive("подключить \"./\"\n").unwrap();
    assert!(!repl.env.has_algorithm("помощник"));
    assert!(!repl.env.has_algorithm("lib.помощник"));
    repl.run_interactive("вывод итог()\n").unwrap();
    assert_eq!(repl.get_output().trim(), "42");
    let error = repl
        .run_interactive("подключить \"lib.kum\"\n")
        .unwrap_err();
    assert!(error.to_string().contains("exports"));
    let mut legacy = Interpreter::new();
    legacy.set_base_dir(dir.path());
    legacy
        .run_interactive("подключить \"lib.kum\"\nвывод помощник(1)\n")
        .unwrap();
    assert_eq!(legacy.get_output().trim(), "2");
}

#[test]
fn repl_alias_preserves_recursive_calls_after_a_conflict() {
    let root = tempfile::tempdir().unwrap();
    let mut repl = Interpreter::new();
    repl.set_base_dir(root.path());
    let library = "алг цел вычислить(цел n)\nнач\nесли n = 0 то\nзнач := 40\nиначе\nзнач := вычислить(n-1) + 1\nвсе\nкон\n";
    std::fs::write(root.path().join("first.kum"), library).unwrap();
    std::fs::write(root.path().join("second.kum"), library.replace("40", "1")).unwrap();
    repl.run_interactive("подключить \"first.kum\" как Демо\n")
        .unwrap();
    let err = repl
        .run_interactive("подключить \"second.kum\" как Демо\n")
        .unwrap_err();
    assert!(err.to_string().contains("псевдонима"));
    assert!(!repl.env.has_algorithm("вычислить"));
    repl.run_interactive("вывод Демо::вычислить(2)\n").unwrap();
    assert_eq!(repl.get_output().trim(), "42");
}

#[test]
fn repl_selection_is_per_import_and_failed_selection_is_atomic() {
    let root = tempfile::tempdir().unwrap();
    let mut repl = Interpreter::new();
    repl.set_base_dir(root.path());
    std::fs::write(
        root.path().join("lib.kum"),
        "алг цел ответ\nнач\nзнач := база() + 2\nкон\nалг цел база\nнач\nзнач := 40\nкон\n",
    )
    .unwrap();
    repl.run_interactive("подключить \"lib.kum\": ответ\n")
        .unwrap();
    assert!(!repl.env.has_algorithm("база"));
    assert!(
        repl.run_interactive("подключить \"lib.kum\": база, опечатка\n")
            .is_err()
    );
    assert!(!repl.env.has_algorithm("база"));
    repl.run_interactive("подключить \"lib.kum\": база\n")
        .unwrap();
    repl.run_interactive("вывод ответ() + база()\n").unwrap();
    assert_eq!(repl.get_output().trim(), "82");
}
