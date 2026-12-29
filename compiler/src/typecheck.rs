// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! `[EXPERIMENTAL]` Static type checking for the compiler.
//!
//! Thin compiler-facing facade over the shared type engine
//! ([`shared::typesys::TypeSystem`], see KITE 10). The compiler and the
//! interpreter share the *same* engine and rules, so assignability,
//! unification and operator typing are decided consistently everywhere.

// =============================================================================
//         SECTION: IMPORTS
// =============================================================================

use shared::codegen::ir::{
    BinaryOp, Guard, IrFunction, IrInstruction, IrModule, IrType, IrValue, LoopKind, UnaryOp, VarId,
};
use shared::types::value::TypeKind;
use shared::typesys::{TypeError, TypeOp, TypeSystem};
use std::collections::HashMap;

// =============================================================================
//         SECTION: TYPE CHECKER
// =============================================================================

/// `[EXPERIMENTAL]` Static type checker used during compilation.
///
/// Wraps the shared [`TypeSystem`] so compiler passes (codegen, diagnostics)
/// can ask the same questions the interpreter does.
pub struct TypeChecker {
    engine: TypeSystem,
}

impl TypeChecker {
    /// Creates a checker with the standard rule set.
    pub fn new() -> Self {
        Self {
            engine: TypeSystem::new(),
        }
    }

    /// Borrows the underlying engine (to register extra rules, attach a registry, …).
    pub fn engine(&self) -> &TypeSystem {
        &self.engine
    }

    /// Mutable access to the engine (extensibility hook).
    pub fn engine_mut(&mut self) -> &mut TypeSystem {
        &mut self.engine
    }

    /// Checks that `source` can be assigned where `target` is expected.
    pub fn check_assignment(&self, target: &TypeKind, source: &TypeKind) -> Result<(), TypeError> {
        self.engine.check_assignable(target, source).map(|_| ())
    }

    /// Computes the static result type of a binary operation.
    pub fn binop_result(
        &self,
        op: TypeOp,
        left: &TypeKind,
        right: &TypeKind,
    ) -> Result<TypeKind, TypeError> {
        self.engine.result_of_binop(op, left, right)
    }

    /// Common type of two branches (e.g. `если … то A иначе B`).
    pub fn branch_type(&self, a: &TypeKind, b: &TypeKind) -> Result<TypeKind, TypeError> {
        self.engine.common_type(a, b)
    }
}

/// Типы временных значений принадлежат одному алгоритму. После свёртки
/// констант таблица строится заново по фактическим инструкциям IR.
pub(crate) type ValueTypes = HashMap<VarId, IrType>;

pub(crate) fn function_table(ty: &IrType) -> bool {
    matches!(ty, IrType::Array(elem) if matches!(**elem, IrType::Function(..)) || function_table(elem))
}

// An empty literal has no element type until a sibling or declaration supplies it.
fn unify_elements(a: IrType, b: IrType) -> Result<IrType, String> {
    match (a, b) {
        (IrType::Void, _) | (_, IrType::Void) => Err("У процедуры нет результата".into()),
        (IrType::Unknown, t) | (t, IrType::Unknown) => Ok(t),
        (IrType::Array(x), IrType::Array(y)) => {
            Ok(IrType::Array(Box::new(unify_elements(*x, *y)?)))
        }
        (x, y) if x == y => Ok(x),
        _ => Err("Элементы таблицы должны иметь одинаковый тип".into()),
    }
}

fn index_type(array: IrType, index: IrType) -> Result<IrType, String> {
    if index != IrType::Int {
        return Err("Индекс таблицы должен быть целым".into());
    }
    match array {
        IrType::Array(t) if *t != IrType::Unknown => Ok(*t),
        _ => Err("Ожидается таблица с известным типом элементов".into()),
    }
}

fn scalar_kind(typ: &IrType) -> Option<TypeKind> {
    Some(match typ {
        IrType::Bool => TypeKind::Bool,
        IrType::Int => TypeKind::Int64,
        IrType::Float => TypeKind::Float64,
        IrType::Float128 => TypeKind::Float128,
        IrType::String => TypeKind::String,
        IrType::Char => TypeKind::Char,
        _ => return None,
    })
}

