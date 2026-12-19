//! TCP operations: connecting, sending, receiving, listening.

use super::sockets::{accept, connect};
use std::io::{Read, Write};
use std::sync::Arc;

use crate::types::library::{LibFunctionDef, LibParamDef};
use crate::types::value::{TypeKind, Value};

/// tcp_подключение(адрес) → лит
pub fn tcp_connect_fn() -> LibFunctionDef {
    LibFunctionDef::new("tcp_подключение")
        .with_aliases(vec![Arc::from("tcp_connect")])
        .with_description("Подключается к TCP-серверу и возвращает адреса проверки соединения")
        .with_param(LibParamDef::value("адрес", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let addr = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'адрес' (host:port)".to_string())?;
            let stream = connect(&addr)?;
            let local = stream
                .local_addr()
                .map(|a| a.to_string())
                .unwrap_or_default();
            let peer = stream
                .peer_addr()
                .map(|a| a.to_string())
                .unwrap_or_default();

            // Одноразовая проверка. Для постоянного соединения есть tcp_открыть.
            drop(stream);
            Ok(Value::String(format!("{}→{}", local, peer)))
        })
}

/// tcp_отправить(адрес, данные) → цел
pub fn tcp_send_fn() -> LibFunctionDef {
    LibFunctionDef::new("tcp_отправить")
        .with_aliases(vec![Arc::from("tcp_send")])
        .with_description("Отправляет данные по TCP и возвращает количество отправленных байтов")
        .with_param(LibParamDef::value("адрес", TypeKind::String))
        .with_param(LibParamDef::value("данные", TypeKind::String))
        .returns(TypeKind::Int64)
        .with_handler(|args| {
            let addr = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'адрес'".to_string())?;
            let data = args
                .get(1)
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'данные'".to_string())?;

            let mut stream = connect(&addr)?;
            stream
                .write_all(data.as_bytes())
                .map_err(|e| format!("Ошибка отправки: {e}"))?;
            Ok((data.len() as i64).into())
        })
}

/// tcp_получить(адрес) → лит
pub fn tcp_receive_fn() -> LibFunctionDef {
    LibFunctionDef::new("tcp_получить")
        .with_aliases(vec![Arc::from("tcp_receive"), Arc::from("tcp_recv")])
        .with_description("Подключается к TCP-серверу и читает ответ")
        .with_param(LibParamDef::value("адрес", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let addr = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'адрес'".to_string())?;

            let mut stream = connect(&addr)?;
            let mut buffer = vec![0u8; 65536];
            let n = stream
                .read(&mut buffer)
                .map_err(|e| format!("Ошибка чтения: {}", e))?;

            let response = String::from_utf8_lossy(&buffer[..n]).into_owned();
            Ok(Value::String(response))
        })
}

/// tcp_слушать(адрес) → лит
pub fn tcp_listen_fn() -> LibFunctionDef {
    LibFunctionDef::new("tcp_слушать")
        .with_aliases(vec![Arc::from("tcp_listen")])
        .with_description("Слушает TCP-порт, принимает одно соединение и читает данные")
        .with_param(LibParamDef::value("адрес", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let addr = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'адрес' (host:port)".to_string())?;

            let listener = std::net::TcpListener::bind(addr.as_str())
                .map_err(|e| format!("Ошибка привязки к '{}': {}", addr, e))?;

            let mut stream = accept(&listener)?;
            let peer = stream.peer_addr().map_err(|e| e.to_string())?;
            let mut buffer = vec![0u8; 65536];
            let n = stream.read(&mut buffer).map_err(|e| e.to_string())?;
            let data = String::from_utf8_lossy(&buffer[..n]).to_string();

            Ok(Value::String(format!("от {}: {}", peer, data)))
        })
}
