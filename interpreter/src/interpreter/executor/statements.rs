//! Miscellaneous statement execution helpers.

use super::super::environment::Environment;
use super::super::error::{ControlFlow, RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::evaluator::ExprEvaluator;
use super::super::ops::TypeOps;
use super::Executor;
use shared::types::{Algorithm, EnumVariant, Expr, Stmt, TypeKind, Value, VarModifiers};
use std::sync::Arc;

impl Executor {
    // =============================================================================
    //                    SIMPLE ASSIGNMENT
    // =============================================================================

    /// Присваивание `имя := выражение`.
    ///
    /// [KITE 2 § 3.1] Значение переменной сохраняет объявленную ширину:
    /// при `цел_8 x` запись `x := 200` — ошибка, а не молчаливое расширение.
    ///
    /// Объявленный тип берётся из **представления хранимого значения**, а не из
    /// таблицы объявлений: окружение (KITE 4) хранит имя и значение, объявленный
    /// тип оно не помнит. Помнит его само значение: `цел_8 x := 100` кладёт в
    /// переменную `Number::I8(100)`, и ширина `I8` — это и есть объявленная
    /// ширина, дошедшая до присваивания.
    pub(crate) fn execute_assignment(
        name: &str,
        value_expr: &Expr,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let value = if let Expr::Variable(source) = value_expr
            && !env.has_variable(source)
            && matches!(env.get_variable(name), Ok(Value::Lambda(_)))
        {
            ExprEvaluator::eval_function_value(value_expr, env, true)?
        } else {
            ExprEvaluator::evaluate(value_expr, env)?
        };

        if let Some(slot) = env
            .current_frame_mut()
            .and_then(|f| f.plain_local_mut(name))
        {
            *slot = Self::fit_assignment(value, Some(slot))?;
        } else {
            let value = Self::fit_assignment(value, env.get_variable(name).ok())?;
            env.set_variable(name, value)?;
        }
        Ok(ControlFlow::None)
    }

    fn fit_assignment(value: Value, current: Option<&Value>) -> RuntimeResult<Value> {
        if let Some(Value::Lambda(lambda)) = current
            && let Some(result) = &lambda.return_type
            && let Some(params) = lambda
                .param_types
                .iter()
                .cloned()
                .collect::<Option<Vec<_>>>()
        {
            let signature = TypeKind::Function {
                params,
                result: Some(Box::new(result.clone())),
            };
            return ExprEvaluator::bind_function(value, Some(&signature));
        }
        if let Some(current @ Value::Number(_)) = current {
            let ty = current.type_kind();
            if TypeOps::has_declared_width(&ty) {
                return TypeOps::fit_to_declared(value, &ty);
            }
        }
        Ok(value)
    }

    // =============================================================================
    //                    ARRAY ELEMENT ASSIGNMENT
    // =============================================================================

    pub(crate) fn execute_array_assignment(
        name: &str,
        indices: &[Expr],
        value_expr: &Expr,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let value = ExprEvaluator::evaluate(value_expr, env)?;

        // Validate before taking a mutable borrow. Complex indices still use
        // a snapshot because evaluating them may change the container.
        if !indices.is_empty()
            && indices.iter().all(ExprEvaluator::is_read_only)
            && let mut item @ Value::Array(_) = env.get_variable(name)?
        {
            let mut path = Vec::with_capacity(indices.len());
            for index in indices {
                let Value::Array(row) = item else {
                    return Err(RuntimeError::type_mismatch("таблица", "другой тип"));
                };
                let i = ExprEvaluator::simple_index(index, env)?.expect("checked read-only index");
                let n = usize::try_from(i)
                    .ok()
                    .filter(|&n| n < row.len())
                    .ok_or_else(|| RuntimeError::index_out_of_bounds(i, row.len()))?;
                path.push(n);
                item = &row[n];
            }
            let mut slot = match env
                .current_frame_mut()
                .and_then(|f| f.plain_local_mut(name))
            {
                Some(local) => local,
                None => env.variable_mut(name)?,
            };
            for n in path {
                let Value::Array(row) = slot else {
                    unreachable!("validated table path")
                };
                slot = &mut row[n];
            }
            Self::store_element(slot, value)?;
            return Ok(ControlFlow::None);
        }

        // Fetch the array.
        let array = env.get_variable(name)?.clone();

        match array {
            mut root @ Value::Array(_) => {
                if indices.is_empty() {
                    return Err(RuntimeError::type_mismatch("индекс", "пустой список"));
                }
                let mut slot = &mut root;
                for index in indices {
                    let Value::Array(elements) = slot else {
                        return Err(RuntimeError::type_mismatch("таблица", "другой тип"));
                    };
                    let i = ExprEvaluator::evaluate(index, env)?
                        .as_int()
                        .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
                    let len = elements.len();
                    slot = usize::try_from(i)
                        .ok()
                        .and_then(|n| elements.get_mut(n))
                        .ok_or_else(|| RuntimeError::index_out_of_bounds(i, len))?;
                }
                Self::store_element(slot, value)?;
                env.set_variable(name, root)?;
            }
            Value::Map(mut map) => {
                if indices.len() != 1 {
                    return Err(RuntimeError::new(
                        "Словарь поддерживает только один ключ",
                        RuntimeErrorKind::Other,
                    ));
                }

                let key = ExprEvaluator::evaluate(&indices[0], env)?;
                map.insert(key, value);
                env.set_variable(name, Value::Map(map))?;
            }
            _ => {
                return Err(RuntimeError::type_mismatch(
                    "массив или словарь",
                    "другой тип",
                ));
            }
        }

        Ok(ControlFlow::None)
    }

    fn store_element(slot: &mut Value, value: Value) -> RuntimeResult<()> {
        // [KITE 2 § 3.1] Элемент таблицы размерного типа хранит свою
        // ширину так же, как переменная: `таб цел_8 t` не даёт положить
        // в `t[0]` число 300. Ширина берётся у элемента, который там
        // сейчас лежит, — по той же причине, что и в присваивании.
        *slot = Self::fit_assignment(value, Some(slot))?;
        Ok(())
    }

    // =============================================================================
    //                     VARIABLE DECLARATIONS
    // =============================================================================

    pub(crate) fn execute_var_decl(
        type_spec: &TypeKind,
        names: &[String],
        init: Option<&Expr>,
        modifiers: &VarModifiers,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        // [KITE 2 § 3.1] Начальное значение укладывается в объявленный тип:
        // `цел_8 x := 200` — ошибка исполнения с диапазоном в сообщении, а не
        // переменная, тихо ставшая 64-битной. Без объявленной ширины (`цел`,
        // `вещ`, `лит`, …) укладка ничего не делает.
        //
        // Значение по умолчанию укладывать не нужно: `default_value` уже отдаёт
        // ноль нужной ширины (`цел_8 x` → `I8(0)`, `вещ_32 x` → `F32(0.0)`).
        let initial_value = if matches!(type_spec, TypeKind::Function { .. }) {
            let expr = init.ok_or_else(|| {
                RuntimeError::new(
                    "Для переменной-функции требуется начальное значение",
                    RuntimeErrorKind::TypeMismatch,
                )
            })?;
            let value = ExprEvaluator::eval_function_value(expr, env, false)?;
            ExprEvaluator::bind_function(value, Some(type_spec))?
        } else if let Some(expr) = init {
            let value = ExprEvaluator::evaluate(expr, env)?;
            TypeOps::fit_to_declared(value, type_spec)?
        } else {
            ExprEvaluator::default_value_for_type(type_spec)
        };

        // `конст` доходит до сюда признаком в модификаторах, и раньше он здесь
        // и терялся: объявление всегда заводило обычную переменную, поэтому
        // константу можно было молча переприсвоить. Отказ на присваивание в
        // `Environment::set_variable` был написан, но проверять ему было нечего.
        let input = shared::iostream::scalar::scalar_reader(type_spec);
        let define = |env: &mut Environment, name: String, value: Value| {
            if modifiers.constant {
                env.define_local_const(name, value);
            } else if let Some(read) = input {
                env.define_scalar(name, value, read);
            } else {
                env.define_local(name, value);
            }
        };

        // If init is present and only one variable, use it.
        if init.is_some() && names.len() == 1 {
            define(env, names[0].clone(), initial_value);
        } else {
            // For multiple variables, use the default value for the type.
            let default = ExprEvaluator::default_value_for_type(type_spec);
            for name in names {
                define(env, name.clone(), default.clone());
            }
        }

        Ok(ControlFlow::None)
    }

    // =============================================================================
    //                         ENUMERATIONS
    // =============================================================================

    pub(crate) fn execute_enum_decl(
        name: &str,
        variants: &[EnumVariant],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let variant_names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
        env.define_enum(name.to_string(), variant_names);
        Ok(ControlFlow::None)
    }

    // =============================================================================
    //                      MODULES AND EXPORTS
    // =============================================================================

    pub(crate) fn execute_module_decl(
        name: &str,
        body: &[Stmt],
        algorithms: &[Algorithm],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        // Регистрируем алгоритмы модуля с префиксом имени модуля
        for alg in algorithms {
            let full_name = format!("{}.{}", name, alg.name);
            // Создаём копию алгоритма с полным именем для вызова через Модуль.алг()
            let mut prefixed_alg = alg.clone();
            prefixed_alg.name = Arc::from(full_name.as_str());
            env.define_algorithm(prefixed_alg);

            // Также регистрируем оригинальный алгоритм (для вызова без префикса внутри модуля)
            env.define_algorithm(alg.clone());
        }

        // Выполняем глобальные объявления модуля
        for stmt in body {
            Self::execute(stmt, env)?;
        }

        Ok(ControlFlow::None)
    }

    pub(crate) fn execute_export(
        _names: &[String],
        _env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        // TODO: реализация экспорта
        Ok(ControlFlow::None)
    }
}
