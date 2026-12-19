// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! Rust backend.
//!
//! Generates Rust code from IR and compiles via rustc.

use super::Backend;
use crate::typecheck::{TypeChecker, ValueTypes};
use shared::codegen::ir::{
    BasicBlock, BinaryOp, IrFunction, IrInstruction, IrModule, IrType, VarId,
};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Представление скаляра и его начальное значение в нативном коде.
fn scalar(typ: &IrType) -> Result<(&'static str, &'static str), String> {
    Ok(match typ {
        IrType::Int | IrType::Void => ("i64", "0i64"),
        IrType::Float => ("f64", "0f64"),
        IrType::Bool => ("bool", "false"),
        IrType::Char => ("char", r"'\0'"),
        IrType::String => ("&'static str", r#""""#),
        _ => return Err(format!("Rust: тип {typ:?} пока не поддерживается")),
    })
}

fn collect_writes(body: &[IrInstruction], writes: &mut HashSet<VarId>) {
    for instr in body {
        match instr {
            IrInstruction::Store { dest, .. } => {
                writes.insert(*dest);
            }
            IrInstruction::If {
                then_body,
                else_body,
                ..
            } => {
                collect_writes(then_body, writes);
                collect_writes(else_body, writes);
            }
            _ => {}
        }
    }
}

/// Бэкенд генерации Rust кода.
pub struct RustBackend {
    debug: bool,
}

impl RustBackend {
    /// Создаёт новый Rust бэкенд.
    pub fn new() -> Self {
        Self { debug: false }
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
        for func in module.functions.values() {
            let types = checker.value_types(module, func)?;
            self.generate_function(func, &types, &mut code)?;
            code.push('\n');
        }

        // Генерируем main если есть функция Главный
        if module.functions.contains_key("Главный") || module.functions.contains_key("main")
        {
            code.push_str("fn main() {\n");
            if module.functions.contains_key("Главный") {
                code.push_str("    kumir_Главный();\n");
            } else {
                code.push_str("    kumir_main();\n");
            }
            code.push_str("}\n");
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
        // Сохраняем регистр пользовательского имени.
        code.push_str("#[allow(non_snake_case)]\n");
        code.push_str(&format!("fn kumir_{}(", func.name));

        // Параметры
        let mut writes = HashSet::new();
        for block in &func.blocks {
            collect_writes(&block.instructions, &mut writes);
        }
        for (i, (_, typ)) in func.params.iter().enumerate() {
            if i > 0 {
                code.push_str(", ");
            }
            if writes.contains(&VarId(i as u32)) {
                code.push_str("mut ");
            }
            code.push_str(&format!("v{i}: {}", scalar(typ)?.0));
        }

        let (ret, default) = scalar(&func.return_type)?;
        code.push_str(&format!(") -> {ret} {{\n"));

        // Тело функции
        for block in &func.blocks {
            self.generate_body(&block.instructions, types, &writes, code)?;
        }

        if !func.blocks.last().is_some_and(BasicBlock::is_terminated) {
            code.push_str(&format!("    {default}\n"));
        }
        code.push_str("}\n");

        Ok(())
    }

    /// Генерирует Rust код для базового блока.
    fn generate_body(
        &self,
        body: &[IrInstruction],
        types: &ValueTypes,
        writes: &HashSet<VarId>,
        code: &mut String,
    ) -> Result<(), String> {
        for instr in body {
            if let IrInstruction::If {
                condition,
                then_body,
                else_body,
                results,
            } = instr
            {
                for result in results {
                    let mutable = if writes.contains(&result.dest) {
                        "mut "
                    } else {
                        ""
                    };
                    code.push_str(&format!("    let {mutable}v{};\n", result.dest.0));
                }
                code.push_str(&format!("    if v{} {{\n", condition.0));
                self.generate_body(then_body, types, writes, code)?;
                for result in results {
                    code.push_str(&format!(
                        "    v{} = v{};\n",
                        result.dest.0, result.then_value.0
                    ));
                }
                if !else_body.is_empty() || !results.is_empty() {
                    code.push_str("    } else {\n");
                    self.generate_body(else_body, types, writes, code)?;
                    for result in results {
                        code.push_str(&format!(
                            "    v{} = v{};\n",
                            result.dest.0, result.else_value.0
                        ));
                    }
                }
                code.push_str("    }\n");
            } else if let IrInstruction::Alloc { dest, typ } = instr {
                let typ = types.get(dest).unwrap_or(typ);
                let (_, default) = scalar(typ)?;
                let mutable = if writes.contains(dest) { "mut " } else { "" };
                code.push_str(&format!("    let {mutable}v{} = {default};\n", dest.0));
            } else {
                self.generate_instruction(instr, types, code)?;
            }
        }

        Ok(())
    }

    /// Генерирует Rust код для инструкции.
    fn generate_instruction(
        &self,
        instr: &IrInstruction,
        types: &ValueTypes,
        code: &mut String,
    ) -> Result<(), String> {
        use shared::codegen::ir::{IrValue, UnaryOp};

        match instr {
            IrInstruction::Store { src, dest } => {
                let cast = if matches!(
                    (types.get(dest), types.get(src)),
                    (Some(IrType::Float), Some(IrType::Int))
                ) {
                    " as f64"
                } else {
                    ""
                };
                code.push_str(&format!("    v{} = v{}{cast};\n", dest.0, src.0));
            }
            IrInstruction::Load { dest, src } => {
                code.push_str(&format!("    let v{} = v{};\n", dest.0, src.0));
            }
            IrInstruction::LoadConst { dest, value } => {
                let val_str = match value {
                    IrValue::Int(i) => format!("{}i64", i),
                    IrValue::Float(f) => format!("{}f64", f),
                    IrValue::Bool(b) => b.to_string(),
                    IrValue::Char(c) => format!("{c:?}"),
                    IrValue::String(s) => format!("{s:?}"),
                    IrValue::Null => "0i64".to_string(),
                    _ => return Err(format!("Неподдерживаемое значение: {:?}", value)),
                };
                code.push_str(&format!("    let v{} = {};\n", dest.0, val_str));
            }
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
                let op_str = match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Mod => "%",
                    BinaryOp::Pow => {
                        code.push_str(&format!(
                            "    let v{} = (v{} as f64).powf(v{} as f64) as i64;\n",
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

                code.push_str(&format!(
                    "    let v{} = v{} {} v{};\n",
                    dest.0, left.0, op_str, right.0
                ));
            }
            IrInstruction::UnaryOp { dest, op, operand } => {
                let op_str = match op {
                    UnaryOp::Neg => "-",
                    UnaryOp::Not => "!",
                    _ => return Err(format!("Неизвестная унарная операция: {:?}", op)),
                };
                code.push_str(&format!(
                    "    let v{} = {}v{};\n",
                    dest.0, op_str, operand.0
                ));
            }
            IrInstruction::Call { dest, func, args } => {
                // Обработка встроенных функций
                let func_name = &func.0;
                if func_name == "print" || func_name == "вывод" {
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
                        code.push_str("    let mut input = String::new();\n");
                        code.push_str("    std::io::stdin().read_line(&mut input).unwrap();\n");
                        code.push_str(&format!(
                            "    let v{} = input.trim().parse::<i64>().unwrap_or(0);\n",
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
                    // Обычный вызов функции
                    if let Some(d) = dest {
                        code.push_str(&format!("    let v{} = kumir_{}(", d.0, func_name));
                    } else {
                        code.push_str(&format!("    kumir_{}(", func_name));
                    }
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            code.push_str(", ");
                        }
                        code.push_str(&format!("v{}", arg.0));
                    }
                    code.push_str(");\n");
                }
            }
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
