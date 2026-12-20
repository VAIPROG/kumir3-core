// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! AST to IR transformation.
//!
//! Converts abstract syntax tree (AST) into intermediate representation (IR)
//! for further compilation.

use shared::codegen::ir::{
    BinaryOp, BlockId, BranchResult, FuncId, IrFunction, IrInstruction, IrModule, IrType, IrValue,
    UnaryOp, VarId,
};
use shared::types::{Algorithm, Expr, Program, Stmt, TypeKind, Value};
use std::collections::{HashMap, HashSet};

pub(crate) fn scalar_type(kind: &TypeKind) -> Result<IrType, String> {
    Ok(match kind {
        TypeKind::Bool => IrType::Bool,
        TypeKind::Char => IrType::Char,
        TypeKind::String => IrType::String,
        TypeKind::Float64 => IrType::Float,
        TypeKind::Int64 => IrType::Int,
        _ => {
            return Err(format!(
                "IR: тип {} пока не поддерживается",
                kind.russian_name()
            ));
        }
    })
}

/// Конвертер AST → IR.
pub struct AstToIr {
    /// Счётчик переменных
    var_counter: u32,
    /// Счётчик блоков
    block_counter: u32,
    /// Таблица переменных (имя → ID)
    var_map: HashMap<String, VarId>,
    imports: HashMap<String, String>,
    result_slot: Option<VarId>,
    constants: HashSet<VarId>,
}

impl AstToIr {
    /// Создаёт новый конвертер.
    pub fn new() -> Self {
        Self {
            var_counter: 0,
            block_counter: 0,
            var_map: HashMap::new(),
            imports: HashMap::new(),
            result_slot: None,
            constants: HashSet::new(),
        }
    }

    /// Конвертирует программу в IR модуль.
    pub fn convert(&mut self, program: &Program) -> Result<IrModule, String> {
        self.imports = crate::system::imports(program)?;
        let mut module = IrModule::new("main");

        // Конвертируем все алгоритмы
        for alg in &program.algorithms {
            let func = self.convert_algorithm(alg)?;
            module.add_function(func);
        }

        Ok(module)
    }

