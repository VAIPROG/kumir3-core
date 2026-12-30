// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! Rust backend.
//!
//! Generates Rust code from IR and compiles via rustc.

use super::Backend;
use crate::typecheck::{TypeChecker, ValueTypes, function_table};
use shared::codegen::ir::{
    BasicBlock, BinaryOp, Guard, IrFunction, IrInstruction, IrModule, IrType, LoopKind, VarId,
};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

// Static slots cannot be named by a source identifier.
fn global_symbol(name: &str) -> String {
    match name.strip_prefix('@') {
        Some(slot) => format!("STATIC_{slot}"),
        None => format!("GLOBAL_{name}"),
    }
}

fn checked_integer(code: &mut String, dest: VarId, expr: &str) {
    code.push_str(&format!("    let v{} = {expr}.unwrap_or_else(|| {{ runtime_numeric_error(\"Переполнение числа\") }});\n", dest.0));
}

/// Представление скаляра и его начальное значение в нативном коде.
fn scalar(typ: &IrType) -> Result<(&'static str, &'static str), String> {
    Ok(match typ {
        IrType::Int8 => ("i8", "0i8"),
        IrType::Int16 => ("i16", "0i16"),
        IrType::Int32 => ("i32", "0i32"),
        IrType::Int128 => ("i128", "0i128"),
        IrType::UInt8 => ("u8", "0u8"),
        IrType::UInt16 => ("u16", "0u16"),
        IrType::UInt32 => ("u32", "0u32"),
        IrType::UInt64 => ("u64", "0u64"),
        IrType::UInt128 => ("u128", "0u128"),
        IrType::Float32 => ("f32", "0f32"),
        IrType::Int | IrType::Void => ("i64", "0i64"),
        IrType::Float => ("f64", "0f64"),
        IrType::Float128 => ("shared::f128::F128", "shared::f128::F128::ZERO"),
        IrType::Bool => ("bool", "false"),
        IrType::Char => ("char", r"'\0'"),
        IrType::Struct(name)
            if matches!(
                name.as_str(),
                crate::system::RESPONSE
                    | crate::system::HEADERS
                    | crate::system::BYTES
                    | crate::system::INT_MAP
                    | crate::system::TEXT_MAP
                    | crate::system::MIXED_MAP
                    | crate::system::DYNAMIC
            ) =>
        {
            ("Value", "Value::Null")
        }
        IrType::Struct(name) if name.starts_with("object:") => ("Value", "Value::Null"),
        IrType::Option(_) => ("Value", "Value::Option(Box::new(None))"),
        IrType::Array(_) => ("Value", "Value::Array(Vec::new())"),
        IrType::String => ("String", "String::new()"),
        _ => return Err(format!("Rust: тип {typ:?} пока не поддерживается")),
    })
}

// A single Rust type must represent different closures from the two arms
// of a branch. Cloning the handle preserves its captured environment.
fn rust_type(typ: &IrType) -> Result<String, String> {
    if let IrType::Array(elem) = typ
        && function_table(typ)
    {
        return Ok(format!("Vec<{}>", rust_type(elem)?));
    }
    if let IrType::Function(params, result) = typ {
        let args = params
            .iter()
            .map(rust_type)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(format!(
            "std::sync::Arc<dyn Fn({}) -> {} + Send + Sync>",
            args.join(", "),
            rust_type(result)?
        ));
    }
    Ok(scalar(typ)?.0.to_owned())
}

fn requires_runtime(typ: &IrType) -> bool {
    match typ {
        IrType::Function(args, ret) => args.iter().any(requires_runtime) || requires_runtime(ret),
        IrType::Array(_) | IrType::Float128 | IrType::Struct(_) | IrType::Option(_) => true,
        _ => false,
    }
}

fn collect_writes(body: &[IrInstruction], writes: &mut HashMap<VarId, usize>) {
    for instr in body {
        match instr {
            IrInstruction::Call { write_back, .. } => {
                for slot in write_back {
                    *writes.entry(*slot).or_default() += 1;
                }
            }
            IrInstruction::Transform(call) => collect_writes(&call.body, writes),
            IrInstruction::Guarded { body: rhs, .. } | IrInstruction::ShortCircuit { rhs, .. } => {
                collect_writes(rhs, writes)
            }
            IrInstruction::FieldSet { object: dest, .. }
            | IrInstruction::ArrayWrite { array: dest, .. }
            | IrInstruction::Store { dest, .. } => {
                *writes.entry(*dest).or_default() += 1;
            }
            IrInstruction::Loop { kind, body } => {
                if let LoopKind::Range { counter, .. } | LoopKind::Each { counter, .. } = kind {
                    *writes.entry(*counter).or_default() += 1;
                }
                if let LoopKind::Condition { test, .. } = kind {
                    collect_writes(test, writes);
                }
                collect_writes(body, writes);
            }
            IrInstruction::TryCatch { body, handler, .. } => {
                collect_writes(body, writes);
                collect_writes(handler, writes);
            }
            IrInstruction::If {
                then_body,
                else_body,
                ..
            } => {
                // Only one arm runs. A result initialized once on either
                // path can be bound immutably, including function values.
                let mut left = HashMap::new();
                let mut right = HashMap::new();
                collect_writes(then_body, &mut left);
                collect_writes(else_body, &mut right);
                for (slot, count) in left {
                    let other = right.remove(&slot).unwrap_or_default();
                    *writes.entry(slot).or_default() += count.max(other);
                }
                for (slot, count) in right {
                    *writes.entry(slot).or_default() += count;
                }
            }
            _ => {}
        }
    }
}

// A local needs no default when its first use is a straight-line store.
// At control-flow boundaries retain the language default conservatively.
fn initialized_locals(body: &[IrInstruction]) -> HashSet<VarId> {
    let mut stores = HashSet::new();
    let mut initialized = HashSet::new();
    for op in body.iter().rev() {
        match op {
            IrInstruction::Alloc { dest, .. } => {
                if stores.remove(dest) {
                    initialized.insert(*dest);
                }
            }
            IrInstruction::Store { src, dest } => {
                stores.insert(*dest);
                stores.remove(src);
            }
            IrInstruction::Load { src, .. }
            | IrInstruction::UnaryOp { operand: src, .. }
            | IrInstruction::FieldGet { object: src, .. } => {
                stores.remove(src);
            }
            IrInstruction::ArrayLiteral { elements, .. } => {
                for id in elements {
                    stores.remove(id);
                }
            }
            IrInstruction::LoadConst { .. } => {}
            IrInstruction::Closure { captures, .. } => {
                for (_, id) in captures {
                    stores.remove(id);
                }
            }
            IrInstruction::Invoke { callee, args, .. } => {
                stores.remove(callee);
                for id in args {
                    stores.remove(id);
                }
            }
            IrInstruction::Call { args, .. } => {
                for id in args {
                    stores.remove(id);
                }
            }
            IrInstruction::BinaryOp { left, right, .. } => {
                stores.remove(left);
                stores.remove(right);
            }
            _ => stores.clear(),
        }
    }
    initialized
}

// Breaks inside nested loops target those loops, not the enclosing server loop.
fn breaks_current_loop(body: &[IrInstruction]) -> bool {
    body.iter().any(|op| match op {
        IrInstruction::Break => true,
        IrInstruction::TryCatch { handler, .. } => breaks_current_loop(handler),
        IrInstruction::If {
            then_body,
            else_body,
            ..
        } => breaks_current_loop(then_body) || breaks_current_loop(else_body),
        _ => false,
    })
}

