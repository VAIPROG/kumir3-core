//! Type checking and conversion functions.

use shared::types::{Expr, Number, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::evaluator::ExprEvaluator;
use super::Builtins;

impl Builtins {
    pub(crate) fn try_call_type(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        match name {
            // Type conversions
            "цел" | "int" | "целое" | "to_int" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let i = Self::to_int(&vals[0])?;
                Ok(Some(Value::Number(Number::I64(i))))
            }

            "вещ" | "float" | "вещественное" | "to_float" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                let f = Self::to_f64(&vals[0])?;
                Ok(Some(Value::Number(Number::F64(f))))
            }

            "лит" | "str" | "строка" | "to_string" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Value::String(vals[0].to_string())))
            }

            "лог" | "bool" | "логическое" | "to_bool" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Value::Boolean(ExprEvaluator::is_truthy(&vals[0]))))
            }

            // Inspect variables by reference so a type check never copies a table.
            "это_число" | "is_number" => {
                let value = Self::read_one(name, args, env)?;
                Ok(Some(Value::Boolean(value.is_number())))
            }

            "это_строка" | "is_string" => {
                let value = Self::read_one(name, args, env)?;
                Ok(Some(Value::Boolean(value.is_string())))
            }

            "это_массив" | "is_array" => {
                let value = Self::read_one(name, args, env)?;
                Ok(Some(Value::Boolean(value.is_array())))
            }

            "это_пусто" | "is_null" => {
                let value = Self::read_one(name, args, env)?;
                Ok(Some(Value::Boolean(
                    value.is_null() || value.is_undefined(),
                )))
            }

            "тип" | "type" | "typeof" | "type_of" => {
                let value = Self::read_one(name, args, env)?;
                Ok(Some(Value::String(value.builtin_type_name().to_owned())))
            }

            // Error construction: ошибка(message) or ошибка(message, kind)
            "ошибка" | "error" => {
                let vals = Self::eval_args(args, env)?;
                if vals.is_empty() || vals.len() > 2 {
                    return Err(RuntimeError::argument_count(name, 1, vals.len()));
                }
                let message = vals[0].to_string();
                let kind = vals
                    .get(1)
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "ошибка".to_string());
                Ok(Some(Value::error(message, kind)))
            }

            // Pairs and tuples
            "пара" | "pair" => {
                let vals = Self::eval_fixed(name, args, env, 2)?;
                Ok(Some(Value::Pair(
                    Box::new(vals[0].clone()),
                    Box::new(vals[1].clone()),
                )))
            }

            "тройка" | "triple" => {
                let vals = Self::eval_fixed(name, args, env, 3)?;
                Ok(Some(Value::Triple(
                    Box::new(vals[0].clone()),
                    Box::new(vals[1].clone()),
                    Box::new(vals[2].clone()),
                )))
            }

            "кортеж" | "tuple" => Ok(Some(Value::Tuple(Self::eval_args(args, env)?))),

            // Options
            "некоторое" | "some" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                Ok(Some(Value::Option(Box::new(Some(vals[0].clone())))))
            }

            "ничего" | "none" => {
                Self::eval_fixed(name, args, env, 0)?;
                Ok(Some(Value::Option(Box::new(None))))
            }

            "есть" | "is_some" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                match &vals[0] {
                    Value::Option(opt) => Ok(Some(Value::Boolean(opt.is_some()))),
                    _ => Err(RuntimeError::type_mismatch("опция", "не опция")),
                }
            }

            "извлечь" | "unwrap" => {
                let vals = Self::eval_fixed(name, args, env, 1)?;
                match &vals[0] {
                    Value::Option(opt) => {
                        let inner = opt.as_ref().as_ref().cloned().ok_or_else(|| {
                            RuntimeError::new(
                                "Попытка извлечь значение из пустой опции",
                                RuntimeErrorKind::Other,
                            )
                        })?;
                        Ok(Some(inner))
                    }
                    Value::Result(res) => match res.as_ref() {
                        Ok(v) => Ok(Some(v.clone())),
                        Err(e) => Err(RuntimeError::new(
                            format!("Попытка извлечь значение из ошибки: {}", e),
                            RuntimeErrorKind::Other,
                        )),
                    },
                    _ => Err(RuntimeError::type_mismatch(
                        "опция или результат",
                        "другой тип",
                    )),
                }
            }

            _ => Ok(None),
        }
    }
}
