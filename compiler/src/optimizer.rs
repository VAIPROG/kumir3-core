// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! IR optimizer.
//!
//! Performs intermediate representation optimizations:
//! - Constant folding
//! - Dead code elimination
//! - Expression simplification

use shared::codegen::ir::{
    BinaryOp, Guard, IrFunction, IrInstruction, IrModule, IrValue, LoopKind, UnaryOp, VarId,
};
use std::collections::{HashMap, HashSet};

/// Оптимизатор IR модуля.
pub struct IrOptimizer {
    /// Уровень оптимизации (0-3)
    level: u8,
    /// Режим отладки
    debug: bool,
}

impl IrOptimizer {
    /// Создаёт новый оптимизатор.
    pub fn new(level: u8) -> Self {
        Self {
            level: level.min(3),
            debug: false,
        }
    }

    /// Включает режим отладки.
    pub fn with_debug(mut self, debug: bool) -> Self {
        self.debug = debug;
        self
    }

    /// Оптимизирует IR модуль.
    pub fn optimize(&self, mut module: IrModule) -> IrModule {
        if self.level == 0 {
            return module;
        }

        if self.debug {
            eprintln!("[Optimizer] Оптимизация уровня {}", self.level);
        }

        // Оптимизируем каждую функцию
        for func in module.functions.values_mut() {
            self.optimize_function(func);
        }

        module
    }

    /// Оптимизирует функцию.
    fn optimize_function(&self, func: &mut IrFunction) {
        // Уровень 1: свёртка констант
        if self.level >= 1 {
            self.constant_folding(func);
            // Folding can leave unused operands even at -O1.
            self.dead_code_elimination(func);
        }

        // Уровень 3: агрессивные оптимизации
        if self.level >= 3 {
            self.aggressive_optimizations(func);
        }
    }

    /// Свёртка констант.
    fn constant_folding(&self, func: &mut IrFunction) {
        for block in &mut func.blocks {
            self.fold_instructions(&mut block.instructions);
        }
    }

