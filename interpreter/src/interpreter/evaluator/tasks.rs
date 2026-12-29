//! KITE 3. Only named algorithms with input parameters can cross a task boundary.
use super::{Environment, Expr, ExprEvaluator, RuntimeError, RuntimeResult, Value};

impl ExprEvaluator {
    pub(super) fn spawn(inner: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        let Expr::Call(name, args) = inner else {
            return Err(RuntimeError::user_exception(
                "запустить требует вызов алгоритма",
            ));
        };
        Self::schedule(name, args, env)
    }

    pub(super) fn schedule(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        let alg = env.algorithm_handle(name)?.clone();
        if alg.params.iter().any(|p| super::call::writes_back(&p.mode)) {
            return Err(RuntimeError::user_exception(
                "Задача не принимает выходные параметры",
            ));
        }
        if alg.params.len() != args.len() {
            return Err(RuntimeError::argument_count(
                name,
                alg.params.len(),
                args.len(),
            ));
        }
        let values = args
            .iter()
            .map(|arg| Self::evaluate(arg, env).map(Expr::Literal))
            .collect::<RuntimeResult<Vec<_>>>()?;
        let task = env
            .tasks
            .submit(move |env| Self::call_algorithm(&alg, &values, env))
            .map_err(RuntimeError::user_exception)?;
        Ok(Value::Promise {
            task: shared::runtime::tasks::TaskHandle::new(task),
        })
    }

    pub(super) fn parallel(args: &[Expr], env: &mut Environment) -> RuntimeResult<Value> {
        use shared::runtime::parallel::{ISOLATION_ERROR, isolated, submit};
        let [Expr::Call(name, params)] = args else {
            return Err(RuntimeError::user_exception(ISOLATION_ERROR));
        };
        let alg = env.algorithm_handle(name)?.clone();
        if !isolated(&alg) {
            return Err(RuntimeError::user_exception(ISOLATION_ERROR));
        }
        if params.len() != alg.params.len() {
            return Err(RuntimeError::argument_count(
                name,
                alg.params.len(),
                params.len(),
            ));
        }
        let mut values = Vec::with_capacity(params.len());
        for expr in params {
            let value = Self::evaluate(expr, env)?;
            if !matches!(&value,Value::Number(n) if n.is_integer()) {
                return Err(RuntimeError::user_exception(ISOLATION_ERROR));
            }
            let number = value
                .as_int()
                .ok_or_else(|| RuntimeError::user_exception(ISOLATION_ERROR))?;
            values.push(Expr::Literal(Value::int(number)));
        }
        let task = submit(move || Self::call_algorithm(&alg, &values, &mut Environment::new()))
            .map_err(RuntimeError::user_exception)?;
        Ok(Value::Promise {
            task: shared::runtime::tasks::TaskHandle::new(task),
        })
    }

    fn run_routes(args: &[Expr], env: &mut Environment) -> RuntimeResult<Value> {
        use shared::libraries::net::web::{Route, Router};
        let [addr, limit] = args else {
            return Err(RuntimeError::argument_count("http_запуск", 2, args.len()));
        };
        let Value::String(addr) = Self::evaluate(addr, env)? else {
            return Err(RuntimeError::user_exception("Ожидается строка адреса"));
        };
        let limit = Self::evaluate(limit, env)?;
        let Value::Number(n) = limit else {
            return Err(RuntimeError::user_exception("Ожидается целый лимит"));
        };
        if !n.is_integer() {
            return Err(RuntimeError::user_exception("Ожидается целый лимит"));
        }
        let mut router = Router::default();
        for name in env.algorithm_names() {
            let alg = env.algorithm_handle(&name)?.clone();
            if alg.attributes.is_empty() {
                continue;
            }
            let route = Route::parse(&alg).map_err(RuntimeError::user_exception)?;
            let (parameter, body) = (route.parameter, route.body);
            router.describe(&route.documentation);
            if let Some(text) = &route.literal_get {
                router.add_literal_get(&route.path, text);
                continue;
            }
            let handler = move |param, text| {
                // Route::parse guarantees input strings in path/body order,
                // with no defaults or write-back. Move them into the frame.
                let args = parameter
                    .then_some(param)
                    .into_iter()
                    .chain(body.then_some(text))
                    .map(Value::String);
                // Validated handlers only use their own call frame. Reuse the
                // worker's registry after success, discard it on error or panic.
                thread_local! {
                    static CONTEXT: std::cell::Cell<Option<Box<Environment>>> = const { std::cell::Cell::new(None) };
                }
                let mut context = CONTEXT.take().unwrap_or_default();
                match Self::call_bound_algorithm(&alg, args, &[], &mut context) {
                    Ok(Value::String(value)) => {
                        CONTEXT.set(Some(context));
                        Ok(value)
                    }
                    _ => Err("Ошибка обработчика".into()),
                }
            };
            if let Some((prefix, suffix)) = route.template_get {
                router.add_template_get(&route.path, &prefix, &suffix, handler);
            } else {
                router.add(&route.method, &route.path, parameter, handler);
            }
        }
        router
            .run(&addr, n.to_i64().unwrap_or(0))
            .map_err(RuntimeError::user_exception)?;
        Ok(Value::Null)
    }

