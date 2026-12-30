//! Resolve explicit imports against the same definitions as the interpreter.
use crate::ast_to_ir::scalar_type;
use shared::{
    codegen::ir::IrType,
    types::{ParamMode, Program, Stmt, TypeKind, library::LibraryDef},
};
use std::{collections::HashMap, sync::LazyLock};

static BUILTINS: LazyLock<Vec<LibraryDef>> = LazyLock::new(shared::libraries::registry::builtins);

pub fn imports(program: &Program) -> Result<HashMap<String, String>, String> {
    let mut names = HashMap::new();

    for stmt in &program.imports {
        let Stmt::Import { path, alias, items } = stmt else {
            continue;
        };
        let Some(lib) = BUILTINS.iter().find(|lib| lib.matches_name(path)) else {
            if path.ends_with(".kum") || path.contains(['/', '\\']) {
                return Err(format!(
                    "Компилятор пока не поддерживает импорт по пути «{path}». Запустите программу в интерпретаторе."
                ));
            }
            return Err(format!("Неизвестная системная библиотека: {path}"));
        };
        if items.is_some() {
            return Err(format!("{path}: пока поддерживается только полный импорт"));
        }
        // Keep one prefix entry per alias, independent of the number of functions.
        for prefix in lib
            .aliases
            .iter()
            .map(|s| s.as_ref())
            .chain([lib.name.as_ref(), lib.id.as_ref()])
            .chain(alias.as_deref())
        {
            if let Some(old) = names.insert(format!("@namespace:{prefix}"), lib.id.to_string())
                && old != lib.id.as_ref()
            {
                return Err(format!("Неоднозначное имя библиотеки: {prefix}"));
            }
        }
        for f in &lib.functions {
            let symbol = format!("@{}::{}", lib.id, f.name);
            for name in std::iter::once(&f.name).chain(&f.aliases) {
                names.insert(name.to_string(), symbol.clone());
                names.insert(format!("@{}.{name}", lib.id), symbol.clone());
            }
        }
    }
    for (symbol, aliases) in [
        ("@core::push", &["добавить", "push", "append"][..]),
        ("@core::pop", &["удалить_последний", "pop"][..]),
        ("@hof::map", &["отобразить", "map"][..]),
        ("@hof::filter", &["отобрать", "отфильтровать", "filter"][..]),
        ("@hof::fold", &["свернуть", "fold", "reduce"][..]),
        ("@hof::any", &["любой_из", "any"][..]),
        ("@hof::all", &["все_из", "all"][..]),
        ("@hof::find", &["найти_первый", "find_first"][..]),
        ("@hof::count", &["количество", "count"][..]),
        ("@hof::sort", &["сортировать_по", "sort_by"][..]),
        ("@core::pair", &["пара", "pair"][..]),
        ("@core::triple", &["тройка", "triple"][..]),
        ("@core::tuple", &["кортеж", "tuple"][..]),
        ("@core::error", &["ошибка", "error"][..]),
        ("@core::some", &["некоторое", "some"][..]),
        ("@core::is_some", &["есть", "is_some"][..]),
        ("@core::unwrap", &["извлечь", "unwrap"][..]),
        ("@core::array", &["массив"][..]),
        ("@core::to_int", &["целое", "to_int"][..]),
        ("@core::to_float", &["вещественное", "to_float"][..]),
        ("@core::to_string", &["строка", "to_string"][..]),
        ("@core::to_bool", &["логическое", "to_bool"][..]),
        ("@core::is_null", &["это_пусто", "is_null"][..]),
        ("@core::write", &["печать"][..]),
        (
            "@core::writeln",
            &["печатьстр", "println", "вывод_строки"][..],
        ),
        (
            "@core::newline",
            &["нс", "newline", "nl", "новая_строка"][..],
        ),
        ("@core::time", &["время", "time"][..]),
        ("@core::sleep", &["sleep"][..]),
        ("@core::is_number", &["это_число", "is_number"][..]),
        ("@core::is_string", &["это_строка", "is_string"][..]),
        ("@core::is_array", &["это_массив", "is_array"][..]),
        ("@core::type_of", &["тип", "typeof", "type_of"][..]),
        ("@core::chr", &["символ", "chr"][..]),
        ("@core::ord", &["код", "ord", "code"][..]),
        (
            "@core::substring",
            &[
                "подстрока",
                "substring",
                "substr",
                "копировать_строку",
                "вырезка",
            ][..],
        ),
        (
            "@core::position",
            &["позиция", "position", "pos", "найти", "find"][..],
        ),
        (
            "@core::upper",
            &[
                "верхний_регистр",
                "to_upper",
                "upper",
                "верхний",
                "uppercase",
            ][..],
        ),
        (
            "@core::lower",
            &["нижний_регистр", "to_lower", "lower", "нижний", "lowercase"][..],
        ),
        ("@core::left", &["слева", "left"][..]),
        ("@core::right", &["справа", "right"][..]),
        ("@core::repeat", &["повторить", "repeat"][..]),
        ("@core::trim", &["обрезать", "trim"][..]),
        ("@core::replace", &["заменить", "replace"][..]),
        ("@core::split", &["разделить", "split", "разбить"][..]),
        ("@core::join", &["соединить", "join"][..]),
        ("@core::bytes", &["байты", "bytes"][..]),
        (
            "@core::text",
            &["строка_из_байт", "байты_в_строку", "bytes_to_string"][..],
        ),
        (
            "@core::len",
            &["длина", "длин", "len", "length", "размер", "size"][..],
        ),
    ] {
        for alias in aliases {
            names.insert((*alias).into(), symbol.into());
        }
    }
    for &(op, aliases) in shared::math::builtins::OPERATIONS {
        for &alias in aliases {
            names.insert(alias.into(), format!("@core::math_{op}"));
        }
    }
    for &(op, aliases) in shared::collections::OPERATIONS {
        for &alias in aliases {
            names.insert(alias.into(), format!("@core::{op}"));
        }
    }
    for alg in program.algorithms.iter().chain(program.main.iter()) {
        names.remove(alg.name.as_ref());
    }
    Ok(names)
}