impl TypeChecker {
    fn check_scalar(&self, target: &IrType, source: &IrType) -> Result<(), String> {
        if target != source
            && (matches!(target, IrType::Option(_)) || matches!(source, IrType::Option(_)))
        {
            if matches!((target,source), (IrType::Option(_),IrType::Option(inner)) if **inner == IrType::Unknown)
            {
                return Ok(());
            }
            return Err(format!("Несовместимые типы опции: {target:?} и {source:?}"));
        }
        if target != source && (function_table(target) || function_table(source)) {
            return Err("Ожидается таблица функций с указанной сигнатурой".into());
        }
        if target != source
            && (matches!(target, IrType::Function(..)) || matches!(source, IrType::Function(..)))
        {
            return Err(format!(
                "Несовместимые типы функции: {target:?} и {source:?}"
            ));
        }
        if target.is_sized_integer()
            || source.is_sized_integer()
            || *target == IrType::Float32
            || *source == IrType::Float32
        {
            if target.is_integer() && source.is_integer()
                || target.is_numeric() && !target.is_integer() && source.is_numeric()
            {
                return Ok(());
            }
            return Err(format!(
                "Несовместимые числовые типы {target:?} и {source:?}"
            ));
        }
        if target != source
            && matches!(
                (target, source),
                (IrType::Promise(_), _) | (_, IrType::Promise(_))
            )
        {
            return Err("Для получения значения задачи используйте ждать".into());
        }
        if target == &IrType::Int && matches!(source, IrType::Float | IrType::Float128) {
            return Err(
                "Для присваивания вещественного значения целому требуется явное приведение".into(),
            );
        }
        if let (Some(to), Some(from)) = (scalar_kind(target), scalar_kind(source)) {
            self.check_assignment(&to, &from)
                .map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    /// Линейный проход допустим только до появления переходов между блоками.
    pub(crate) fn value_types(
        &self,
        module: &IrModule,
        function: &IrFunction,
    ) -> Result<ValueTypes, String> {
        if function.blocks.len() != 1 {
            return Err("Rust: переходы между блоками пока не поддерживаются".into());
        }
        let mut types: ValueTypes = function
            .params
            .iter()
            .enumerate()
            .map(|(i, (_, typ))| (VarId(i as u32), typ.clone()))
            .collect();
        self.infer_instructions(
            module,
            function,
            &function.blocks[0].instructions,
            &mut types,
        )?;
        Ok(types)
    }

    fn infer_instructions(
        &self,
        module: &IrModule,
        function: &IrFunction,
        instructions: &[IrInstruction],
        types: &mut ValueTypes,
    ) -> Result<(), String> {
        for instr in instructions {
            if let IrInstruction::Loop { kind, body } = instr {
                if let LoopKind::Condition { test, .. } = kind {
                    self.infer_instructions(module, function, test, types)?;
                }
                let require = |id: &VarId, ty: IrType| {
                    if types.get(id) == Some(&ty) {
                        Ok(())
                    } else {
                        Err(format!(
                            "Цикл: требуется тип {ty:?}, получен {:?}",
                            types.get(id)
                        ))
                    }
                };
                match kind {
                    LoopKind::Forever => {}
                    LoopKind::Repeat(count) => require(count, IrType::Int)?,
                    LoopKind::Condition { condition, .. } => require(condition, IrType::Bool)?,
                    LoopKind::Range {
                        counter,
                        start,
                        end,
                        step,
                        ..
                    } => {
                        for id in [counter, start, end].into_iter().chain(step.iter()) {
                            require(id, IrType::Int)?;
                        }
                    }
                    LoopKind::Each { source, counter } => {
                        require(source, IrType::String)?;
                        require(counter, IrType::Char)?;
                    }
                }
                self.infer_instructions(module, function, body, types)?;
                continue;
            }
            if let IrInstruction::TryCatch {
                body,
                error,
                handler,
            } = instr
            {
                self.infer_instructions(module, function, body, types)?;
                types.insert(*error, IrType::String);
                self.infer_instructions(module, function, handler, types)?;
                continue;
            }
            if let IrInstruction::If {
                condition,
                then_body,
                else_body,
                results,
            } = instr
            {
                if types.get(condition) != Some(&IrType::Bool) {
                    return Err("Условие «если» требует логического значения".into());
                }
                // VarId уникальны во всём алгоритме, включая вложенные ветви.
                self.infer_instructions(module, function, then_body, types)?;
                self.infer_instructions(module, function, else_body, types)?;
                for result in results {
                    let left = types.get(&result.then_value);
                    let right = types.get(&result.else_value);
                    match (left, right) {
                        (Some(a), Some(b)) if a == b && *a != IrType::Unknown => {
                            types.insert(result.dest, a.clone());
                        }
                        _ => {
                            return Err(format!(
                                "Несовместимые типы '{}' в ветвях условия",
                                result.name
                            ));
                        }
                    }
                }
                continue;
            }
            if let IrInstruction::Closure {
                dest,
                params,
                captures,
                body,
                result,
                return_type,
            } = instr
            {
                for (inner, outer) in captures {
                    let ty = types
                        .get(outer)
                        .cloned()
                        .ok_or("Неизвестный тип захваченной переменной")?;
                    if matches!(ty, IrType::Void | IrType::Unknown | IrType::Promise(_)) {
                        return Err(format!("Нельзя захватить значение {ty:?}"));
                    }
                    types.insert(*inner, ty);
                }
                types.extend(params.iter().cloned());
                self.infer_instructions(module, function, body, types)?;
                if types.get(result) != Some(return_type) {
                    return Err(format!(
                        "Результат лямбды: ожидается {return_type:?}, получен {:?}",
                        types.get(result)
                    ));
                }
                types.insert(
                    *dest,
                    IrType::Function(
                        params.iter().map(|(_, ty)| ty.clone()).collect(),
                        Box::new(return_type.clone()),
                    ),
                );
                continue;
            }
            if let IrInstruction::Invoke { dest, callee, args } = instr {
                let Some(IrType::Function(params, result)) = types.get(callee) else {
                    return Err("Вызов значения, не являющегося функцией".into());
                };
                if params.len() != args.len() {
                    return Err(format!(
                        "Функция ожидает аргументов: {}, получено {}",
                        params.len(),
                        args.len()
                    ));
                }
                for (i, (param, arg)) in params.iter().zip(args).enumerate() {
                    if types.get(arg) != Some(param) {
                        return Err(format!(
                            "Аргумент {}: ожидается {param:?}, получен {:?}",
                            i + 1,
                            types.get(arg)
                        ));
                    }
                }
                types.insert(*dest, *result.clone());
                continue;
            }
            if let IrInstruction::Transform(call) = instr {
                use shared::codegen::ir::TableOp::*;
                let Some(IrType::Array(elem)) = types.get(&call.source).cloned() else {
                    return Err("Ожидается таблица".into());
                };
                if matches!(*elem, IrType::Function(..))
                    || function_table(&elem)
                    || call
                        .seed
                        .is_some_and(|v| types.get(&v).is_some_and(function_table))
                {
                    return Err("Сначала выберите функцию по индексу".into());
                }
                let seed = call.seed.and_then(|v| types.get(&v).cloned());
                let item = if *elem == IrType::Unknown {
                    seed.clone().unwrap_or(IrType::Int)
                } else {
                    *elem
                };
                types.insert(call.item, item.clone());
                if let Some(t) = &seed {
                    types.insert(call.dest, t.clone());
                }
                self.infer_instructions(module, function, &call.body, types)?;
                let result = types
                    .get(&call.result)
                    .cloned()
                    .ok_or("Нет результата функции")?;
                if function_table(&result)
                    || matches!(
                        result,
                        IrType::Void | IrType::Unknown | IrType::Promise(_) | IrType::Function(..)
                    )
                {
                    return Err("Функция должна вернуть значение".into());
                }
                let ty = match call.op {
                    Map => IrType::Array(Box::new(result)),
                    Fold if seed.as_ref() == Some(&result) => result,
                    Fold => return Err("Тип накопителя должен сохраняться".into()),
                    Sort if result.is_numeric()
                        || matches!(result, IrType::String | IrType::Char) =>
                    {
                        IrType::Array(Box::new(item))
                    }
                    Sort => return Err("Несравнимый тип ключа сортировки".into()),
                    _ if result != IrType::Bool => return Err("Предикат должен вернуть лог".into()),
                    Filter => IrType::Array(Box::new(item)),
                    Find => IrType::Option(Box::new(item)),
                    Any | All => IrType::Bool,
                    Count => IrType::Int,
                };
                types.insert(call.dest, ty);
                continue;
            }
            if let IrInstruction::ShortCircuit { rhs, .. }
            | IrInstruction::Guarded { body: rhs, .. } = instr
            {
                self.infer_instructions(module, function, rhs, types)?;
            }
            let lookup = |id: &VarId| types.get(id).cloned().unwrap_or(IrType::Unknown);
            let (id, typ) = match instr {
                IrInstruction::Guarded {
                    dest, left, guard, ..
                } => {
                    let ty = lookup(left);
                    let dynamic = crate::system::dynamic();
                    let nullable = matches!(ty, IrType::Option(_)) || ty == dynamic;
                    let valid = |t: &IrType| {
                        !matches!(
                            t,
                            IrType::Unknown
                                | IrType::Void
                                | IrType::Function(..)
                                | IrType::Promise(_)
                        ) && !function_table(t)
                    };
                    if !valid(&ty) {
                        return Err("Ожидается значение слева от ?? или ?.".into());
                    }
                    if let Guard::Method { args, .. } = guard
                        && args.iter().any(|id| !valid(&lookup(id)))
                    {
                        return Err("Аргумент метода должен быть значением".into());
                    }
                    let result = match guard {
                        Guard::Fallback(id) => {
                            let fallback = lookup(id);
                            if !valid(&fallback) {
                                return Err("Ожидается значение справа от ??".into());
                            }
                            match ty {
                                IrType::Option(inner)
                                    if *inner == IrType::Unknown || *inner == fallback =>
                                {
                                    fallback
                                }
                                IrType::Option(_) => dynamic,
                                _ => ty,
                            }
                        }
                        Guard::Field(_) | Guard::Method { .. } if matches!(&ty, IrType::Option(inner) if **inner == IrType::Unknown) => {
                            ty
                        }
                        Guard::Field(_) | Guard::Method { .. } if nullable => dynamic,
                        Guard::Field(field) => crate::system::field_type(&ty, field)?,
                        Guard::Method { name, args } => {
                            let symbol = crate::ast_to_ir::method_symbol(name)
                                .ok_or_else(|| format!("Неизвестный метод: {name}"))?;
                            let mut params = vec![ty];
                            params.extend(args.iter().map(lookup));
                            crate::system::signature(symbol, &params)?
                        }
                    };
                    (dest, result)
                }
                IrInstruction::Alloc { dest, typ } => (dest, typ.clone()),
                IrInstruction::LoadConst { dest, value } => (
                    dest,
                    match value {
                        IrValue::Bool(_) => IrType::Bool,
                        IrValue::Int(_) => IrType::Int,
                        IrValue::Signed(_) => IrType::Int128,
                        IrValue::Unsigned(_) => IrType::UInt128,
                        IrValue::Float(_) => IrType::Float,
                        IrValue::Char(_) => IrType::Char,
                        IrValue::String(_) => IrType::String,
                        IrValue::Null => IrType::Option(Box::new(IrType::Unknown)),
                    },
                ),
                IrInstruction::ArrayLiteral {
                    dest,
                    elements,
                    element_type,
                } => {
                    let elem = elements.iter().map(lookup).try_fold(
                        element_type.clone().unwrap_or(IrType::Unknown),
                        unify_elements,
                    )?;
                    if function_table(&elem) && elements.iter().any(|id| lookup(id) != elem) {
                        return Err(
                            "Для каждой строки таблицы функций нужна известная сигнатура".into(),
                        );
                    }
                    (dest, IrType::Array(Box::new(elem)))
                }
                IrInstruction::ArrayGet { dest, array, index } => {
                    let ty = match (lookup(array), lookup(index)) {
                        (IrType::Struct(name), IrType::String | IrType::Int)
                            if name == crate::system::DYNAMIC =>
                        {
                            crate::system::dynamic()
                        }
                        (IrType::Struct(name), IrType::Int) if name == crate::system::INT_MAP => {
                            IrType::String
                        }
                        (IrType::Struct(name), IrType::String)
                            if name == crate::system::TEXT_MAP =>
                        {
                            IrType::String
                        }
                        (IrType::Struct(name), IrType::String)
                            if name == crate::system::MIXED_MAP =>
                        {
                            crate::system::dynamic()
                        }
                        (a, i) => index_type(a, i)?,
                    };
                    (dest, ty)
                }
                IrInstruction::ArrayWrite {
                    array,
                    indices,
                    value,
                } => {
                    let mut elem = lookup(array);
                    for index in indices {
                        elem = index_type(elem, lookup(index))?;
                    }
                    if indices.is_empty()
                        || (function_table(&elem) && lookup(value) != elem)
                        || unify_elements(elem.clone(), lookup(value))? != elem
                    {
                        return Err("Неверный тип элемента таблицы".into());
                    }
                    continue;
                }
                IrInstruction::FieldSet {
                    object,
                    field,
                    value,
                } => {
                    let target = field_type(module, &lookup(object), field)?;
                    let source = lookup(value);
                    if target != source && !(target.is_numeric() && source.is_numeric()) {
                        return Err(format!(
                            "Поле '{field}': ожидался {target:?}, получен {source:?}"
                        ));
                    }
                    self.check_scalar(&target, &source)?;
                    continue;
                }
                IrInstruction::FieldGet {
                    dest,
                    object,
                    field,
                } => {
                    let ty = lookup(object);
                    // Computed receivers (including array elements and keyed reads)
                    // only acquire their nominal class during IR inference.
                    let dispatch = &module.dispatch;
                    if let IrType::Struct(class) = &ty
                        && let Some((owner, visibility)) =
                            dispatch.restricted.get(&(class.clone(), field.clone()))
                    {
                        let caller = dispatch.owners.get(&function.name);
                        let inherited = caller
                            .and_then(|c| dispatch.ancestors.get(c))
                            .is_some_and(|chain| chain.contains(owner));
                        if caller != Some(owner)
                            && !(*visibility == shared::types::Visibility::Protected && inherited)
                        {
                            return Err(format!("Поле '{field}' закрыто для внешнего доступа"));
                        }
                    }
                    let result = if let IrType::Struct(class) = &ty
                        && let Some(target) = dispatch.getters.get(&(class.clone(), field.clone()))
                    {
                        module.functions[target].return_type.clone()
                    } else {
                        field_type(module, &ty, field)?
                    };
                    (dest, result)
                }
                IrInstruction::Load { dest, src } => (dest, lookup(src)),
                IrInstruction::Store { dest, src } => {
                    let target = lookup(dest);
                    let source = lookup(src);
                    if source == IrType::Void {
                        return Err("У процедуры нет результата".into());
                    }
                    if target != IrType::Unknown
                        && target != source
                        && (function_table(&target) || function_table(&source))
                    {
                        return Err("Несовместимые типы таблицы функций".into());
                    }
                    if matches!(&target,IrType::Struct(name) if name==crate::system::TABLE) {
                        if !matches!(&source, IrType::Struct(_) | IrType::Array(_)) {
                            return Err("Ожидается таблица или буфер".into());
                        }
                        types.insert(*dest, source);
                        continue;
                    }
                    if matches!((&target, &source), (IrType::Array(_), IrType::Array(_)))
                        && unify_elements(target.clone(), source.clone())? == target
                    {
                        continue;
                    }
                    if target != IrType::Unknown
                        && target != source
                        && (matches!(&source, IrType::Struct(_) | IrType::Array(_))
                            || matches!(&target, IrType::Struct(_) | IrType::Array(_)))
                    {
                        return Err("Несовместимые типы таблицы".into());
                    }
                    if target != IrType::Unknown {
                        self.check_scalar(&target, &source)?;
                        continue;
                    }
                    (dest, source)
                }
                IrInstruction::ShortCircuit {
                    dest,
                    op,
                    left,
                    right,
                    ..
                }
                | IrInstruction::BinaryOp {
                    dest,
                    op,
                    left,
                    right,
                } => {
                    let a = lookup(left);
                    let b = lookup(right);
                    if function_table(&a)
                        || function_table(&b)
                        || matches!(a, IrType::Function(..))
                        || matches!(b, IrType::Function(..))
                    {
                        return Err("Операция над функцией требует её вызова".into());
                    }
                    let result = match op {
                        BinaryOp::And | BinaryOp::Or => {
                            let operation = if *op == BinaryOp::And {
                                TypeOp::And
                            } else {
                                TypeOp::Or
                            };
                            if let (Some(l), Some(r)) = (scalar_kind(&a), scalar_kind(&b)) {
                                self.binop_result(operation, &l, &r)
                                    .map_err(|e| e.to_string())?;
                            }
                            IrType::Bool
                        }
                        BinaryOp::Eq
                        | BinaryOp::Ne
                        | BinaryOp::Lt
                        | BinaryOp::Le
                        | BinaryOp::Gt
                        | BinaryOp::Ge => IrType::Bool,
                        BinaryOp::Add | BinaryOp::Sub
                            if matches!((&a, &b), (IrType::Array(_), IrType::Array(_))) =>
                        {
                            unify_elements(a, b)?
                        }
                        BinaryOp::Mul
                            if (a == IrType::String && b.is_integer())
                                || (b == IrType::String && a.is_integer()) =>
                        {
                            IrType::String
                        }
                        BinaryOp::Div if a == IrType::String && b.is_integer() => {
                            IrType::Array(Box::new(IrType::String))
                        }
                        BinaryOp::Div if a == IrType::String && b == IrType::String => {
                            crate::system::dynamic()
                        }
                        BinaryOp::Div if a.is_numeric() && b.is_numeric() => IrType::Float128,
                        BinaryOp::Div => return Err("Деление требует числовых операндов".into()),
                        BinaryOp::Add
                        | BinaryOp::Sub
                        | BinaryOp::Mul
                        | BinaryOp::IntDiv
                        | BinaryOp::Mod
                            if a.is_integer()
                                && b.is_integer()
                                && (a.is_sized_integer() || b.is_sized_integer()) =>
                        {
                            if a.is_unsigned() && b.is_unsigned() {
                                IrType::UInt128
                            } else {
                                IrType::Int128
                            }
                        }
                        BinaryOp::IntDiv | BinaryOp::Mod
                            if a == IrType::Int && b == IrType::Int =>
                        {
                            IrType::Int
                        }
                        BinaryOp::IntDiv | BinaryOp::Mod => {
                            return Err("див и мод требуют целых операндов".into());
                        }
                        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul
                            if a.is_numeric()
                                && b.is_numeric()
                                && (a != b
                                    || a == IrType::Float128
                                    || b == IrType::Float128
                                    || a == IrType::Float32
                                    || b == IrType::Float32
                                    || a.is_sized_integer()
                                    || b.is_sized_integer()) =>
                        {
                            IrType::Float128
                        }
                        BinaryOp::Pow if a.is_numeric() && b.is_numeric() => IrType::Float128,
                        BinaryOp::Pow => return Err("Степень требует числовых операндов".into()),
                        _ if a == b => a,
                        _ => IrType::Unknown,
                    };
                    (dest, result)
                }
                IrInstruction::UnaryOp {
                    dest,
                    op: UnaryOp::Not,
                    operand,
                } => {
                    if !matches!(lookup(operand), IrType::Bool | IrType::Unknown) {
                        return Err("Оператор «не» требует логического значения".into());
                    }
                    (dest, IrType::Bool)
                }
                IrInstruction::UnaryOp { dest, operand, .. } => {
                    let ty = lookup(operand);
                    if function_table(&ty) || matches!(ty, IrType::Function(..)) {
                        return Err("Унарный минус неприменим к функции".into());
                    }
                    if ty.is_unsigned() {
                        return Err("Унарный минус требует знакового числа".into());
                    }
                    (dest, ty)
                }
                IrInstruction::Call {
                    dest,
                    func,
                    args,
                    write_back,
                } => {
                    if func.0 != "@core::len"
                        && !module.functions.contains_key(&func.0)
                        && args.iter().any(|id| function_table(&lookup(id)))
                    {
                        return Err(format!("{}: сначала выберите функцию по индексу", func.0));
                    }
                    if !module.functions.contains_key(&func.0)
                        && args
                            .iter()
                            .any(|v| matches!(lookup(v), IrType::Function(..)))
                    {
                        return Err(format!("{}: ожидается результат вызова функции", func.0));
                    }
                    if args.iter().any(|v| lookup(v) == IrType::Void) {
                        return Err("У процедуры нет результата".into());
                    }
                    if !matches!(func.0.as_str(), "$await" | "$timed" | "$cancel" | "$ready")
                        && args.iter().any(|v| matches!(lookup(v), IrType::Promise(_)))
                    {
                        return Err("Для получения значения задачи используйте ждать".into());
                    }
                    let spawn = func
                        .0
                        .strip_prefix("$spawn:")
                        .or_else(|| func.0.strip_prefix("$cpu:"));
                    let result = match spawn.unwrap_or(&func.0) {
                        op if op.starts_with("$is:") => IrType::Bool,
                        "$throw" => IrType::Void,
                        op if op.starts_with("$virtual:") => {
                            let name = &op[9..];
                            let targets = module
                                .dispatch
                                .methods
                                .get(name)
                                .ok_or_else(|| format!("Неизвестный метод '{name}'"))?;
                            if !matches!(lookup(&args[0]), IrType::Struct(n) if n.starts_with("object:"))
                            {
                                return Err(format!("Метод '{name}' требует объект"));
                            }
                            let mut result = None;
                            for (_, target) in targets {
                                let dispatch = &module.dispatch;
                                if let Some(vis) = dispatch.method_visibility.get(target) {
                                    let owner = &dispatch.owners[target];
                                    let caller = dispatch.owners.get(&function.name);
                                    let inherited = caller
                                        .and_then(|c| dispatch.ancestors.get(c))
                                        .is_some_and(|chain| chain.contains(owner));
                                    if caller != Some(owner)
                                        && !(*vis == shared::types::Visibility::Protected
                                            && inherited)
                                    {
                                        return Err(format!(
                                            "Метод '{name}' недоступен вне класса '{owner}'"
                                        ));
                                    }
                                }
                                let f = &module.functions[target];
                                if f.outputs != [0]
                                    || f.params.len() != args.len()
                                    || f.params
                                        .iter()
                                        .zip(args)
                                        .skip(1)
                                        .any(|((_, t), v)| *t != lookup(v))
                                    || result.as_ref().is_some_and(|t| *t != f.return_type)
                                {
                                    return Err(format!("Несовместимая сигнатура метода '{name}'"));
                                }
                                result = Some(f.return_type.clone());
                            }
                            result.ok_or("Нет реализации метода")?
                        }
                        op if op.starts_with("$http.") => IrType::String,
                        "$web" => {
                            if module.routes.is_empty() {
                                return Err("Нет маршрутов HTTP".into());
                            }
                            if !matches!(args.as_slice(),[addr,limit] if lookup(addr)==IrType::String && lookup(limit)==IrType::Int)
                            {
                                return Err("http_запуск требует адрес и лимит".into());
                            }
                            IrType::Void
                        }
                        op @ ("$timed" | "$cancel" | "$ready" | "$channel" | "$send"
                        | "$receive" | "$size" | "$close") => {
                            let params = args.iter().map(lookup).collect::<Vec<_>>();
                            use IrType::{Bool, Int, Promise};
                            match (op, params.as_slice()) {
                                ("$timed", [Promise(_), Int])
                                | ("$cancel" | "$ready", [Promise(_)])
                                | ("$send", [Int, Int])
                                | ("$close", [Int]) => Bool,
                                ("$channel" | "$size" | "$receive", [Int]) => Int,
                                _ => return Err(format!("Неверные аргументы операции задач {op}")),
                            }
                        }
                        "$yield" => IrType::Void,
                        "$await" => match lookup(&args[0]) {
                            IrType::Promise(inner) => *inner,
                            other => other,
                        },
                        name if spawn.is_some() && !module.functions.contains_key(name) => {
                            return Err(
                                "запустить требует вызов пользовательского алгоритма".into()
                            );
                        }
                        "input" | "ввод" => {
                            let target = args.first().map(lookup).unwrap_or(IrType::Int);
                            if !target.is_numeric()
                                && !matches!(target, IrType::String | IrType::Bool | IrType::Char)
                            {
                                return Err("Ввод поддерживает только скалярные переменные".into());
                            }
                            target
                        }
                        "print" | "вывод" | "assert" => IrType::Void,
                        name if name.starts_with('@') => crate::system::signature(
                            name,
                            &args.iter().map(lookup).collect::<Vec<_>>(),
                        )?,
                        name => {
                            let callee = module
                                .functions
                                .get(name)
                                .ok_or_else(|| format!("Неизвестный алгоритм: {name}"))?;
                            if callee.params.len() != args.len() {
                                return Err(format!(
                                    "{name}: ожидалось аргументов {}, получено {}",
                                    callee.params.len(),
                                    args.len()
                                ));
                            }
                            for ((parameter, param), arg) in callee.params.iter().zip(args) {
                                self.check_scalar(param, &lookup(arg)).map_err(
                                    |error| match module.dispatch.owners.get(name) {
                                        Some(owner) => format!(
                                            "Класс '{owner}', параметр '{parameter}': {error}"
                                        ),
                                        None => format!("{name}: {error}"),
                                    },
                                )?;
                                if param != &lookup(arg) {
                                    return Err(format!(
                                        "{name}: преобразование аргумента в {param:?} пока не поддерживается"
                                    ));
                                }
                            }
                            if callee.outputs.len() != write_back.len()
                                || callee.outputs.iter().zip(write_back).any(|(&index, slot)| {
                                    callee
                                        .params
                                        .get(index)
                                        .is_none_or(|(_, typ)| typ != &lookup(slot))
                                })
                            {
                                return Err(format!("{name}: неверные выходные параметры"));
                            }
                            callee.return_type.clone()
                        }
                    };
                    let result = if spawn.is_some() {
                        IrType::Promise(Box::new(result))
                    } else {
                        result
                    };
                    let Some(id) = dest else { continue };
                    (id, result)
                }
                IrInstruction::Return { value: Some(id) }
                    if function.return_type != IrType::Void =>
                {
                    let source = lookup(id);
                    self.check_scalar(&function.return_type, &source)?;
                    if source != function.return_type {
                        return Err(format!(
                            "{}: преобразование результата пока не поддерживается",
                            function.name
                        ));
                    }
                    continue;
                }
                _ => continue,
            };
            types.insert(*id, typ);
        }
        Ok(())
    }
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

fn field_type(module: &IrModule, ty: &IrType, name: &str) -> Result<IrType, String> {
    if let IrType::Struct(class) = ty
        && let Some(fields) = module.structs.get(class)
    {
        return fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, ty)| ty.clone())
            .ok_or_else(|| format!("Нет поля '{name}'"));
    }
    crate::system::field_type(ty, name)
}

// =============================================================================
//         SECTION: UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// [STABLE] Widening is implicit; narrowing is compatible only via coercion.
    fn checker_assignment_widening() {
        let tc = TypeChecker::new();
        // Widening (цел_16 -> цел_64) is implicitly assignable.
        assert!(
            tc.engine()
                .is_assignable(&TypeKind::Int64, &TypeKind::Int16)
        );
        // Narrowing (цел_64 -> цел_16) is NOT implicit ...
        assert!(
            !tc.engine()
                .is_assignable(&TypeKind::Int16, &TypeKind::Int64)
        );
        // ... but it is still compatible (coercible), so a checked assignment is Ok.
        assert!(
            tc.check_assignment(&TypeKind::Int16, &TypeKind::Int64)
                .is_ok()
        );
        // A genuinely incompatible assignment is rejected.
        assert!(
            tc.check_assignment(&TypeKind::Int64, &TypeKind::String)
                .is_err()
        );
    }

    #[test]
    /// [STABLE] Operator typing matches the shared engine.
    fn checker_binop_and_branch() {
        let tc = TypeChecker::new();
        assert_eq!(
            tc.binop_result(TypeOp::Add, &TypeKind::Int16, &TypeKind::Int64)
                .unwrap(),
            TypeKind::Int64
        );
        assert_eq!(
            tc.branch_type(&TypeKind::Int16, &TypeKind::Int64).unwrap(),
            TypeKind::Int64
        );
    }
}