    pub(super) fn task_control(
        op: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        if op == "$web" {
            return Self::run_routes(args, env);
        }
        let count = if matches!(op, "$send" | "$timed") {
            2
        } else {
            1
        };
        if args.len() != count {
            return Err(RuntimeError::argument_count(op, count, args.len()));
        }
        let first = Self::evaluate(&args[0], env)?;
        let int = |value: &Value| {
            if matches!(value,Value::Number(n) if n.is_integer())
                && let Some(n) = value.as_int()
            {
                return Ok(n);
            }
            Err(RuntimeError::user_exception("Требуется целое число"))
        };
        let second = if count == 2 {
            int(&Self::evaluate(&args[1], env)?)?
        } else {
            0
        };
        if matches!(op, "$cancel" | "$timed" | "$ready") {
            let Value::Promise { task } = first else {
                return Err(RuntimeError::user_exception("Ожидается задача"));
            };
            let task = task
                .task::<RuntimeResult<Value>>()
                .ok_or_else(|| RuntimeError::user_exception("Чужое обещание"))?;
            let result = match op {
                "$cancel" => env.tasks.cancel(task),
                "$ready" => task.ready(),
                _ => task
                    .wait_for::<&str>(second, || {
                        let Some(run) = env.tasks.pop()? else {
                            return Ok(false);
                        };
                        run(env);
                        Ok(true)
                    })
                    .map_err(RuntimeError::user_exception)?,
            };
            return Ok(Value::Boolean(result));
        }
        let id = int(&first)?;
        Ok(match op {
            "$channel" => Value::int(
                env.tasks
                    .channels
                    .create(id)
                    .map_err(RuntimeError::user_exception)?,
            ),
            "$send" => Value::Boolean(env.tasks.channels.send(id, second)),
            "$size" => Value::int(env.tasks.channels.len_of(id)),
            "$close" => Value::Boolean(env.tasks.channels.close(id)),
            "$receive" => loop {
                if let Some(value) = env
                    .tasks
                    .channels
                    .receive(id)
                    .map_err(RuntimeError::user_exception)?
                {
                    break Value::int(value);
                }
                let run = env
                    .tasks
                    .pop()
                    .map_err(RuntimeError::user_exception)?
                    .ok_or_else(|| {
                        RuntimeError::user_exception("Нет отправителя для пустого канала")
                    })?;
                run(env);
            },
            _ => unreachable!(),
        })
    }

    pub(crate) fn wait(inner: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        let value = Self::evaluate(inner, env)?;
        let Value::Promise { task } = value else {
            return Ok(value);
        };
        let task = task
            .task::<RuntimeResult<Value>>()
            .ok_or_else(|| RuntimeError::user_exception("Чужое обещание"))?;
        loop {
            if let Some(value) = task.result().map_err(RuntimeError::user_exception)? {
                return value.clone();
            }
            let run = env
                .tasks
                .pop()
                .map_err(RuntimeError::user_exception)?
                .ok_or_else(|| {
                    RuntimeError::user_exception("Задача недоступна или ждёт саму себя")
                })?;
            run(env);
        }
    }
}