pub const BYTES: &str = "core.Bytes";

fn buffer() -> IrType {
    IrType::Struct(BYTES.into())
}
fn integers() -> IrType {
    IrType::Array(Box::new(IrType::Int))
}

fn library_type(kind: &TypeKind) -> Result<IrType, String> {
    match kind {
        TypeKind::Array(elem) if **elem == TypeKind::UInt8 => Ok(buffer()),
        TypeKind::Array(elem) if **elem == TypeKind::Int64 => Ok(integers()),
        TypeKind::Map(key, value) => match (&**key, &**value) {
            (TypeKind::Int64, TypeKind::String) => Ok(IrType::Struct(INT_MAP.into())),
            (TypeKind::String, TypeKind::String) => Ok(IrType::Struct(TEXT_MAP.into())),
            (TypeKind::String, TypeKind::Auto | TypeKind::Any) => {
                Ok(IrType::Struct(MIXED_MAP.into()))
            }
            _ => Err("Неизвестный тип словаря".into()),
        },
        _ => scalar_type(kind),
    }
}

fn math_signature(op: &str, args: &[IrType]) -> Result<IrType, String> {
    use IrType::{Float, Float128, Int};
    let range = shared::math::builtins::arity(op);
    if !range.contains(&args.len()) {
        return Err(format!("{op}: неверное число аргументов ({})", args.len()));
    }
    if matches!(op, "min" | "max") && args.iter().all(|x| *x == IrType::String) {
        return Ok(IrType::String);
    }
    if !args.iter().all(IrType::is_numeric) {
        return Err(format!("{op}: ожидаются числа"));
    }
    match op {
        "pi" | "e" => Ok(Float),
        "random" if args.is_empty() => Ok(Float),
        "random" | "div" | "rem" if !args.iter().all(IrType::is_integer) => {
            Err(format!("{op}: ожидаются целые числа"))
        }
        "random" | "floor" | "ceil" | "trunc" | "sign" => Ok(Int),
        "round" => match args {
            [_] => Ok(Int),
            [_, digits] if digits.is_integer() => Ok(Float),
            _ => Err("round: число знаков должно быть целым".into()),
        },
        "sqrt" | "ctg" | "pow" => Ok(Float128),
        "abs" | "min" | "max" | "div" | "rem" => {
            let first = &args[0];
            if args.iter().all(|x| x == first) {
                Ok(first.clone())
            } else if args.iter().all(IrType::is_unsigned) {
                Ok(IrType::UInt128)
            } else if args.iter().all(IrType::is_integer) {
                Ok(IrType::Int128)
            } else {
                Ok(Float128)
            }
        }
        _ => Ok(Float),
    }
}

