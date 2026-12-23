//! String manipulation and bytes operations.

use shared::strings::StringOperations;
use shared::types::{Expr, Number, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::Builtins;

impl Builtins {
    pub(crate) fn try_call_string(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        match name {
            // String operations
            "длина" | "длин" | "len" | "length" | "размер" | "size" => {
                match Self::read_one(name, args, env)?.as_ref() {
                    Value::String(s) => {
                        Ok(Some(Value::Number(Number::I64(s.chars().count() as i64))))
                    }
                    Value::Array(a) => Ok(Some(Value::Number(Number::I64(a.len() as i64)))),
                    Value::Bytes(b) => Ok(Some(Value::Number(Number::I64(b.len() as i64)))),
                    other @ Value::Range { .. } => Ok(Some(Value::Number(Number::I64(
                        other.len().unwrap_or(0) as i64,
                    )))),
                    _ => Err(RuntimeError::type_mismatch(
                        "строка, массив, диапазон или байты",
                        "другой тип",
                    )),
                }
            }

            // Bytes operations [KITE 2]
            "байты" | "bytes" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                match vals[0].as_ref() {
                    Value::String(s) => Ok(Some(Value::Bytes(s.clone().into_bytes()))),
                    Value::Bytes(b) => Ok(Some(Value::Bytes(b.clone()))),
                    value @ Value::Array(_) => {
                        let data = value.checked_bytes().map_err(|message| {
                            let kind = if message.starts_with("Ожидается") {
                                RuntimeErrorKind::TypeMismatch
                            } else {
                                RuntimeErrorKind::Other
                            };
                            RuntimeError::new(message, kind)
                        })?;
                        Ok(Some(Value::Bytes(data.into_owned())))
                    }
                    _ => Err(RuntimeError::type_mismatch(
                        "строка или массив целых",
                        "другой тип",
                    )),
                }
            }

            "строка_из_байт" | "байты_в_строку" | "bytes_to_string" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                match vals[0].as_ref() {
                    Value::Bytes(b) => {
                        Ok(Some(Value::String(String::from_utf8_lossy(b).into_owned())))
                    }
                    _ => Err(RuntimeError::type_mismatch("байты", "другой тип")),
                }
            }

            "символ" | "chr" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                let code = vals[0]
                    .as_int()
                    .ok_or_else(|| RuntimeError::type_mismatch("целое число", "не целое"))?;
                let c = StringOperations::char_from_unicode(code)
                    .map_err(|e| RuntimeError::new(e.msg(), RuntimeErrorKind::Other))?;
                Ok(Some(Value::Char(c)))
            }

            "код" | "ord" | "code" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                match vals[0].as_ref() {
                    Value::Char(c) => Ok(Some(Value::Number(Number::I64(
                        StringOperations::code_unicode(*c),
                    )))),
                    // Символов, а не байтов: в UTF-8 «а» занимает два байта, и
                    // проверка по длине в байтах отвергала любую букву русского
                    // алфавита, принимая при этом «+».
                    Value::String(s) if s.chars().count() == 1 => {
                        let c = s.chars().next().unwrap();
                        Ok(Some(Value::Number(Number::I64(
                            StringOperations::code_unicode(c),
                        ))))
                    }
                    _ => Err(RuntimeError::type_mismatch("символ", "не символ")),
                }
            }

            "подстрока" | "substring" | "substr" | "копировать_строку" | "вырезка" =>
            {
                if !(2..=3).contains(&args.len()) {
                    return Err(RuntimeError::argument_count(name, 2, args.len()));
                }
                let vals = Self::read_fixed(name, args, env, args.len())?;
                let text = Self::as_str(&vals[0])?;
                let start = Self::to_int(&vals[1])?;
                let count = vals
                    .get(2)
                    .map(|v| Self::to_int(v))
                    .transpose()?
                    .unwrap_or(i64::MAX);
                let result = StringOperations::substring(text, start, count)
                    .map_err(|e| RuntimeError::new(e.msg(), RuntimeErrorKind::Other))?;
                Ok(Some(Value::String(result)))
            }

            "позиция" | "position" | "pos" | "найти" | "find" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                Ok(Some(Value::from(shared::collections::position(
                    Self::as_str(&vals[0])?,
                    Self::as_str(&vals[1])?,
                ))))
            }

            "верхний_регистр" | "to_upper" | "upper" | "верхний" | "uppercase" =>
            {
                let vals = Self::read_fixed(name, args, env, 1)?;
                let s = match vals[0].as_ref() {
                    Value::String(s) => s.to_uppercase(),
                    _ => return Err(RuntimeError::type_mismatch("строка", "не строка")),
                };
                Ok(Some(Value::String(s)))
            }

            "нижний_регистр" | "to_lower" | "lower" | "нижний" | "lowercase" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                let s = match vals[0].as_ref() {
                    Value::String(s) => s.to_lowercase(),
                    _ => return Err(RuntimeError::type_mismatch("строка", "не строка")),
                };
                Ok(Some(Value::String(s)))
            }

            "слева" | "left" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                let s = Self::as_str(&vals[0])?;
                let n = Self::as_count(&vals[1])?;
                Ok(Some(Value::String(s.chars().take(n).collect())))
            }

            "справа" | "right" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                let s = Self::as_str(&vals[0])?;
                let n = Self::as_count(&vals[1])?;
                Ok(Some(Value::String(
                    StringOperations::right(s, n as i64)
                        .map_err(|e| RuntimeError::new(e.msg(), RuntimeErrorKind::Other))?,
                )))
            }

            "повторить" | "repeat" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                let s = Self::as_str(&vals[0])?;
                let n = Self::as_count(&vals[1])?;
                Ok(Some(Value::String(
                    StringOperations::repeat(s, n as i64)
                        .map_err(|e| RuntimeError::new(e.msg(), RuntimeErrorKind::Other))?,
                )))
            }

            "обрезать" | "trim" => {
                let vals = Self::read_fixed(name, args, env, 1)?;
                let s = match vals[0].as_ref() {
                    Value::String(s) => s.trim().to_string(),
                    _ => return Err(RuntimeError::type_mismatch("строка", "не строка")),
                };
                Ok(Some(Value::String(s)))
            }

            "заменить" | "replace" => {
                let vals = Self::read_fixed(name, args, env, 3)?;
                Ok(Some(Value::String(Self::as_str(&vals[0])?.replace(
                    Self::as_str(&vals[1])?,
                    Self::as_str(&vals[2])?,
                ))))
            }
            "разделить" | "split" | "разбить" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                let parts = Self::as_str(&vals[0])?
                    .split(Self::as_str(&vals[1])?)
                    .map(|p| Value::String(p.to_owned()))
                    .collect();
                Ok(Some(Value::Array(parts)))
            }
            "соединить" | "join" => {
                let vals = Self::read_fixed(name, args, env, 2)?;
                let Value::Array(arr) = vals[0].as_ref() else {
                    return Err(RuntimeError::type_mismatch("массив", "не массив"));
                };
                Ok(Some(Value::String(StringOperations::join_values(
                    arr,
                    Self::as_str(&vals[1])?,
                ))))
            }

            _ => Ok(None),
        }
    }
}