    /// Конвертирует алгоритм в IR функцию.
    fn convert_algorithm(&mut self, alg: &Algorithm) -> Result<IrFunction, String> {
        // Сбрасываем состояние для новой функции
        self.var_map.clear();
        self.constants.clear();
        self.var_counter = 0;
        self.block_counter = 0;

        let params = alg
            .params
            .iter()
            .map(|p| {
                if p.mode != shared::types::ParamMode::In {
                    return Err(format!(
                        "Параметр {}: режим {:?} пока не поддерживается",
                        p.name, p.mode
                    ));
                }
                let typ = p
                    .type_kind
                    .as_ref()
                    .map(scalar_type)
                    .transpose()?
                    .unwrap_or(IrType::Unknown);
                Ok((p.name.to_string(), typ))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let return_type = alg
            .return_type
            .as_ref()
            .map(scalar_type)
            .transpose()?
            .unwrap_or(IrType::Void);

        let mut func = IrFunction::new(&alg.name, params, return_type);

        // Регистрируем параметры как переменные
        for (name, _) in &func.params {
            let var_id = self.alloc_var();
            self.var_map.insert(name.clone(), var_id);
        }

        self.result_slot = (func.return_type != IrType::Void).then(|| {
            let dest = self.alloc_var();
            func.push_to_block(
                func.entry_block,
                IrInstruction::Alloc {
                    dest,
                    typ: func.return_type.clone(),
                },
            );
            dest
        });
        // Конвертируем тело алгоритма
        if let Some(body) = &alg.body {
            let entry_block = func.entry_block;
            for stmt in body {
                self.convert_stmt(stmt, &mut func, entry_block)?;
            }
        }

        if let Some(slot) = self.result_slot {
            let entry = &mut func.blocks[0];
            if !entry.is_terminated() {
                if !Self::defines_result(&entry.instructions, slot) {
                    return Err(format!("{}: знач задано не на всех путях", alg.name));
                }
                entry.push(IrInstruction::Return { value: Some(slot) });
            }
        }
        Ok(func)
    }

    fn defines_result(body: &[IrInstruction], slot: VarId) -> bool {
        body.iter().any(|op| match op {
            IrInstruction::Store { dest, .. } => *dest == slot,
            IrInstruction::Return { value: Some(_) } => true,
            IrInstruction::If {
                then_body,
                else_body,
                ..
            } => Self::defines_result(then_body, slot) && Self::defines_result(else_body, slot),
            _ => false,
        })
    }

    /// KITE 4 §3.5. Запись через ввод подчиняется тем же правилам, что и присваивание.
    fn writable(&self, name: &str) -> Result<Option<VarId>, String> {
        let var = self.var_map.get(name).copied();
        if var.is_some_and(|id| self.constants.contains(&id)) {
            return Err(format!("Нельзя изменить константу '{name}'"));
        }
        Ok(var)
    }

    fn convert_arm(
        &mut self,
        statements: &[Stmt],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<Vec<IrInstruction>, String> {
        let start = func.blocks[block.0 as usize].instructions.len();
        for stmt in statements {
            self.convert_stmt(stmt, func, block)?;
        }
        Ok(func.blocks[block.0 as usize].instructions.split_off(start))
    }

    fn join_names(
        &mut self,
        left: &HashMap<String, VarId>,
        right: &HashMap<String, VarId>,
    ) -> Result<Vec<BranchResult>, String> {
        let mut results = Vec::new();
        let mut names: Vec<_> = left
            .keys()
            .filter(|name| right.contains_key(*name))
            .collect();
        names.sort_unstable();
        for name in names {
            let (then_value, else_value) = (left[name], right[name]);
            if then_value == else_value {
                continue;
            }
            let constant = self.constants.contains(&then_value);
            if constant != self.constants.contains(&else_value) {
                return Err(format!("Разная изменяемость '{name}' в ветвях условия"));
            }
            let dest = self.alloc_var();
            if constant {
                self.constants.insert(dest);
            }
            self.var_map.insert(name.clone(), dest);
            results.push(BranchResult {
                name: name.clone(),
                dest,
                then_value,
                else_value,
            });
        }
        Ok(results)
    }

    /// Конвертирует инструкцию в IR.
    fn convert_stmt(
        &mut self,
        stmt: &Stmt,
        func: &mut IrFunction,
        block_id: BlockId,
    ) -> Result<(), String> {
        match stmt {
            Stmt::Assignment(name, expr) => {
                // Вычисляем выражение
                let value_var = self.convert_expr(expr, func, block_id)?;

                // Получаем или создаём переменную
                let dest_var = if let Some(var) = self.writable(name)? {
                    var
                } else {
                    let var = self.alloc_var();
                    self.var_map.insert(name.clone(), var);
                    // Выделяем память для новой переменной
                    func.push_to_block(
                        block_id,
                        IrInstruction::Alloc {
                            dest: var,
                            typ: IrType::Unknown,
                        },
                    );
                    var
                };

                // Сохраняем значение
                func.push_to_block(
                    block_id,
                    IrInstruction::Store {
                        src: value_var,
                        dest: dest_var,
                    },
                );
            }

            Stmt::Output(exprs) => {
                let args = exprs
                    .iter()
                    .map(|expr| self.convert_expr(expr, func, block_id))
                    .collect::<Result<Vec<_>, _>>()?;
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: None,
                        func: FuncId("print".to_string()),
                        args,
                    },
                );
            }

            Stmt::Return => {
                func.push_to_block(block_id, IrInstruction::Return { value: None });
            }

            Stmt::ReturnValue(expr) => {
                let value_var = self.convert_expr(expr, func, block_id)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::Return {
                        value: Some(value_var),
                    },
                );
            }

            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let condition = self.convert_expr(condition, func, block_id)?;
                // KITE 4 §3.2. Ветви используют общую область алгоритма, но ни одна
                // из них не может читать имена, объявленные только в другой.
                let before = self.var_map.clone();
                let then_body = self.convert_arm(then_branch, func, block_id)?;
                let then_names = std::mem::replace(&mut self.var_map, before.clone());
                let else_body =
                    self.convert_arm(else_branch.as_deref().unwrap_or_default(), func, block_id)?;
                let else_names = std::mem::replace(&mut self.var_map, before);
                let results = self.join_names(&then_names, &else_names)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::If {
                        condition,
                        then_body,
                        else_body,
                        results,
                    },
                );
            }

