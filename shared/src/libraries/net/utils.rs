//! Network utilities: DNS, URL encoding, Base64, JSON, local IP.

use std::net::ToSocketAddrs;
use std::sync::Arc;

use crate::types::library::{LibFunctionDef, LibParamDef};
use crate::types::value::{TypeKind, Value};

// ========================= DNS =========================

/// dns_поиск(хост) → `[лит]`
pub fn dns_lookup_fn() -> LibFunctionDef {
    LibFunctionDef::new("dns_поиск")
        .with_aliases(vec![Arc::from("dns_lookup"), Arc::from("resolve")])
        .with_description("Разрешает DNS-имя в список IP-адресов")
        .with_param(LibParamDef::value("хост", TypeKind::String))
        .returns(TypeKind::Array(Box::new(TypeKind::String)))
        .with_handler(|args| {
            let host = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'хост'".to_string())?;

            let addrs: Vec<Value> = (host.as_str(), 0)
                .to_socket_addrs()
                .map_err(|e| format!("Ошибка DNS-резолва '{}': {}", host, e))?
                .map(|a| Value::String(a.ip().to_string()))
                .collect();
            Ok(Value::Array(addrs))
        })
}

/// dns_обратный(ip) → лит
pub fn dns_reverse_fn() -> LibFunctionDef {
    LibFunctionDef::new("dns_обратный")
        .with_aliases(vec![Arc::from("dns_reverse"), Arc::from("reverse_dns")])
        .with_description("Обратный DNS-запрос: IP → имя хоста (через PTR)")
        .with_param(LibParamDef::value("ip", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let ip = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'ip'".to_string())?;

            let address = ip.parse().map_err(|_| "Ожидается IP-адрес".to_owned())?;
            dns_lookup::lookup_addr(&address)
                .map(Value::String)
                .map_err(|e| format!("Ошибка обратного поиска {ip}: {e}"))
        })
}

// ========================= URL =========================

/// url_кодирование(строка) → лит
pub fn url_encode_fn() -> LibFunctionDef {
    LibFunctionDef::new("url_кодирование")
        .with_aliases(vec![Arc::from("url_encode"), Arc::from("urlencode")])
        .with_description("URL-кодирование строки (percent-encoding)")
        .with_param(LibParamDef::value("строка", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let s = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент".to_string())?;

            let mut encoded = String::new();
            for byte in s.bytes() {
                match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        encoded.push(byte as char);
                    }
                    _ => {
                        encoded.push_str(&format!("%{:02X}", byte));
                    }
                }
            }
            Ok(Value::String(encoded))
        })
}

/// url_декодирование(строка) → лит
pub fn url_decode_fn() -> LibFunctionDef {
    LibFunctionDef::new("url_декодирование")
        .with_aliases(vec![Arc::from("url_decode"), Arc::from("urldecode")])
        .with_description("Декодирование URL-строки (percent-decoding)")
        .with_param(LibParamDef::value("строка", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let s = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент".to_string())?;

            let mut decoded = Vec::new();
            let bytes = s.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%'
                    && i + 2 < bytes.len()
                    && let Ok(byte) =
                        u8::from_str_radix(&String::from_utf8_lossy(&bytes[i + 1..i + 3]), 16)
                {
                    decoded.push(byte);
                    i += 3;
                    continue;
                }
                if bytes[i] == b'+' {
                    decoded.push(b' ');
                } else {
                    decoded.push(bytes[i]);
                }
                i += 1;
            }
            let result = String::from_utf8_lossy(&decoded).into_owned();
            Ok(Value::String(result))
        })
}