// Comparing in f64 would round integers above 2^53 before the comparison.
fn extended_real(left: &VarId, right: &VarId, types: &ValueTypes) -> bool {
    matches!((types.get(left),types.get(right)),(Some(a),Some(b)) if a.is_numeric() && b.is_numeric() &&
        !(a.is_integer() && b.is_integer()) &&
        (a.is_sized_integer() || b.is_sized_integer() || *a==IrType::Float32 || *b==IrType::Float32))
}

fn mixed_int_float(op: &BinaryOp, left: &VarId, right: &VarId, types: &ValueTypes) -> bool {
    matches!(
        op,
        BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge
    ) && matches!(
        (types.get(left), types.get(right)),
        (Some(IrType::Float), Some(IrType::Int)) | (Some(IrType::Int), Some(IrType::Float))
    )
}

// Search borrows the receiver, including for a multi-megabyte table.
fn borrowed_search(symbol: &str, args: &[VarId], types: &ValueTypes) -> Option<String> {
    let [source, needle] = args else { return None };
    let op = symbol.strip_prefix("core::")?;
    let (s, n) = (source.0, needle.0);
    let expr = match (types.get(source)?, op) {
        (IrType::String, "contains" | "starts_with" | "ends_with") => {
            format!("v{s}.{op}(v{n}.as_str())")
        }
        (IrType::String, "position" | "index_of") => {
            format!("shared::collections::position(&v{s}, &v{n})")
        }
        (IrType::String, "occurrences") => {
            format!("shared::collections::text_occurrences(&v{s}, &v{n})")
        }
        (IrType::Array(_), "contains" | "index_of" | "occurrences") => {
            let item = if matches!(types.get(needle), Some(IrType::Array(_))) {
                format!("&v{n}")
            } else {
                format!("&Value::from(v{n}.clone())")
            };
            let call = if op == "contains" {
                format!("items.contains({item})")
            } else {
                format!("shared::collections::{op}(items, {item})")
            };
            format!("match &v{s} {{ Value::Array(items) => {call}, _ => unreachable!() }}")
        }
        _ => return None,
    };
    Some(format!("Value::from({expr})"))
}

fn uses_runtime(body: &[IrInstruction], types: &ValueTypes) -> bool {
    body.iter().any(|i| match i {
        IrInstruction::BinaryOp {
            op, left, right, ..
        } if mixed_int_float(op, left, right, types) || extended_real(left, right, types) => true,
        IrInstruction::BinaryOp {
            op: BinaryOp::Mul,
            left,
            right,
            ..
        } if types.get(left) == Some(&IrType::String)
            || types.get(right) == Some(&IrType::String) =>
        {
            true
        }
        IrInstruction::BinaryOp {
            op: BinaryOp::Sub,
            left,
            ..
        } if types.get(left) == Some(&IrType::String) => true,
        IrInstruction::BinaryOp {
            op: BinaryOp::Div | BinaryOp::Pow,
            ..
        }
        | IrInstruction::ArrayLiteral { .. }
        | IrInstruction::ArrayGet { .. }
        | IrInstruction::ArrayWrite { .. }
        | IrInstruction::Alloc {
            typ: IrType::Array(_) | IrType::Float128 | IrType::Option(_),
            ..
        } => true,
        IrInstruction::TryCatch { .. } => true,
        IrInstruction::Call { func, .. } => {
            func.0.starts_with(['@', '$']) || matches!(func.0.as_str(), "input" | "ввод")
        }
        IrInstruction::Loop { kind, body } => {
            uses_runtime(body, types)
                || matches!(kind,LoopKind::Condition{test,..} if uses_runtime(test, types))
        }
        IrInstruction::If {
            then_body,
            else_body,
            ..
        } => uses_runtime(then_body, types) || uses_runtime(else_body, types),
        IrInstruction::Closure {
            body,
            params,
            return_type,
            ..
        } => {
            params.iter().any(|(_, t)| requires_runtime(t))
                || requires_runtime(return_type)
                || uses_runtime(body, types)
        }
        IrInstruction::Guarded { .. }
        | IrInstruction::LoadConst {
            value: shared::codegen::ir::IrValue::Null,
            ..
        }
        | IrInstruction::Transform(_) => true,
        IrInstruction::ShortCircuit { rhs, .. } => uses_runtime(rhs, types),
        _ => false,
    })
}

fn bind_result(
    code: &mut String,
    d: VarId,
    types: &ValueTypes,
    symbol: &str,
    expr: &str,
) -> Result<(), String> {
    let accessor = match types.get(&d) {
        Some(t) if t.is_sized_integer() => {
            let ty = scalar(t)?.0;
            let conversion = if t.is_unsigned() {
                "to_u128"
            } else {
                "to_i128"
            };
            code.push_str(&format!("    let v{} = {expr}.as_number().and_then(|n| n.{conversion}()).and_then(|n| {ty}::try_from(n).ok()).unwrap_or_else(|| library_error({symbol:?}, \"Число вне диапазона {ty}\"));\n",d.0));
            return Ok(());
        }
        Some(IrType::Float32) => {
            code.push_str(&format!("    let v{} = {expr}.as_number().and_then(|n| n.to_f32()).unwrap_or_else(|| library_error({symbol:?}, \"Ожидается вещ_32\"));\n",d.0));
            return Ok(());
        }
        Some(IrType::Int) => "as_int",
        Some(IrType::Bool) => "as_bool",
        Some(IrType::Float) => "as_float",
        Some(IrType::Float128) => {
            code.push_str(&format!("    let v{} = {expr}.as_number().unwrap_or_else(|| library_error({symbol:?}, \"Ожидается число\")).to_f128();\n", d.0));
            return Ok(());
        }
        Some(IrType::Char) => "as_char",
        Some(IrType::String) => "as_string",
        Some(IrType::Struct(_) | IrType::Array(_) | IrType::Option(_)) => {
            code.push_str(&format!("    let v{} = {expr};\n", d.0));
            return Ok(());
        }
        Some(IrType::Void) => {
            code.push_str(&format!("    {expr};\n"));
            return Ok(());
        }
        _ => return Err(format!("Неизвестный тип результата {symbol}")),
    };
    code.push_str(&format!("    let v{} = {expr}.{accessor}().unwrap_or_else(|| library_error({symbol:?}, \"Неверный тип результата\"));\n",d.0));
    Ok(())
}

/// Бэкенд генерации Rust кода.
pub struct RustBackend {
    dispatch: std::sync::Arc<shared::codegen::ir::ObjectDispatch>,
    globals: HashMap<VarId, String>,
    initializing: bool,
    debug: bool,
}

impl RustBackend {
    /// Создаёт новый Rust бэкенд.
    pub fn new() -> Self {
        Self {
            dispatch: Default::default(),
            debug: false,
            globals: HashMap::new(),
            initializing: false,
        }
    }

    /// Включает режим отладки.
    pub fn with_debug(mut self, debug: bool) -> Self {
        self.debug = debug;
        self
    }

    /// Компилирует Rust код в исполняемый файл через rustc.
    pub fn compile_to_exe(&self, rust_code: &str, output: &Path) -> Result<(), String> {
        if self.debug {
            eprintln!("[Rust Backend] Компиляция через rustc...");
        }

        if rust_code.starts_with("// kumir: shared\n") {
            return super::native::compile(rust_code, output)
                .map_err(|e| format!("Сборка с системными библиотеками: {e}"));
        }
        let mut child = Command::new("rustc")
            .stdin(Stdio::piped())
            .arg("-")
            .arg("-o")
            .arg(output)
            .arg("-C")
            .arg("opt-level=2")
            .spawn()
            .map_err(|e| format!("Не удалось запустить rustc: {}", e))?;

        // Закрываем stdin до ожидания и забираем статус даже при обрыве канала.
        let write_result = child
            .stdin
            .take()
            .ok_or_else(|| "Нет stdin rustc".to_string())
            .and_then(|mut stdin| {
                stdin
                    .write_all(rust_code.as_bytes())
                    .map_err(|e| format!("Ошибка записи в rustc: {e}"))
            });
        let status = child
            .wait()
            .map_err(|e| format!("Ошибка ожидания rustc: {e}"))?;
        write_result?;
        if !status.success() {
            return Err("rustc завершился с ошибкой".to_string());
        }

        if self.debug {
            eprintln!("[Rust Backend] Компиляция завершена");
        }

        Ok(())
    }