    /// Не переносим значения за границы ленивого операнда и не клонируем его тело.
    fn fold_instructions(&self, instructions: &mut [IrInstruction]) {
        let mut constants = HashMap::new();
        for instr in instructions {
            let (dest, value) = match instr {
                IrInstruction::LoadConst { dest, value } => {
                    if matches!(
                        value,
                        IrValue::Int(_) | IrValue::Float(_) | IrValue::Bool(_)
                    ) {
                        constants.insert(*dest, value.clone());
                    }
                    continue;
                }
                IrInstruction::Loop { kind, body } => {
                    if let LoopKind::Condition { test, .. } = kind {
                        self.fold_instructions(test);
                    }
                    self.fold_instructions(body);
                    continue;
                }
                IrInstruction::TryCatch {
                    body: then_body,
                    handler: else_body,
                    ..
                }
                | IrInstruction::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    self.fold_instructions(then_body);
                    self.fold_instructions(else_body);
                    continue;
                }
                IrInstruction::Transform(call) => {
                    self.fold_instructions(&mut call.body);
                    continue;
                }
                IrInstruction::Guarded { body: rhs, .. }
                | IrInstruction::Closure { body: rhs, .. }
                | IrInstruction::ShortCircuit { rhs, .. } => {
                    self.fold_instructions(rhs);
                    continue;
                }
                IrInstruction::BinaryOp {
                    dest,
                    op,
                    left,
                    right,
                } => (
                    *dest,
                    constants
                        .get(left)
                        .zip(constants.get(right))
                        .and_then(|(a, b)| self.fold_binary_op(*op, a, b)),
                ),
                IrInstruction::UnaryOp { dest, op, operand } => (
                    *dest,
                    constants
                        .get(operand)
                        .and_then(|arg| self.fold_unary_op(*op, arg)),
                ),
                _ => continue,
            };
            if let Some(value) = value {
                constants.insert(dest, value.clone());
                *instr = IrInstruction::LoadConst { dest, value };
            }
        }
    }

    /// Свёртка бинарной операции.
    fn fold_binary_op(&self, op: BinaryOp, left: &IrValue, right: &IrValue) -> Option<IrValue> {
        match (left, right) {
            (IrValue::Int(a), IrValue::Int(b)) => {
                let result = match op {
                    BinaryOp::Add => a.checked_add(*b)?,
                    BinaryOp::Sub => a.checked_sub(*b)?,
                    BinaryOp::Mul => a.checked_mul(*b)?,
                    BinaryOp::IntDiv => a.checked_div(*b)?,
                    BinaryOp::Mod => a.checked_rem(*b)?,
                    BinaryOp::Eq => return Some(IrValue::Bool(a == b)),
                    BinaryOp::Ne => return Some(IrValue::Bool(a != b)),
                    BinaryOp::Lt => return Some(IrValue::Bool(a < b)),
                    BinaryOp::Le => return Some(IrValue::Bool(a <= b)),
                    BinaryOp::Gt => return Some(IrValue::Bool(a > b)),
                    BinaryOp::Ge => return Some(IrValue::Bool(a >= b)),
                    _ => return None,
                };
                Some(IrValue::Int(result))
            }

            (IrValue::Float(a), IrValue::Float(b)) => {
                let result = match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Eq => return Some(IrValue::Bool(a == b)),
                    BinaryOp::Ne => return Some(IrValue::Bool(a != b)),
                    BinaryOp::Lt => return Some(IrValue::Bool(a < b)),
                    BinaryOp::Le => return Some(IrValue::Bool(a <= b)),
                    BinaryOp::Gt => return Some(IrValue::Bool(a > b)),
                    BinaryOp::Ge => return Some(IrValue::Bool(a >= b)),
                    _ => return None,
                };
                Some(IrValue::Float(result))
            }

            (IrValue::Bool(a), IrValue::Bool(b)) => {
                let result = match op {
                    BinaryOp::And => *a && *b,
                    BinaryOp::Or => *a || *b,
                    BinaryOp::Eq => a == b,
                    BinaryOp::Ne => a != b,
                    _ => return None,
                };
                Some(IrValue::Bool(result))
            }

            _ => None,
        }
    }

    /// Свёртка унарной операции.
    fn fold_unary_op(&self, op: UnaryOp, operand: &IrValue) -> Option<IrValue> {
        match operand {
            IrValue::Int(n) => {
                let result = match op {
                    UnaryOp::Neg => n.checked_neg()?,
                    _ => return None,
                };
                Some(IrValue::Int(result))
            }

            IrValue::Float(f) => {
                let result = match op {
                    UnaryOp::Neg => -f,
                    _ => return None,
                };
                Some(IrValue::Float(result))
            }

            IrValue::Bool(b) => {
                let result = match op {
                    UnaryOp::Not => !b,
                    _ => return None,
                };
                Some(IrValue::Bool(result))
            }

            _ => None,
        }
    }

    /// Удаление мёртвого кода.
    fn dead_code_elimination(&self, func: &mut IrFunction) {
        // Находим используемые переменные
        let mut used_vars: HashSet<VarId> = HashSet::new();
        // Global default initialization is observable from other algorithms.
        if func.name == crate::ast_to_ir::AstToIr::INIT {
            used_vars.extend(func.global_slots.keys().copied());
        }

        fn collect_uses(instructions: &[IrInstruction], used_vars: &mut HashSet<VarId>) {
            for instr in instructions {
                match instr {
                    IrInstruction::Loop { kind, body } => {
                        match kind {
                            LoopKind::Condition {
                                test, condition, ..
                            } => {
                                collect_uses(test, used_vars);
                                used_vars.insert(*condition);
                            }
                            LoopKind::Range {
                                counter,
                                start,
                                end,
                                step,
                                ..
                            } => {
                                used_vars.extend([*counter, *start, *end]);
                                used_vars.extend(step.iter().copied());
                            }
                            LoopKind::Each { source, counter } => {
                                used_vars.extend([*source, *counter])
                            }
                            LoopKind::Repeat(count) => {
                                used_vars.insert(*count);
                            }
                            LoopKind::Forever => {}
                        }
                        collect_uses(body, used_vars);
                    }
                    IrInstruction::TryCatch { body, handler, .. } => {
                        collect_uses(body, used_vars);
                        collect_uses(handler, used_vars);
                    }
                    IrInstruction::If {
                        condition,
                        then_body,
                        else_body,
                        results,
                    } => {
                        used_vars.insert(*condition);
                        for result in results {
                            used_vars.extend([result.then_value, result.else_value]);
                        }
                        collect_uses(then_body, used_vars);
                        collect_uses(else_body, used_vars);
                    }
                    IrInstruction::Closure {
                        captures,
                        body,
                        result,
                        ..
                    } => {
                        used_vars.extend(captures.iter().map(|(_, src)| *src));
                        used_vars.insert(*result);
                        collect_uses(body, used_vars);
                    }
                    IrInstruction::Invoke { callee, args, .. } => {
                        used_vars.insert(*callee);
                        used_vars.extend(args);
                    }
                    IrInstruction::Transform(call) => {
                        used_vars.extend([call.source, call.result]);
                        used_vars.extend(call.seed);
                        collect_uses(&call.body, used_vars);
                    }
                    IrInstruction::Guarded {
                        left, body, guard, ..
                    } => {
                        used_vars.insert(*left);
                        match guard {
                            Guard::Fallback(id) => {
                                used_vars.insert(*id);
                            }
                            Guard::Method { args, .. } => used_vars.extend(args),
                            Guard::Field(_) => {}
                        }
                        collect_uses(body, used_vars);
                    }
                    IrInstruction::ShortCircuit {
                        left, right, rhs, ..
                    } => {
                        used_vars.extend([*left, *right]);
                        collect_uses(rhs, used_vars);
                    }
                    IrInstruction::FieldGet { object: src, .. }
                    | IrInstruction::Load { src, .. } => {
                        used_vars.insert(*src);
                    }
                    IrInstruction::Store { src, dest } => {
                        used_vars.insert(*src);
                        used_vars.insert(*dest); // dest также используется
                    }
                    IrInstruction::BinaryOp { left, right, .. } => {
                        used_vars.insert(*left);
                        used_vars.insert(*right);
                    }
                    IrInstruction::UnaryOp { operand, .. } => {
                        used_vars.insert(*operand);
                    }
                    IrInstruction::ArrayLiteral { elements, .. } => used_vars.extend(elements),
                    IrInstruction::ArrayGet { array, index, .. } => {
                        used_vars.extend([*array, *index])
                    }
                    IrInstruction::ArrayWrite {
                        array,
                        indices,
                        value,
                    } => {
                        used_vars.extend([*array, *value]);
                        used_vars.extend(indices);
                    }
                    IrInstruction::Call {
                        args, write_back, ..
                    } => {
                        used_vars.extend(args);
                        used_vars.extend(write_back);
                    }
                    IrInstruction::MethodCall { object, args, .. } => {
                        used_vars.insert(*object);
                        used_vars.extend(args);
                    }
                    IrInstruction::Phi { incoming, .. } => {
                        used_vars.extend(incoming.iter().map(|(v, _)| *v))
                    }
                    IrInstruction::ArraySet {
                        array,
                        index,
                        value,
                    } => used_vars.extend([*array, *index, *value]),
                    IrInstruction::FieldSet { object, value, .. } => {
                        used_vars.extend([*object, *value])
                    }
                    IrInstruction::AllocArray { size, .. }
                    | IrInstruction::Cast { src: size, .. } => {
                        used_vars.insert(*size);
                    }
                    IrInstruction::InlineRust {
                        inputs, outputs, ..
                    } => {
                        used_vars.extend(inputs);
                        used_vars.extend(outputs);
                    }
                    IrInstruction::Return { value: Some(v) } => {
                        used_vars.insert(*v);
                    }
                    IrInstruction::CondBranch { condition, .. } => {
                        used_vars.insert(*condition);
                    }
                    _ => {}
                }
            }
        }

        for block in &func.blocks {
            collect_uses(&block.instructions, &mut used_vars);
        }

        fn prune(body: &mut Vec<IrInstruction>, used: &HashSet<VarId>, level: u8) {
            body.retain_mut(|instruction| {
                match instruction {
                    IrInstruction::LoadConst { dest, .. } => return used.contains(dest),
                    IrInstruction::Alloc { dest, .. } if level >= 2 => return used.contains(dest),
                    IrInstruction::Loop { kind, body } => {
                        if let LoopKind::Condition { test, .. } = kind {
                            prune(test, used, level);
                        }
                        prune(body, used, level);
                    }
                    IrInstruction::TryCatch {
                        body: then_body,
                        handler: else_body,
                        ..
                    }
                    | IrInstruction::If {
                        then_body,
                        else_body,
                        ..
                    } => {
                        prune(then_body, used, level);
                        prune(else_body, used, level);
                    }
                    IrInstruction::Guarded { body, .. } | IrInstruction::Closure { body, .. } => {
                        prune(body, used, level)
                    }
                    IrInstruction::Transform(call) => prune(&mut call.body, used, level),
                    IrInstruction::ShortCircuit { rhs, .. } => prune(rhs, used, level),
                    _ => {}
                }
                true
            });
        }
        for block in &mut func.blocks {
            prune(&mut block.instructions, &used_vars, self.level);
        }
    }

    /// Агрессивные оптимизации.
    fn aggressive_optimizations(&self, _func: &mut IrFunction) {
        // TODO: инлайнинг функций, оптимизация циклов, и т.д.
        if self.debug {
            eprintln!("[Optimizer] Агрессивные оптимизации пока не реализованы");
        }
    }
}