/// url_разбор(url) → Мап
pub fn url_parse_fn() -> LibFunctionDef {
    LibFunctionDef::new("url_разбор")
        .with_aliases(vec![Arc::from("url_parse"), Arc::from("parse_url")])
        .with_description("Разбирает URL на компоненты: scheme, host, port, path, query, fragment")
        .with_param(LibParamDef::value("url", TypeKind::String))
        .returns(TypeKind::Map(
            Box::new(TypeKind::String),
            Box::new(TypeKind::String),
        ))
        .as_pure()
        .with_handler(|args| {
            let url = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'url'".to_string())?;
            let url_str = url.as_str();

            let mut entries = std::collections::BTreeMap::new();

            // Scheme
            let (scheme, rest) = if let Some(idx) = url_str.find("://") {
                (&url_str[..idx], &url_str[idx + 3..])
            } else {
                ("http", url_str)
            };
            entries.insert(
                Value::String("scheme".to_string()),
                Value::String(scheme.to_string()),
            );

            // Fragment
            let (rest, fragment) = if let Some(idx) = rest.find('#') {
                (&rest[..idx], &rest[idx + 1..])
            } else {
                (rest, "")
            };
            entries.insert(
                Value::String("fragment".to_string()),
                Value::String(fragment.to_string()),
            );

            // Query
            let (rest, query) = if let Some(idx) = rest.find('?') {
                (&rest[..idx], &rest[idx + 1..])
            } else {
                (rest, "")
            };
            entries.insert(
                Value::String("query".to_string()),
                Value::String(query.to_string()),
            );

            // Path
            let (host_port, path) = if let Some(idx) = rest.find('/') {
                (&rest[..idx], &rest[idx..])
            } else {
                (rest, "/")
            };
            entries.insert(
                Value::String("path".to_string()),
                Value::String(path.to_string()),
            );

            // Host and port
            let (host, port) = if let Some(idx) = host_port.rfind(':') {
                (&host_port[..idx], &host_port[idx + 1..])
            } else {
                (host_port, if scheme == "https" { "443" } else { "80" })
            };
            entries.insert(
                Value::String("host".to_string()),
                Value::String(host.to_string()),
            );
            entries.insert(
                Value::String("port".to_string()),
                Value::String(port.to_string()),
            );

            Ok(Value::Map(entries))
        })
}