pub fn signature(symbol: &str, args: &[IrType]) -> Result<IrType, String> {
    if let Some(builtin) = symbol.strip_prefix("@core::") {
        use IrType::{Array, Char, Int, String as Text};
        if let Some(op) = builtin.strip_prefix("math_") {
            return math_signature(op, args);
        }
        if args
            .iter()
            .any(|x| matches!(x, IrType::Void | IrType::Promise(_) | IrType::Unknown))
        {
            return Err(format!("{builtin}: требуется значение"));
        }
        return match (builtin, args) {
            ("pair", [_, _]) | ("triple", [_, _, _]) | ("tuple", _) | ("error", [_] | [_, _]) => {
                Ok(dynamic())
            }
            ("some", [x]) => Ok(IrType::Option(Box::new(x.clone()))),
            ("is_some", [IrType::Option(_)]) => Ok(IrType::Bool),
            ("unwrap", [IrType::Option(x)]) => Ok((**x).clone()),
            ("stderr" | "write" | "writeln", _) => Ok(IrType::Void),
            ("array", items) if items.is_empty() || items.iter().all(|t| *t == items[0]) => Ok(
                Array(Box::new(items.first().cloned().unwrap_or(IrType::Unknown))),
            ),
            ("array", items)
                if items
                    .iter()
                    .all(|t| matches!(t,IrType::Struct(n) if n.starts_with("object:"))) =>
            {
                Ok(Array(Box::new(IrType::Struct("object:*".into()))))
            }
            ("to_int", [x])
                if x.is_numeric() || matches!(x, Text | IrType::Bool) || *x == dynamic() =>
            {
                Ok(Int)
            }
            ("to_float", [x]) if x.is_numeric() || *x == Text || *x == dynamic() => {
                Ok(IrType::Float)
            }
            ("to_string", [_]) => Ok(Text),
            ("is_null" | "to_bool", [_]) => Ok(IrType::Bool),
            ("newline", []) => Ok(Text),
            ("time", []) => Ok(IrType::Float),
            ("sleep", [x]) if x.is_integer() => Ok(IrType::Void),
            ("contains" | "starts_with" | "ends_with", [Text, Text])
            | ("empty", [Array(_) | Text]) => Ok(IrType::Bool),
            ("contains", [Array(elem), item]) if **elem == *item || **elem == IrType::Unknown => {
                Ok(IrType::Bool)
            }
            ("occurrences" | "index_of", [Text, Text]) => Ok(Int),
            ("occurrences" | "index_of", [Array(elem), item])
                if **elem == *item || **elem == IrType::Unknown =>
            {
                Ok(Int)
            }
            ("push", [arg @ Array(elem), item]) if **elem == *item => Ok(arg.clone()),
            ("unique" | "sort", [arg @ Array(_)]) => Ok(arg.clone()),
            ("reverse", [arg @ (Array(_) | Text)]) => Ok(arg.clone()),
            ("first" | "last", [Text]) => Ok(Char),
            ("array_len", [Array(_)]) => Ok(Int),
            ("first" | "last" | "pop", [Array(elem)]) if **elem != IrType::Unknown => {
                Ok((**elem).clone())
            }
            ("sum" | "avg", [Array(elem)]) if matches!(**elem, Int | IrType::Float) => {
                Ok(IrType::Float)
            }
            ("is_number" | "is_string" | "is_array" | "type_of", [arg])
                if arg.is_numeric()
                    || matches!(arg, IrType::Bool | Char | Text | Array(_))
                    || matches!(arg, IrType::Struct(_) | IrType::Option(_)) =>
            {
                Ok(if builtin == "type_of" {
                    Text
                } else {
                    IrType::Bool
                })
            }
            ("chr", [Int]) => Ok(Char),
            ("ord", [Char | Text]) | ("position", [Text, Text]) => Ok(Int),
            ("substring", [Text, Int] | [Text, Int, Int])
            | ("left" | "right" | "repeat", [Text, Int])
            | ("upper" | "lower" | "trim", [Text])
            | ("replace", [Text, Text, Text])
            | ("join", [Array(_), Text]) => Ok(Text),
            ("split", [Text, Text]) => Ok(Array(Box::new(Text))),
            ("bytes", [arg]) if *arg == Text || *arg == buffer() || *arg == integers() => {
                Ok(buffer())
            }
            ("text", [arg]) if *arg == buffer() => Ok(Text),
            ("len", [arg]) if matches!(arg, Text | Array(_)) || *arg == buffer() => Ok(Int),
            _ => Err(format!("{builtin}: неподдерживаемые аргументы {args:?}")),
        };
    }
    let (lib, name) = symbol
        .trim_start_matches('@')
        .split_once("::")
        .ok_or("Нет имени библиотеки")?;
    let f = BUILTINS
        .iter()
        .find(|l| l.id.as_ref() == lib)
        .and_then(|l| l.find_function(name))
        .ok_or_else(|| format!("Неизвестная функция: {symbol}"))?;
    let min = f
        .params
        .iter()
        .filter(|p| !p.optional && p.default.is_none())
        .count();
    if !(min..=f.params.len()).contains(&args.len()) {
        return Err(format!(
            "{name}: ожидалось {min}..{} аргументов, получено {}",
            f.params.len(),
            args.len()
        ));
    }
    for (p, t) in f.params.iter().zip(args) {
        if symbol == "@net::json_строка" && *t == dynamic() {
            continue;
        }
        if symbol == "@net::json_строка"
            && matches!(
                t,
                IrType::Int
                    | IrType::Float
                    | IrType::Bool
                    | IrType::Char
                    | IrType::String
                    | IrType::Array(_)
            )
        {
            continue;
        }
        let expected = library_type(&p.type_kind)?;
        let byte_input = matches!(
            symbol,
            "@files::запись_байтов" | "@net::tcp_записать_байты" | "@net::udp_послать_байты"
        ) && (expected == buffer() || expected == integers())
            && (*t == buffer() || *t == integers());
        let time_integer = lib == "time" && expected.is_integer() && t.is_integer();
        if p.mode != ParamMode::In || (expected != *t && !byte_input && !time_integer) {
            return Err(format!(
                "{name}: параметр {} требует тип {}",
                p.name,
                p.type_kind.russian_name()
            ));
        }
    }
    if symbol == "@net::json_разбор" {
        return Ok(dynamic());
    }
    if matches!(
        symbol,
        "@net::http_получить" | "@net::http_расширенный_запрос"
    ) {
        return Ok(IrType::Struct(RESPONSE.into()));
    }
    match &f.returns {
        Some(t) => library_type(t),
        None if f.is_procedure => Ok(IrType::Void),
        _ => Err(format!("{name}: неизвестный результат")),
    }
}

