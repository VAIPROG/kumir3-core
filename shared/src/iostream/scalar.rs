//! KITE 7 console input. One physical line per target, including empty strings.
use crate::f128::F128;
use crate::types::{TypeKind, Value};
use std::io::BufRead;

pub trait InputScalar: Sized {
    fn parse_line(line: String) -> Option<Self>;
}

impl InputScalar for String {
    fn parse_line(line: String) -> Option<Self> {
        Some(line)
    }
}

impl InputScalar for char {
    fn parse_line(line: String) -> Option<Self> {
        line.parse().ok()
    }
}

impl InputScalar for bool {
    fn parse_line(line: String) -> Option<Self> {
        match line.trim() {
            "да" | "true" => Some(true),
            "нет" | "false" => Some(false),
            _ => None,
        }
    }
}

macro_rules! numeric_input {
    ($($ty:ty),*) => {$(
        impl InputScalar for $ty {
            fn parse_line(line: String) -> Option<Self> {
                line.trim().parse().ok()
            }
        }
    )*};
}
numeric_input!(i8, i16, i32, i64, i128, u8, u16, u32, u64, u128);

macro_rules! real_input {
    ($($ty:ty),*) => {$(
        impl InputScalar for $ty {
            fn parse_line(line: String) -> Option<Self> {
                line.trim().parse::<Self>().ok().filter(|n| n.is_finite())
            }
        }
    )*};
}
real_input!(f32, f64, F128);

pub fn read_scalar<T: InputScalar>(reader: &mut dyn BufRead) -> Result<T, String> {
    let mut line = String::new();
    if reader
        .read_line(&mut line)
        .map_err(|e| format!("Ошибка ввода: {e}"))?
        == 0
    {
        return Err("Ошибка ввода: конец потока".into());
    }
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    T::parse_line(line).ok_or_else(|| "Ошибка ввода: неверное значение для типа переменной".into())
}

pub type ScalarReader = fn(&mut dyn BufRead) -> Result<Value, String>;

pub fn scalar_reader(ty: &TypeKind) -> Option<ScalarReader> {
    fn read<T: InputScalar + Into<Value>>(reader: &mut dyn BufRead) -> Result<Value, String> {
        read_scalar::<T>(reader).map(Into::into)
    }
    Some(match ty {
        TypeKind::Int8 => read::<i8>,
        TypeKind::Int16 => read::<i16>,
        TypeKind::Int32 => read::<i32>,
        TypeKind::Int64 => read::<i64>,
        TypeKind::Int128 => read::<i128>,
        TypeKind::UInt8 => read::<u8>,
        TypeKind::UInt16 => read::<u16>,
        TypeKind::UInt32 => read::<u32>,
        TypeKind::UInt64 => read::<u64>,
        TypeKind::UInt128 => read::<u128>,
        TypeKind::Float32 => read::<f32>,
        TypeKind::Float64 => read::<f64>,
        TypeKind::Float128 => read::<F128>,
        TypeKind::Bool => read::<bool>,
        TypeKind::String => read::<String>,
        TypeKind::Char => read::<char>,
        _ => return None,
    })
}
