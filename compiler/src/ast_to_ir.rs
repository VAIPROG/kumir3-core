// Copyright (c) 2024-2026 Vadim Khristenko <just@vai-prog.ru>
// Licensed under MIT OR Apache-2.0

//! AST to IR transformation.
//!
//! Converts abstract syntax tree (AST) into intermediate representation (IR)
//! for further compilation.

mod objects;
pub(crate) use objects::class_symbol;
use shared::codegen::ir::{
    BinaryOp, BlockId, BranchResult, FuncId, Guard, IrFunction, IrInstruction, IrModule, IrType,
    IrValue, LoopKind, UnaryOp, VarId,
};
use shared::types::{Algorithm, Expr, ParamMode, Program, Stmt, TypeKind, Value};
use std::collections::{HashMap, HashSet};

pub(crate) fn method_symbol(method: &str) -> Option<&'static str> {
    Some(match shared::collections::canonical(method) {
        "длина" | "length" | "len" => "@core::len",
        "размер" | "size" => "@core::array_len",
        "верхний_регистр" | "to_upper" | "upper" => "@core::upper",
        "нижний_регистр" | "to_lower" | "lower" => "@core::lower",
        "обрезать" | "trim" => "@core::trim",
        "заменить" | "replace" => "@core::replace",
        "разделить" | "split" => "@core::split",
        "starts_with" => "@core::starts_with",
        "ends_with" => "@core::ends_with",
        "contains" => "@core::contains",
        "empty" => "@core::empty",
        "first" => "@core::first",
        "last" => "@core::last",
        "sum" => "@core::sum",
        "sort" => "@core::sort",
        "unique" => "@core::unique",
        "occurrences" => "@core::occurrences",
        "avg" => "@core::avg",
        "reverse" => "@core::reverse",
        "index_of" => "@core::index_of",
        "соединить" | "join" => "@core::join",
        _ => return None,
    })
}

// Only direct algorithm parameters and results accept a table of callbacks.
fn signature_type(kind: &TypeKind) -> Result<IrType, String> {
    if let TypeKind::Array(elem) = kind {
        return Ok(IrType::Array(Box::new(signature_type(elem)?)));
    }
    scalar_type(kind)
}

pub(crate) fn scalar_type(kind: &TypeKind) -> Result<IrType, String> {
    Ok(match kind {
        TypeKind::Function {
            params,
            result: Some(result),
        } => IrType::Function(
            params.iter().map(scalar_type).collect::<Result<_, _>>()?,
            Box::new(scalar_type(result)?),
        ),
        TypeKind::Array(elem) => {
            let ty = scalar_type(elem)?;
            if matches!(ty, IrType::Function(..)) {
                return Err(
                    "Для таблицы функций используйте локальное объявление через «пусть»".into(),
                );
            }
            IrType::Array(Box::new(ty))
        }
        TypeKind::Option(inner) => {
            let ty = scalar_type(inner)?;
            if matches!(ty, IrType::Function(..)) {
                return Err("Опции функций пока не поддерживаются".into());
            }
            IrType::Option(Box::new(ty))
        }
        TypeKind::Object(name) => IrType::Struct(format!("object:{name}")),
        TypeKind::Bool => IrType::Bool,
        TypeKind::Char => IrType::Char,
        TypeKind::String => IrType::String,
        TypeKind::Float64 => IrType::Float,
        TypeKind::Float128 => IrType::Float128,
        TypeKind::Int64 => IrType::Int,
        TypeKind::Int8 => IrType::Int8,
        TypeKind::Int16 => IrType::Int16,
        TypeKind::Int32 => IrType::Int32,
        TypeKind::Int128 => IrType::Int128,
        TypeKind::UInt8 => IrType::UInt8,
        TypeKind::UInt16 => IrType::UInt16,
        TypeKind::UInt32 => IrType::UInt32,
        TypeKind::UInt64 => IrType::UInt64,
        TypeKind::UInt128 => IrType::UInt128,
        TypeKind::Float32 => IrType::Float32,

        _ => {
            return Err(format!(
                "IR: тип {} пока не поддерживается",
                kind.russian_name()
            ));
        }
    })
}

#[derive(Clone)]
struct LocalClosure {
    params: Vec<String>,
    body: Box<Expr>,
    captures: HashMap<String, VarId>,
}

/// Конвертер AST → IR.
pub struct AstToIr {
    objects: objects::Objects,
    /// Счётчик переменных
    var_counter: u32,
    loop_depth: usize,
    catching: bool,
    /// Счётчик блоков
    block_counter: u32,
    /// Таблица переменных (имя → ID)
    var_map: HashMap<String, VarId>,
    closures: HashMap<VarId, LocalClosure>,
    function_slots: HashMap<VarId, IrType>,
    // Element signatures are needed to lower calls before type checking.
    function_tables: HashMap<VarId, IrType>,
    signatures: HashMap<String, (Vec<IrType>, IrType)>,
    call_depth: usize,
    expansions: usize,
    imports: HashMap<String, String>,
    task_mode: bool,
    route: bool,
    isolated: HashSet<String>,
    async_names: HashSet<String>,
    outputs: HashMap<String, Vec<usize>>,
    result_slot: Option<VarId>,
    constants: HashSet<VarId>,
}

impl AstToIr {
    /// Создаёт новый конвертер.
    pub fn new() -> Self {
        Self {
            objects: Default::default(),
            var_counter: 0,
            loop_depth: 0,
            catching: false,
            block_counter: 0,
            var_map: HashMap::new(),
            closures: HashMap::new(),
            function_slots: HashMap::new(),
            function_tables: HashMap::new(),
            signatures: HashMap::new(),
            call_depth: 0,
            expansions: 0,
            imports: HashMap::new(),
            task_mode: false,
            route: false,
            isolated: HashSet::new(),
            async_names: HashSet::new(),
            outputs: HashMap::new(),
            result_slot: None,
            constants: HashSet::new(),
        }
    }

    /// Internal name cannot collide with a source identifier.
    pub(crate) const INIT: &str = "$globals";

    /// Конвертирует программу в IR модуль.
    pub fn convert(&mut self, program: &Program) -> Result<IrModule, String> {
        self.convert_linked(program, HashMap::new())
    }

