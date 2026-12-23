//! Built-in functions for the Kumir 3 interpreter.
//!
//! Implements standard functions: math, strings, arrays, I/O, type operations, etc.

use std::time::{SystemTime, UNIX_EPOCH};

use shared::types::{Expr, Number, Value};

use super::environment::Environment;
use super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::evaluator::ExprEvaluator;

pub mod array;
pub mod functional;
pub mod io;
pub mod math;
pub mod ownership;
pub mod string;
pub mod types;

#[cfg(test)]
mod tests;

/// Built-in function dispatcher.
pub struct Builtins;

impl Builtins {
    /// Attempts to dispatch a built-in function call.
    ///
    /// Returns `Some(value)` if the function is found and callable, `None` otherwise.
    pub fn try_call(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        // [KITE 2 § 3.5] Операции владения — первыми и по той же причине, что
        // функции высшего порядка: им нужен неразобранный аргумент. `перемещение x`
        // работает с *именем* `x`, а не с его значением. Имена начинаются с `@`,
        // так что столкнуться с пользовательскими они не могут.
        if let Some(v) = Self::try_call_ownership(name, args, env)? {
            return Ok(Some(v));
        }
        // Resolve the callee before evaluating arguments. A missed category must
        // never run an expression, especially one that consumes input.
        if let Some(v) = Self::try_call_functional(name, args, env)? {
            return Ok(Some(v));
        }
        if let Some(v) = Self::try_call_math(name, args, env)? {
            return Ok(Some(v));
        }
        if let Some(v) = Self::try_call_string(name, args, env)? {
            return Ok(Some(v));
        }
        if let Some(v) = Self::try_call_array(name, args, env)? {
            return Ok(Some(v));
        }
        if let Some(v) = Self::try_call_type(name, args, env)? {
            return Ok(Some(v));
        }
        if let Some(v) = Self::try_call_io(name, args, env)? {
            return Ok(Some(v));
        }
        Ok(None)
    }

    /// Evaluate only after matching a builtin name.
    fn eval_args(args: &[Expr], env: &mut Environment) -> RuntimeResult<Vec<Value>> {
        args.iter()
            .map(|e| ExprEvaluator::evaluate(e, env))
            .collect()
    }

    // =============================================================================
    //                        HELPER FUNCTIONS
    // =============================================================================

    fn eval_fixed(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
        expected: usize,
    ) -> RuntimeResult<Vec<Value>> {
        if args.len() != expected {
            Err(RuntimeError::argument_count(name, expected, args.len()))
        } else {
            Self::eval_args(args, env)
        }
    }

