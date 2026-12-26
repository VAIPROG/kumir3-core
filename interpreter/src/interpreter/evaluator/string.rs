use super::ExprEvaluator;

use shared::types::{Expr, Number, Value};

use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl ExprEvaluator {
    pub(crate) fn call_string_method(
        s: &str,
        method: &str,
        args: &[Expr],
        mut evaluate: impl FnMut(&Expr) -> RuntimeResult<Value>,
    ) -> RuntimeResult<Value> {
        let op = shared::collections::canonical(method);
        match op {
            "first"
            | "last"
            | "empty"
            | "reverse"
            | "длина"
            | "length"
            | "len"
            | "верхний_регистр"
            | "to_upper"
            | "upper"
            | "нижний_регистр"
            | "to_lower"
            | "lower"
            | "обрезать"
            | "trim"
                if !args.is_empty() =>
            {
                Err(RuntimeError::argument_count(method, 0, args.len()))
            }
            "first" | "last" => {
                let ch = if op == "first" {
                    s.chars().next()
                } else {
                    s.chars().next_back()
                };
                ch.map(Value::Char).ok_or_else(|| {
                    RuntimeError::new("Строка пуста", RuntimeErrorKind::IndexOutOfBounds)
                })
            }
            "empty" => Ok(Value::Boolean(s.is_empty())),
            "reverse" => Ok(Value::String(shared::strings::StringOperations::reverse(s))),
            "длина" | "length" | "len" => {
                Ok(Value::Number(Number::I64(s.chars().count() as i64)))
            }
            "верхний_регистр" | "to_upper" | "upper" => {
                Ok(Value::String(s.to_uppercase()))
            }
            "нижний_регистр" | "to_lower" | "lower" => {
                Ok(Value::String(s.to_lowercase()))
            }
            "index_of" | "contains" | "occurrences" | "starts_with" | "ends_with" => {
                if args.len() != 1 {
                    return Err(RuntimeError::argument_count(method, 1, args.len()));
                }
                let substr = evaluate(&args[0])?;
                if let Value::String(sub) = substr {
                    if op == "starts_with" {
                        Ok(Value::Boolean(s.starts_with(&sub)))
                    } else if op == "ends_with" {
                        Ok(Value::Boolean(s.ends_with(&sub)))
                    } else if op == "occurrences" {
                        Ok(Value::from(shared::collections::text_occurrences(s, &sub)))
                    } else if op == "index_of" {
                        Ok(Value::from(shared::collections::position(s, &sub)))
                    } else {
                        Ok(Value::Boolean(s.contains(&sub)))
                    }
                } else {
                    Err(RuntimeError::type_mismatch("строка", "не строка"))
                }
            }
            "разделить" | "split" => {
                if args.len() != 1 {
                    return Err(RuntimeError::argument_count(method, 1, args.len()));
                }
                let delim = evaluate(&args[0])?;
                if let Value::String(d) = delim {
                    let parts: Vec<Value> =
                        s.split(&d).map(|p| Value::String(p.to_string())).collect();
                    Ok(Value::Array(parts))
                } else {
                    Err(RuntimeError::type_mismatch("строка", "не строка"))
                }
            }
            "обрезать" | "trim" => Ok(Value::String(s.trim().to_string())),
            "заменить" | "replace" => {
                if args.len() != 2 {
                    return Err(RuntimeError::argument_count(method, 2, args.len()));
                }
                let from = evaluate(&args[0])?;
                let to = evaluate(&args[1])?;
                match (from, to) {
                    (Value::String(f), Value::String(t)) => Ok(Value::String(s.replace(&f, &t))),
                    _ => Err(RuntimeError::type_mismatch("строка, строка", "другое")),
                }
            }
            _ => Err(RuntimeError::new(
                format!("Метод '{}' не найден для строки", method),
                RuntimeErrorKind::Other,
            )),
        }
    }
}