pub const INT_MAP: &str = "map.int.text";
pub const TEXT_MAP: &str = "map.text.text";
pub const MIXED_MAP: &str = "map.text.value";
pub const DYNAMIC: &str = "core.Value";
pub fn dynamic() -> IrType {
    IrType::Struct(DYNAMIC.into())
}

pub const RESPONSE: &str = "net.Response";
pub const HEADERS: &str = "net.Headers";
pub const TABLE: &str = "таб";

pub fn field_type(object: &IrType, field: &str) -> Result<IrType, String> {
    match object {
        IrType::Struct(name) if name == RESPONSE => match field {
            "код" | "status" => Ok(IrType::Int),
            "успех" | "ok" => Ok(IrType::Bool),
            "тело" | "body" | "причина" | "reason" => Ok(IrType::String),
            "заголовки" | "headers" => Ok(IrType::Struct(HEADERS.into())),
            _ => Err(format!("Нет поля HTTP-ответа: {field}")),
        },
        IrType::Struct(name) if name == HEADERS || name == TEXT_MAP => Ok(IrType::String),
        IrType::Struct(name) if name == MIXED_MAP || name == DYNAMIC => Ok(dynamic()),
        _ => Err("Индексация пока поддерживается только для HTTP-ответов".into()),
    }
}