    // Borrow uncomplicated arguments only if no later expression can mutate them.
    // Otherwise evaluate the entire list left to right, preserving snapshots.
    fn read_fixed<'a>(
        name: &str,
        args: &'a [Expr],
        env: &'a mut Environment,
        expected: usize,
    ) -> RuntimeResult<Vec<std::borrow::Cow<'a, Value>>> {
        if args.len() != expected {
            return Err(RuntimeError::argument_count(name, expected, args.len()));
        }
        if args.iter().all(ExprEvaluator::is_read_only) {
            args.iter()
                .map(|arg| ExprEvaluator::read_only(arg, env))
                .collect()
        } else {
            args.iter()
                .map(|arg| ExprEvaluator::evaluate(arg, env).map(std::borrow::Cow::Owned))
                .collect()
        }
    }

    // A single read-only argument cannot be invalidated by a later argument.
    fn read_one<'a>(
        name: &str,
        args: &'a [Expr],
        env: &'a mut Environment,
    ) -> RuntimeResult<std::borrow::Cow<'a, Value>> {
        use std::borrow::Cow;
        match args {
            [Expr::Variable(id)] => env.get_variable(id).map(Cow::Borrowed),
            [Expr::Literal(value)] => Ok(Cow::Borrowed(value)),
            [expr] => ExprEvaluator::evaluate(expr, env).map(Cow::Owned),
            _ => Err(RuntimeError::argument_count(name, 1, args.len())),
        }
    }

    fn to_f64(value: &Value) -> RuntimeResult<f64> {
        match value {
            Value::Number(n) => n
                .to_f64()
                .ok_or_else(|| RuntimeError::type_mismatch("число", "не число")),
            Value::String(s) => s
                .parse::<f64>()
                .map_err(|_| RuntimeError::type_mismatch("число", "строка")),
            _ => Err(RuntimeError::type_mismatch("число", "другой тип")),
        }
    }

    fn to_int(value: &Value) -> RuntimeResult<i64> {
        match value {
            Value::Number(n) => n
                .to_i64()
                .ok_or_else(|| RuntimeError::type_mismatch("целое", "не целое")),
            Value::String(s) => s
                .parse::<i64>()
                .map_err(|_| RuntimeError::type_mismatch("целое", "строка")),
            Value::Boolean(b) => Ok(if *b { 1 } else { 0 }),
            _ => Err(RuntimeError::type_mismatch("целое", "другой тип")),
        }
    }

    /// Extracts a string from a value (strict: only `Value::String` is accepted).
    fn as_str(value: &Value) -> RuntimeResult<&str> {
        match value {
            Value::String(s) => Ok(s),
            _ => Err(RuntimeError::type_mismatch("строка", "не строка")),
        }
    }

    /// Extracts a non-negative count for operations like `слева`, `справа`, `повторить`.
    fn as_count(value: &Value) -> RuntimeResult<usize> {
        let n = Self::to_int(value)?;
        if n < 0 {
            return Err(RuntimeError::new(
                "Количество не может быть отрицательным",
                RuntimeErrorKind::Other,
            ));
        }
        Ok(n as usize)
    }

    /// Модуль числа.
    ///
    /// Здесь была своя копия вычисления, перекрывавшая `MathOperators::abs`, и
    /// она брала обычный `abs` — то есть паниковала на наименьшем значении
    /// знакового типа. С появлением узких типов до этой паники стало можно
    /// дотянуться из программы (`цел_8 x := -128`). Копия удалена: расчёт живёт
    /// в одном месте и сообщает о непредставимом результате ошибкой.
    fn abs(value: &Value) -> RuntimeResult<Value> {
        shared::math::MathOperators::abs(value.clone()).map_err(RuntimeError::from)
    }

    fn trig_func<F>(value: &Value, f: F) -> RuntimeResult<Value>
    where
        F: Fn(f64) -> f64,
    {
        let x = Self::to_f64(value)?;
        Ok(Value::Number(Number::F64(f(x))))
    }

    fn compare_values(a: &Value, b: &Value) -> RuntimeResult<i32> {
        match (a, b) {
            (Value::Number(na), Value::Number(nb)) => {
                let fa = na.to_f64().unwrap_or(0.0);
                let fb = nb.to_f64().unwrap_or(0.0);
                Ok(fa.partial_cmp(&fb).map(|o| o as i32).unwrap_or(0))
            }
            (Value::String(sa), Value::String(sb)) => Ok(sa.cmp(sb) as i32),
            _ => Err(RuntimeError::type_mismatch("сравнимые типы", "несравнимые")),
        }
    }

    fn type_name(value: &Value) -> String {
        match value {
            Value::Number(Number::I64(_)) => "цел".to_string(),
            Value::Number(Number::F64(_)) => "вещ".to_string(),
            Value::Number(_) => "число".to_string(),
            Value::String(_) => "лит".to_string(),
            Value::Boolean(_) => "лог".to_string(),
            Value::Char(_) => "сим".to_string(),
            Value::Array(_) => "таб".to_string(),
            Value::Range { .. } => "диапазон".to_string(),
            Value::Bytes(_) => "байты".to_string(),
            Value::Pair(_, _) => "пара".to_string(),
            Value::Triple(_, _, _) => "тройка".to_string(),
            Value::Tuple(_) => "кортеж".to_string(),
            Value::Set(_) => "множество".to_string(),
            Value::Map(_) => "словарь".to_string(),
            Value::Option(_) => "опция".to_string(),
            Value::Result(_) => "результат".to_string(),
            Value::Pointer(_) => "указатель".to_string(),
            Value::Enum { .. } => "перечисление".to_string(),
            Value::Object { .. } => "объект".to_string(),
            Value::NativeObject { type_name, .. } => type_name.clone(),
            Value::Promise { .. } => "промис".to_string(),
            Value::Reference { .. } => "ссылка".to_string(),
            Value::Lambda(_) => "лямбда".to_string(),
            Value::PartialApp { .. } => "частичное_применение".to_string(),
            Value::Generator { .. } => "генератор".to_string(),
            Value::Channel { .. } => "канал".to_string(),
            Value::Error { .. } => "ошибка".to_string(),
            Value::Type(_) => "тип".to_string(),
            Value::Null => "пусто".to_string(),
            Value::Undefined => "неопределено".to_string(),
        }
    }

    /// Simple pseudo-random number generator (thread-local PRNG).
    fn simple_random() -> f64 {
        use std::cell::Cell;
        use std::time::{SystemTime, UNIX_EPOCH};

        thread_local! {
            static SEED: Cell<u64> = Cell::new(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64
            );
        }

        SEED.with(|seed| {
            let mut s = seed.get();
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            seed.set(s);
            (s as f64) / (u64::MAX as f64)
        })
    }
}
