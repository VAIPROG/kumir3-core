//! Array manipulation functions.

use shared::types::{Expr, Number, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::Builtins;
use super::ExprEvaluator;

impl Builtins {
    pub(crate) fn try_call_array(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        let op = shared::collections::canonical(name);
        match op {
            // Array constructors and basic operations
            "таб" | "array" | "массив" => {
                Ok(Some(Value::Array(Self::eval_args(args, env)?)))
            }

            "добавить" | "push" | "append" => {
                let mut vals = Self::eval_fixed(name, args, env, 2)?;
                let item = vals.pop().expect("two arguments");
                let Some(Value::Array(mut arr)) = vals.pop() else {
                    return Err(RuntimeError::type_mismatch("массив", "не массив"));
                };
                arr.push(item);
                Ok(Some(Value::Array(arr)))
            }

            "удалить_последний" | "pop" => {
                let receiver = Self::read_one(name, args, env)?;
                let Value::Array(arr) = receiver.as_ref() else {
                    return Err(RuntimeError::type_mismatch("массив", "не массив"));
                };
                Ok(Some(arr.last().cloned().ok_or_else(|| {
                    RuntimeError::new("Массив пуст", RuntimeErrorKind::IndexOutOfBounds)
                })?))
            }

            "first" => match Self::read_one(name, args, env)?.as_ref() {
                Value::String(s) => Ok(Some(Value::Char(s.chars().next().ok_or_else(|| {
                    RuntimeError::new("Строка пуста", RuntimeErrorKind::IndexOutOfBounds)
                })?))),
                Value::Array(a) => Ok(Some(a.first().cloned().ok_or_else(|| {
                    RuntimeError::new("Массив пуст", RuntimeErrorKind::IndexOutOfBounds)
                })?)),
                _ => Err(RuntimeError::type_mismatch("массив", "не массив")),
            },

            "last" => match Self::read_one(name, args, env)?.as_ref() {
                Value::String(s) => Ok(Some(Value::Char(s.chars().next_back().ok_or_else(
                    || RuntimeError::new("Строка пуста", RuntimeErrorKind::IndexOutOfBounds),
                )?))),
                Value::Array(a) => Ok(Some(a.last().cloned().ok_or_else(|| {
                    RuntimeError::new("Массив пуст", RuntimeErrorKind::IndexOutOfBounds)
                })?)),
                _ => Err(RuntimeError::type_mismatch("массив", "не массив")),
            },

            "sum" => match Self::read_one(name, args, env)?.as_ref() {
                Value::Array(a) => {
                    let mut sum = 0.0_f64;
                    for v in a {
                        sum += Self::to_f64(v)?;
                    }
                    Ok(Some(Value::Number(Number::F64(sum))))
                }
                _ => Err(RuntimeError::type_mismatch("массив", "не массив")),
            },

            "avg" => match Self::read_one(name, args, env)?.as_ref() {
                Value::Array(a) => {
                    if a.is_empty() {
                        return Err(RuntimeError::new("Массив пуст", RuntimeErrorKind::Other));
                    }
                    let mut sum = 0.0_f64;
                    for v in a {
                        sum += Self::to_f64(v)?;
                    }
                    Ok(Some(Value::Number(Number::F64(sum / a.len() as f64))))
                }
                _ => Err(RuntimeError::type_mismatch("массив", "не массив")),
            },

            "reverse" => match Self::read_one(name, args, env)?.as_ref() {
                Value::Array(a) => Ok(Some(Value::Array(a.iter().rev().cloned().collect()))),
                Value::String(s) => {
                    let reversed = shared::strings::StringOperations::reverse(s);
                    Ok(Some(Value::String(reversed)))
                }
                _ => Err(RuntimeError::type_mismatch(
                    "массив или строка",
                    "другой тип",
                )),
            },

            "unique" | "sort" => match Self::read_one(name, args, env)?.as_ref() {
                Value::Array(a) if op == "unique" => Ok(Some(shared::collections::unique(a))),
                Value::Array(a) => Ok(Some(shared::collections::sorted(a))),
                _ => Err(RuntimeError::type_mismatch("массив", "не массив")),
            },

            "contains" | "index_of" | "occurrences" | "starts_with" | "ends_with" => {
                // Complex arguments can change the collection while they run.
                // Evaluate those left-to-right with the usual snapshot semantics.
                let evaluated;
                let needle_value;
                let (collection, needle) = match args {
                    [Expr::Variable(id), item] if ExprEvaluator::is_read_only(item) => {
                        let receiver = env.get_variable(id)?;
                        needle_value = ExprEvaluator::read_only(item, env)?;
                        (receiver, needle_value.as_ref())
                    }
                    _ => {
                        evaluated = Self::eval_fixed(name, args, env, 2)?;
                        (&evaluated[0], &evaluated[1])
                    }
                };
                if matches!(op, "starts_with" | "ends_with") {
                    let (Value::String(text), Value::String(part)) = (collection, needle) else {
                        return Err(RuntimeError::type_mismatch("две строки", "другой тип"));
                    };
                    return Ok(Some(Value::Boolean(if op == "starts_with" {
                        text.starts_with(part)
                    } else {
                        text.ends_with(part)
                    })));
                }
                let result = match collection {
                    Value::Array(items) if op == "occurrences" => {
                        Value::from(shared::collections::occurrences(items, needle))
                    }
                    Value::String(text) if op == "occurrences" => {
                        let Value::String(part) = needle else {
                            return Err(RuntimeError::type_mismatch("строка", "не строка"));
                        };
                        Value::from(shared::collections::text_occurrences(text, part))
                    }
                    Value::Array(items) if op == "contains" => {
                        Value::Boolean(items.contains(needle))
                    }
                    Value::Array(items) => {
                        Value::from(shared::collections::index_of(items, needle))
                    }
                    Value::String(text) => {
                        let formatted;
                        let part = match needle {
                            Value::String(s) => s,
                            other => {
                                formatted = other.to_string();
                                &formatted
                            }
                        };
                        if op == "contains" {
                            Value::Boolean(text.contains(part))
                        } else {
                            Value::from(shared::collections::position(text, part))
                        }
                    }
                    _ => {
                        return Err(RuntimeError::type_mismatch(
                            "массив или строка",
                            "другой тип",
                        ));
                    }
                };
                Ok(Some(result))
            }

            "empty" => {
                let empty = match Self::read_one(name, args, env)?.as_ref() {
                    Value::Array(a) => a.is_empty(),
                    Value::String(s) => s.is_empty(),
                    Value::Null | Value::Undefined => true,
                    _ => false,
                };
                Ok(Some(Value::Boolean(empty)))
            }

            _ => Ok(None),
        }
    }
}