#[cfg(test)]
mod kite16 {
    use super::*;
    use std::collections::HashSet;
    const CATALOG: &str = include_str!("../../arch/kite/KITE-0016-stdlib.html");

    fn rows(id: &str) -> impl Iterator<Item = (&'static str, bool)> {
        CATALOG
            .split_once(&format!("id=\"{id}\""))
            .unwrap()
            .1
            .split_once("</section>")
            .unwrap()
            .0
            .lines()
            .filter(|line| line.contains("><td><code>") && line.trim_start().starts_with("<tr"))
            .map(|line| {
                let cell = line
                    .split_once("<td>")
                    .unwrap()
                    .1
                    .split_once("</td>")
                    .unwrap()
                    .0;
                let mode = line.rsplit_once("<td>").unwrap().1;
                assert!(
                    matches!(mode, "Оба</td></tr>" | "Интерпретатор</td></tr>"),
                    "{cell}"
                );
                (cell, mode.starts_with("Оба"))
            })
    }

    #[test]
    fn builtin_modes_match_compiler_aliases() {
        let program = shared::parser::parse("алг главный\nнач\nвывод 1\nкон\n").unwrap();
        let mut available = imports(&program).unwrap();
        for id in [
            "builtins-math",
            "builtins-string",
            "builtins-io",
            "builtins-other",
        ] {
            for (cell, native) in rows(id) {
                for alias in cell
                    .split("<code>")
                    .skip(1)
                    .map(|s| s.split_once("</code>").unwrap().0)
                {
                    assert!(
                        matches!(shared::parser::parse_expression(&format!("{alias}()")),Ok(shared::types::Expr::Call(n,_)) if n==alias),
                        "{alias}"
                    );
                    assert_eq!(available.remove(alias).is_some(), native, "{alias}");
                }
            }
        }
        assert!(available.is_empty(), "{available:?}");
    }

    #[test]
    fn library_modes_match_registered_signatures() {
        for lib in BUILTINS.iter() {
            let section = match lib.id.as_ref() {
                "time" => "biblioteka-vremya",
                "syscall" => "biblioteka-sistema",
                "files" => "biblioteka-fajly",
                "net" => "biblioteka-set",
                "extensions" => "biblioteka-extensions",
                name => panic!("Нет раздела KITE 16 для {name}"),
            };
            let mut seen = HashSet::new();
            for (cell, native) in rows(section) {
                let name = cell
                    .strip_prefix("<code>")
                    .unwrap()
                    .split_once("</code>")
                    .unwrap()
                    .0;
                let f = lib.find_function(name).unwrap_or_else(|| panic!("{name}"));
                assert!(seen.insert(&f.name) && f.handler.is_some(), "{name}");
                if let Some((_, aliases)) = cell.split_once("<span>(") {
                    for alias in aliases.strip_suffix(")</span>").unwrap().split(", ") {
                        assert!(f.matches_name(alias), "{name}: {alias}");
                        assert!(
                            matches!(shared::parser::parse_expression(&format!("{alias}()")),Ok(shared::types::Expr::Call(n,_)) if n==alias),
                            "{alias}"
                        );
                    }
                }
                let symbol = format!("@{}::{}", lib.id, f.name);
                let args = f
                    .params
                    .iter()
                    .map(|p| {
                        if symbol == "@net::json_строка" {
                            Ok(IrType::String)
                        } else {
                            library_type(&p.type_kind)
                        }
                    })
                    .collect::<Result<Vec<_>, _>>();
                assert_eq!(
                    args.and_then(|args| signature(&symbol, &args)).is_ok(),
                    native,
                    "{symbol}"
                );
            }
            assert_eq!(seen.len(), lib.functions.len(), "{}", lib.id);
        }
    }
}