    pub(crate) fn convert_linked(
        &mut self,
        program: &Program,
        bindings: HashMap<String, String>,
    ) -> Result<IrModule, String> {
        self.imports = crate::system::imports(program)?;
        for (name, target) in bindings {
            if let Some((alias, _)) = name.split_once("::")
                && self.imports.contains_key(&format!("@namespace:{alias}"))
            {
                return Err(format!("Конфликт псевдонима '{alias}'"));
            }
            self.imports.insert(name, target);
        }
        let mut module = IrModule::new("main");

        let members = self.objects.prepare(program, &mut module)?;
        // Resolve signatures before lowering forward and recursive calls.
        self.outputs.clear();
        self.signatures.clear();
        self.task_mode = program.task_mode();
        self.isolated.clear();
        self.async_names.clear();
        for alg in program
            .algorithms
            .iter()
            .chain(program.main.iter())
            .chain(&members)
        {
            if !alg.attributes.is_empty() {
                module
                    .routes
                    .push(shared::libraries::net::web::Route::parse(alg)?);
            }
            if self.task_mode && shared::runtime::parallel::isolated(alg) {
                self.isolated.insert(alg.name.to_string());
            }
            if self.task_mode && alg.effects.is_async {
                self.async_names.insert(alg.name.to_string());
            }
            if shared::constants::builtin_category(&alg.name).is_some()
                || matches!(alg.name.as_ref(), "print" | "input" | "assert")
            {
                return Err(format!("{}: имя занято встроенной функцией", alg.name));
            }
            let params = alg
                .params
                .iter()
                .map(|p| {
                    p.type_kind
                        .as_ref()
                        .map(signature_type)
                        .transpose()
                        .map(|t| t.unwrap_or(IrType::Unknown))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let result = alg
                .return_type
                .as_ref()
                .map(signature_type)
                .transpose()?
                .unwrap_or(IrType::Void);
            self.signatures
                .insert(alg.name.to_string(), (params, result));
            let indices = alg
                .params
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    matches!(
                        p.mode,
                        ParamMode::Out | ParamMode::InOut | ParamMode::BorrowMut
                    )
                    .then_some(i)
                })
                .collect();
            if self.outputs.insert(alg.name.to_string(), indices).is_some() {
                return Err(format!(
                    "{}: перегрузка алгоритмов пока не поддерживается",
                    alg.name
                ));
            }
        }

        // Evaluate initializers once, in source order, before entering main.
        self.reset_frame();
        let mut init = IrFunction::new(Self::INIT, vec![], IrType::Void);
        let mut globals = Vec::new();
        let mut statics = vec![];
        for class in &program.classes {
            for f in class.fields.iter().filter(|f| f.is_static) {
                statics.push((
                    class.name.to_string(),
                    Stmt::VarDecl {
                        type_kind: f.type_kind.clone(),
                        names: vec![objects::static_name(&class.name, "field", &f.name)],
                        init: f.default.clone(),
                        modifiers: shared::types::VarModifiers {
                            constant: !f.is_mutable,
                            ..Default::default()
                        },
                    },
                ));
            }
        }
        for (owner, stmt) in statics
            .iter()
            .map(|(owner, s)| (Some(owner.clone()), s))
            .chain(program.globals.iter().map(|s| (None, s)))
        {
            self.objects.owner = owner;
            let Stmt::VarDecl {
                names,
                type_kind,
                modifiers,
                ..
            } = stmt
            else {
                continue;
            };
            let typ = if *type_kind == TypeKind::Auto {
                IrType::Unknown
            } else {
                scalar_type(type_kind)?
            };
            self.convert_stmt(stmt, &mut init, BlockId(0))?;
            for name in names {
                if module
                    .globals
                    .insert(name.clone(), (typ.clone(), None))
                    .is_some()
                {
                    return Err(format!("Повторная глобальная переменная '{name}'"));
                }
                init.global_slots.insert(self.var_map[name], name.clone());
                let resolved = self.objects.slots.get(&self.var_map[name]).map_or_else(
                    || typ.clone(),
                    |class| IrType::Struct(format!("object:{class}")),
                );
                globals.push((name.clone(), resolved, modifiers.constant));
            }
        }
        if !globals.is_empty() {
            module.add_function(init);
        }
        for alg in program
            .algorithms
            .iter()
            .chain(program.main.iter())
            .chain(&members)
        {
            let func = self.convert_algorithm(alg, &globals)?;
            module.add_function(func);
        }
        // Auto globals need the result types of forward calls. Infer them
        // after collecting all signatures, then give every alias the same type.
        if module
            .globals
            .values()
            .any(|(ty, _)| *ty == IrType::Unknown)
        {
            let init = &module.functions[Self::INIT];
            let types = crate::typecheck::TypeChecker::new().value_types(&module, init)?;
            for (id, name) in &init.global_slots {
                let ty = &types[id];
                if matches!(
                    ty,
                    IrType::Unknown | IrType::Promise(_) | IrType::Function(..)
                ) {
                    return Err(format!("Недопустимый тип глобальной переменной '{name}'"));
                }
                module.globals.get_mut(name).unwrap().0 = ty.clone();
            }
            for func in module.functions.values_mut() {
                for instr in &mut func.blocks[0].instructions {
                    if let IrInstruction::Alloc { dest, typ } = instr
                        && let Some(name) = func.global_slots.get(dest)
                    {
                        *typ = module.globals[name].0.clone();
                    }
                }
            }
        }
        Ok(module)
    }

    fn reset_frame(&mut self) {
        self.result_slot = None;
        self.route = false;
        self.objects.slots.clear();
        self.objects.owner = None;
        self.var_map.clear();
        self.closures.clear();
        self.function_slots.clear();
        self.function_tables.clear();
        self.expansions = 0;
        self.constants.clear();
        self.var_counter = 0;
        self.block_counter = 0;
    }