            Stmt::LoopWhile { condition, body } => {
                let loop_cond = func.add_block("loop_cond");
                let loop_body = func.add_block("loop_body");
                let loop_exit = func.add_block("loop_exit");

                // Переход к проверке условия
                func.push_to_block(block_id, IrInstruction::Branch { target: loop_cond });

                // Проверка условия
                let cond_var = self.convert_expr(condition, func, loop_cond)?;
                func.push_to_block(
                    loop_cond,
                    IrInstruction::CondBranch {
                        condition: cond_var,
                        then_block: loop_body,
                        else_block: loop_exit,
                    },
                );

                // Тело цикла
                for stmt in body {
                    self.convert_stmt(stmt, func, loop_body)?;
                }
                func.push_to_block(loop_body, IrInstruction::Branch { target: loop_cond });
            }

            Stmt::LoopFor {
                variable,
                from,
                to,
                step,
                body,
            } => {
                // Инициализация счётчика
                let from_var = self.convert_expr(from, func, block_id)?;
                let counter_var = self.alloc_var();
                self.var_map.insert(variable.clone(), counter_var);

                func.push_to_block(
                    block_id,
                    IrInstruction::Alloc {
                        dest: counter_var,
                        typ: IrType::Int,
                    },
                );
                func.push_to_block(
                    block_id,
                    IrInstruction::Store {
                        src: from_var,
                        dest: counter_var,
                    },
                );

                let loop_cond = func.add_block("for_cond");
                let loop_body = func.add_block("for_body");
                let loop_incr = func.add_block("for_incr");
                let loop_exit = func.add_block("for_exit");

                func.push_to_block(block_id, IrInstruction::Branch { target: loop_cond });

                // Проверка условия: counter <= to
                let counter_load = self.alloc_var();
                func.push_to_block(
                    loop_cond,
                    IrInstruction::Load {
                        dest: counter_load,
                        src: counter_var,
                    },
                );
                let to_var = self.convert_expr(to, func, loop_cond)?;
                let cond_var = self.alloc_var();
                func.push_to_block(
                    loop_cond,
                    IrInstruction::BinaryOp {
                        dest: cond_var,
                        op: BinaryOp::Le,
                        left: counter_load,
                        right: to_var,
                    },
                );
                func.push_to_block(
                    loop_cond,
                    IrInstruction::CondBranch {
                        condition: cond_var,
                        then_block: loop_body,
                        else_block: loop_exit,
                    },
                );

                // Тело цикла
                for stmt in body {
                    self.convert_stmt(stmt, func, loop_body)?;
                }
                func.push_to_block(loop_body, IrInstruction::Branch { target: loop_incr });

                // Инкремент счётчика
                let step_var = if let Some(step_expr) = step {
                    self.convert_expr(step_expr, func, loop_incr)?
                } else {
                    let one = self.alloc_var();
                    func.push_to_block(
                        loop_incr,
                        IrInstruction::LoadConst {
                            dest: one,
                            value: IrValue::Int(1),
                        },
                    );
                    one
                };

                let counter_load2 = self.alloc_var();
                func.push_to_block(
                    loop_incr,
                    IrInstruction::Load {
                        dest: counter_load2,
                        src: counter_var,
                    },
                );
                let new_counter = self.alloc_var();
                func.push_to_block(
                    loop_incr,
                    IrInstruction::BinaryOp {
                        dest: new_counter,
                        op: BinaryOp::Add,
                        left: counter_load2,
                        right: step_var,
                    },
                );
                func.push_to_block(
                    loop_incr,
                    IrInstruction::Store {
                        src: new_counter,
                        dest: counter_var,
                    },
                );
                func.push_to_block(loop_incr, IrInstruction::Branch { target: loop_cond });
            }

