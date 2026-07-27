use shared::types::{Number, Token, Value};

use super::TypeOps;
use crate::interpreter::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl TypeOps {
    /// Applies unary operator to already-evaluated operand.
    pub fn unary(op: &Token, value: Value) -> RuntimeResult<Value> {
        match op {
            Token::Minus => match value {
                Value::Number(n) => {
                    let negated = TypeOps::negate_number(n)?;
                    Ok(Value::Number(negated))
                }
                _ => Err(RuntimeError::type_mismatch("число", "не число")),
            },
            Token::Not => Ok(Value::Boolean(!TypeOps::is_truthy(&value))),
            _ => Err(RuntimeError::new(
                format!("Неизвестный унарный оператор: {:?}", op),
                RuntimeErrorKind::Other,
            )),
        }
    }

    /// Унарный минус над числом.
    ///
    /// `checked_neg` вместо `-`: диапазон знакового типа несимметричен, у
    /// наименьшего значения нет положительной пары, и обычное отрицание там
    /// паникует — то есть роняет интерпретатор из программы в четыре строки.
    /// Раньше до этого было не дотянуться (`цел` даёт `i64::MIN` только окольно),
    /// но с появлением узких типов `цел_8 x := -128` пишется прямо.
    fn negate_number(n: Number) -> RuntimeResult<Number> {
        /// Отрицание не представимо: то же по смыслу, что `мин див -1`.
        fn overflow(value: impl std::fmt::Display, type_name: &str) -> RuntimeError {
            RuntimeError::new(
                format!(
                    "Значение {value} нельзя сделать положительным: в типе {type_name} \
                     отрицательных значений на одно больше, чем положительных"
                ),
                RuntimeErrorKind::Overflow,
            )
        }

        Ok(match n {
            Number::I8(v) => Number::I8(v.checked_neg().ok_or_else(|| overflow(v, "цел_8"))?),
            Number::I16(v) => Number::I16(v.checked_neg().ok_or_else(|| overflow(v, "цел_16"))?),
            Number::I32(v) => Number::I32(v.checked_neg().ok_or_else(|| overflow(v, "цел_32"))?),
            Number::I64(v) => Number::I64(v.checked_neg().ok_or_else(|| overflow(v, "цел"))?),
            Number::I128(v) => Number::I128(v.checked_neg().ok_or_else(|| overflow(v, "цел_128"))?),
            Number::F32(v) => Number::F32(-v),
            Number::F64(v) => Number::F64(-v),
            Number::F128(v) => Number::F128(-v),
            // Unsigned numbers cannot be negated.
            _ => {
                return Err(RuntimeError::new(
                    "Нельзя применить унарный минус к беззнаковому числу",
                    RuntimeErrorKind::TypeMismatch,
                ));
            }
        })
    }
}
