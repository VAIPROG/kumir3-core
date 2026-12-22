//! Loop execution (for, while, do-while, foreach).

use super::super::environment::Environment;
use super::super::error::{ControlFlow, RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::evaluator::ExprEvaluator;
use super::Executor;
use shared::types::{Expr, Number, Stmt, Value};

impl Executor {
    // =============================================================================
    //                            LOOPS
    // =============================================================================

    pub(crate) fn execute_repeat(
        count: &Expr,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let n = ExprEvaluator::evaluate(count, env)?
            .as_number()
            .filter(|n| n.is_integer())
            .and_then(|n| n.to_i64())
            .ok_or_else(|| RuntimeError::type_mismatch("целое число повторений", "не целое"))?;
        for _ in 0..n {
            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::Continue | ControlFlow::None => {}
            }
        }
        Ok(ControlFlow::None)
    }

    pub(crate) fn execute_while(
        condition: &Expr,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        loop {
            let cond_value = ExprEvaluator::evaluate(condition, env)?;
            if !ExprEvaluator::is_truthy(&cond_value) {
                break;
            }

            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Continue => continue,
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::None => {}
            }
        }
        Ok(ControlFlow::None)
    }

    pub(crate) fn execute_for(
        variable: &str,
        from: &Expr,
        to: &Expr,
        step: Option<&Expr>,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let start = ExprEvaluator::evaluate(from, env)?;
        let end = ExprEvaluator::evaluate(to, env)?;
        let step_val = if let Some(s) = step {
            ExprEvaluator::evaluate(s, env)?
        } else {
            Value::Number(Number::I64(1))
        };

        let start_i = start
            .as_int()
            .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
        let end_i = end
            .as_int()
            .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
        let step_i = step_val
            .as_int()
            .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;

        if step_i == 0 {
            return Err(RuntimeError::new(
                "Шаг цикла не может быть равен нулю",
                RuntimeErrorKind::Other,
            ));
        }

        Self::execute_range(variable, start_i, end_i, step_i, true, body, env)
    }

    fn execute_range(
        variable: &str,
        start: i64,
        end: i64,
        step: i64,
        inclusive: bool,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        // Stop on overflow, including ranges ending exactly at i64::MIN/MAX.
        let items = std::iter::successors(Some(start), |i| i.checked_add(step))
            .take_while(|&i| (inclusive && i == end) || if step > 0 { i < end } else { i > end });
        for i in items {
            env.define_local(variable.to_string(), Value::int(i));
            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::Continue | ControlFlow::None => {}
            }
        }
        Ok(ControlFlow::None)
    }

    /// Foreach loop: `нц для x в <iterable> … кц` [KITE 2/4].
    pub(crate) fn execute_for_each(
        variable: &str,
        iterable: &Expr,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let value = ExprEvaluator::evaluate(iterable, env)?;

        // Диапазон обходим лениво, без выделения массива.
        match value {
            Value::Range {
                start,
                end,
                inclusive,
                step,
            } => {
                if step == 0 {
                    return Err(RuntimeError::new(
                        "Шаг диапазона не может быть равен нулю",
                        RuntimeErrorKind::Other,
                    ));
                }
                Self::execute_range(variable, start, end, step, inclusive, body, env)
            }
            Value::Array(items) | Value::Tuple(items) => {
                Self::execute_items(variable, items, body, env)
            }
            Value::Set(items) => Self::execute_items(variable, items, body, env),
            // Keep the original string alive as the loop snapshot. A break
            // after one character never needs to materialize the remaining text.
            Value::String(text) => {
                Self::execute_items(variable, text.chars().map(Value::Char), body, env)
            }
            other => Err(RuntimeError::type_mismatch(
                "коллекция или диапазон",
                &other.type_kind().russian_name(),
            )),
        }
    }

    fn execute_items(
        variable: &str,
        items: impl IntoIterator<Item = Value>,
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        for item in items {
            env.define_local(variable.to_string(), item);
            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Continue => {}
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::None => {}
            }
        }

        Ok(ControlFlow::None)
    }

    pub(crate) fn execute_infinite_loop(
        body: &[Stmt],
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        loop {
            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Continue => continue,
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::None => {}
            }
        }
        Ok(ControlFlow::None)
    }

    pub(crate) fn execute_do_while(
        body: &[Stmt],
        condition: &Expr,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        loop {
            match Self::execute_stmts(body, env)? {
                ControlFlow::Break => break,
                ControlFlow::Continue => {}
                ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                ControlFlow::None => {}
            }

            let cond_value = ExprEvaluator::evaluate(condition, env)?;
            if !ExprEvaluator::is_truthy(&cond_value) {
                break;
            }
        }
        Ok(ControlFlow::None)
    }
}
