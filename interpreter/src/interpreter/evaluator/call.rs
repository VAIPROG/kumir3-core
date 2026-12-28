use super::ExprEvaluator;

use shared::types::{Algorithm, Expr, LambdaValue, ParamMode, TypeKind, Value};

use super::super::builtins::Builtins;
use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: ALGORITHM CALLS
    // =============================================================================

    pub(crate) fn eval_call(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // [KITE-0015] Qualified call `Module::member(...)`: the parser joins the name
        // via `::`, and import/`module` register the member as `Module.member`.
        // Resolve it the same way as the dotted form.
        if let Some((module, member)) = name.rsplit_once("::") {
            return Self::eval_qualified_call(module, member, name, args, env);
        }
        Self::eval_plain_call(name, args, env)
    }

    /// Call by simple (unqualified) name: builtins → lambdas → library → algorithms.
    pub(crate) fn eval_plain_call(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        use shared::libraries::net::web::context;
        if name.starts_with("http_")
            && context::active()
            && let Some(op) = context::operation(name)
        {
            let (status, strings) = if matches!(op, "$http.json" | "$http.reply") {
                let Expr::Literal(Value::Number(shared::types::Number::I64(status))) = &args[0]
                else {
                    return Err(RuntimeError::user_exception("Требуется код HTTP"));
                };
                (*status, &args[1..])
            } else {
                (200, args)
            };
            let mut values = Vec::with_capacity(strings.len());
            for arg in strings {
                let Value::String(v) = Self::evaluate(arg, env)? else {
                    return Err(RuntimeError::user_exception("Требуется строка HTTP"));
                };
                values.push(v);
            }
            return Ok(Value::String(context::invoke(
                op,
                status,
                &values.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
        }
        if env.task_mode
            && let Some(op) = shared::runtime::mailbox::intrinsic(name)
        {
            return Self::task_control(op, args, env);
        }
        if env.task_mode && shared::runtime::parallel::is_intrinsic(name) {
            return Self::parallel(args, env);
        }
        // Try builtins first.
        if let Some(result) = Builtins::try_call(name, args, env)? {
            return Ok(result);
        }

        // Try lambda value stored in a variable.
        // Most calls have no variable binding. Avoid constructing an undefined-variable
        // error on that path, and clone only a callable (never an unrelated table).
        if env.has_variable(name)
            && let Ok(Value::Lambda(lambda)) = env.get_variable(name)
        {
            let lambda = lambda.clone();
            return Self::call_lambda(lambda.as_ref(), args, env);
        }

        // Library function (`use time` → `current_year()`).
        // Searched after value algorithms but before user algorithms:
        // a program may define its own algorithm with the same name and hide
        // the library one, as overloads do.
        if !env.has_algorithm(name)
            && env.is_library_function(name)
            && let Some(result) = Self::call_library(name, args, env)?
        {
            return Ok(result);
        }

        // Check overloaded algorithms.
        if let Some(overloaded) = env.overload_handle(name).cloned() {
            // Select matching overload by argument count.
            for alg in &overloaded.overloads {
                if alg.params.len() == args.len() {
                    return Self::call_algorithm(alg, args, env);
                }
            }
            return Err(RuntimeError::argument_count(
                name,
                overloaded.overloads[0].params.len(),
                args.len(),
            ));
        }

        // Get algorithm.
        let algorithm = match env.algorithm_handle(name) {
            Ok(alg) => alg.clone(),
            Err(err) => return Err(Self::explain_unknown_call(name, err)),
        };

        // Check argument count.
        let required_params = algorithm
            .params
            .iter()
            .filter(|p| p.default.is_none())
            .count();

        if args.len() < required_params || args.len() > algorithm.params.len() {
            return Err(RuntimeError::argument_count(
                name,
                algorithm.params.len(),
                args.len(),
            ));
        }

        if env.task_mode && algorithm.effects.is_async {
            return Self::schedule(name, args, env);
        }
        Self::call_algorithm(&algorithm, args, env)
    }

    /// Enhances "algorithm not defined" error with library suggestion.
    ///
    /// The most common cause of this error is a forgotten `use`: the function
    /// exists but its library is not imported. A bare "algorithm not defined"
    /// then misleads to search for a typo where there is none.
    fn explain_unknown_call(name: &str, err: RuntimeError) -> RuntimeError {
        let Some(library) = shared::libraries::registry::library_providing_function(name) else {
            return err;
        };
        RuntimeError::new(
            format!(
                "Алгоритм не определён: '{name}'. \
                 Такая функция есть в библиотеке «{library}» — \
                 добавьте в начало программы: использовать {library}"
            ),
            RuntimeErrorKind::UndefinedAlgorithm,
        )
    }

    /// Calls a library function.
    ///
    /// Library handlers receive ready values, so arguments are evaluated here;
    /// laziness is not needed—these are regular functions.
    fn call_library(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(Self::evaluate(arg, env)?);
        }
        env.call_library_function(name, &values)
    }

    fn contains_function(ty: &TypeKind) -> bool {
        match ty {
            TypeKind::Function { .. } => true,
            TypeKind::Array(elem) => Self::contains_function(elem),
            _ => false,
        }
    }

    /// Resolve a bare algorithm name only where a function value is expected.
    /// Local values take precedence. Synthetic names cannot shadow a user binding.
    fn eval_bound(
        expr: &Expr,
        expected: Option<&TypeKind>,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        if let (Expr::ArrayLiteral(items), Some(TypeKind::Array(elem))) = (expr, expected)
            && Self::contains_function(elem)
        {
            return items
                .iter()
                .map(|item| Self::eval_bound(item, Some(elem), env))
                .collect::<RuntimeResult<Vec<_>>>()
                .map(Value::Array);
        }
        if matches!(expected, Some(TypeKind::Function { .. })) {
            return Self::eval_function_value(expr, env, false);
        }
        Self::evaluate(expr, env)
    }

    pub(crate) fn eval_function_value(
        expr: &Expr,
        env: &mut Environment,
        infer_signature: bool,
    ) -> RuntimeResult<Value> {
        if let Expr::Variable(name) = expr
            && !env.has_variable(name)
            && let Ok(alg) = env.get_algorithm(name)
        {
            if alg.effects.is_async
                || (infer_signature && alg.params.iter().any(|p| p.type_kind.is_none()))
                || alg.return_type.is_none()
                || alg.params.iter().any(|p| writes_back(&p.mode))
            {
                return Err(RuntimeError::new(
                    format!("Алгоритм '{name}' нельзя передать как функцию"),
                    RuntimeErrorKind::TypeMismatch,
                ));
            }
            let params: Vec<_> = (0..alg.params.len()).map(|i| format!("@arg{i}")).collect();
            let args = params.iter().cloned().map(Expr::Variable).collect();
            return Ok(Value::Lambda(Box::new(LambdaValue {
                params,
                param_types: alg.params.iter().map(|p| p.type_kind.clone()).collect(),
                return_type: alg.return_type.clone(),
                body: Box::new(Expr::Call(name.clone(), args)),
                captures: Default::default(),
            })));
        }
        Self::evaluate(expr, env)
    }

    pub(crate) fn eval_result(expr: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        if matches!(expr, Expr::Variable(_) | Expr::ArrayLiteral(_))
            && let Some(frame) = env.current_frame()
            && let Ok(alg) = env.algorithm_handle(&frame.algorithm_name).cloned()
        {
            return Self::eval_bound(expr, alg.return_type.as_ref(), env);
        }
        Self::evaluate(expr, env)
    }

    /// Check callable signatures when crossing a typed algorithm boundary.
    /// Preserve the concrete signature for later calls of an unannotated lambda.
    pub(crate) fn bind_function(
        mut value: Value,
        expected: Option<&TypeKind>,
    ) -> RuntimeResult<Value> {
        Self::bind_signature(&mut value, expected)?;
        Ok(value)
    }

    fn bind_signature(value: &mut Value, expected: Option<&TypeKind>) -> RuntimeResult<()> {
        if let Some(ty @ TypeKind::Array(elem)) = expected
            && Self::contains_function(elem)
        {
            let Value::Array(items) = value else {
                return Err(RuntimeError::type_mismatch(
                    &ty.to_string(),
                    &value.type_name_ru(),
                ));
            };
            for item in items {
                Self::bind_signature(item, Some(elem))?;
            }
            return Ok(());
        }
        let Some(ty @ TypeKind::Function { params, result }) = expected else {
            return Ok(());
        };
        let Value::Lambda(lambda) = value else {
            return Err(RuntimeError::type_mismatch(
                &ty.to_string(),
                &value.type_name_ru(),
            ));
        };
        if lambda.params.len() != params.len()
            || lambda
                .param_types
                .iter()
                .zip(params)
                .any(|(actual, expected)| actual.as_ref().is_some_and(|t| t != expected))
            || lambda
                .return_type
                .as_ref()
                .is_some_and(|t| Some(t) != result.as_deref())
        {
            return Err(RuntimeError::type_mismatch(
                &ty.to_string(),
                &value.type_name_ru(),
            ));
        }
        lambda.param_types = params.iter().cloned().map(Some).collect();
        lambda.return_type = result.as_deref().cloned();
        Ok(())
    }

    fn check_lambda_value(value: Value, expected: Option<&TypeKind>) -> RuntimeResult<Value> {
        match expected {
            Some(TypeKind::Function { .. }) => Self::bind_function(value, expected),
            Some(ty) if !super::super::ops::TypeOps::type_check(&value, ty) => Err(
                RuntimeError::type_mismatch(&ty.to_string(), &value.type_name_ru()),
            ),
            _ => Ok(value),
        }
    }

    pub(crate) fn call_algorithm(
        algorithm: &Algorithm,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // Evaluate all arguments in the caller before binding any callee names.
        let mut bound = Vec::with_capacity(algorithm.params.len());
        // Parameters whose final value belongs to the caller: `рез` and `аргрез`.
        let mut outgoing: Vec<(&str, &str)> = Vec::new();
        for (i, param) in algorithm.params.iter().enumerate() {
            if writes_back(&param.mode) && i < args.len() {
                let Expr::Variable(target) = &args[i] else {
                    return Err(RuntimeError::new(
                        format!(
                            "Параметру '{}' алгоритма '{}' можно передать только переменную: \
                             он объявлен как {} и возвращает значение вызывающему",
                            param.name,
                            algorithm.name,
                            mode_name(&param.mode)
                        ),
                        RuntimeErrorKind::TypeMismatch,
                    ));
                };
                outgoing.push((param.name.as_ref(), target.as_ref()));
            }

            let value = if i < args.len() {
                // A `рез` parameter carries nothing in, and its argument may well
                // be a variable that has not been given a value yet — so a failure
                // to read it is not an error, it is the normal case.
                match Self::eval_bound(&args[i], param.type_kind.as_ref(), env) {
                    Ok(value) => value,
                    Err(_) if matches!(param.mode, ParamMode::Out) => Value::Null,
                    Err(e) => return Err(e),
                }
            } else if let Some(default) = &param.default {
                Self::eval_bound(default, param.type_kind.as_ref(), env)?
            } else {
                return Err(RuntimeError::argument_count(
                    &algorithm.name,
                    algorithm.params.len(),
                    args.len(),
                ));
            };
            bound.push(if matches!(param.mode, ParamMode::Out) {
                value
            } else {
                Self::bind_function(value, param.type_kind.as_ref())?
            });
        }

        Self::call_bound_algorithm(algorithm, bound, &outgoing, env)
    }

    pub(super) fn call_bound_algorithm(
        algorithm: &Algorithm,
        bound: impl IntoIterator<Item = Value>,
        outgoing: &[(&str, &str)],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        env.push_frame(algorithm.name.as_ref())?;
        for (param, value) in algorithm.params.iter().zip(bound) {
            env.define_local(param.name.to_string(), value);
        }

        // Execute algorithm body.
        let result = super::super::executor::Executor::execute_stmts(
            algorithm.body.as_deref().unwrap_or(&[]),
            env,
        );

        // Read the outgoing parameters while the callee frame is still alive;
        // they can only be assigned once it is gone and the caller's variables
        // are visible again.
        let written: Vec<(&str, Value)> = outgoing
            .iter()
            .filter_map(|(param, target)| {
                env.get_variable(param).ok().map(|v| (*target, v.clone()))
            })
            .collect();

        // Take ownership of `знач`, including any large table returned by value.
        let return_value = env.pop_frame().and_then(|frame| frame.result_value);

        let result = match result {
            Ok(super::super::error::ControlFlow::Return(value)) => value.unwrap_or(Value::Null),
            Ok(_) => return_value.unwrap_or(Value::Null),
            Err(e) if e.is_propagation() => *e.propagate.expect("propagation carries a value"),
            Err(e) => return Err(e),
        };
        let value = Self::bind_function(result, algorithm.return_type.as_ref())?;
        Self::write_back(written, env)?;
        Ok(value)
    }

    /// Assigns `рез` and `аргрез` results into the caller's variables.
    fn write_back(written: Vec<(&str, Value)>, env: &mut Environment) -> RuntimeResult<()> {
        for (target, value) in written {
            // The variable may not exist in the caller yet: `рез` is exactly how
            // an algorithm hands out a value the caller has not computed itself.
            if env.set_variable(target, value.clone()).is_err() {
                env.define_local(target.to_string(), value);
            }
        }
        Ok(())
    }

    /// Calls a user algorithm with already-evaluated arguments.
    pub(crate) fn call_user_algorithm(
        name: &str,
        args: &[Value],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // Get algorithm.
        let algorithm = match env.algorithm_handle(name) {
            Ok(alg) => alg.clone(),
            Err(err) => return Err(Self::explain_unknown_call(name, err)),
        };

        // Check argument count.
        let required_params = algorithm
            .params
            .iter()
            .filter(|p| p.default.is_none())
            .count();

        if args.len() < required_params || args.len() > algorithm.params.len() {
            return Err(RuntimeError::argument_count(
                name,
                algorithm.params.len(),
                args.len(),
            ));
        }

        // Create new frame.
        env.push_frame(algorithm.name.as_ref())?;

        // Bind parameters.
        for (i, param) in algorithm.params.iter().enumerate() {
            let value = if i < args.len() {
                args[i].clone()
            } else if let Some(default) = &param.default {
                Self::evaluate(default, env)?
            } else {
                return Err(RuntimeError::argument_count(
                    &algorithm.name,
                    algorithm.params.len(),
                    args.len(),
                ));
            };
            env.define_local(param.name.to_string(), value);
        }

        // Execute algorithm body.
        let result = super::super::executor::Executor::execute_stmts(
            algorithm.body.as_deref().unwrap_or(&[]),
            env,
        );

        // Take ownership of `знач`, including any large table returned by value.
        let return_value = env.pop_frame().and_then(|frame| frame.result_value);

        // Handle result.
        match result {
            Ok(super::super::error::ControlFlow::Return(value)) => Ok(value.unwrap_or(Value::Null)),
            Ok(_) => Ok(return_value.unwrap_or(Value::Null)),
            // [KITE-0002] `?` operator signal: early return of this value.
            Err(e) if e.is_propagation() => Ok(*e.propagate.expect("propagation carries a value")),
            Err(e) => Err(e),
        }
    }

    /// Calls a lambda value with given arguments.
    pub(crate) fn call_lambda(
        lambda: &LambdaValue,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        if args.len() != lambda.params.len() {
            return Err(RuntimeError::argument_count(
                "lambda",
                lambda.params.len(),
                args.len(),
            ));
        }

        // Arguments are evaluated in the caller's frame.
        let mut arg_values: Vec<Value> = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let expected = lambda.param_types.get(i).and_then(Option::as_ref);
            let value = Self::eval_bound(arg, expected, env)?;
            arg_values.push(Self::check_lambda_value(value, expected)?);
        }

        // New frame for lambda.
        env.push_frame("lambda")?;

        // Captured variables.
        for (name, value) in &lambda.captures {
            env.define_local(name.clone(), value.clone());
        }

        // Parameters.
        for (param, value) in lambda.params.iter().zip(arg_values) {
            env.define_local(param.clone(), value);
        }

        // Execute lambda body.
        let result = Self::eval_bound(&lambda.body, lambda.return_type.as_ref(), env);

        // Pop frame regardless of result.
        env.pop_frame();

        // [KITE-0002] `?` operator signal inside lambda body—early return.
        let value = match result {
            Err(e) if e.is_propagation() => *e.propagate.expect("propagation carries a value"),
            other => other?,
        };
        Self::check_lambda_value(value, lambda.return_type.as_ref())
    }
}

// =============================================================================
//         SECTION: PARAMETER MODES
// =============================================================================

/// Does this mode hand the parameter's final value back to the caller?
///
/// `рез` and `аргрез` are the whole point of КуМир's parameter modes: an
/// algorithm that swaps two values has nowhere else to put its result. `Out` and
/// `InOut` are their direct spelling; `BorrowMut` is the modern form of the same
/// intent.
pub(super) fn writes_back(mode: &ParamMode) -> bool {
    matches!(
        mode,
        ParamMode::Out | ParamMode::InOut | ParamMode::BorrowMut
    )
}

/// Mode name as it is written in a program — for diagnostics.
fn mode_name(mode: &ParamMode) -> &'static str {
    match mode {
        ParamMode::Out => "рез",
        ParamMode::InOut => "аргрез",
        ParamMode::BorrowMut => "изм",
        ParamMode::In => "арг",
        ParamMode::Borrow => "ссылка",
        ParamMode::Move => "перемещение",
    }
}