    /// Генерирует Rust код из IR модуля.
    fn generate_rust(&self, module: &IrModule) -> Result<String, String> {
        let mut code = String::new();

        // Заголовок
        code.push_str("// Сгенерировано компилятором Kumir 3\n");
        code.push_str("// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>\n\n");

        // Генерируем функции
        let checker = TypeChecker::new();
        let mut needs_runtime = !module.routes.is_empty();
        if !module.routes.is_empty() {
            code.push_str("fn make_router()->shared::libraries::net::web::Router{\n    let mut router=shared::libraries::net::web::Router::default();\n");
            for route in &module.routes {
                code.push_str(&format!(
                    "    router.describe({:?});\n",
                    route.documentation
                ));
                if route.literal_get.is_some() {
                    code.push_str(&format!(
                        "    router.add_literal_get({:?}, &kumir_{}());\n",
                        route.path, route.algorithm
                    ));
                    continue;
                }
                if let Some((prefix, suffix)) = &route.template_get {
                    code.push_str(&format!(
                        "    router.add_template_get({:?},{prefix:?},{suffix:?},|_param,_body|Ok(kumir_{}(_param)));\n",
                        route.path, route.algorithm
                    ));
                    continue;
                }
                let params = match (route.parameter, route.body) {
                    (true, true) => "_param,_body",
                    (true, false) => "_param",
                    (false, true) => "_body",
                    _ => "",
                };
                code.push_str(&format!(
                    "    router.add({:?},{:?},{},|_param,_body|Ok(kumir_{}({params})));\n",
                    route.method, route.path, route.parameter, route.algorithm
                ));
            }
            code.push_str("    router\n}\n");
        }
        // Keep generated source stable across randomized HashMap seeds.
        let mut globals: Vec<_> = module.globals.iter().collect();
        globals.sort_unstable_by_key(|(name, _)| *name);
        for (name, (typ, _)) in globals {
            let symbol = global_symbol(name);
            let ty = rust_type(typ)?;
            needs_runtime |= requires_runtime(typ);
            code.push_str(&format!("#[allow(non_upper_case_globals)]\nstatic {symbol}: std::sync::Mutex<Option<{ty}>> = std::sync::Mutex::new(None);\n"));
        }
        let dispatch = std::sync::Arc::new(module.dispatch.clone());
        for (name, id) in &dispatch.classes {
            let name = crate::ast_to_ir::class_symbol(name);
            needs_runtime = true;
            code.push_str(&format!("#[allow(non_snake_case,dead_code)] fn make_object_{name}()->Value {{ Value::Object {{ type_id: shared::types::TypeId({id}), fields:Default::default() }} }}\n"));
        }
        let mut functions: Vec<_> = module.functions.iter().collect();
        functions.sort_unstable_by_key(|(name, _)| *name);
        for (_, func) in functions {
            let types = checker.value_types(module, func)?;
            needs_runtime |= requires_runtime(&func.return_type)
                || func.params.iter().any(|(_, t)| requires_runtime(t))
                || func
                    .blocks
                    .iter()
                    .any(|b| uses_runtime(&b.instructions, &types));
            let emitter = Self {
                dispatch: dispatch.clone(),
                debug: self.debug,
                globals: func.global_slots.clone(),
                initializing: func.name == crate::ast_to_ir::AstToIr::INIT,
            };
            emitter.generate_function(func, &types, &mut code)?;
            code.push('\n');
        }

        if let Some(entry) = ["", "главный", "Главный", "Тест", "Main", "main"]
            .into_iter()
            .find(|entry| module.functions.contains_key(*entry))
        {
            let init = if module.globals.is_empty() {
                ""
            } else {
                "init_globals(); "
            };
            code.push_str(&format!("fn main() {{ {init}kumir_{entry}(); }}\n"));
        }

        if code.contains("runtime_numeric_error(") {
            let fail = if needs_runtime {
                "shared::runtime::tasks::fail(message.to_owned())"
            } else {
                r#"eprintln!("{message}"); std::process::exit(1)"#
            };
            code.push_str(&format!(
                "fn runtime_numeric_error(message:&str)->! {{ {fail} }}\n"
            ));
        }
        if needs_runtime {
            code.insert_str(
                0,
                concat!("// kumir: shared\n", include_str!("runtime.inc"), "\n"),
            );
        }
        Ok(code)
    }

    /// Генерирует Rust код для функции.
    fn generate_function(
        &self,
        func: &IrFunction,
        types: &ValueTypes,
        code: &mut String,
    ) -> Result<(), String> {
        if func.name.starts_with("__kite11_") {
            code.push_str("#[allow(dead_code)]\n");
        }
        // Сохраняем регистр пользовательского имени.
        // Loop counters have a language default even if the first iteration overwrites it.
        code.push_str("#[allow(non_snake_case, unused_assignments)]\n");
        if func.name == crate::ast_to_ir::AstToIr::INIT {
            code.push_str("fn init_globals(");
        } else {
            code.push_str(&format!("fn kumir_{}(", func.name));
        }

        // Параметры
        let mut writes = HashMap::new();
        for block in &func.blocks {
            collect_writes(&block.instructions, &mut writes);
        }
        for (i, (_, typ)) in func.params.iter().enumerate() {
            if i > 0 {
                code.push_str(", ");
            }
            if writes.contains_key(&VarId(i as u32)) {
                code.push_str("mut ");
            }
            code.push_str(&format!("v{i}: {}", rust_type(typ)?));
        }

        let ret = rust_type(&func.return_type)?;
        if func.outputs.is_empty() {
            code.push_str(&format!(") -> {ret} {{\n"));
        } else {
            // Early returns exit the closure, leaving the final parameter values available.
            code.push_str(&format!(") -> ({ret}"));
            for &i in &func.outputs {
                code.push_str(&format!(", {}", rust_type(&func.params[i].1)?));
            }
            code.push_str(&format!(") {{\n    let result = (|| -> {ret} {{\n"));
        }

        // Тело функции
        for block in &func.blocks {
            self.generate_body(&block.instructions, types, &writes, code)?;
        }

        let diverges = matches!(func.blocks.last().and_then(|b|b.instructions.last()),Some(IrInstruction::Loop{kind:LoopKind::Forever,body}) if !breaks_current_loop(body));
        if !diverges && !func.blocks.last().is_some_and(BasicBlock::is_terminated) {
            let default = scalar(&func.return_type)?.1;
            code.push_str(&format!("    {default}\n"));
        }
        if !func.outputs.is_empty() {
            code.push_str("    })();\n    (result");
            for i in &func.outputs {
                code.push_str(&format!(", v{i}"));
            }
            code.push_str(")\n");
        }
        code.push_str("}\n");

        Ok(())
    }

    // Hold a lock for one read or write only. In particular a nested call may
    // change a global before the next instruction of the calling algorithm.
    fn read_global(&self, id: VarId, code: &mut String) {
        if let Some(name) = self.globals.get(&id) {
            let symbol = global_symbol(name);
            code.push_str(&format!(
                "    v{} = {symbol}.lock().unwrap().clone().unwrap_or_else(||runtime_numeric_error(\"Глобальная переменная {name} ещё не определена\"));\n",
                id.0
            ));
        }
    }