// ========================= Base64 =========================

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode_bytes(input: &[u8]) -> String {
    let mut output = String::new();
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };

        let triple = (b0 << 16) | (b1 << 8) | b2;

        output.push(BASE64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        output.push(BASE64_TABLE[((triple >> 12) & 0x3F) as usize] as char);

        if i + 1 < input.len() {
            output.push(BASE64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            output.push('=');
        }
        if i + 2 < input.len() {
            output.push(BASE64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            output.push('=');
        }
        i += 3;
    }
    output
}

fn base64_decode_byte(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode_bytes(input: &str) -> Result<Vec<u8>, String> {
    let input = input.trim_end_matches('=');
    let bytes = input.as_bytes();
    let mut output = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = base64_decode_byte(bytes[i]).ok_or("Некорректный Base64")?;
        let b1 = if i + 1 < bytes.len() {
            base64_decode_byte(bytes[i + 1]).ok_or("Некорректный Base64")?
        } else {
            0
        };
        let b2 = if i + 2 < bytes.len() {
            base64_decode_byte(bytes[i + 2]).ok_or("Некорректный Base64")?
        } else {
            0
        };
        let b3 = if i + 3 < bytes.len() {
            base64_decode_byte(bytes[i + 3]).ok_or("Некорректный Base64")?
        } else {
            0
        };

        let triple = (b0 << 18) | (b1 << 12) | (b2 << 6) | b3;

        output.push(((triple >> 16) & 0xFF) as u8);
        if i + 2 < bytes.len() {
            output.push(((triple >> 8) & 0xFF) as u8);
        }
        if i + 3 < bytes.len() {
            output.push((triple & 0xFF) as u8);
        }
        i += 4;
    }
    Ok(output)
}

/// base64_кодирование(строка) → лит
pub fn base64_encode_fn() -> LibFunctionDef {
    LibFunctionDef::new("base64_кодирование")
        .with_aliases(vec![Arc::from("base64_encode"), Arc::from("btoa")])
        .with_description("Кодирует строку в Base64")
        .with_param(LibParamDef::value("строка", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let s = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент".to_string())?;
            let encoded = base64_encode_bytes(s.as_bytes());
            Ok(Value::String(encoded))
        })
}

/// base64_декодирование(строка) → лит
pub fn base64_decode_fn() -> LibFunctionDef {
    LibFunctionDef::new("base64_декодирование")
        .with_aliases(vec![Arc::from("base64_decode"), Arc::from("atob")])
        .with_description("Декодирует строку из Base64")
        .with_param(LibParamDef::value("строка", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let s = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент".to_string())?;
            let decoded = base64_decode_bytes(s.as_str())?;
            let result = String::from_utf8(decoded)
                .map_err(|_| "Декодированные данные не являются UTF-8".to_string())?;
            Ok(Value::String(result))
        })
}

// ========================= JSON =========================
/// Strict scalar readers share JSON Pointer semantics with json_type.
pub fn json_fields() -> [LibFunctionDef; 4] {
    use serde_json::Value as Json;

    fn reader(
        name: &str,
        alias: &str,
        kind: TypeKind,
        read: fn(&Json) -> Option<Value>,
    ) -> LibFunctionDef {
        LibFunctionDef::new(name)
            .with_aliases(vec![Arc::from(alias)])
            .with_description(
                "Значение по JSON Pointer или заданная замена при ошибке или несовпадении типа",
            )
            .with_param(LibParamDef::value("текст", TypeKind::String))
            .with_param(LibParamDef::value("путь", TypeKind::String))
            .with_param(LibParamDef::value("замена", kind.clone()))
            .returns(kind)
            .as_pure()
            .with_handler(move |args| {
                let [Value::String(input), Value::String(path), fallback] = args else {
                    return Err("Ожидаются текст JSON, указатель и замена".into());
                };
                Ok(serde_json::from_str::<Json>(input)
                    .ok()
                    .and_then(|root| root.pointer(path).and_then(read))
                    .unwrap_or_else(|| fallback.clone()))
            })
    }

    [
        reader("json_цел", "json_int", TypeKind::Int64, |v| {
            v.as_i64().map(Value::from)
        }),
        reader("json_вещ", "json_float", TypeKind::Float64, |v| {
            v.as_f64().map(Value::from)
        }),
        reader("json_лог", "json_bool", TypeKind::Bool, |v| {
            v.as_bool().map(Value::from)
        }),
        reader("json_лит", "json_text", TypeKind::String, |v| {
            v.as_str().map(|s| Value::String(s.to_owned()))
        }),
    ]
}

fn decode_json(input: serde_json::Value) -> Result<Value, String> {
    use serde_json::Value as Json;
    Ok(match input {
        Json::Null => Value::Null,
        Json::Bool(b) => b.into(),
        Json::String(s) => s.into(),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into()
            } else if let Some(i) = n.as_u64() {
                i.into()
            } else {
                n.as_f64().ok_or("Неверное число JSON")?.into()
            }
        }
        Json::Array(items) => Value::Array(
            items
                .into_iter()
                .map(decode_json)
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(entries) => Value::Map(
            entries
                .into_iter()
                .map(|(k, v)| Ok((Value::String(k), decode_json(v)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

fn value_to_json(val: &Value) -> Result<String, String> {
    match val {
        Value::Null => Ok("null".into()),
        Value::Boolean(b) => Ok(b.to_string()),
        Value::Number(n) => {
            let text = n.to_string();
            if serde_json::from_str::<serde_json::Number>(&text).is_err() {
                return Err("Число не представимо в JSON".into());
            }
            Ok(text)
        }
        Value::String(s) => serde_json::to_string(s).map_err(|e| e.to_string()),
        Value::Char(c) => serde_json::to_string(c).map_err(|e| e.to_string()),
        Value::Array(arr) => Ok(format!(
            "[{}]",
            arr.iter()
                .map(value_to_json)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        )),
        Value::Map(entries) => {
            let fields = entries
                .iter()
                .map(|(k, v)| {
                    if !matches!(k, Value::String(_) | Value::Char(_)) {
                        return Err("Ключ JSON должен быть строкой".into());
                    }
                    Ok(format!("{}:{}", value_to_json(k)?, value_to_json(v)?))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(format!("{{{}}}", fields.join(",")))
        }
        _ => Err("Тип не представим в JSON".into()),
    }
}

/// Validate with the same number and recursion limits as json_parse.
pub fn json_valid_fn() -> LibFunctionDef {
    LibFunctionDef::new("json_корректен")
        .with_aliases(vec![Arc::from("json_valid")])
        .with_description("Проверяет, содержит ли строка одно значение JSON")
        .with_param(LibParamDef::value("текст", TypeKind::String))
        .returns(TypeKind::Bool)
        .as_pure()
        .with_handler(|args| {
            let [Value::String(input)] = args else {
                return Err("Ожидается строка".into());
            };
            Ok(serde_json::from_str::<serde_json::Value>(input)
                .is_ok()
                .into())
        })
}

pub fn json_type_fn() -> LibFunctionDef {
    use serde_json::Value as Json;
    LibFunctionDef::new("json_тип")
        .with_aliases(vec![Arc::from("json_type")])
        .with_description("Тип значения по JSON Pointer или пустая строка при ошибке")
        .with_param(LibParamDef::value("текст", TypeKind::String))
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let [Value::String(input), Value::String(path)] = args else {
                return Err("Ожидаются две строки".into());
            };
            let json = serde_json::from_str::<Json>(input).ok();
            let kind = match json.as_ref().and_then(|v| v.pointer(path)) {
                Some(Json::Null) => "null",
                Some(Json::Bool(_)) => "boolean",
                Some(Json::Number(_)) => "number",
                Some(Json::String(_)) => "string",
                Some(Json::Array(_)) => "array",
                Some(Json::Object(_)) => "object",
                None => "",
            };
            Ok(Value::String(kind.into()))
        })
}

/// Return a JSON fragment, preserving the distinction between null and missing.
pub fn json_pointer_fn() -> LibFunctionDef {
    LibFunctionDef::new("json_указатель")
        .with_aliases(vec![Arc::from("json_pointer")])
        .with_description("JSON Pointer: фрагмент JSON или пустая строка при ошибке")
        .with_param(LibParamDef::value("текст", TypeKind::String))
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let [Value::String(input), Value::String(path)] = args else {
                return Err("Ожидаются две строки".into());
            };
            let json = serde_json::from_str::<serde_json::Value>(input).ok();
            Ok(fragment(json.as_ref(), path))
        })
}

fn fragment(root: Option<&serde_json::Value>, path: &str) -> Value {
    Value::String(
        root.and_then(|v| v.pointer(path))
            .map(|v| v.to_string())
            .unwrap_or_default(),
    )
}

/// Resolve all paths against one parse without retaining request data.
pub fn json_pointers_fn() -> LibFunctionDef {
    let strings = TypeKind::Array(Box::new(TypeKind::String));
    LibFunctionDef::new("json_указатели")
        .with_aliases(vec![Arc::from("json_pointers")])
        .with_description("Фрагменты JSON в порядке указателей за один разбор документа")
        .with_param(LibParamDef::value("текст", TypeKind::String))
        .with_param(LibParamDef::value("пути", strings.clone()))
        .returns(strings)
        .as_pure()
        .with_handler(|args| {
            let [Value::String(input), Value::Array(paths)] = args else {
                return Err("Ожидаются текст JSON и таблица путей".into());
            };
            if paths.is_empty() {
                return Ok(Value::Array(Vec::new()));
            }
            let root = serde_json::from_str::<serde_json::Value>(input).ok();
            let mut results = Vec::with_capacity(paths.len());
            for path in paths {
                let Value::String(path) = path else {
                    return Err("Каждый путь JSON должен быть строкой".into());
                };
                results.push(fragment(root.as_ref(), path));
            }
            Ok(Value::Array(results))
        })
}

/// json_разбор(строка) → значение
pub fn json_parse_fn() -> LibFunctionDef {
    LibFunctionDef::new("json_разбор")
        .with_aliases(vec![Arc::from("json_parse"), Arc::from("JSON_parse")])
        .with_description("Разбирает JSON-строку в значение КуМира")
        .with_param(LibParamDef::value("строка", TypeKind::String))
        .returns(TypeKind::Any)
        .as_pure()
        .with_handler(|args| {
            let s = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент".to_string())?;
            decode_json(serde_json::from_str(&s).map_err(|e| e.to_string())?)
        })
}

/// json_строка(значение) → лит
pub fn json_stringify_fn() -> LibFunctionDef {
    LibFunctionDef::new("json_строка")
        .with_aliases(vec![
            Arc::from("json_stringify"),
            Arc::from("JSON_stringify"),
        ])
        .with_description("Преобразует значение КуМира в JSON-строку")
        .with_param(LibParamDef::value("значение", TypeKind::Any))
        .returns(TypeKind::String)
        .as_pure()
        .with_handler(|args| {
            let val = args
                .first()
                .ok_or_else(|| "Ожидается аргумент 'значение'".to_string())?;
            let json = value_to_json(val)?;
            Ok(Value::String(json))
        })
}

// ========================= Локальный IP =========================

/// локальный_ip() → лит
pub fn local_ip_fn() -> LibFunctionDef {
    LibFunctionDef::new("локальный_ip")
        .with_aliases(vec![Arc::from("local_ip"), Arc::from("my_ip")])
        .with_description("Возвращает предполагаемый локальный IP-адрес машины")
        .returns(TypeKind::String)
        .with_handler(|_args| {
            // Способ без внешних библиотек: подключаемся к public DNS и смотрим local_addr
            match std::net::UdpSocket::bind("0.0.0.0:0") {
                Ok(socket) => {
                    let _ = socket.connect("8.8.8.8:80");
                    match socket.local_addr() {
                        Ok(addr) => Ok(Value::String(addr.ip().to_string())),
                        Err(_) => Ok(Value::String("127.0.0.1".to_string())),
                    }
                }
                Err(_) => Ok(Value::String("127.0.0.1".to_string())),
            }
        })
}

#[cfg(test)]
mod json_tests {
    use super::*;

    #[test]
    fn unicode_and_controls_round_trip() {
        let parse = json_parse_fn();
        let original = parse
            .call(&[r#"{"s":"\uD83E\uDD80\u0000","n":[null,true,1]}"#.into()])
            .unwrap();
        assert_eq!(original.get_by_key(&"s".into()), Some(&Value::from("🦀\0")));
        let encoded = json_stringify_fn()
            .call(std::slice::from_ref(&original))
            .unwrap();
        assert_eq!(parse.call(&[encoded]).unwrap(), original);
        for bad in ["true false", "[1,]", "01", r#""\uDEAD""#] {
            assert!(parse.call(&[bad.into()]).is_err());
        }
        assert!(json_stringify_fn().call(&[Value::from(f64::NAN)]).is_err());
    }

    #[test]
    fn batch_matches_individual_pointers() {
        let batch = json_pointers_fn();
        let single = json_pointer_fn();
        for input in [r#"{"a/b":[null,"я"],"~":true}"#, "bad"] {
            let paths = ["", "/a~1b/1", "/~0", "/missing", "/a~1b/0", "/~0"];
            let expected = paths
                .iter()
                .map(|path| single.call(&[input.into(), (*path).into()]).unwrap())
                .collect();
            let args = [
                input.into(),
                Value::Array(paths.into_iter().map(Value::from).collect()),
            ];
            assert_eq!(batch.call(&args).unwrap(), Value::Array(expected));
        }
        assert_eq!(
            batch.call(&["{}".into(), Value::Array(vec![])]).unwrap(),
            Value::Array(vec![])
        );
        assert!(
            batch
                .call(&["{}".into(), Value::Array(vec![Value::Null])])
                .is_err()
        );
    }

    #[test]
    fn pointer_distinguishes_missing_from_null() {
        let input = Value::from(r#"{"a/b":[null,"я"]}"#);
        for (path, want) in [("/a~1b/0", "null"), ("/a~1b/1", r#""я""#), ("/missing", "")] {
            assert_eq!(
                json_pointer_fn()
                    .call(&[input.clone(), path.into()])
                    .unwrap(),
                Value::from(want)
            );
        }
    }
}
