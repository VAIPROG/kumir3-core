//! KITE 16 §6. Resolve aliases only after dispatch to a built-in collection.
use crate::types::Value;

pub const OPERATIONS: &[(&str, &[&str])] = &[
    ("first", &["первый", "первая", "первое", "first", "head"]),
    ("last", &["последний", "последняя", "последнее", "last"]),
    (
        "empty",
        &[
            "пустая",
            "пустой",
            "пустое",
            "пуста",
            "пуст",
            "empty",
            "is_empty",
        ],
    ),
    ("sort", &["сортировать", "sort"]),
    ("reverse", &["обратить", "перевернуть", "reverse"]),
    ("index_of", &["индекс", "index_of"]),
    ("contains", &["содержит", "contains"]),
    ("avg", &["среднее", "avg", "average"]),
    ("sum", &["сумма", "sum"]),
];

pub fn canonical(name: &str) -> &str {
    if name == "пусто" {
        return "empty";
    }
    OPERATIONS
        .iter()
        .find(|(_, aliases)| aliases.contains(&name))
        .map_or(name, |(op, _)| op)
}

pub fn index_of(items: &[Value], needle: &Value) -> i64 {
    items
        .iter()
        .position(|v| v == needle)
        .map_or(0, |i| i as i64 + 1)
}

pub fn position(text: &str, needle: &str) -> i64 {
    text.find(needle)
        .map_or(0, |i| text[..i].chars().count() as i64 + 1)
}

/// KITE 16 §6. Stable ascending sort of a copy, using the language's value order.
pub fn sorted(items: &[Value]) -> Value {
    let mut result = items.to_vec();
    result.sort();
    Value::Array(result)
}