    fn write_global(&self, id: VarId, code: &mut String) {
        if let Some(name) = self.globals.get(&id) {
            let symbol = global_symbol(name);
            code.push_str(&format!(
                "    *{symbol}.lock().unwrap() = Some(v{}.clone());\n",
                id.0
            ));
        }
    }

    /// Генерирует Rust код для базового блока.
    fn generate_body(
        &self,
        body: &[IrInstruction],
        types: &ValueTypes,
        writes: &HashMap<VarId, usize>,
        code: &mut String,
    ) -> Result<(), String> {
        let initialized = initialized_locals(body);
        for instr in body {
            if let IrInstruction::Loop { kind, body } = instr {
                match kind {
                    LoopKind::Forever => code.push_str("    loop {\n"),
                    LoopKind::Repeat(count) => {
                        code.push_str(&format!("    for _ in 0..v{} {{\n", count.0))
                    }
                    LoopKind::Each { source, counter } => code.push_str(&format!(
                        "    for item in v{}.chars() {{ v{} = item;\n",
                        source.0, counter.0
                    )),
                    LoopKind::Range {
                        counter,
                        start,
                        end,
                        step,
                        inclusive,
                    } => {
                        let step = step.map_or_else(|| "1i64".to_owned(), |v| format!("v{}", v.0));
                        let (lt, gt) = if *inclusive { ("<=", ">=") } else { ("<", ">") };
                        code.push_str(&format!("    let step = {step};\n    if step == 0 {{ runtime_numeric_error(\"Шаг цикла не может быть равен нулю\"); }}\n    for item in std::iter::successors(Some(v{}), |i| i.checked_add(step)).take_while(|&i| if step > 0 {{ i {lt} v{} }} else {{ i {gt} v{} }}) {{\n        v{} = item;\n",start.0,end.0,end.0,counter.0));
                    }
                    LoopKind::Condition {
                        test,
                        condition,
                        post,
                    } => {
                        // A continue in a post-tested loop must still evaluate the condition.
                        if *post {
                            code.push_str("    let mut first = true;\n");
                        }
                        code.push_str("    loop {\n");
                        if *post {
                            code.push_str("        if !first {\n");
                        }
                        self.generate_body(test, types, writes, code)?;
                        code.push_str(&format!("        if !v{} {{ break; }}\n", condition.0));
                        if *post {
                            code.push_str("        }\n        first = false;\n");
                        }
                    }
                }
                if let LoopKind::Range { counter, .. } | LoopKind::Each { counter, .. } = kind {
                    self.write_global(*counter, code);
                }
                self.generate_body(body, types, writes, code)?;
                code.push_str("    }\n");
            } else if let IrInstruction::TryCatch {
                body,
                error,
                handler,
            } = instr
            {
                let mutable = if writes.contains_key(error) {
                    "mut "
                } else {
                    ""
                };
                code.push_str(&format!(
                    "    if let Err({mutable}v{}) = shared::runtime::tasks::capture(|| {{\n",
                    error.0
                ));
                self.generate_body(body, types, writes, code)?;
                code.push_str("    }) {\n");
                self.generate_body(handler, types, writes, code)?;
                code.push_str("    }\n");
            } else if let IrInstruction::If {
                condition,
                then_body,
                else_body,
                results,
            } = instr
            {
                for result in results {
                    let mutable = if writes.contains_key(&result.dest) {
                        "mut "
                    } else {
                        ""
                    };
                    code.push_str(&format!("    let {mutable}v{};\n", result.dest.0));
                }
                code.push_str(&format!("    if v{} {{\n", condition.0));
                self.generate_body(then_body, types, writes, code)?;
                for result in results {
                    self.read_global(result.then_value, code);
                    code.push_str(&format!(
                        "    v{} = v{};\n",
                        result.dest.0, result.then_value.0
                    ));
                }
                if !else_body.is_empty() || !results.is_empty() {
                    code.push_str("    } else {\n");
                    self.generate_body(else_body, types, writes, code)?;
                    for result in results {
                        self.read_global(result.else_value, code);
                        code.push_str(&format!(
                            "    v{} = v{};\n",
                            result.dest.0, result.else_value.0
                        ));
                    }
                }
                code.push_str("    }\n");
            } else if let IrInstruction::Alloc { dest, typ } = instr {
                let typ = types.get(dest).unwrap_or(typ);
                if let Some(name) = self.globals.get(dest) {
                    if self.initializing && !writes.contains_key(dest) {
                        let symbol = global_symbol(name);
                        let default = scalar(typ)?.1;
                        code.push_str(&format!(
                            "    *{symbol}.lock().unwrap() = Some({default});\n"
                        ));
                    }
                    code.push_str(&format!(
                        "    #[allow(unused_mut,unused_variables)] let mut v{}: {};\n",
                        dest.0,
                        rust_type(typ)?
                    ));
                    continue;
                }
                // Function slots have no default. A result assigned on both
                // sides of an if is initialized exactly once on each path.
                let assigned = initialized.contains(dest)
                    || function_table(typ)
                    || matches!(typ, IrType::Promise(_) | IrType::Function(..));
                let mutable =
                    if writes.get(dest).copied().unwrap_or_default() > usize::from(assigned) {
                        "mut "
                    } else {
                        ""
                    };
                if assigned {
                    let rust_type = if matches!(typ, IrType::Promise(_)) {
                        "_".to_owned()
                    } else {
                        rust_type(typ)?
                    };
                    code.push_str(&format!("    let {mutable}v{}: {rust_type};\n", dest.0));
                } else {
                    let default = match typ {
                        IrType::Struct(t) if t.starts_with("object:") => {
                            format!("make_object_{}()", crate::ast_to_ir::class_symbol(&t[7..]))
                        }
                        _ => scalar(typ)?.1.to_owned(),
                    };
                    code.push_str(&format!("    let {mutable}v{} = {default};\n", dest.0));
                }
            } else {
                self.generate_instruction(instr, types, code)?;
            }
        }

        Ok(())
    }

    fn transform(
        &self,
        call: &shared::codegen::ir::TableCall,
        types: &ValueTypes,
        code: &mut String,
    ) -> Result<(), String> {
        use shared::codegen::ir::TableOp::*;
        let (d, s, r) = (call.dest.0, call.source.0, call.result.0);
        let init = match call.op {
            Map | Sort => "Vec::with_capacity(items.len())".into(),
            Filter => "Vec::new()".into(),
            Fold => format!("v{}.clone()", call.seed.expect("fold seed").0),
            Any => "false".into(),
            All => "true".into(),
            Count => "0i64".into(),
            Find => "None".into(),
        };
        code.push_str(&format!("    let v{d} = {{ let items=v{s}.as_array().expect(\"таблица\"); let mut v{d}={init}; for item in items {{\n"));
        bind_result(code, call.item, types, "таблица", "item.clone()")?;
        for instr in &call.body {
            self.generate_instruction(instr, types, code)?
        }
        let step = match call.op {
            Map => format!("v{d}.push(Value::from(v{r}));"),
            Filter => format!("if v{r} {{v{d}.push(item.clone());}}"),
            Fold => format!("v{d}=v{r};"),
            Any => format!("if v{r} {{v{d}=true;break;}}"),
            All => format!("if !v{r} {{v{d}=false;break;}}"),
            Count => format!("v{d}+=i64::from(v{r});"),
            Find => format!("if v{r} {{v{d}=Some(item.clone());break;}}"),
            Sort => format!("v{d}.push((Value::from(v{r}),item.clone()));"),
        };
        let finish = match call.op {
            Map | Filter => format!("Value::Array(v{d})"),
            Find => format!("Value::Option(Box::new(v{d}))"),
            Sort => format!(
                "v{d}.sort_by(|a,b|a.0.cmp(&b.0)); Value::Array(v{d}.into_iter().map(|(_,x)|x).collect())"
            ),
            _ => format!("v{d}"),
        };
        code.push_str(&format!("    {step} }} {finish} }};\n"));
        Ok(())
    }

