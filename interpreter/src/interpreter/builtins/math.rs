//! Math functions and random number generation.

use std::f64::consts::{E, FRAC_PI_2, PI};

use shared::math::MathOperators;
use shared::types::{Expr, Number, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::Builtins;

impl Builtins {
    pub(crate) fn try_call_math(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        match name {
            // Math functions
            "abs" | "модуль" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::abs(&vals[0])?))
            }

            "sqrt" | "корень" | "квадратный_корень" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                MathOperators::sqrt(vals[0].clone(), false)
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "sin" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::sin)?))
            }

            "cos" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::cos)?))
            }

            "tan" | "tg" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::tan)?))
            }

            "asin" | "arcsin" | "acos" | "arccos" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = match &vals[0] {
                    Value::Number(n) => n.to_f128(),
                    value => Self::to_f64(value)?.into(),
                };
                MathOperators::inverse_trig(name, x)
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "atan" | "arctg" | "arctan" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::atan)?))
            }

            "ctg" | "cot" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                MathOperators::ctg(vals[0].clone())
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "arcctg" | "arccot" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                // arcctg(x) = π/2 − arctg(x), continuous branch on (0, π).
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::F64(FRAC_PI_2 - x.atan()))))
            }

            "sh" | "sinh" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::sinh)?))
            }

            "ch" | "cosh" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::cosh)?))
            }

            "th" | "tanh" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Self::trig_func(&vals[0], f64::tanh)?))
            }

            "atan2" | "arctg2" => {
                let vals = Self::eval_fixed(name, args, env, 2)?;
                let y = Self::to_f64(&vals[0])?;
                let x = Self::to_f64(&vals[1])?;
                Ok(Some(Value::Number(Number::F64(y.atan2(x)))))
            }

            "ln" | "log" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                if x <= 0.0 {
                    return Err(RuntimeError::new(
                        "Логарифм определён только для положительных чисел",
                        RuntimeErrorKind::Other,
                    ));
                }
                Ok(Some(Value::Number(Number::F64(x.ln()))))
            }

            "log10" | "lg" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                if x <= 0.0 {
                    return Err(RuntimeError::new(
                        "Логарифм определён только для положительных чисел",
                        RuntimeErrorKind::Other,
                    ));
                }
                Ok(Some(Value::Number(Number::F64(x.log10()))))
            }

            "exp" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::F64(x.exp()))))
            }

            "pow" | "степень" => {
                let vals = Self::eval_fixed(name, args, env, 2)?;
                MathOperators::pow(vals[0].clone(), vals[1].clone(), false)
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "floor" | "пол" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::I64(x.floor() as i64))))
            }

            "ceil" | "потолок" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::I64(x.ceil() as i64))))
            }

            "цел_часть" | "trunc" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::I64(x.trunc() as i64))))
            }

            "frac" | "дробь" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::F64(x.fract()))))
            }

            // Integer division and remainder as callable functions.
            // Keywords `див`/`мод` are reserved; English `mod`/`модуль` collide with
            // module keyword, so remainder alias is `остаток`.
            "div" | "цел_деление" => {
                let vals = Self::eval_fixed(name, args, env, 2)?;
                MathOperators::int_div(vals[0].clone(), vals[1].clone(), false)
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "остаток" | "rem" => {
                let vals = Self::eval_fixed(name, args, env, 2)?;
                MathOperators::modulus(vals[0].clone(), vals[1].clone(), false)
                    .map(Some)
                    .map_err(RuntimeError::from)
            }

            "round" | "округлить" | "округл" => {
                let vals = Self::eval_args(args, env)?;
                if vals.is_empty() || vals.len() > 2 {
                    return Err(RuntimeError::argument_count(name, 1, vals.len()));
                }
                let x = Self::to_f64(&vals[0])?;
                if vals.len() == 2 {
                    let digits = vals[1].as_int().unwrap_or(0);
                    let factor = 10_f64.powi(digits as i32);
                    Ok(Some(Value::Number(Number::F64(
                        (x * factor).round() / factor,
                    ))))
                } else {
                    Ok(Some(Value::Number(Number::I64(x.round() as i64))))
                }
            }

            "min" | "минимум" | "мин" => {
                let vals = Self::eval_args(args, env)?;
                if vals.is_empty() {
                    return Err(RuntimeError::argument_count(name, 1, 0));
                }
                let mut min = vals[0].clone();
                for v in &vals[1..] {
                    let cmp = Self::compare_values(&min, v)?;
                    if cmp > 0 {
                        min = v.clone();
                    }
                }
                Ok(Some(min))
            }

            "max" | "максимум" | "макс" => {
                let vals = Self::eval_args(args, env)?;
                if vals.is_empty() {
                    return Err(RuntimeError::argument_count(name, 1, 0));
                }
                let mut max = vals[0].clone();
                for v in &vals[1..] {
                    let cmp = Self::compare_values(&max, v)?;
                    if cmp < 0 {
                        max = v.clone();
                    }
                }
                Ok(Some(max))
            }

            "sign" | "знак" | "sgn" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let x = Self::to_f64(&vals[0])?;
                let sign = if x > 0.0 {
                    1
                } else if x < 0.0 {
                    -1
                } else {
                    0
                };
                Ok(Some(Value::Number(Number::I64(sign))))
            }

            "пи" | "pi" => {
                Self::eval_fixed(name, args, env, 0)?;
                Ok(Some(Value::Number(Number::F64(PI))))
            }

            "е" | "e" => {
                Self::eval_fixed(name, args, env, 0)?;
                Ok(Some(Value::Number(Number::F64(E))))
            }

            // Random numbers
            "случайное" | "случ" | "random" | "rand" => {
                let vals = Self::eval_args(args, env)?;
                if vals.is_empty() {
                    // Random float in [0, 1)
                    let r = Self::simple_random();
                    Ok(Some(Value::Number(Number::F64(r))))
                } else if vals.len() == 1 {
                    // Random integer in [0, n)
                    let n = vals[0]
                        .as_int()
                        .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
                    let r = (Self::simple_random() * n as f64) as i64;
                    Ok(Some(Value::Number(Number::I64(r))))
                } else if vals.len() == 2 {
                    // Random integer in [a, b]
                    let a = vals[0]
                        .as_int()
                        .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
                    let b = vals[1]
                        .as_int()
                        .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
                    let r = a + (Self::simple_random() * (b - a + 1) as f64) as i64;
                    Ok(Some(Value::Number(Number::I64(r))))
                } else {
                    Err(RuntimeError::argument_count(name, 2, vals.len()))
                }
            }

            _ => Ok(None),
        }
    }
}