            Stmt::Input(vars) => {
                // Для каждой переменной генерируем вызов функции ввода
                for var_name in vars {
                    let input_var = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::Call {
                            dest: Some(input_var),
                            func: FuncId("input".to_string()),
                            args: vec![],
                        },
                    );

                    // Получаем или создаём переменную
                    let dest_var = if let Some(var) = self.writable(var_name)? {
                        var
                    } else {
                        let var = self.alloc_var();
                        self.var_map.insert(var_name.clone(), var);
                        func.push_to_block(
                            block_id,
                            IrInstruction::Alloc {
                                dest: var,
                                typ: IrType::Int,
                            },
                        );
                        var
                    };

                    func.push_to_block(
                        block_id,
                        IrInstruction::Store {
                            src: input_var,
                            dest: dest_var,
                        },
                    );
                }
            }

            Stmt::VarDecl {
                type_kind,
                names,
                init,
                modifiers,
            } => {
                for name in names {
                    let var = self.alloc_var();
                    self.var_map.insert(name.clone(), var);

                    if modifiers.constant {
                        self.constants.insert(var);
                    }
                    func.push_to_block(
                        block_id,
                        IrInstruction::Alloc {
                            dest: var,
                            typ: match type_kind {
                                TypeKind::Array(elem) if **elem == TypeKind::Auto => {
                                    IrType::Struct(crate::system::TABLE.into())
                                }
                                _ => scalar_type(type_kind)?,
                            },
                        },
                    );

                    // Инициализация если есть
                    if let Some(init_expr) = init {
                        let init_var = self.convert_expr(init_expr, func, block_id)?;
                        func.push_to_block(
                            block_id,
                            IrInstruction::Store {
                                src: init_var,
                                dest: var,
                            },
                        );
                    }
                }
            }

            Stmt::ExprStmt(expr) => {
                // Вычисляем выражение, результат игнорируем
                self.convert_expr(expr, func, block_id)?;
            }

            Stmt::Assert(expr) => {
                let cond_var = self.convert_expr(expr, func, block_id)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: None,
                        func: FuncId("assert".to_string()),
                        args: vec![cond_var],
                    },
                );
            }

            Stmt::LoopInfinite { body } => {
                let loop_body = func.add_block("infinite_body");
                let _loop_exit = func.add_block("infinite_exit");

                func.push_to_block(block_id, IrInstruction::Branch { target: loop_body });

                // Тело цикла
                for stmt in body {
                    self.convert_stmt(stmt, func, loop_body)?;
                }
                func.push_to_block(loop_body, IrInstruction::Branch { target: loop_body });
            }

            Stmt::LoopDoWhile { body, condition } => {
                let loop_body = func.add_block("do_body");
                let loop_cond = func.add_block("do_cond");
                let loop_exit = func.add_block("do_exit");

                func.push_to_block(block_id, IrInstruction::Branch { target: loop_body });

                // Тело цикла
                for stmt in body {
                    self.convert_stmt(stmt, func, loop_body)?;
                }
                func.push_to_block(loop_body, IrInstruction::Branch { target: loop_cond });

                // Проверка условия после тела
                let cond_var = self.convert_expr(condition, func, loop_cond)?;
                func.push_to_block(
                    loop_cond,
                    IrInstruction::CondBranch {
                        condition: cond_var,
                        then_block: loop_body,
                        else_block: loop_exit,
                    },
                );
            }

            Stmt::LoopForEach {
                variable,
                var_type: _,
                iterable: _,
                body: _,
            } => {
                // TODO: полная реализация итераторов
                // Пока генерируем комментарий
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("TODO: ForEach loop over {}", variable)),
                );
            }

            Stmt::ArrayAssignment(name, _indices, value) => {
                let _value_var = self.convert_expr(value, func, block_id)?;

                // TODO: правильная индексация массивов
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("TODO: ArrayAssignment {}[...] := value", name)),
                );
            }

            Stmt::ResultAssign(expr) => {
                let dest = self.result_slot.ok_or("знач вне алгоритма с результатом")?;
                let src = self.convert_expr(expr, func, block_id)?;
                func.push_to_block(block_id, IrInstruction::Store { dest, src });
            }

            Stmt::AutoVarDecl {
                name,
                init,
                modifiers,
            } => {
                let init_var = self.convert_expr(init, func, block_id)?;
                let var = self.alloc_var();
                self.var_map.insert(name.clone(), var);
                if modifiers.constant {
                    self.constants.insert(var);
                }

                func.push_to_block(
                    block_id,
                    IrInstruction::Alloc {
                        dest: var,
                        typ: IrType::Unknown,
                    },
                );
                func.push_to_block(
                    block_id,
                    IrInstruction::Store {
                        src: init_var,
                        dest: var,
                    },
                );
            }

            Stmt::OutputFormatted { format, args } => {
                // Форматированный вывод
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("TODO: Formatted output: {}", format)),
                );

                // Пока просто выводим аргументы
                for arg in args {
                    let arg_var = self.convert_expr(arg, func, block_id)?;
                    func.push_to_block(
                        block_id,
                        IrInstruction::Call {
                            dest: None,
                            func: FuncId("print".to_string()),
                            args: vec![arg_var],
                        },
                    );
                }
            }

            Stmt::Block(stmts) => {
                // Блок инструкций
                for stmt in stmts {
                    self.convert_stmt(stmt, func, block_id)?;
                }
            }

            Stmt::Nop => {
                // Пустая инструкция - ничего не делаем
            }

            Stmt::Break | Stmt::Continue => {
                // TODO: требуется отслеживание контекста цикла
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(
                        "TODO: Break/Continue требует контекст цикла".to_string(),
                    ),
                );
            }

            _ => {
                // TODO: остальные инструкции
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("TODO: {:?}", stmt)),
                );
            }
        }

        Ok(())
    }

    /// Конвертирует выражение в IR.
    fn convert_expr(
        &mut self,
        expr: &Expr,
        func: &mut IrFunction,
        block_id: BlockId,
    ) -> Result<VarId, String> {
        match expr {
            Expr::Literal(val) => {
                let dest = self.alloc_var();
                let ir_value = self.convert_value(val)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::LoadConst {
                        dest,
                        value: ir_value,
                    },
                );
                Ok(dest)
            }

            Expr::Variable(name) => {
                if let Some(&var) = self.var_map.get(name) {
                    let dest = self.alloc_var();
                    func.push_to_block(block_id, IrInstruction::Load { dest, src: var });
                    Ok(dest)
                } else {
                    Err(format!("Неопределённая переменная: {}", name))
                }
            }

            Expr::BinaryOp(left, op, right) => {
                let left_var = self.convert_expr(left, func, block_id)?;
                let op = self.convert_binary_op_token(op)?;
                let start = func.blocks[block_id.0 as usize].instructions.len();
                let right_var = self.convert_expr(right, func, block_id)?;
                let dest = self.alloc_var();

                let instr = if matches!(op, BinaryOp::And | BinaryOp::Or) {
                    // Вызовы справа должны оставаться внутри ленивого выражения.
                    let rhs = func.blocks[block_id.0 as usize]
                        .instructions
                        .split_off(start);
                    IrInstruction::ShortCircuit {
                        dest,
                        op,
                        left: left_var,
                        rhs,
                        right: right_var,
                    }
                } else {
                    IrInstruction::BinaryOp {
                        dest,
                        op,
                        left: left_var,
                        right: right_var,
                    }
                };
                func.push_to_block(block_id, instr);
                Ok(dest)
            }

            Expr::UnaryOp(op, operand) => {
                let operand_var = self.convert_expr(operand, func, block_id)?;
                let dest = self.alloc_var();

                let ir_op = self.convert_unary_op_token(op)?;

                func.push_to_block(
                    block_id,
                    IrInstruction::UnaryOp {
                        dest,
                        op: ir_op,
                        operand: operand_var,
                    },
                );

                Ok(dest)
            }

            Expr::Call(name, args) => {
                let mut arg_vars = Vec::new();
                for arg in args {
                    let arg_var = self.convert_expr(arg, func, block_id)?;
                    arg_vars.push(arg_var);
                }

                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: Some(dest),
                        func: FuncId(
                            self.imports
                                .get(name.as_str())
                                .cloned()
                                .unwrap_or_else(|| name.to_string()),
                        ),
                        args: arg_vars,
                    },
                );

                Ok(dest)
            }

            Expr::ArrayAccess(name, indices) => {
                let object = self
                    .var_map
                    .get(name)
                    .copied()
                    .ok_or_else(|| format!("Неопределённая переменная: {name}"))?;
                self.lower_keys(object, indices, func, block_id)
            }

            Expr::IfExpr {
                condition,
                then_expr,
                else_expr,
            } => {
                let cond_var = self.convert_expr(condition, func, block_id)?;

                let then_block = func.add_block("if_then");
                let else_block = func.add_block("if_else");
                let merge_block = func.add_block("if_merge");

                let result_var = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Alloc {
                        dest: result_var,
                        typ: IrType::Int, // TODO: определить тип из выражений
                    },
                );

                func.push_to_block(
                    block_id,
                    IrInstruction::CondBranch {
                        condition: cond_var,
                        then_block,
                        else_block,
                    },
                );

                // Then ветка
                let then_val = self.convert_expr(then_expr, func, then_block)?;
                func.push_to_block(
                    then_block,
                    IrInstruction::Store {
                        src: then_val,
                        dest: result_var,
                    },
                );
                func.push_to_block(
                    then_block,
                    IrInstruction::Branch {
                        target: merge_block,
                    },
                );

                // Else ветка
                let else_val = self.convert_expr(else_expr, func, else_block)?;
                func.push_to_block(
                    else_block,
                    IrInstruction::Store {
                        src: else_val,
                        dest: result_var,
                    },
                );
                func.push_to_block(
                    else_block,
                    IrInstruction::Branch {
                        target: merge_block,
                    },
                );

                // Загружаем результат
                let final_result = self.alloc_var();
                func.push_to_block(
                    merge_block,
                    IrInstruction::Load {
                        dest: final_result,
                        src: result_var,
                    },
                );

                Ok(final_result)
            }

            Expr::FieldAccess(object, field) => {
                let _object_var = self.convert_expr(object, func, block_id)?;
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("FieldAccess: .{}", field)),
                );
                // TODO: реализовать доступ к полям через IR
                Ok(dest)
            }

            Expr::MethodCall {
                object,
                method,
                args,
            } => {
                let object_var = self.convert_expr(object, func, block_id)?;

                if method == "__index__" {
                    return self.lower_keys(object_var, args, func, block_id);
                }
                let mut arg_vars = vec![object_var]; // self как первый аргумент
                for arg in args {
                    let arg_var = self.convert_expr(arg, func, block_id)?;
                    arg_vars.push(arg_var);
                }

                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: Some(dest),
                        func: FuncId(format!("method_{}", method)),
                        args: arg_vars,
                    },
                );

                Ok(dest)
            }

            Expr::Cast { expr, target_type } => {
                let _src_var = self.convert_expr(expr, func, block_id)?;
                let dest = self.alloc_var();
                // TODO: реализовать приведение типов
                func.push_to_block(
                    block_id,
                    IrInstruction::Comment(format!("Cast to {:?}", target_type)),
                );
                Ok(dest)
            }

            Expr::None => {
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::LoadConst {
                        dest,
                        value: IrValue::Null,
                    },
                );
                Ok(dest)
            }

            // [KITE-0002] Compiler support for ?? is not yet implemented.
            Expr::Coalesce(_, _) => {
                Err("Оператор ?? пока не поддерживается компилятором".to_string())
            }

            // [KITE-0002] Safe navigation is not yet supported by the compiler backend.
            Expr::SafeField { .. } | Expr::SafeMethod { .. } => Err(
                "Оператор безопасной навигации (?.) пока не поддерживается компилятором"
                    .to_string(),
            ),

            // [KITE-0002] Lambdas are not yet supported by the compiler backend.
            Expr::Lambda { .. } => Err("Лямбды пока не поддерживаются компилятором".to_string()),

            _ => Err(format!("Неподдерживаемое выражение: {:?}", expr)),
        }
    }

    fn lower_keys(
        &mut self,
        mut object: VarId,
        keys: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        if keys.is_empty() {
            return Err("Не указан ключ".into());
        }
        for key in keys {
            let Expr::Literal(Value::String(field)) = key else {
                return Err("Ожидается строковый литерал ключа HTTP-ответа".into());
            };
            let dest = self.alloc_var();
            func.push_to_block(
                block,
                IrInstruction::FieldGet {
                    dest,
                    object,
                    field: field.clone(),
                },
            );
            object = dest;
        }
        Ok(object)
    }

    /// Конвертирует значение в IR значение.
    fn convert_value(&self, val: &Value) -> Result<IrValue, String> {
        match val {
            Value::Number(n) => {
                // Number может быть Int или Float
                if n.is_integer() {
                    let i = n.to_i64().ok_or("Не удалось преобразовать в i64")?;
                    Ok(IrValue::Int(i))
                } else {
                    let f = n.to_f64().ok_or("Не удалось преобразовать в f64")?;
                    Ok(IrValue::Float(f))
                }
            }
            Value::Boolean(b) => Ok(IrValue::Bool(*b)),
            Value::Char(c) => Ok(IrValue::Char(*c)),
            Value::String(s) => Ok(IrValue::String(s.clone())),
            _ => Err(format!("Неподдерживаемое значение: {:?}", val)),
        }
    }

    /// Конвертирует токен бинарной операции.
    fn convert_binary_op_token(&self, op: &shared::types::Token) -> Result<BinaryOp, String> {
        use shared::types::Token;
        match op {
            Token::Plus => Ok(BinaryOp::Add),
            Token::Minus => Ok(BinaryOp::Sub),
            Token::Star => Ok(BinaryOp::Mul),
            Token::Slash => Ok(BinaryOp::Div),
            Token::Percent => Ok(BinaryOp::Mod),
            Token::Power => Ok(BinaryOp::Pow),
            Token::Equal => Ok(BinaryOp::Eq),
            Token::NotEqual => Ok(BinaryOp::Ne),
            Token::Less => Ok(BinaryOp::Lt),
            Token::LessEqual => Ok(BinaryOp::Le),
            Token::Greater => Ok(BinaryOp::Gt),
            Token::GreaterEqual => Ok(BinaryOp::Ge),
            Token::And => Ok(BinaryOp::And),
            Token::Or => Ok(BinaryOp::Or),
            _ => Err(format!("Неизвестная операция: {:?}", op)),
        }
    }

    /// Конвертирует токен унарной операции.
    fn convert_unary_op_token(&self, op: &shared::types::Token) -> Result<UnaryOp, String> {
        use shared::types::Token;
        match op {
            Token::Minus => Ok(UnaryOp::Neg),
            Token::Not => Ok(UnaryOp::Not),
            _ => Err(format!("Неизвестная унарная операция: {:?}", op)),
        }
    }

    /// Выделяет новый ID переменной.
    fn alloc_var(&mut self) -> VarId {
        let id = VarId(self.var_counter);
        self.var_counter += 1;
        id
    }

    /// Выделяет новый ID блока.
    fn _alloc_block(&mut self) -> BlockId {
        let id = BlockId(self.block_counter);
        self.block_counter += 1;
        id
    }
}

impl Default for AstToIr {
    fn default() -> Self {
        Self::new()
    }
}
