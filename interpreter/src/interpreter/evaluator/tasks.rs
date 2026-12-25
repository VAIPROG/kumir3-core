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
