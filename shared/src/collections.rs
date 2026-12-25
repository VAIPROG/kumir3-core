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
    ("unique", &["уникальные", "unique"]),
    ("occurrences", &["вхождений", "occurrences"]),
    ("sort", &["сортировать", "sort"]),
    ("reverse", &["обратить", "перевернуть", "reverse"]),
    ("index_of", &["индекс", "index_of"]),
    ("starts_with", &["начинается_с", "starts_with"]),
    ("ends_with", &["заканчивается_на", "ends_with"]),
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

/// Merge one or two already ordered batches directly into the output. Avoid
/// materializing a key per row for sorted data and concatenated sorted chunks.
/// Stop scanning as soon as there is a second inversion or a non-string item.
fn merge_string_runs(items: &[Value]) -> Option<Vec<Value>> {
    let mut split = None;
    for (i, pair) in items.windows(2).enumerate() {
        let [Value::String(a), Value::String(b)] = pair else {
            return None;
        };
        if a > b && split.replace(i + 1).is_some() {
            return None;
        }
    }
    let Some(mid) = split else {
        return Some(items.to_vec());
    };
    let (mut left, mut right) = items.split_at(mid);
    let mut output = Vec::with_capacity(items.len());
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        if a <= b {
            output.push(a.clone());
            left = &left[1..];
        } else {
            output.push(b.clone());
            right = &right[1..];
        }
    }
    output.extend_from_slice(left);
    output.extend_from_slice(right);
    Some(output)
}

/// KITE 16 §6. Stable ascending sort of a copy, using the language's value order.
pub fn sorted(items: &[Value]) -> Value {
    // Equal keys in these two homogeneous representations are identical.
    // Reorder compact keys instead of moving full Value payloads at every swap.
    // Keep the stable general path for mixed representations and compound values.
    if items.len() >= 64 {
        match items.first() {
            Some(Value::String(_)) => {
                if let Some(result) = merge_string_runs(items) {
                    return Value::Array(result);
                }
                let keys: Option<Vec<_>> = items
                    .iter()
                    .map(|v| match v {
                        Value::String(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                if let Some(mut keys) = keys {
                    keys.sort_unstable();
                    return Value::Array(
                        keys.into_iter()
                            .map(|s| Value::String(s.to_owned()))
                            .collect(),
                    );
                }
            }
            Some(Value::Number(crate::types::Number::I64(_))) => {
                let keys: Option<Vec<_>> = items
                    .iter()
                    .map(|v| match v {
                        Value::Number(crate::types::Number::I64(n)) => Some(*n),
                        _ => None,
                    })
                    .collect();
                if let Some(mut keys) = keys {
                    keys.sort_unstable();
                    return Value::Array(keys.into_iter().map(Value::from).collect());
                }
            }
            _ => {}
        }
    }
    let mut result = items.to_vec();
    result.sort();
    Value::Array(result)
}

/// Retain the first occurrence in input order, cloning only the output.
/// Compound values can compare equal despite different display-based hashes.
pub fn unique(items: &[Value]) -> Value {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for item in items {
        let first = match item {
            Value::String(_) | Value::Char(_) | Value::Boolean(_) | Value::Number(_) => {
                seen.insert(item)
            }
            _ => !result.contains(item),
        };
        if first {
            result.push(item.clone());
        }
    }
    Value::Array(result)
}

pub fn occurrences(items: &[Value], needle: &Value) -> i64 {
    items.iter().filter(|item| *item == needle).count() as i64
}

/// Non-overlapping matches. The empty pattern matches every Unicode scalar
/// boundary, including the positions before and after the string.
pub fn text_occurrences(text: &str, needle: &str) -> i64 {
    match needle.as_bytes() {
        [] => text.chars().count() as i64 + 1,
        [byte] => text.as_bytes().iter().filter(|b| *b == byte).count() as i64,
        _ => text.matches(needle).count() as i64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Number;

    #[test]
    fn compact_keys_match_stable_sort_and_preserve_numeric_variants() {
        for size in [0, 1, 63, 64, 257] {
            let ints: Vec<_> = (0..size)
                .map(|i| Value::from((i * 17 % 23) as i64 - 5))
                .collect();
            let strings: Vec<_> = ints
                .iter()
                .map(|n| Value::String(format!("ёж{n}")))
                .collect();
            for input in [ints, strings] {
                let mut expected = input.clone();
                expected.sort();
                assert_eq!(sorted(&input), Value::Array(expected));
            }
        }
        let runs: Vec<_> = (0..50)
            .chain(20..80)
            .map(|i| Value::String(format!("я{i:02}")))
            .collect();
        let mut expected = runs.clone();
        expected.sort();
        assert_eq!(sorted(&runs), Value::Array(expected.clone()));
        assert_eq!(sorted(&expected), Value::Array(expected));
        let mut mixed = vec![Value::from(1i64); 80];
        mixed[67] = Value::Number(Number::I8(1));
        let Value::Array(output) = sorted(&mixed) else {
            unreachable!()
        };
        assert!(matches!(output[67], Value::Number(Number::I8(1))));
    }
}