impl Default for IrOptimizer {
    fn default() -> Self {
        Self::new(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_removes_only_unreferenced_operands() {
        use shared::codegen::ir::IrType;
        for level in 1..=3 {
            let mut f = IrFunction::new("neg", vec![], IrType::Int);
            f.blocks[0].instructions = vec![
                IrInstruction::LoadConst {
                    dest: VarId(0),
                    value: IrValue::Int(3),
                },
                IrInstruction::UnaryOp {
                    dest: VarId(1),
                    op: UnaryOp::Neg,
                    operand: VarId(0),
                },
                IrInstruction::Return {
                    value: Some(VarId(1)),
                },
            ];
            IrOptimizer::new(level).optimize_function(&mut f);
            assert!(matches!(
                f.blocks[0].instructions.as_slice(),
                [
                    IrInstruction::LoadConst {
                        dest: VarId(1),
                        value: IrValue::Int(-3)
                    },
                    IrInstruction::Return {
                        value: Some(VarId(1))
                    },
                ]
            ));
        }
    }

    #[test]
    fn folding_skips_unrepresentable_integers() {
        let optimizer = IrOptimizer::new(1);
        let min = IrValue::Int(i64::MIN);
        for op in [BinaryOp::IntDiv, BinaryOp::Mod] {
            for divisor in [-1, 0] {
                assert!(
                    optimizer
                        .fold_binary_op(op, &min, &IrValue::Int(divisor))
                        .is_none()
                );
            }
        }
        assert!(optimizer.fold_unary_op(UnaryOp::Neg, &min).is_none());
    }
}