    fn convert_algorithm(
        &mut self,
        alg: &Algorithm,
        globals: &[(String, IrType, bool)],
    ) -> Result<IrFunction, String> {
        self.reset_frame();
        self.objects.owner = self.objects.owners.get(alg.name.as_ref()).cloned();
        self.route = !alg.attributes.is_empty();
        let (parameter_types, return_type) = &self.signatures[alg.name.as_ref()];
        let params = alg
            .params
            .iter()
            .zip(parameter_types)
            .map(|(p, typ)| {
                if !matches!(
                    p.mode,
                    ParamMode::In | ParamMode::Out | ParamMode::InOut | ParamMode::BorrowMut
                ) || ((matches!(typ, IrType::Function(..))
                    || crate::typecheck::function_table(typ))
                    && p.mode != ParamMode::In)
                {
                    return Err(format!(
                        "Параметр {}: режим {:?} пока не поддерживается",
                        p.name, p.mode
                    ));
                }
                Ok((p.name.to_string(), typ.clone()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut func = IrFunction::new(&alg.name, params, return_type.clone());

        func.outputs = self.outputs[alg.name.as_ref()].clone();
        // Регистрируем параметры как переменные
        for (name, ty) in &func.params {
            let var_id = self.alloc_var();
            self.track_function(var_id, ty);
            if let IrType::Struct(t) = ty
                && let Some(class) = t.strip_prefix("object:")
            {
                if !self.objects.layouts.contains_key(class) {
                    return Err(format!("Неизвестный класс '{class}'"));
                }
                self.objects.slots.insert(var_id, class.to_owned());
            }
            self.var_map.insert(name.clone(), var_id);
        }

        for (name, typ, constant) in globals {
            if self.var_map.contains_key(name) {
                continue;
            }
            let dest = self.alloc_var();
            self.var_map.insert(name.clone(), dest);
            if let IrType::Struct(t) = typ
                && let Some(class) = t.strip_prefix("object:")
            {
                self.objects.slots.insert(dest, class.to_owned());
            }
            func.global_slots.insert(dest, name.clone());
            if *constant {
                self.constants.insert(dest);
            }
            func.push_to_block(
                func.entry_block,
                IrInstruction::Alloc {
                    dest,
                    typ: typ.clone(),
                },
            );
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
        if let Some((target, args)) = self.objects.parent_calls.get(&func.name).cloned() {
            let block = func.entry_block;
            self.call_member(self.var_map[objects::THIS], target, &args, &mut func, block)?;
        }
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
        if self.closure_id(name).is_some() {
            return Err(format!("Нельзя переназначить локальную лямбду '{name}'"));
        }
        let var = self.var_map.get(name).copied();
        if var.is_some_and(|id| self.constants.contains(&id)) {
            return Err(format!("Нельзя изменить константу '{name}'"));
        }
        Ok(var)
    }

    fn loop_header(
        &mut self,
        stmt: &Stmt,
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<LoopKind, String> {
        let (name, range) = match stmt {
            Stmt::LoopRepeat { count, .. } => {
                return Ok(LoopKind::Repeat(self.convert_expr(count, func, block)?));
            }
            Stmt::LoopInfinite { .. } => return Ok(LoopKind::Forever),
            Stmt::LoopWhile { condition, .. } | Stmt::LoopDoWhile { condition, .. } => {
                let start = func.blocks[block.0 as usize].instructions.len();
                let condition = self.convert_expr(condition, func, block)?;
                let test = func.blocks[block.0 as usize].instructions.split_off(start);
                return Ok(LoopKind::Condition {
                    test,
                    condition,
                    post: matches!(stmt, Stmt::LoopDoWhile { .. }),
                });
            }
            Stmt::LoopFor {
                variable,
                from,
                to,
                step,
                ..
            } => (variable, (from, to, step.as_ref(), true)),
            Stmt::LoopForEach {
                variable,
                iterable:
                    Expr::Range {
                        start: Some(start),
                        end: Some(end),
                        step,
                        inclusive,
                    },
                ..
            } => (
                variable,
                (start.as_ref(), end.as_ref(), step.as_deref(), *inclusive),
            ),
            Stmt::LoopForEach {
                variable, iterable, ..
            } => {
                let source = self.convert_expr(iterable, func, block)?;
                let counter = self.loop_counter(variable, IrType::Char, func, block)?;
                return Ok(LoopKind::Each { counter, source });
            }
            _ => unreachable!("loop header"),
        };
        let (from, to, step, inclusive) = range;
        let start = self.convert_expr(from, func, block)?;
        let end = self.convert_expr(to, func, block)?;
        let step = step
            .map(|expr| self.convert_expr(expr, func, block))
            .transpose()?;
        let counter = self.loop_counter(name, IrType::Int, func, block)?;
        Ok(LoopKind::Range {
            counter,
            start,
            end,
            step,
            inclusive,
        })
    }

    fn loop_counter(
        &mut self,
        name: &str,
        typ: IrType,
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        if let Some(id) = self.writable(name)? {
            return Ok(id);
        }
        let dest = self.alloc_var();
        self.var_map.insert(name.to_string(), dest);
        func.push_to_block(block, IrInstruction::Alloc { dest, typ });
        Ok(dest)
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
            if self.closures.contains_key(&then_value) || self.closures.contains_key(&else_value) {
                return Err(format!(
                    "Выбор лямбды '{name}' в ветвях пока не поддерживается"
                ));
            }
            let constant = self.constants.contains(&then_value);
            if constant != self.constants.contains(&else_value) {
                return Err(format!("Разная изменяемость '{name}' в ветвях условия"));
            }
            let dest = self.alloc_var();
            if constant {
                self.constants.insert(dest);
            }
            self.copy_signature(dest, then_value);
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
                let expected = self
                    .var_map
                    .get(name)
                    .and_then(|id| self.function_slots.get(id))
                    .cloned()
                    .unwrap_or(IrType::Unknown);
                let value_var = self.typed_value(expr, &expected, func, block_id)?;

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

                self.copy_signature(dest_var, value_var);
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
                        write_back: vec![],
                        dest: None,
                        func: FuncId("print".to_string()),
                        args,
                    },
                );
            }

            Stmt::Return | Stmt::ReturnValue(_) if self.catching => {
                return Err("Выход из попытки пока не поддержан".into());
            }
            Stmt::Return => {
                func.push_to_block(block_id, IrInstruction::Return { value: None });
            }

            Stmt::ReturnValue(expr) => {
                let value_var =
                    self.typed_value(expr, &func.return_type.clone(), func, block_id)?;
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

            Stmt::LoopWhile { body, .. }
            | Stmt::LoopDoWhile { body, .. }
            | Stmt::LoopInfinite { body }
            | Stmt::LoopRepeat { body, .. }
            | Stmt::LoopFor { body, .. }
            | Stmt::LoopForEach { body, .. } => {
                let before = self.var_map.clone();
                let kind = self.loop_header(stmt, func, block_id)?;
                self.loop_depth += 1;
                let nested = self.convert_arm(body, func, block_id);
                self.loop_depth -= 1;
                // A loop may not execute, so only incoming bindings are definite.
                self.var_map = before;
                func.push_to_block(
                    block_id,
                    IrInstruction::Loop {
                        kind,
                        body: nested?,
                    },
                );
            }

            Stmt::Input(vars) => {
                // Для каждой переменной генерируем вызов функции ввода
                for var_name in vars {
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

                    let input_var = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::Call {
                            write_back: vec![],
                            dest: Some(input_var),
                            func: FuncId("input".to_string()),
                            // Type witness only. Input never reads the previous value.
                            args: vec![dest_var],
                        },
                    );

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
                    if matches!(type_kind, TypeKind::Function { .. }) {
                        if init.is_none() {
                            return Err(
                                "Для переменной-функции требуется начальное значение".into()
                            );
                        }
                        self.track_function(var, &scalar_type(type_kind)?);
                    }
                    if modifiers.constant {
                        self.constants.insert(var);
                    }
                    func.push_to_block(
                        block_id,
                        IrInstruction::Alloc {
                            dest: var,
                            typ: match type_kind {
                                TypeKind::Auto if func.name == Self::INIT => IrType::Unknown,
                                TypeKind::Any if matches!(init, Some(Expr::None)) => {
                                    IrType::Unknown
                                }
                                TypeKind::Array(elem) if **elem == TypeKind::Auto => {
                                    IrType::Struct(crate::system::TABLE.into())
                                }
                                _ => scalar_type(type_kind)?,
                            },
                        },
                    );

                    // Инициализация если есть
                    if let Some(init_expr) = init {
                        let expected = self
                            .function_slots
                            .get(&var)
                            .cloned()
                            .unwrap_or(IrType::Unknown);
                        let init_var = self.typed_value(init_expr, &expected, func, block_id)?;
                        if let Some(class) = self.objects.slots.get(&init_var).cloned() {
                            self.objects.slots.insert(var, class);
                        }
                        func.push_to_block(
                            block_id,
                            IrInstruction::Store {
                                src: init_var,
                                dest: var,
                            },
                        );
                    }
                    self.var_map.insert(name.clone(), var);
                }
            }

            Stmt::YieldNow if self.task_mode => func.push_to_block(
                block_id,
                IrInstruction::Call {
                    dest: None,
                    func: FuncId("$yield".into()),
                    args: vec![],
                    write_back: vec![],
                },
            ),
            Stmt::Await(inner) => {
                self.lower_wait(inner, func, block_id, true)?;
            }
            Stmt::ExprStmt(expr) => {
                // A call used as a statement still has effects and output parameters.
                let result = self.convert_expr(expr, func, block_id)?;
                if let Some(IrInstruction::Call { dest, .. }) = func
                    .get_block_mut(block_id)
                    .and_then(|b| b.instructions.last_mut())
                    && *dest == Some(result)
                {
                    *dest = None;
                }
            }

            Stmt::TryCatch {
                try_block,
                catch_var,
                catch_type: None,
                catch_block,
                finally_block: None,
            } => {
                let before = self.var_map.clone();
                let depth = std::mem::take(&mut self.loop_depth);
                let catching = std::mem::replace(&mut self.catching, true);
                let body = self.convert_arm(try_block, func, block_id);
                self.loop_depth = depth;
                self.catching = catching;
                self.var_map = before.clone();
                let error = self.alloc_var();
                if let Some(name) = catch_var {
                    self.var_map.insert(name.clone(), error);
                }
                let handler = self.convert_arm(catch_block, func, block_id)?;
                self.var_map = before;
                func.push_to_block(
                    block_id,
                    IrInstruction::TryCatch {
                        body: body?,
                        error,
                        handler,
                    },
                );
            }
            Stmt::Throw(expr) => {
                let value = self.convert_expr(expr, func, block_id)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: None,
                        func: FuncId("$throw".into()),
                        args: vec![value],
                        write_back: vec![],
                    },
                );
            }
            Stmt::Assert(expr) => {
                let cond_var = self.convert_expr(expr, func, block_id)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        write_back: vec![],
                        dest: None,
                        func: FuncId("assert".to_string()),
                        args: vec![cond_var],
                    },
                );
            }

