//! KITE 16 §3. Shared arithmetic for interpreted and native calls.
use super::{MathErr, MathOperators as Ops};
use crate::types::Value;
use std::f64::consts::{E, FRAC_PI_2, PI};

macro_rules! names {
    ($($($name:literal)|+ => $op:literal,)+) => {
        pub const OPERATIONS: &[(&str, &[&str])] = &[$(($op, &[$($name),+])),+];
        pub fn resolve(name: &str) -> Option<&'static str> {
            match name { $($($name)|+ => Some($op),)+ _ => None }
        }
    }
}
names! {
    "abs" => "abs",
    "sqrt" | "корень" | "квадратный_корень" => "sqrt",
    "sin" => "sin",
    "cos" => "cos",
    "tan" | "tg" => "tan",
    "asin" | "arcsin" => "asin",
    "acos" | "arccos" => "acos",
    "atan" | "arctg" | "arctan" => "atan",
    "ctg" | "cot" => "ctg",
    "arcctg" | "arccot" => "arcctg",
    "sh" | "sinh" => "sh",
    "ch" | "cosh" => "ch",
    "th" | "tanh" => "th",
    "atan2" | "arctg2" => "atan2",
    "ln" | "log" => "ln",
    "log10" | "lg" => "log10",
    "exp" => "exp",
    "pow" | "степень" => "pow",
    "floor" | "пол" => "floor",
    "ceil" | "потолок" => "ceil",
    "цел_часть" | "trunc" => "trunc",
    "frac" | "дробь" => "frac",
    "div" | "цел_деление" => "div",
    "остаток" | "rem" => "rem",
    "round" | "округлить" | "округл" => "round",
    "min" | "минимум" | "мин" => "min",
    "max" | "максимум" | "макс" => "max",
    "sign" | "знак" | "sgn" => "sign",
    "пи" | "pi" => "pi",
    "е" | "e" => "e",
    "случайное" | "случ" | "random" | "rand" => "random",
}

pub fn arity(op: &str) -> std::ops::RangeInclusive<usize> {
    match op {
        "pi" | "e" => 0..=0,
        "pow" | "div" | "rem" | "atan2" => 2..=2,
        "round" => 1..=2,
        "random" => 0..=2,
        "min" | "max" => 1..=usize::MAX,
        _ => 1..=1,
    }
}

fn real(v: &Value) -> Result<f64, MathErr> {
    v.as_float()
        .or_else(|| v.as_str()?.parse().ok())
        .ok_or(MathErr::TypeMismatch("ожидается число"))
}

pub fn call(op: &str, args: &[Value]) -> Result<Value, MathErr> {
    if !arity(op).contains(&args.len()) {
        return Err(MathErr::TypeMismatch("неверное число аргументов"));
    }
    match op {
        "pi" => return Ok(PI.into()),
        "e" => return Ok(E.into()),
        "random" => return random(args),
        _ => {}
    }
    let a = &args[0];
    match op {
        "abs" => return Ops::abs(a.clone()),
        "sqrt" => return Ops::sqrt(a.clone(), false),
        "ctg" => return Ops::ctg(a.clone()),
        "pow" => return Ops::pow(a.clone(), args[1].clone(), false),
        "div" => return Ops::int_div(a.clone(), args[1].clone(), false),
        "rem" => return Ops::modulus(a.clone(), args[1].clone(), false),
        "asin" | "acos" => {
            return Ops::inverse_trig(
                op,
                match a {
                    Value::Number(n) => n.to_f128(),
                    _ => real(a)?.into(),
                },
            );
        }
        "min" | "max" => {
            let mut best = a;
            for v in &args[1..] {
                if !matches!(
                    (a, v),
                    (Value::Number(_), Value::Number(_)) | (Value::String(_), Value::String(_))
                ) {
                    return Err(MathErr::TypeMismatch("несравнимые значения"));
                }
                if (op == "min" && v < best) || (op == "max" && v > best) {
                    best = v
                }
            }
            return Ok(best.clone());
        }
        _ => {}
    }
    let x = real(a)?;
    Ok(Value::from(match op {
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "atan" => x.atan(),
        "arcctg" => FRAC_PI_2 - x.atan(),
        "sh" => x.sinh(),
        "ch" => x.cosh(),
        "th" => x.tanh(),
        "atan2" => x.atan2(real(&args[1])?),
        "ln" | "log10" if x <= 0.0 => {
            return Err(MathErr::DomainError(
                "Логарифм определён только для положительных чисел",
            ));
        }
        "ln" => x.ln(),
        "log10" => x.log10(),
        "exp" => x.exp(),
        "floor" => return Ok(Value::from(x.floor() as i64)),
        "ceil" => return Ok(Value::from(x.ceil() as i64)),
        "trunc" => return Ok(Value::from(x.trunc() as i64)),
        "frac" => x.fract(),
        "round" if args.len() == 1 => return Ok(Value::from(x.round() as i64)),
        "round" => {
            let digits = args[1]
                .as_int()
                .ok_or(MathErr::TypeMismatch("ожидается число знаков"))?;
            let factor = 10_f64.powi(digits.clamp(-309, 309) as i32);
            if !factor.is_finite() || !(x * factor).is_finite() {
                x
            } else {
                (x * factor).round() / factor
            }
        }
        "sign" => return Ok(Value::from(i64::from(x > 0.0) - i64::from(x < 0.0))),
        _ => return Err(MathErr::TypeMismatch("неизвестная математическая функция")),
    }))
}

fn random(args: &[Value]) -> Result<Value, MathErr> {
    let integer = |v: &Value| {
        v.as_int()
            .ok_or(MathErr::TypeMismatch("ожидается целое число"))
    };
    let (lo, hi) = match args {
        [] => {
            return Ok(Value::from(
                (next_random() >> 11) as f64 / (1u64 << 53) as f64,
            ));
        }
        [n] if integer(n)? > 0 => (0, integer(n)? - 1),
        [a, b] if integer(a)? <= integer(b)? => (integer(a)?, integer(b)?),
        _ => return Err(MathErr::DomainError("Пустой диапазон случайных чисел")),
    };
    // Inclusive i64 bounds may span 2^64 values.
    let width = (hi as i128 - lo as i128 + 1) as u128;
    let offset = (u128::from(next_random()) * width) >> 64;
    Ok(Value::from((lo as i128 + offset as i128) as i64))
}

/// Simple pseudo-random number generator (thread-local PRNG).
fn next_random() -> u64 {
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
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domain_and_bounds() {
        let n = |x: i64| Value::from(x);
        assert_eq!(call("random", &[n(7), n(7)]), Ok(n(7)));
        assert!(call("random", &[n(i64::MIN), n(i64::MAX)]).is_ok());
        assert!(call("random", &[n(0)]).is_err());
        assert!(call("random", &[n(3), n(2)]).is_err());
        assert!(call("ln", &[n(0)]).is_err());
        assert_eq!(call("div", &[n(1), n(0)]), Err(MathErr::DivisionByZero));
        assert!(call("min", &[]).is_err());
        assert_eq!(
            call("max", &[n(1 << 53), n((1 << 53) + 1)]),
            Ok(n((1 << 53) + 1))
        );
    }
}
