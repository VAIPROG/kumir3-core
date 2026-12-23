use super::ExprEvaluator;

use shared::types::{Expr, Number, Token, Value};
use std::borrow::Cow;

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::ops::TypeOps;

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: ARRAY ACCESS
    // =============================================================================

    /// Indexing by variable name: `a[i]`.
    pub(crate) fn eval_array_access(
        name: &str,
        indices: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        let array = env.get_variable(name)?;
        if let Some(item) = Self::borrow_index(array, indices, env)? {
            return Ok(item.clone());
        }
        if let (Value::String(text), [index]) = (array, indices)
            && let Some(index) = Self::simple_index(index, env)?
        {
            return Self::string_at(text, index);
        }
        Self::index_value(array.clone(), indices, env)
    }

    /// Expressions we can evaluate with a borrowed receiver. Leave calls
    /// (possible mutations) and short-circuiting operators to the full evaluator.
    pub(crate) fn is_read_only(expr: &Expr) -> bool {
        match expr {
            Expr::Variable(_) | Expr::Literal(_) => true,
            Expr::UnaryOp(_, operand) => Self::is_read_only(operand),
            Expr::BinaryOp(left, op, right) => {
                !matches!(op, Token::And | Token::Or)
                    && Self::is_read_only(left)
                    && Self::is_read_only(right)
            }
            _ => false,
        }
    }

    /// Use the normal operator kernels in left-to-right evaluation order.
    pub(crate) fn read_only<'a>(
        expr: &'a Expr,
        env: &'a Environment,
    ) -> RuntimeResult<Cow<'a, Value>> {
        match expr {
            Expr::Literal(v) => Ok(Cow::Borrowed(v)),
            Expr::Variable(name) => env.get_variable(name).map(Cow::Borrowed),
            Expr::UnaryOp(op, operand) => {
                let value = Self::read_only(operand, env)?.into_owned();
                TypeOps::unary(op, value).map(Cow::Owned)
            }
            Expr::BinaryOp(left, op, right) => {
                let left = Self::read_only(left, env)?.into_owned();
                let right = Self::read_only(right, env)?.into_owned();
                TypeOps::binary(op, left, right).map(Cow::Owned)
            }
            _ => unreachable!("checked read-only expression"),
        }
    }

    pub(crate) fn simple_index(expr: &Expr, env: &Environment) -> RuntimeResult<Option<i64>> {
        let computed;
        let value = match expr {
            Expr::Literal(v) => v,
            Expr::Variable(name) => env.get_variable(name)?,
            _ if Self::is_read_only(expr) => {
                computed = Self::read_only(expr, env)?;
                computed.as_ref()
            }
            _ => return Ok(None),
        };
        TypeOps::to_index(value).map(Some)
    }

    fn borrow_index<'a>(
        value: &'a Value,
        indices: &[Expr],
        env: &Environment,
    ) -> RuntimeResult<Option<&'a Value>> {
        let (Value::Array(items), [index]) = (value, indices) else {
            return Ok(None);
        };
        let Some(i) = Self::simple_index(index, env)? else {
            return Ok(None);
        };
        usize::try_from(i)
            .ok()
            .and_then(|n| items.get(n))
            .map(Some)
            .ok_or_else(|| RuntimeError::index_out_of_bounds(i, items.len()))
    }

    pub(super) fn nested_item<'a>(
        object: &Expr,
        args: &[Expr],
        env: &'a Environment,
    ) -> RuntimeResult<Option<&'a Value>> {
        let parent = match object {
            Expr::ArrayAccess(name, indices) => {
                Self::borrow_index(env.get_variable(name)?, indices, env)?
            }
            Expr::MethodCall {
                object,
                method,
                args,
            } if method == "__index__" => Self::nested_item(object, args, env)?,
            _ => None,
        };
        match parent {
            Some(value) => Self::borrow_index(value, args, env),
            None => Ok(None),
        }
    }

    fn string_at(text: &str, idx: i64) -> RuntimeResult<Value> {
        usize::try_from(idx)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| text.chars().nth(n))
            .map(Value::Char)
            .ok_or_else(|| RuntimeError::index_out_of_bounds(idx, text.chars().count()))
    }

    /// Indexing arbitrary values.
    ///
    /// Separated from [`Self::eval_array_access`] because indexing is not limited
    /// to variables: `parse_iso(d)["year"]` and `[1, 2, 3][0]` are also indexing
    /// operations and must behave identically.
    pub(crate) fn index_value(
        container: Value,
        indices: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        match container {
            Value::Array(elements) => {
                if indices.len() != 1 {
                    return Err(RuntimeError::not_implemented("многомерные массивы"));
                }

                let index = Self::evaluate(&indices[0], env)?;
                let idx = TypeOps::to_index(&index)?;

                if idx < 0 || idx as usize >= elements.len() {
                    return Err(RuntimeError::index_out_of_bounds(idx, elements.len()));
                }

                Ok(elements[idx as usize].clone())
            }
            Value::String(s) => {
                if indices.len() != 1 {
                    return Err(RuntimeError::new(
                        "Строка поддерживает только один индекс",
                        RuntimeErrorKind::Other,
                    ));
                }

                let index = Self::evaluate(&indices[0], env)?;
                let idx = TypeOps::to_index(&index)?;

                Self::string_at(&s, idx)
            }
            Value::Map(map) => {
                if indices.len() != 1 {
                    return Err(RuntimeError::new(
                        "Словарь поддерживает только один ключ",
                        RuntimeErrorKind::Other,
                    ));
                }

                let key = Self::evaluate(&indices[0], env)?;
                map.get(&key).cloned().ok_or_else(|| {
                    RuntimeError::new(
                        format!("Ключ не найден в словаре: {}", key),
                        RuntimeErrorKind::Other,
                    )
                })
            }
            _ => Err(RuntimeError::type_mismatch(
                "массив, строка или словарь",
                "другой тип",
            )),
        }
    }

    pub(crate) fn call_array_method(
        arr: &[Value],
        method: &str,
        args: &[Expr],
        mut evaluate: impl FnMut(&Expr) -> RuntimeResult<Value>,
    ) -> RuntimeResult<Value> {
        let op = shared::collections::canonical(method);
        match op {
            "first" | "last" | "empty" | "reverse" | "unique" | "sort" | "длина" | "length"
            | "len" | "avg" | "sum" | "размер" | "size"
                if !args.is_empty() =>
            {
                Err(RuntimeError::argument_count(method, 0, args.len()))
            }
            "длина" | "length" | "len" | "размер" | "size" => {
                Ok(Value::Number(Number::I64(arr.len() as i64)))
            }
            "unique" => Ok(shared::collections::unique(arr)),
            "sort" => Ok(shared::collections::sorted(arr)),
            "reverse" => Ok(Value::Array(arr.iter().rev().cloned().collect())),
            "соединить" | "join" => {
                if args.len() != 1 {
                    return Err(RuntimeError::argument_count(method, 1, args.len()));
                }
                let Value::String(sep) = evaluate(&args[0])? else {
                    return Err(RuntimeError::type_mismatch("строка", "не строка"));
                };
                Ok(Value::String(
                    shared::strings::StringOperations::join_values(arr, &sep),
                ))
            }
            "empty" => Ok(Value::Boolean(arr.is_empty())),
            "first" => arr.first().cloned().ok_or_else(|| {
                RuntimeError::new("Массив пуст", RuntimeErrorKind::IndexOutOfBounds)
            }),
            "last" => arr.last().cloned().ok_or_else(|| {
                RuntimeError::new("Массив пуст", RuntimeErrorKind::IndexOutOfBounds)
            }),
            "index_of" | "contains" | "occurrences" => {
                if args.len() != 1 {
                    return Err(RuntimeError::argument_count(method, 1, args.len()));
                }
                let value = evaluate(&args[0])?;
                if op == "occurrences" {
                    Ok(Value::from(shared::collections::occurrences(arr, &value)))
                } else if op == "index_of" {
                    Ok(Value::from(shared::collections::index_of(arr, &value)))
                } else {
                    Ok(Value::Boolean(arr.contains(&value)))
                }
            }
            "avg" | "sum" => {
                if op == "avg" && arr.is_empty() {
                    return Err(RuntimeError::new("Массив пуст", RuntimeErrorKind::Other));
                }
                let mut sum: f64 = 0.0;
                for val in arr {
                    if let Some(n) = val.as_number().and_then(|n| n.to_f64()) {
                        sum += n;
                    } else {
                        return Err(RuntimeError::type_mismatch("числа", "не число"));
                    }
                }
                Ok(Value::Number(Number::F64(if op == "avg" {
                    sum / arr.len() as f64
                } else {
                    sum
                })))
            }
            _ => Err(RuntimeError::new(
                format!("Метод '{}' не найден для массива", method),
                RuntimeErrorKind::Other,
            )),
        }
    }
}