            Stmt::FieldAssignment {
                object,
                field,
                value,
            } => {
                if let Some(class) = self.objects.class_receiver(&self.var_map, object) {
                    let key = self.objects.static_member(class, field, false, true)?;
                    if !self.var_map.contains_key(&key) {
                        return Err(format!("Поле '{field}' ещё не инициализировано"));
                    }
                    return self.convert_stmt(
                        &Stmt::Assignment(key, value.clone()),
                        func,
                        block_id,
                    );
                }
                let (object, class) = self
                    .objects
                    .receiver(&self.var_map, object)
                    .ok_or("Для записи поля нужен объект")?;
                if self.constants.contains(&object) {
                    return Err("Нельзя изменить поле константы".into());
                }
                if let Some(property) = self
                    .objects
                    .layouts
                    .get(&class)
                    .and_then(|c| c.properties.get(field))
                {
                    if property.write.is_none() {
                        return Err(format!("Свойство '{field}' доступно только для чтения"));
                    }
                    let target = self.method_target(
                        &class,
                        &shared::oop::Accessor::Write.symbol(field),
                        false,
                    )?;
                    self.call_member(object, target, std::slice::from_ref(value), func, block_id)?;
                    return Ok(());
                }
                self.objects.check_field(&class, field)?;
                if self.objects.layouts[&class]
                    .fields
                    .iter()
                    .any(|(_, f)| f.name.as_ref() == field && !f.is_mutable)
                {
                    return Err(format!("Нельзя изменить поле-константу '{field}'"));
                }
                let value = self.convert_expr(value, func, block_id)?;
                func.push_to_block(
                    block_id,
                    IrInstruction::FieldSet {
                        object,
                        field: field.clone(),
                        value,
                    },
                );
            }
            Stmt::ArrayAssignment(name, indices, value) => {
                let array = *self
                    .var_map
                    .get(name)
                    .ok_or_else(|| format!("Неопределённая таблица: {name}"))?;
                if self.constants.contains(&array) {
                    return Err(format!("Нельзя изменить константу '{name}'"));
                }
                let value = self.convert_expr(value, func, block_id)?;
                let indices = indices
                    .iter()
                    .map(|e| self.convert_expr(e, func, block_id))
                    .collect::<Result<Vec<_>, _>>()?;
                func.push_to_block(
                    block_id,
                    IrInstruction::ArrayWrite {
                        array,
                        indices,
                        value,
                    },
                );
            }

            Stmt::ResultAssign(expr) => {
                let dest = self.result_slot.ok_or("знач вне алгоритма с результатом")?;
                let src = self.typed_value(expr, &func.return_type.clone(), func, block_id)?;
                func.push_to_block(block_id, IrInstruction::Store { dest, src });
            }