    /// Генерирует Rust код для инструкции.
    fn generate_instruction(
        &self,
        instr: &IrInstruction,
        types: &ValueTypes,
        code: &mut String,
    ) -> Result<(), String> {
        match instr {
            IrInstruction::Load { src, dest } if self.globals.contains_key(src) => {
                self.read_global(*src, code);
                code.push_str(&format!("    let v{} = v{};\n", dest.0, src.0));
                return Ok(());
            }
            IrInstruction::ArrayGet { array: src, .. }
            | IrInstruction::ArrayWrite { array: src, .. }
            | IrInstruction::FieldSet { object: src, .. }
            | IrInstruction::FieldGet { object: src, .. } => self.read_global(*src, code),
            IrInstruction::Closure { captures, .. } => {
                for (_, outer) in captures {
                    self.read_global(*outer, code);
                }
            }
            _ => {}
        }
        self.emit_instruction(instr, types, code)?;
        match instr {
            IrInstruction::FieldSet { object: dest, .. }
            | IrInstruction::Store { dest, .. }
            | IrInstruction::ArrayWrite { array: dest, .. } => self.write_global(*dest, code),
            IrInstruction::Call { write_back, .. } => {
                for slot in write_back {
                    self.write_global(*slot, code);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn emit_instruction(
        &self,
        instr: &IrInstruction,
        types: &ValueTypes,
        code: &mut String,
    ) -> Result<(), String> {
        use shared::codegen::ir::{IrValue, UnaryOp};

        match instr {
            IrInstruction::Store { src, dest } => {
                if let (Some(to), Some(from)) = (types.get(dest), types.get(src))
                    && to != from
                {
                    if to.is_integer() && from.is_integer() {
                        let ty = scalar(to)?.0;
                        code.push_str(&format!("    v{} = <{ty} as std::convert::TryFrom<_>>::try_from(v{}).unwrap_or_else(|_|runtime_numeric_error(\"Значение вне диапазона {ty}\"));\n",dest.0,src.0));
                        return Ok(());
                    }
                    if matches!(to, IrType::Float32 | IrType::Float) && from.is_numeric() {
                        let ty = scalar(to)?.0;
                        let conv = if *from == IrType::Float128 {
                            ".to_f64()"
                        } else {
                            ""
                        };
                        code.push_str(&format!("    v{} = v{}{conv} as {ty};\n", dest.0, src.0));
                        return Ok(());
                    }
                }
                let cast = if types.get(dest) == Some(&IrType::Float128) {
                    ".into()"
                } else if types.get(dest) == Some(&IrType::Float)
                    && types.get(src) == Some(&IrType::Float128)
                {
                    ".to_f64()"
                } else if matches!(
                    (types.get(dest), types.get(src)),
                    (Some(IrType::Float), Some(IrType::Int))
                ) {
                    " as f64"
                } else {
                    ""
                };
                code.push_str(&format!("    v{} = v{}.clone(){cast};\n", dest.0, src.0));
            }
            IrInstruction::Load { dest, src } => {
                code.push_str(&format!("    let v{} = v{}.clone();\n", dest.0, src.0));
            }
            IrInstruction::LoadConst { dest, value } => {
                let val_str = match value {
                    IrValue::Signed(i) => format!("{i}i128"),
                    IrValue::Unsigned(i) => format!("{i}u128"),
                    IrValue::Int(i) => format!("{}i64", i),
                    IrValue::Float(f) => format!("{}f64", f),
                    IrValue::Bool(b) => b.to_string(),
                    IrValue::Char(c) => format!("{c:?}"),
                    IrValue::String(s) => format!("{s:?}.to_owned()"),
                    IrValue::Null => "Value::Null".to_string(),
                    _ => return Err(format!("Неподдерживаемое значение: {:?}", value)),
                };
                code.push_str(&format!("    let v{} = {};\n", dest.0, val_str));
            }
            IrInstruction::Closure {
                dest,
                params,
                captures,
                body,
                result,
                ..
            } => {
                let typ = rust_type(types.get(dest).ok_or("Неизвестная сигнатура замыкания")?)?;
                code.push_str(&format!("    let v{}: {typ} = {{\n", dest.0));
                for (inner, outer) in captures {
                    code.push_str(&format!(
                        "        let v{} = v{}.clone();\n",
                        inner.0, outer.0
                    ));
                }
                let mut writes = HashMap::new();
                collect_writes(body, &mut writes);
                code.push_str("        std::sync::Arc::new(move |");
                for (i, (id, ty)) in params.iter().enumerate() {
                    if i > 0 {
                        code.push_str(", ");
                    }
                    if writes.contains_key(id) {
                        code.push_str("mut ");
                    }
                    code.push_str(&format!("v{}: {}", id.0, rust_type(ty)?));
                }
                code.push_str("| {\n");
                // A write through an output parameter belongs to this invocation.
                for (id, _) in captures {
                    if writes.contains_key(id) {
                        code.push_str(&format!("        let mut v{0} = v{0}.clone();\n", id.0));
                    }
                }
                self.generate_body(body, types, &writes, code)?;
                let copy = if captures.iter().any(|(id, _)| id == result) {
                    ".clone()"
                } else {
                    ""
                };
                code.push_str(&format!("        v{}{copy}\n    }})\n    }};\n", result.0));
            }
            IrInstruction::Invoke { dest, callee, args } => {
                let args = args
                    .iter()
                    .map(|id| format!("v{}.clone()", id.0))
                    .collect::<Vec<_>>()
                    .join(", ");
                code.push_str(&format!("    let v{} = v{}({args});\n", dest.0, callee.0));
            }
            IrInstruction::Guarded {
                dest,
                left,
                body,
                guard,
            } => {
                let d = dest.0;
                let l = left.0;
                if !matches!(guard, Guard::Fallback(_))
                    && matches!(&types[left], IrType::Option(inner) if **inner == IrType::Unknown)
                {
                    code.push_str(&format!("    let v{d} = v{l}.clone();\n"));
                    return Ok(());
                }
                if matches!(guard, Guard::Fallback(_))
                    && !matches!(types.get(left), Some(IrType::Option(_)))
                    && types[left] != crate::system::dynamic()
                {
                    code.push_str(&format!("    let v{d} = v{l}.clone();\n"));
                    return Ok(());
                }
                code.push_str(&format!(
                    "    let guarded = {{ let receiver = Value::from(v{l}.clone());\n"
                ));
                if matches!(guard, Guard::Fallback(_)) {
                    code.push_str(
                        "    match present_value(receiver) { Some(value) => value, None => {\n",
                    );
                } else {
                    code.push_str("    if matches!(&receiver,Value::Null) || receiver.as_option().is_some_and(Option::is_none) { Value::Null } else {\n");
                }
                let mut writes = HashMap::new();
                collect_writes(body, &mut writes);
                self.generate_body(body, types, &writes, code)?;
                match guard {
                    Guard::Fallback(id) => {
                        code.push_str(&format!("    Value::from(v{}) }} }}\n", id.0))
                    }
                    Guard::Field(field) => {
                        code.push_str(&format!("    safe_field(receiver, {field:?}) }}\n"))
                    }
                    Guard::Method { name, args } => {
                        if let Some(symbol) = crate::ast_to_ir::method_symbol(name) {
                            code.push_str(&format!(
                                "    library_call({:?}, &[receiver",
                                &symbol[1..]
                            ));
                            for arg in args {
                                code.push_str(&format!(", Value::from(v{})", arg.0));
                            }
                            code.push_str("]) }\n");
                        } else {
                            for arg in args {
                                code.push_str(&format!("    let _ = v{};\n", arg.0));
                            }
                            code.push_str(&format!(
                                "    library_error({name:?}, \"Неизвестный метод\") }}\n"
                            ));
                        }
                    }
                }
                code.push_str("    };\n");
                bind_result(code, *dest, types, "?. или ??", "guarded")?;
            }
            IrInstruction::Transform(call) => self.transform(call, types, code)?,
            IrInstruction::ShortCircuit {
                dest,
                op,
                left,
                rhs,
                right,
            } => {
                let operator = match op {
                    BinaryOp::And => "&&",
                    BinaryOp::Or => "||",
                    _ => return Err(format!("Ожидалось «и» или «или», получено {op:?}")),
                };
                code.push_str(&format!(
                    "    let v{} = v{} {operator} {{\n",
                    dest.0, left.0
                ));
                for nested in rhs {
                    self.generate_instruction(nested, types, code)?;
                }
                code.push_str(&format!("        v{}\n    }};\n", right.0));
            }
            IrInstruction::BinaryOp {
                dest,
                op,
                left,
                right,
            } => {
                let operation = match (op, types.get(left), types.get(right)) {
                    (BinaryOp::Add, Some(IrType::Array(_)), Some(IrType::Array(_))) => Some("add"),
                    (BinaryOp::Sub, Some(IrType::Array(_)), Some(IrType::Array(_))) => Some("sub"),
                    (BinaryOp::Mul, Some(IrType::String), _)
                    | (BinaryOp::Mul, _, Some(IrType::String)) => Some("mul"),
                    (BinaryOp::Div, Some(IrType::String), _) => Some("div"),
                    _ => None,
                };
                if let Some(method) = operation {
                    let expr = format!(
                        "shared::math::MathOperators::{method}(Value::from(v{}.clone()),Value::from(v{}.clone()),false).unwrap_or_else(|e|library_error({method:?},&e.msg()))",
                        left.0, right.0
                    );
                    return bind_result(code, *dest, types, method, &expr);
                }
                if let (Some(a), Some(b)) = (types.get(left), types.get(right))
                    && a.is_integer()
                    && b.is_integer()
                    && (a.is_sized_integer() || b.is_sized_integer())
                    && !matches!(op, BinaryOp::Div | BinaryOp::Pow)
                {
                    let unsigned = a.is_unsigned() && b.is_unsigned();
                    let widen = |id: VarId, ty: &IrType| {
                        if unsigned {
                            format!("u128::from(v{})", id.0)
                        } else if *ty == IrType::UInt128 {
                            format!(
                                "<i128 as std::convert::TryFrom<_>>::try_from(v{}).unwrap_or_else(|_|runtime_numeric_error(\"Переполнение числа\"))",
                                id.0
                            )
                        } else {
                            format!("i128::from(v{})", id.0)
                        }
                    };
                    let x = widen(*left, a);
                    let y = widen(*right, b);
                    let method = match op {
                        BinaryOp::Add => Some("checked_add"),
                        BinaryOp::Sub => Some("checked_sub"),
                        BinaryOp::Mul => Some("checked_mul"),
                        BinaryOp::IntDiv => Some("checked_div"),
                        BinaryOp::Mod => Some("checked_rem"),
                        _ => None,
                    };
                    if let Some(method) = method {
                        if matches!(op, BinaryOp::IntDiv | BinaryOp::Mod) {
                            code.push_str(&format!(
                                "    if v{} == 0 {{runtime_numeric_error(\"Деление на ноль\")}}\n",
                                right.0
                            ));
                        }
                        checked_integer(code, *dest, &format!("{x}.{method}({y})"));
                    } else {
                        let cmp = match op {
                            BinaryOp::Eq => "==",
                            BinaryOp::Ne => "!=",
                            BinaryOp::Lt => "<",
                            BinaryOp::Le => "<=",
                            BinaryOp::Gt => ">",
                            BinaryOp::Ge => ">=",
                            _ => return Err("Ожидается сравнение чисел".into()),
                        };
                        // (sign class, low bits) orders mixed signed and unsigned
                        // operands exactly, including values above i128::MAX.
                        let key = |id: VarId, ty: &IrType| {
                            let positive = if ty.is_unsigned() {
                                "true".into()
                            } else {
                                format!("v{} >= 0", id.0)
                            };
                            format!("({positive}, v{} as u128)", id.0)
                        };
                        code.push_str(&format!(
                            "    let v{} = {} {cmp} {};\n",
                            dest.0,
                            key(*left, a),
                            key(*right, b)
                        ));
                    }
                    return Ok(());
                }
                if types.get(left) == Some(&IrType::Int) && types.get(right) == Some(&IrType::Int) {
                    let method = match op {
                        BinaryOp::Add => Some("checked_add"),
                        BinaryOp::Sub => Some("checked_sub"),
                        BinaryOp::Mul => Some("checked_mul"),
                        _ => None,
                    };
                    if let Some(method) = method {
                        checked_integer(
                            code,
                            *dest,
                            &format!("v{}.{method}(v{})", left.0, right.0),
                        );
                        return Ok(());
                    }
                }
                let op_str = match op {
                    BinaryOp::Add
                        if types.get(left) == Some(&IrType::String)
                            && types.get(right) == Some(&IrType::String) =>
                    {
                        code.push_str(&format!(
                            "    let v{} = v{} + &v{};\n",
                            dest.0, left.0, right.0
                        ));
                        return Ok(());
                    }
                    BinaryOp::Add => "+",
                    BinaryOp::Sub
                        if types.get(left) == Some(&IrType::String)
                            && types.get(right) == Some(&IrType::String) =>
                    {
                        code.push_str(&format!("    let v{} = shared::math::MathOperators::remove_all_substring_bytes(v{}, &v{});\n",dest.0,left.0,right.0));
                        return Ok(());
                    }
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => {
                        code.push_str(&format!(
                            "    let v{} = real_div(v{}.into(), v{}.into());\n",
                            dest.0, left.0, right.0
                        ));
                        return Ok(());
                    }
                    BinaryOp::IntDiv | BinaryOp::Mod => {
                        let operation = if *op == BinaryOp::IntDiv {
                            format!(
                                "v{}.checked_div(v{}).unwrap_or_else(|| {{ runtime_numeric_error(\"Переполнение при делении\") }})",
                                left.0, right.0
                            )
                        } else {
                            format!("v{}.wrapping_rem(v{})", left.0, right.0)
                        };
                        code.push_str(&format!("    if v{} == 0 {{ runtime_numeric_error(\"Деление на ноль\") }}\n    let v{} = {operation};\n",right.0,dest.0));
                        return Ok(());
                    }
                    BinaryOp::Pow => {
                        code.push_str(&format!(
                            "    let v{} = shared::f128::F128::from(v{}).powf(v{}.into());\n",
                            dest.0, left.0, right.0
                        ));
                        return Ok(());
                    }
                    BinaryOp::Eq => "==",
                    BinaryOp::Ne => "!=",
                    BinaryOp::Lt => "<",
                    BinaryOp::Gt => ">",
                    BinaryOp::Le => "<=",
                    BinaryOp::Ge => ">=",
                    BinaryOp::And => "&&",
                    BinaryOp::Or => "||",
                    _ => return Err(format!("Неизвестная операция: {:?}", op)),
                };

                if types.get(left) == Some(&IrType::Float128)
                    || types.get(right) == Some(&IrType::Float128)
                    || mixed_int_float(op, left, right, types)
                    || extended_real(left, right, types)
                {
                    code.push_str(&format!("    let v{} = shared::f128::F128::from(v{}) {op_str} shared::f128::F128::from(v{});\n",dest.0,left.0,right.0));
                    return Ok(());
                }
                code.push_str(&format!(
                    "    let v{} = v{} {} v{};\n",
                    dest.0, left.0, op_str, right.0
                ));
            }
            IrInstruction::UnaryOp { dest, op, operand } => {
                let op_str = match op {
                    UnaryOp::Neg if types.get(operand).is_some_and(IrType::is_integer) => {
                        checked_integer(code, *dest, &format!("v{}.checked_neg()", operand.0));
                        return Ok(());
                    }
                    UnaryOp::Neg => "-",
                    UnaryOp::Not => "!",
                    _ => return Err(format!("Неизвестная унарная операция: {:?}", op)),
                };
                code.push_str(&format!(
                    "    let v{} = {}v{};\n",
                    dest.0, op_str, operand.0
                ));
            }
            IrInstruction::ArrayLiteral { dest, elements, .. }
                if types.get(dest).is_some_and(function_table) =>
            {
                let values = elements
                    .iter()
                    .map(|id| format!("v{}.clone()", id.0))
                    .collect::<Vec<_>>()
                    .join(", ");
                let ty = rust_type(&types[dest])?;
                code.push_str(&format!("    let v{}: {ty} = vec![{values}];\n", dest.0));
            }
            IrInstruction::ArrayLiteral { dest, elements, .. } => {
                let values = elements
                    .iter()
                    .map(|v| format!("Value::from(v{}.clone())", v.0))
                    .collect::<Vec<_>>()
                    .join(", ");
                code.push_str(&format!(
                    "    let v{} = Value::Array(vec![{values}]);\n",
                    dest.0
                ));
            }
            IrInstruction::ArrayGet { dest, array, index } => {
                if types.get(array).is_some_and(function_table) {
                    let a = array.0;
                    code.push_str(&format!(
                        "    let v{} = v{a}[table_index(v{}, v{a}.len())].clone();\n",
                        dest.0, index.0
                    ));
                    return Ok(());
                }
                if matches!(types.get(array), Some(IrType::Struct(_))) {
                    let expr = format!("read_key(&v{},Value::from(v{}.clone()))", array.0, index.0);
                    return bind_result(code, *dest, types, "словарь", &expr);
                }
                bind_result(
                    code,
                    *dest,
                    types,
                    "таблица",
                    &format!("table_read(&v{}, v{})", array.0, index.0),
                )?;
            }
            IrInstruction::ArrayWrite {
                array,
                indices,
                value,
            } => {
                if types.get(array).is_some_and(function_table) {
                    code.push_str(&format!("    {{ let row = &mut v{};\n", array.0));
                    for index in indices {
                        code.push_str(&format!(
                            "    let i = table_index(v{}, row.len()); let row = &mut row[i];\n",
                            index.0
                        ));
                    }
                    code.push_str(&format!("    *row = v{}.clone(); }}\n", value.0));
                    return Ok(());
                }
                let path = indices
                    .iter()
                    .map(|v| format!("v{}", v.0))
                    .collect::<Vec<_>>()
                    .join(", ");
                code.push_str(&format!(
                    "    table_write(&mut v{}, &[{path}], Value::from(v{}.clone()));\n",
                    array.0, value.0
                ));
            }
            IrInstruction::FieldSet {
                object,
                field,
                value,
            } => {
                code.push_str(&format!("    if let Value::Object {{fields,..}} = &mut v{} {{fields.insert({field:?}.into(),Value::from(v{}.clone()));}} else {{library_error({field:?},\"Ожидался объект\")}}\n",object.0,value.0));
            }
            IrInstruction::FieldGet {
                dest,
                object,
                field,
            } if matches!(types.get(object),Some(IrType::Struct(name)) if name.starts_with("object:")) =>
            {
                if let Some(IrType::Struct(class)) = types.get(object)
                    && let Some(target) = self.dispatch.getters.get(&(class.clone(), field.clone()))
                {
                    code.push_str(&format!(
                        "    let v{} = kumir_{target}(v{}.clone()).0;\n",
                        dest.0, object.0
                    ));
                    return Ok(());
                }
                let expr = format!("object_field(&v{}, {field:?})", object.0);
                bind_result(code, *dest, types, field, &expr)?;
            }
            IrInstruction::FieldGet {
                dest,
                object,
                field,
            } => {
                let expr = format!(
                    "v{}.get_by_key(&Value::from({field:?})).unwrap_or_else(|| library_error({field:?}, \"Нет поля\")).clone()",
                    object.0
                );
                bind_result(code, *dest, types, field, &expr)?;
            }
            IrInstruction::Call {
                dest,
                func,
                args,
                write_back,
            } => {
                // Обработка встроенных функций
                let func_name = &func.0;
                if let Some(target) = func_name.strip_prefix("$is:") {
                    if let Some(d) = dest {
                        let ids = self
                            .dispatch
                            .subtypes
                            .get(target)
                            .map(Vec::as_slice)
                            .unwrap_or_default();
                        let check = if matches!(types.get(&args[0]),Some(IrType::Struct(name)) if name.starts_with("object:"))
                        {
                            format!(
                                "matches!(&v{},Value::Object{{type_id,..}} if {ids:?}.contains(&type_id.0))",
                                args[0].0
                            )
                        } else {
                            "false".into()
                        };
                        code.push_str(&format!("    let v{} = {check};\n", d.0));
                    }
                } else if func_name == "$throw" {
                    code.push_str(&format!(
                        "    shared::runtime::tasks::fail(v{}.to_string());\n",
                        args[0].0
                    ));
                } else if let Some(method) = func_name.strip_prefix("$virtual:") {
                    if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = ", d.0));
                    }
                    code.push_str(&format!("match &v{} {{\n", args[0].0));
                    let params = args
                        .iter()
                        .map(|v| format!("v{}.clone()", v.0))
                        .collect::<Vec<_>>()
                        .join(",");
                    for (id, target) in &self.dispatch.methods[method] {
                        code.push_str(&format!("Value::Object{{type_id:shared::types::TypeId({id}),..}}=>kumir_{target}({params}).0,\n"));
                    }
                    code.push_str(&format!(
                        "_=>library_error({method:?},\"Метод не найден\")}};\n"
                    ));
                } else if func_name == "@core::len"
                    && let [table] = args.as_slice()
                    && types.get(table).is_some_and(function_table)
                {
                    if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = v{}.len() as i64;\n", d.0, table.0));
                    }
                } else if func_name.starts_with("$http.") {
                    let d = dest.ok_or("У HTTP-выражения нет результата")?;
                    let (status, strings) =
                        if matches!(func_name.as_str(), "$http.json" | "$http.reply") {
                            (format!("v{}", args[0].0), &args[1..])
                        } else {
                            ("200".into(), args.as_slice())
                        };
                    let params = strings
                        .iter()
                        .map(|a| format!("&v{}", a.0))
                        .collect::<Vec<_>>()
                        .join(",");
                    code.push_str(&format!("    let v{} = shared::libraries::net::web::context::invoke({func_name:?},{status},&[{params}]);\n",d.0));
                } else if func_name == "$web" {
                    code.push_str(&format!("    make_router().run(&v{},v{}).unwrap_or_else(|e|library_error(\"http_запуск\",&e));\n",args[0].0,args[1].0));
                } else if matches!(
                    func_name.as_str(),
                    "$timed"
                        | "$cancel"
                        | "$ready"
                        | "$channel"
                        | "$send"
                        | "$receive"
                        | "$size"
                        | "$close"
                ) {
                    let id = args[0].0;
                    let expr = match func_name.as_str() {
                        "$ready" => format!("v{id}.ready()"),
                        "$cancel" => format!("TASKS.with_borrow_mut(|q|q.cancel(&v{id}))"),
                        "$timed" => format!("wait_ms(&v{id},v{})", args[1].0),
                        "$channel" => format!(
                            "TASKS.with_borrow_mut(|q|q.channels.create(v{id})).unwrap_or_else(|err|library_error(\"канал\",err))"
                        ),
                        "$send" => format!(
                            "TASKS.with_borrow_mut(|q|q.channels.send(v{id},v{}))",
                            args[1].0
                        ),
                        "$receive" => format!("receive_int(v{id})"),
                        "$size" => format!("TASKS.with_borrow(|q|q.channels.len_of(v{id}))"),
                        "$close" => format!("TASKS.with_borrow_mut(|q|q.channels.close(v{id}))"),
                        _ => unreachable!(),
                    };
                    let binding = dest.map_or_else(String::new, |d| format!("let v{} = ", d.0));
                    code.push_str(&format!("    {binding}{expr};\n"));
                } else if func_name == "$yield" {
                    code.push_str("    yield_now();\n");
                } else if let Some(name) = func_name
                    .strip_prefix("$spawn:")
                    .or_else(|| func_name.strip_prefix("$cpu:"))
                {
                    let runner = if func_name.starts_with("$cpu:") {
                        "compute(move ||"
                    } else {
                        "enqueue(move |_|"
                    };
                    let params = args
                        .iter()
                        .enumerate()
                        .map(|(i, _)| format!("capture{i}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let binding = dest.map_or_else(String::new, |d| format!("let v{} = ", d.0));
                    code.push_str(&format!("    {binding}{{\n"));
                    for (i, arg) in args.iter().enumerate() {
                        code.push_str(&format!("        let capture{i} = v{}.clone();\n", arg.0));
                    }
                    code.push_str(&format!(
                        "        {runner} kumir_{name}({params}))\n    }};\n"
                    ));
                } else if func_name == "$await" {
                    let arg = args[0];
                    let binding = dest.map_or_else(String::new, |d| format!("let v{} = ", d.0));
                    if matches!(types.get(&arg), Some(IrType::Promise(_))) {
                        code.push_str(&format!("    {binding}wait_for(&v{});\n", arg.0));
                    } else {
                        code.push_str(&format!("    {binding}v{}.clone();\n", arg.0));
                    }
                } else if let Some(symbol) = func_name.strip_prefix('@') {
                    // Tables already use Value. A unary builtin can borrow its input
                    // without building a temporary copy of every element.
                    let expr = if let Some(expr) = borrowed_search(symbol, args, types) {
                        expr
                    } else if let [arg] = args.as_slice()
                        && matches!(types.get(arg), Some(IrType::Array(_)))
                        && symbol.starts_with("core::")
                    {
                        format!(
                            "library_call({symbol:?}, std::slice::from_ref(&v{}))",
                            arg.0
                        )
                    } else {
                        let params = args
                            .iter()
                            .map(|v| format!("Value::from(v{}.clone())", v.0))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("library_call({symbol:?}, &[{params}])")
                    };
                    if let Some(d) = dest {
                        bind_result(code, *d, types, symbol, &expr)?
                    } else {
                        code.push_str(&format!("    {expr};\n"))
                    }
                } else if func_name == "print" || func_name == "вывод" {
                    code.push_str("    println!(\"");
                    for _ in args {
                        code.push_str("{}");
                    }
                    code.push('"');
                    for arg in args {
                        if types.get(arg) == Some(&IrType::Bool) {
                            code.push_str(&format!(
                                ", if v{} {{ \"да\" }} else {{ \"нет\" }}",
                                arg.0
                            ));
                        } else {
                            code.push_str(&format!(", v{}", arg.0));
                        }
                    }
                    code.push_str(");\n");
                    if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = 0i64;\n", d.0));
                    }
                } else if func_name == "input" || func_name == "ввод" {
                    if let Some(d) = dest {
                        let ty = rust_type(types.get(d).ok_or("Неизвестный тип ввода")?)?;
                        code.push_str(&format!(
                            "    let v{} = shared::iostream::scalar::read_scalar::<{ty}>(&mut std::io::stdin().lock()).unwrap_or_else(|e| runtime_numeric_error(&e));\n",
                            d.0
                        ));
                    }
                } else if func_name == "assert" {
                    if let Some(arg) = args.first() {
                        code.push_str(&format!(
                            "    assert!(v{}{}, \"Assertion failed\");\n",
                            arg.0,
                            if types.get(arg) == Some(&IrType::Bool) {
                                ""
                            } else {
                                " != 0"
                            }
                        ));
                    }
                    if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = 0i64;\n", d.0));
                    }
                } else {
                    // Procedure calls only produce output parameters.
                    let dest = dest.filter(|v| types.get(v) != Some(&IrType::Void));
                    if !write_back.is_empty() {
                        let result = dest.map_or_else(|| "_".to_string(), |d| format!("v{}", d.0));
                        code.push_str(&format!("    let ({result}"));
                        for i in 0..write_back.len() {
                            code.push_str(&format!(", out{i}"));
                        }
                        code.push_str(&format!(") = kumir_{func_name}("));
                    } else if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = kumir_{}(", d.0, func_name));
                    } else {
                        code.push_str(&format!("    kumir_{}(", func_name));
                    }
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            code.push_str(", ");
                        }
                        code.push_str(&format!("v{}.clone()", arg.0));
                    }
                    code.push_str(");\n");
                    for (i, slot) in write_back.iter().enumerate() {
                        if i == 0 && self.dispatch.receivers.contains(func_name) {
                            // Preserve side effects in arguments when the method left this unchanged.
                            if self.globals.contains_key(slot) {
                                self.read_global(*slot, code);
                            }
                            code.push_str(&format!(
                                "    if out0 != v{} {{ v{} = out0; }}\n",
                                args[0].0, slot.0
                            ));
                        } else {
                            code.push_str(&format!("    v{} = out{i};\n", slot.0));
                        }
                    }
                }
            }
            IrInstruction::Break => code.push_str("    break;\n"),
            IrInstruction::Continue => code.push_str("    continue;\n"),
            IrInstruction::Return { value } => {
                if let Some(v) = value {
                    code.push_str(&format!("    return v{};\n", v.0));
                } else {
                    code.push_str("    return Default::default();\n");
                }
            }
            IrInstruction::Branch { .. } | IrInstruction::CondBranch { .. } => {
                return Err("Rust: переходы между блоками пока не поддерживаются".into());
            }
            // AstToIr помечает так операции без реализации. Их пропуск меняет программу.
            IrInstruction::Comment(text) => {
                return Err(format!("Rust: операция пока не реализована: {text}"));
            }
            _ => return Err(format!("Rust: неподдерживаемая инструкция {instr:?}")),
        }

        Ok(())
    }
}

impl Backend for RustBackend {
    fn generate(&self, module: &IrModule) -> Result<String, String> {
        self.generate_rust(module)
    }

    fn compile(&self, code: &str, output: &Path) -> Result<(), String> {
        self.compile_to_exe(code, output)
    }
}

impl Default for RustBackend {
    fn default() -> Self {
        Self::new()
    }
}
