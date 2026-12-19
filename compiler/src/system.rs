//! Resolve explicit imports against the same definitions as the interpreter.
use crate::ast_to_ir::scalar_type;
use shared::{
    codegen::ir::IrType,
    types::{ParamMode, Program, Stmt, library::LibraryDef},
};
use std::{collections::HashMap, sync::LazyLock};

static BUILTINS: LazyLock<Vec<LibraryDef>> = LazyLock::new(shared::libraries::registry::builtins);

pub fn imports(program: &Program) -> Result<HashMap<String, String>, String> {
    let mut names = HashMap::new();
    if program.imports.is_empty() {
        return Ok(names);
    }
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
    for alg in &program.algorithms {
        names.remove(alg.name.as_ref());
    }
    Ok(names)
}

pub fn signature(symbol: &str, args: &[IrType]) -> Result<IrType, String> {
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
        if p.mode != ParamMode::In || scalar_type(&p.type_kind)? != *t {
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
        Some(t) => scalar_type(t),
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