            Stmt::AutoVarDecl {
                name,
                init,
                modifiers,
            } => {
                let init_var = if let Expr::Variable(source) = init
                    && !self.var_map.contains_key(source)
                    && let Some((params, result)) = self.signatures.get(source)
                {
                    if *result == IrType::Void || params.contains(&IrType::Unknown) {
                        return Err(format!(
                            "Для функции '{source}' нужны типы параметров и результата"
                        ));
                    }
                    let signature = IrType::Function(params.clone(), Box::new(result.clone()));
                    self.typed_value(init, &signature, func, block_id)?
                } else {
                    self.local_value(init, func, block_id)?
                };
                if self.closures.contains_key(&init_var) {
                    self.var_map.insert(name.clone(), init_var);
                    return Ok(());
                }
                let var = self.alloc_var();
                self.copy_signature(var, init_var);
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
                            write_back: vec![],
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
                if self.loop_depth == 0 {
                    return Err("Команда управления циклом вне цикла".into());
                }
                func.push_to_block(
                    block_id,
                    if matches!(stmt, Stmt::Break) {
                        IrInstruction::Break
                    } else {
                        IrInstruction::Continue
                    },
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
    // Reserved IR calls retain the optimizer's normal call effects.
    fn lower_wait(
        &mut self,
        inner: &Expr,
        func: &mut IrFunction,
        block: BlockId,
        discard: bool,
    ) -> Result<VarId, String> {
        let input = self.convert_expr(inner, func, block)?;
        if !self.task_mode {
            return Ok(input);
        }
        let dest = self.alloc_var();
        func.push_to_block(
            block,
            IrInstruction::Call {
                dest: (!discard).then_some(dest),
                func: FuncId("$await".into()),
                args: vec![input],
                write_back: vec![],
            },
        );
        Ok(dest)
    }

    fn lower_spawn(
        &mut self,
        operation: &str,
        name: &str,
        args: &[Expr],
        func: &mut IrFunction,
        block_id: BlockId,
    ) -> Result<VarId, String> {
        if self.outputs.get(name).is_some_and(|out| !out.is_empty()) {
            return Err("Задача не принимает выходные параметры".into());
        }
        let args = args
            .iter()
            .map(|arg| self.convert_expr(arg, func, block_id))
            .collect::<Result<Vec<_>, _>>()?;
        let dest = self.alloc_var();
        func.push_to_block(
            block_id,
            IrInstruction::Call {
                dest: Some(dest),
                func: FuncId(format!("${operation}:{name}")),
                args,
                write_back: vec![],
            },
        );
        Ok(dest)
    }

    // A later call may mutate the receiver through an output parameter.
    // Reuse the slot only if all remaining operands are side-effect free.
    fn builtin_operand(
        &mut self,
        expr: &Expr,
        remaining: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        if let Expr::Variable(name) = expr
            && remaining
                .iter()
                .all(|e| matches!(e, Expr::Variable(_) | Expr::Literal(_)))
            && let Some(&slot) = self.var_map.get(name)
            && !func.global_slots.contains_key(&slot)
            && !self.closures.contains_key(&slot)
        {
            return Ok(slot);
        }
        self.convert_expr(expr, func, block)
    }

    // A closure handle is local to lowering. Only its captured values enter IR.
    fn closure_id(&self, name: &str) -> Option<VarId> {
        self.var_map
            .get(name)
            .copied()
            .filter(|id| self.closures.contains_key(id))
    }

    fn track_function(&mut self, dest: VarId, typ: &IrType) {
        if let IrType::Array(elem) = typ
            && crate::typecheck::function_table(typ)
        {
            self.function_tables.insert(dest, (**elem).clone());
        }
        if matches!(typ, IrType::Function(..)) {
            self.function_slots.insert(dest, typ.clone());
        }
    }

    fn copy_signature(&mut self, dest: VarId, src: VarId) {
        if let Some(name) = self.objects.slots.get(&src).cloned() {
            self.objects.slots.insert(dest, name);
        }
        if let Some(ty) = self.function_tables.get(&src).cloned() {
            self.function_tables.insert(dest, ty);
        }
        if let Some(ty) = self.function_slots.get(&src).cloned() {
            self.function_slots.insert(dest, ty);
        }
    }

    // Local lambdas are templates. At an algorithm boundary the expected
    // signature fixes their types and we emit a real callable value.
    fn typed_value(
        &mut self,
        expr: &Expr,
        expected: &IrType,
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        if let (Expr::ArrayLiteral(items), IrType::Array(elem)) = (expr, expected)
            && crate::typecheck::function_table(expected)
        {
            let elements = items
                .iter()
                .map(|item| self.typed_value(item, elem, func, block))
                .collect::<Result<Vec<_>, _>>()?;
            let dest = self.alloc_var();
            self.track_function(dest, expected);
            func.push_to_block(
                block,
                IrInstruction::ArrayLiteral {
                    dest,
                    elements,
                    element_type: Some((**elem).clone()),
                },
            );
            return Ok(dest);
        }
        let IrType::Function(inputs, output) = expected else {
            return self.convert_expr(expr, func, block);
        };
        let closure = match expr {
            Expr::Lambda {
                params,
                param_types,
                return_type,
                body,
            } => {
                if let Some(types) = param_types {
                    let annotated = types
                        .iter()
                        .map(scalar_type)
                        .collect::<Result<Vec<_>, _>>()?;
                    if annotated != *inputs {
                        return Err("Несовместимые типы параметров лямбды".into());
                    }
                }
                if let Some(ty) = return_type
                    && scalar_type(ty)? != **output
                {
                    return Err("Несовместимый тип результата лямбды".into());
                }
                let bound = HashSet::from_iter(params.iter().cloned());
                if bound.len() != params.len() {
                    return Err("Повтор параметра лямбды".into());
                }
                let captures = body
                    .free_vars(&bound)
                    .into_iter()
                    .filter_map(|name| self.var_map.get(&name).map(|&id| (name, id)))
                    .collect();
                LocalClosure {
                    params: params.clone(),
                    body: body.clone(),
                    captures,
                }
            }
            Expr::Variable(name)
                if !self.var_map.contains_key(name) && self.outputs.contains_key(name) =>
            {
                if !self.outputs[name].is_empty() || self.async_names.contains(name) {
                    return Err(format!("Алгоритм '{name}' нельзя передать как функцию"));
                }
                let params: Vec<_> = (0..inputs.len()).map(|i| format!("@argument{i}")).collect();
                let args = params.iter().cloned().map(Expr::Variable).collect();
                LocalClosure {
                    params,
                    captures: HashMap::new(),
                    body: Box::new(Expr::Call(name.clone(), args)),
                }
            }
            _ => {
                let id = self.local_value(expr, func, block)?;
                let Some(template) = self.closures.get(&id) else {
                    return Ok(id);
                };
                template.clone()
            }
        };
        if closure.params.len() != inputs.len() {
            return Err(format!(
                "Лямбда: ожидается параметров {}, получено {}",
                inputs.len(),
                closure.params.len()
            ));
        }
        let mut frame = HashMap::new();
        let mut captures = Vec::new();
        let mut remap = HashMap::new();
        let mut captured: Vec<_> = closure.captures.into_iter().collect();
        captured.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, src) in captured {
            let inner = self.capture_slot(src, &mut remap, &mut captures);
            frame.insert(name, inner);
        }
        let mut params = Vec::new();
        for (name, ty) in closure.params.into_iter().zip(inputs) {
            let slot = self.alloc_var();
            self.track_function(slot, ty);
            params.push((slot, ty.clone()));
            frame.insert(name, slot);
        }
        let caller = std::mem::replace(&mut self.var_map, frame);
        let start = func.blocks[block.0 as usize].instructions.len();
        self.call_depth += 1;
        let value = self.typed_value(&closure.body, output, func, block);
        self.call_depth -= 1;
        self.var_map = caller;
        let result = value?;
        let body = func.blocks[block.0 as usize].instructions.split_off(start);
        let dest = self.alloc_var();
        self.track_function(dest, expected);
        func.push_to_block(
            block,
            IrInstruction::Closure {
                dest,
                params,
                captures,
                body,
                result,
                return_type: *output.clone(),
            },
        );
        Ok(dest)
    }

    // Rebind captures of nested templates too. Only concrete values are stored
    // at runtime, with one snapshot per source slot even for a shared dependency.
    fn capture_slot(
        &mut self,
        src: VarId,
        remap: &mut HashMap<VarId, VarId>,
        captures: &mut Vec<(VarId, VarId)>,
    ) -> VarId {
        if let Some(&id) = remap.get(&src) {
            return id;
        }
        let id = self.alloc_var();
        remap.insert(src, id);
        if let Some(mut template) = self.closures.get(&src).cloned() {
            let mut names: Vec<_> = template.captures.keys().cloned().collect();
            names.sort_unstable();
            for name in names {
                let slot = self.capture_slot(template.captures[&name], remap, captures);
                template.captures.insert(name, slot);
            }
            self.closures.insert(id, template);
        } else {
            self.copy_signature(id, src);
            captures.push((id, src));
        }
        id
    }

    fn local_value(
        &mut self,
        expr: &Expr,
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        match expr {
            Expr::Variable(name) if self.closure_id(name).is_some() => Ok(self.var_map[name]),
            Expr::Compose(left, right) => {
                // Resolve both operands now. The generated names are outside the
                // source identifier alphabet, so named algorithms cannot collide.
                let mut captures = HashMap::new();
                let mut bind = |operand: &Expr, slot: &str| -> Result<String, String> {
                    if let Expr::Variable(name) = operand
                        && !self.var_map.contains_key(name)
                    {
                        return Ok(name.clone());
                    }
                    let id = self.local_value(operand, func, block)?;
                    if !self.closures.contains_key(&id) && !self.function_slots.contains_key(&id) {
                        return Err("Оператор >> ожидает две функции".into());
                    }
                    captures.insert(slot.to_owned(), id);
                    Ok(slot.to_owned())
                };
                let first = bind(left, "@left")?;
                let second = bind(right, "@right")?;
                let param = "@arg".to_owned();
                let inner = Expr::Call(first, vec![Expr::Variable(param.clone())]);
                let id = self.alloc_var();
                self.closures.insert(
                    id,
                    LocalClosure {
                        params: vec![param],
                        body: Box::new(Expr::Call(second, vec![inner])),
                        captures,
                    },
                );
                Ok(id)
            }
            Expr::Lambda {
                params,
                body,
                param_types: None,
                return_type: None,
            } => {
                let bound = HashSet::from_iter(params.iter().cloned());
                if bound.len() != params.len() {
                    return Err("Повтор параметра лямбды".into());
                }
                let mut free: Vec<_> = body.free_vars(&bound).into_iter().collect();
                free.sort_unstable();
                let mut captures = HashMap::new();
                for name in free {
                    if let Some(&src) = self.var_map.get(&name) {
                        let snapshot = if self.closures.contains_key(&src) {
                            src
                        } else {
                            let dest = self.alloc_var();
                            self.copy_signature(dest, src);
                            func.push_to_block(block, IrInstruction::Load { dest, src });
                            dest
                        };
                        captures.insert(name, snapshot);
                    }
                }
                let id = self.alloc_var();
                self.closures.insert(
                    id,
                    LocalClosure {
                        params: params.clone(),
                        body: body.clone(),
                        captures,
                    },
                );
                Ok(id)
            }
            Expr::Call(name, args) if self.closure_id(name).is_some() => {
                let id = self.var_map[name];
                let closure = self.closures[&id].clone();
                if closure.params.len() != args.len() {
                    return Err(format!(
                        "{name}: ожидается аргументов {}",
                        closure.params.len()
                    ));
                }
                if self.call_depth >= 32 || self.expansions >= 4096 {
                    return Err("Превышен предел развёртывания локальных лямбд".into());
                }
                self.expansions += 1;
                let mut frame = closure.captures;
                for (param, arg) in closure.params.into_iter().zip(args) {
                    frame.insert(param, self.local_value(arg, func, block)?);
                }
                let caller = std::mem::replace(&mut self.var_map, frame);
                self.call_depth += 1;
                let result = self.local_value(&closure.body, func, block);
                self.call_depth -= 1;
                self.var_map = caller;
                result
            }
            _ => self.convert_expr(expr, func, block),
        }
    }

    fn convert_expr(
        &mut self,
        expr: &Expr,
        func: &mut IrFunction,
        block_id: BlockId,
    ) -> Result<VarId, String> {
        match expr {
            Expr::Variable(name) | Expr::Call(name, _) if self.closure_id(name).is_some() => {
                let id = self.local_value(expr, func, block_id)?;
                if self.closures.contains_key(&id) {
                    return Err(format!("Ожидается результат вызова лямбды '{name}'"));
                }
                Ok(id)
            }
            Expr::Call(name, args)
                if self
                    .var_map
                    .get(name)
                    .is_some_and(|id| self.function_slots.contains_key(id)) =>
            {
                let callee = self.var_map[name];
                let IrType::Function(inputs, output) = self.function_slots[&callee].clone() else {
                    unreachable!()
                };
                if inputs.len() != args.len() {
                    return Err(format!("{name}: ожидается аргументов {}", inputs.len()));
                }
                let args = args
                    .iter()
                    .zip(&inputs)
                    .map(|(arg, ty)| self.typed_value(arg, ty, func, block_id))
                    .collect::<Result<Vec<_>, _>>()?;
                let dest = self.alloc_var();
                self.track_function(dest, &output);
                func.push_to_block(block_id, IrInstruction::Invoke { dest, callee, args });
                Ok(dest)
            }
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
                    self.copy_signature(dest, var);
                    func.push_to_block(block_id, IrInstruction::Load { dest, src: var });
                    Ok(dest)
                } else {
                    Err(format!("Неопределённая переменная: {}", name))
                }
            }

            Expr::BinaryOp(left, op, right) => {
                let left_var = self.convert_expr(left, func, block_id)?;
                if let Some(class) = self.objects.slots.get(&left_var)
                    && let Some(layout) = self.objects.layouts.get(class)
                    && let Some(overload) = shared::oop::Operator::lookup(&layout.operators, op)
                {
                    let target = self.method_target(class, overload.method, false)?;
                    // Method writeback belongs to a private slot, never to the left operand.
                    let typ = self.signatures[&target].0[0].clone();
                    let receiver = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::Alloc {
                            dest: receiver,
                            typ,
                        },
                    );
                    func.push_to_block(
                        block_id,
                        IrInstruction::Store {
                            dest: receiver,
                            src: left_var,
                        },
                    );
                    let result = self.call_member(
                        receiver,
                        target,
                        std::slice::from_ref(right.as_ref()),
                        func,
                        block_id,
                    )?;
                    if !overload.comparison() {
                        return Ok(result);
                    }
                    let zero = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::LoadConst {
                            dest: zero,
                            value: IrValue::Int(0),
                        },
                    );
                    let dest = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::BinaryOp {
                            dest,
                            op: self.convert_binary_op_token(op)?,
                            left: result,
                            right: zero,
                        },
                    );
                    return Ok(dest);
                }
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

            Expr::Call(name, args)
                if (self.task_mode && shared::runtime::mailbox::intrinsic(name).is_some())
                    || (self.route
                        && shared::libraries::net::web::context::operation(name).is_some()) =>
            {
                let op = shared::runtime::mailbox::intrinsic(name)
                    .or_else(|| shared::libraries::net::web::context::operation(name))
                    .unwrap();
                let args = args
                    .iter()
                    .map(|expr| self.convert_expr(expr, func, block_id))
                    .collect::<Result<Vec<_>, _>>()?;
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: Some(dest),
                        func: FuncId(op.into()),
                        args,
                        write_back: vec![],
                    },
                );
                Ok(dest)
            }
            Expr::Await(inner) => self.lower_wait(inner, func, block_id, false),
            Expr::Spawn(inner) if !self.task_mode => self.convert_expr(inner, func, block_id),
            Expr::Spawn(inner) => {
                let Expr::Call(name, args) = inner.as_ref() else {
                    return Err("запустить требует вызов алгоритма".into());
                };
                self.lower_spawn("spawn", name, args, func, block_id)
            }
            Expr::Call(name, args)
                if self.task_mode && shared::runtime::parallel::is_intrinsic(name) =>
            {
                let [Expr::Call(target, params)] = args.as_slice() else {
                    return Err(shared::runtime::parallel::ISOLATION_ERROR.into());
                };
                if !self.isolated.contains(target.as_str()) {
                    return Err(shared::runtime::parallel::ISOLATION_ERROR.into());
                }
                self.lower_spawn("cpu", target, params, func, block_id)
            }
            Expr::Call(name, args) if self.async_names.contains(name.as_str()) => {
                self.lower_spawn("spawn", name, args, func, block_id)
            }
            Expr::Call(name, args) => {
                if self.objects.owners.contains_key(name) {
                    return Err(format!("Неизвестный алгоритм '{name}'"));
                }
                let name = name.strip_prefix("@method:").unwrap_or(name);
                let target = self.imports.get(name).cloned().unwrap_or_else(|| {
                    if name == "@stderr" {
                        "@core::stderr".into()
                    } else {
                        name.to_string()
                    }
                });
                if let Some(op) = target.strip_prefix("@hof::") {
                    return self.lower_transform(op, args, func, block_id);
                }
                let mut arg_vars = Vec::with_capacity(args.len());
                for (i, arg) in args.iter().enumerate() {
                    let id = if target.starts_with("@core::") {
                        self.builtin_operand(arg, &args[i + 1..], func, block_id)?
                    } else {
                        let ty = self
                            .signatures
                            .get(&target)
                            .and_then(|(params, _)| params.get(i))
                            .cloned()
                            .unwrap_or(IrType::Unknown);
                        self.typed_value(arg, &ty, func, block_id)?
                    };
                    arg_vars.push(id);
                }
                let mut write_back = Vec::new();
                for &index in self.outputs.get(&target).into_iter().flatten() {
                    let Some(Expr::Variable(var)) = args.get(index) else {
                        return Err(format!(
                            "{name}: аргумент {} должен быть переменной",
                            index + 1
                        ));
                    };
                    // A lowered frame contains snapshots and temporaries, not writable slots.
                    if self.call_depth != 0 {
                        return Err(format!(
                            "{name}: выходной параметр в локальной лямбде пока не поддерживается"
                        ));
                    }
                    let slot = self.var_map[var.as_str()];
                    if self.constants.contains(&slot) {
                        return Err(format!("{name}: нельзя изменить константу {var}"));
                    }
                    write_back.push(slot);
                }
                let dest = self.alloc_var();
                self.track_object_result(&target, dest);
                if let Some((_, ty)) = self.signatures.get(&target)
                    && (matches!(ty, IrType::Function(..)) || crate::typecheck::function_table(ty))
                {
                    let result_type = ty.clone();
                    self.track_function(dest, &result_type);
                }
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        write_back,
                        dest: Some(dest),
                        func: FuncId(target),
                        args: arg_vars,
                    },
                );

                Ok(dest)
            }

            Expr::ArrayLiteral(items) => {
                let elements = items
                    .iter()
                    .map(|e| self.convert_expr(e, func, block_id))
                    .collect::<Result<Vec<_>, _>>()?;
                let dest = self.alloc_var();
                if let Some(id) = elements.first() {
                    if let Some(signature) = self.function_slots.get(id) {
                        self.function_tables.insert(dest, signature.clone());
                    } else if let Some(elem) = self.function_tables.get(id) {
                        self.function_tables
                            .insert(dest, IrType::Array(Box::new(elem.clone())));
                    }
                }
                func.push_to_block(
                    block_id,
                    IrInstruction::ArrayLiteral {
                        dest,
                        elements,
                        element_type: None,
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

            Expr::NewInstance { class_name, args } => {
                self.new_object(class_name, args, func, block_id)
            }
            Expr::SelfRef => {
                self.convert_expr(&Expr::Variable(objects::THIS.to_owned()), func, block_id)
            }
            Expr::TypeCheck {
                expr,
                check_type: TypeKind::Object(target),
            } => {
                let var = self.convert_expr(expr, func, block_id)?;
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        dest: Some(dest),
                        func: FuncId(format!("$is:{target}")),
                        args: vec![var],
                        write_back: vec![],
                    },
                );
                Ok(dest)
            }
            Expr::SuperRef => Err(
                "'предок' можно использовать только как вызов метода предка: 'предок.метод(...)'"
                    .into(),
            ),
            Expr::FieldAccess(object, field)
                if self.objects.class_receiver(&self.var_map, object).is_some() =>
            {
                let class = self.objects.class_receiver(&self.var_map, object).unwrap();
                let key = self.objects.static_member(class, field, false, false)?;
                self.convert_expr(&Expr::Variable(key), func, block_id)
            }
            Expr::MethodCall {
                object,
                method,
                args,
            } if self.objects.class_receiver(&self.var_map, object).is_some() => {
                let class = self.objects.class_receiver(&self.var_map, object).unwrap();
                let target = self.objects.static_member(class, method, true, false)?;
                self.convert_expr(
                    &Expr::Call(format!("@method:{target}"), args.clone()),
                    func,
                    block_id,
                )
            }
            Expr::FieldAccess(object, field) | Expr::SafeField { object, field }
                if matches!(expr, Expr::FieldAccess(..))
                    || self.objects.receiver(&self.var_map, object).is_some() =>
            {
                // FieldGet borrows an object slot. Keep a snapshot for
                // expressions with effects and preserve the bare-super error.
                let object = match self.objects.receiver(&self.var_map, object) {
                    Some((slot, _)) if !matches!(object.as_ref(), Expr::SuperRef) => slot,
                    _ => self.convert_expr(object, func, block_id)?,
                };
                if let Some(class) = self.objects.slots.get(&object) {
                    self.objects.check_field(class, field)?;
                }
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::FieldGet {
                        dest,
                        object,
                        field: field.clone(),
                    },
                );
                Ok(dest)
            }
            Expr::MethodCall {
                object,
                method,
                args,
            }
            | Expr::SafeMethod {
                object,
                method,
                args,
            } if self.objects.receiver(&self.var_map, object).is_some() => {
                let (slot, class) = self.objects.receiver(&self.var_map, object).unwrap();
                if method == "деструктор" && self.constants.contains(&slot) {
                    return Err("Нельзя вызвать деструктор константы".into());
                }
                let target =
                    self.method_target(&class, method, matches!(object.as_ref(), Expr::SuperRef))?;
                self.call_member(slot, target, args, func, block_id)
            }
            Expr::MethodCall {
                object,
                method,
                args,
            } => {
                if let Expr::Variable(prefix) = object.as_ref()
                    && !self.var_map.contains_key(prefix)
                    && let Some(target) = self.imports.get(&format!("{prefix}::{method}")).cloned()
                {
                    return self.convert_expr(&Expr::Call(target, args.clone()), func, block_id);
                }
                if let Expr::Variable(prefix) = object.as_ref()
                    && !self.var_map.contains_key(prefix)
                    && let Some(id) = self.imports.get(&format!("@namespace:{prefix}"))
                    && let Some(target) = self.imports.get(&format!("@{id}.{method}")).cloned()
                {
                    let args = args
                        .iter()
                        .map(|arg| self.convert_expr(arg, func, block_id))
                        .collect::<Result<Vec<_>, _>>()?;
                    let dest = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::Call {
                            write_back: Vec::new(),
                            dest: Some(dest),
                            func: FuncId(target),
                            args,
                        },
                    );
                    return Ok(dest);
                }
                if method == "__index__" {
                    let object_var = self.convert_expr(object, func, block_id)?;
                    return self.lower_keys(object_var, args, func, block_id);
                }
                let mut arg_vars = vec![self.builtin_operand(object, args, func, block_id)?];
                for (i, arg) in args.iter().enumerate() {
                    let arg_var = self.builtin_operand(arg, &args[i + 1..], func, block_id)?;
                    arg_vars.push(arg_var);
                }

                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Call {
                        write_back: vec![],
                        dest: Some(dest),
                        func: FuncId(if let Some(builtin) = method_symbol(method) {
                            builtin.into()
                        } else if self.objects.layouts.values().any(|l| {
                            l.methods
                                .iter()
                                .any(|(_, m)| m.algorithm.name.as_ref() == method)
                        }) {
                            format!("$virtual:{method}")
                        } else {
                            return Err(format!("Неизвестный метод: {method}"));
                        }),
                        args: arg_vars,
                    },
                );

                Ok(dest)
            }

            Expr::Cast { expr, target_type } => {
                let typ = scalar_type(target_type)?;
                if typ == IrType::String {
                    let src = self.convert_expr(expr, func, block_id)?;
                    let dest = self.alloc_var();
                    func.push_to_block(
                        block_id,
                        IrInstruction::Call {
                            dest: Some(dest),
                            func: FuncId("@core::to_string".into()),
                            args: vec![src],
                            write_back: vec![],
                        },
                    );
                    return Ok(dest);
                }
                if !typ.is_numeric() {
                    return Err("В нативной сборке поддержано только числовое приведение".into());
                }
                let src = self.convert_expr(expr, func, block_id)?;
                let dest = self.alloc_var();
                func.push_to_block(block_id, IrInstruction::Alloc { dest, typ });
                func.push_to_block(block_id, IrInstruction::Store { dest, src });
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

            Expr::Coalesce(object, _)
            | Expr::SafeMethod { object, .. }
            | Expr::SafeField { object, .. } => {
                let left = self.convert_expr(object, func, block_id)?;
                let start = func.blocks[block_id.0 as usize].instructions.len();
                let guard = match expr {
                    Expr::Coalesce(_, fallback) => {
                        Guard::Fallback(self.convert_expr(fallback, func, block_id)?)
                    }
                    Expr::SafeField { field, .. } => Guard::Field(field.clone()),
                    Expr::SafeMethod { method, args, .. } => Guard::Method {
                        name: method.clone(),
                        args: args
                            .iter()
                            .map(|arg| self.convert_expr(arg, func, block_id))
                            .collect::<Result<_, _>>()?,
                    },
                    _ => unreachable!(),
                };
                let body = func.blocks[block_id.0 as usize]
                    .instructions
                    .split_off(start);
                let dest = self.alloc_var();
                func.push_to_block(
                    block_id,
                    IrInstruction::Guarded {
                        dest,
                        left,
                        body,
                        guard,
                    },
                );
                Ok(dest)
            }

            // Non-escaping lambdas are handled by local_value and lower_transform.
            Expr::Lambda { .. } => Err("В этом контексте лямбда не поддерживается".to_string()),

            _ => Err(format!("Неподдерживаемое выражение: {:?}", expr)),
        }
    }

    fn lower_transform(
        &mut self,
        op: &str,
        args: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        use shared::codegen::ir::{TableCall, TableOp::*};
        let op = match op {
            "map" => Map,
            "filter" => Filter,
            "fold" => Fold,
            "any" => Any,
            "all" => All,
            "count" => Count,
            "find" => Find,
            "sort" => Sort,
            _ => unreachable!(),
        };
        let arity = if op == Fold { 3 } else { 2 };
        if args.len() != arity {
            return Err(format!("{op:?}: ожидается аргументов {arity}"));
        }
        let source = self.convert_expr(&args[0], func, block)?;
        let seed = if op == Fold {
            Some(self.convert_expr(&args[1], func, block)?)
        } else {
            None
        };
        let dest = self.alloc_var();
        let item = self.alloc_var();
        let outer = self.var_map.clone();
        let (params, expr) = match &args[arity - 1] {
            Expr::Lambda {
                params,
                body,
                param_types: None,
                return_type: None,
            } => (params.clone(), *body.clone()),
            callback @ (Expr::Variable(_)
            | Expr::Call(..)
            | Expr::Compose(..)
            | Expr::ArrayAccess(..)
            | Expr::MethodCall { .. }) => {
                let name = if let Expr::Variable(name) = callback {
                    name.clone()
                } else {
                    let id = self.local_value(callback, func, block)?;
                    if !self.function_slots.contains_key(&id) && !self.closures.contains_key(&id) {
                        return Err("Ожидается функция обработки элемента таблицы".into());
                    }
                    self.var_map.insert("@callback".into(), id);
                    "@callback".into()
                };
                let params = if seed.is_some() {
                    vec!["@acc".into(), "@item".into()]
                } else {
                    vec!["@item".into()]
                };
                let call = Expr::Call(name, params.iter().cloned().map(Expr::Variable).collect());
                (params, call)
            }
            _ => return Err("Ожидается имя алгоритма или лямбда без аннотаций типов".into()),
        };
        if params.len() != arity - 1 || (params.len() == 2 && params[0] == params[1]) {
            return Err(format!("{op:?}: неверные параметры функции"));
        }
        self.var_map.insert(params[arity - 2].clone(), item);
        if seed.is_some() {
            self.var_map.insert(params[0].clone(), dest);
        }
        let start = func.blocks[block.0 as usize].instructions.len();
        let result = self.convert_expr(&expr, func, block)?;
        self.var_map = outer;
        let body = func.blocks[block.0 as usize].instructions.split_off(start);
        func.push_to_block(
            block,
            IrInstruction::Transform(Box::new(TableCall {
                op,
                dest,
                source,
                item,
                seed,
                body,
                result,
            })),
        );
        Ok(dest)
    }

    fn lower_keys(
        &mut self,
        object: VarId,
        keys: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        let [key] = keys else {
            return Err("Укажите один индекс в каждой паре скобок".into());
        };
        let dest = self.alloc_var();
        let op = if let Expr::Literal(Value::String(field)) = key {
            IrInstruction::FieldGet {
                dest,
                object,
                field: field.clone(),
            }
        } else {
            let index = self.convert_expr(key, func, block)?;
            if let Some(elem) = self.function_tables.get(&object).cloned() {
                self.track_function(dest, &elem);
            }
            IrInstruction::ArrayGet {
                dest,
                array: object,
                index,
            }
        };
        func.push_to_block(block, op);
        Ok(dest)
    }

    /// Конвертирует значение в IR значение.
    fn convert_value(&self, val: &Value) -> Result<IrValue, String> {
        match val {
            Value::Number(n) => {
                match n {
                    shared::types::Number::I128(i) => return Ok(IrValue::Signed(*i)),
                    shared::types::Number::U128(i) => return Ok(IrValue::Unsigned(*i)),
                    _ => {}
                }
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
            Token::IntDiv => Ok(BinaryOp::IntDiv),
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
