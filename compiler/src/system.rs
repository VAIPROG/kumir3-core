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
            return Err(format!("Неизвестная системная библиотека: {path}"));
        };
        if alias.is_some() || items.is_some() {
            return Err(format!("{path}: пока поддерживается только полный импорт"));
        }
        for f in &lib.functions {
            let symbol = format!("@{}::{}", lib.id, f.name);
            for name in std::iter::once(&f.name).chain(&f.aliases) {
                names.insert(name.to_string(), symbol.clone());
            }
        }
    }
    for (symbol, aliases) in [
        ("@core::asin", &["asin", "arcsin"][..]),
        ("@core::acos", &["acos", "arccos"][..]),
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
        _ => scalar_type(kind),
    }
}

pub fn signature(symbol: &str, args: &[IrType]) -> Result<IrType, String> {
    if let Some(builtin) = symbol.strip_prefix("@core::") {
        use IrType::{Array, Char, Int, String as Text};
        return match (builtin, args) {
            ("asin" | "acos", [x]) if x.is_numeric() => Ok(IrType::Float),
            ("contains", [Text, Text]) | ("empty", [Array(_) | Text]) => Ok(IrType::Bool),
            ("contains", [Array(elem), item]) if **elem == *item => Ok(IrType::Bool),
            ("occurrences" | "index_of", [Text, Text]) => Ok(Int),
            ("occurrences" | "index_of", [Array(elem), item]) if **elem == *item => Ok(Int),
            ("unique" | "sort", [arg @ Array(_)]) => Ok(arg.clone()),
            ("reverse", [arg @ (Array(_) | Text)]) => Ok(arg.clone()),
            ("first" | "last", [Text]) => Ok(Char),
            ("array_len", [Array(_)]) => Ok(Int),
            ("first" | "last", [Array(elem)]) if **elem != IrType::Unknown => Ok((**elem).clone()),
            ("sum" | "avg", [Array(elem)]) if matches!(**elem, Int | IrType::Float) => {
                Ok(IrType::Float)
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
        if p.mode != ParamMode::In || (expected != *t && !byte_input) {
            return Err(format!(
                "{name}: параметр {} требует тип {}",
                p.name,
                p.type_kind.russian_name()
            ));
        }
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
        IrType::Struct(name) if name == HEADERS => Ok(IrType::String),
        _ => Err("Индексация пока поддерживается только для HTTP-ответов".into()),
    }
}
