//! File read/write functions.

use std::sync::Arc;

use crate::types::library::{LibFunctionDef, LibParamDef};
use crate::types::{TypeKind, Value};

/// чтение_текста(путь) → лит
pub fn read_text_fn() -> LibFunctionDef {
    LibFunctionDef::new("чтение_текста")
        .with_aliases(vec![Arc::from("read_text"), Arc::from("прочитать_файл")])
        .with_description("Читает текстовый файл целиком и возвращает строку")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let content = std::fs::read_to_string(path.as_str())
                .map_err(|e| format!("Ошибка чтения файла '{}': {}", path, e))?;
            Ok(Value::String(content))
        })
}

/// A caller-supplied fallback lets long-running services handle read errors.
pub fn read_text_or_fn() -> LibFunctionDef {
    LibFunctionDef::new("чтение_текста_или")
        .with_aliases(vec![Arc::from("read_text_or")])
        .with_description("Возвращает запасной текст при ошибке чтения UTF-8")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value("замена", TypeKind::String))
        .returns(TypeKind::String)
        .with_handler(|args| {
            let [Value::String(path), Value::String(fallback)] = args else {
                return Err("Нужны путь и замена".into());
            };
            Ok(Value::String(
                std::fs::read_to_string(path).unwrap_or_else(|_| fallback.clone()),
            ))
        })
}

/// чтение_строк(путь) → `[лит]`
pub fn read_lines_fn() -> LibFunctionDef {
    LibFunctionDef::new("чтение_строк")
        .with_aliases(vec![Arc::from("read_lines"), Arc::from("прочитать_строки")])
        .with_description("Читает файл и возвращает массив строк")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .returns(TypeKind::Array(Box::new(TypeKind::String)))
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let content = std::fs::read_to_string(path.as_str())
                .map_err(|e| format!("Ошибка чтения файла '{}': {}", path, e))?;
            let lines: Vec<Value> = content
                .lines()
                .map(|l| Value::String(l.to_string()))
                .collect();
            Ok(Value::Array(lines))
        })
}

/// запись_текста(путь, содержимое)
pub fn write_text_fn() -> LibFunctionDef {
    LibFunctionDef::new("запись_текста")
        .with_aliases(vec![Arc::from("write_text"), Arc::from("записать_файл")])
        .with_description("Записывает строку в файл (перезаписывает)")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value("содержимое", TypeKind::String))
        .as_procedure()
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let content = args
                .get(1)
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'содержимое'".to_string())?;
            std::fs::write(path.as_str(), content.as_bytes())
                .map_err(|e| format!("Ошибка записи файла '{}': {}", path, e))?;
            Ok(Value::Null)
        })
}

/// дозапись_текста(путь, содержимое)
pub fn append_text_fn() -> LibFunctionDef {
    use std::io::Write;
    LibFunctionDef::new("дозапись_текста")
        .with_aliases(vec![Arc::from("append_text"), Arc::from("дописать_файл")])
        .with_description("Дозаписывает строку в конец файла")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value("содержимое", TypeKind::String))
        .as_procedure()
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let content = args
                .get(1)
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'содержимое'".to_string())?;
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(path.as_str())
                .map_err(|e| format!("Ошибка открытия '{}': {}", path, e))?;
            file.write_all(content.as_bytes())
                .map_err(|e| format!("Ошибка дозаписи в '{}': {}", path, e))?;
            Ok(Value::Null)
        })
}

/// чтение_байтов(путь) → `[цел]`
pub fn read_bytes_fn() -> LibFunctionDef {
    LibFunctionDef::new("чтение_байтов")
        .with_aliases(vec![Arc::from("read_bytes"), Arc::from("прочитать_байты")])
        .with_description("Читает файл как массив байтов")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .returns(TypeKind::Array(Box::new(TypeKind::Int64)))
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let bytes = std::fs::read(path.as_str())
                .map_err(|e| format!("Ошибка чтения файла '{}': {}", path, e))?;
            let values: Vec<Value> = bytes
                .iter()
                .map(|&b| Value::Number(crate::types::Number::I64(b as i64)))
                .collect();
            Ok(Value::Array(values))
        })
}

/// запись_байтов(путь, байты)
pub fn write_bytes_fn() -> LibFunctionDef {
    LibFunctionDef::new("запись_байтов")
        .with_aliases(vec![Arc::from("write_bytes"), Arc::from("записать_байты")])
        .with_description("Записывает буфер или массив целых от 0 до 255 в файл")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value(
            "байты",
            TypeKind::Array(Box::new(TypeKind::Int64)),
        ))
        .as_procedure()
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let bytes = args
                .get(1)
                .ok_or("Ожидается массив байтов")?
                .checked_bytes()?;
            std::fs::write(path.as_str(), &bytes)
                .map_err(|e| format!("Ошибка записи файла '{}': {}", path, e))?;
            Ok(Value::Null)
        })
}

/// запись_строк(путь, строки)
pub fn write_lines_fn() -> LibFunctionDef {
    LibFunctionDef::new("запись_строк")
        .with_aliases(vec![Arc::from("write_lines"), Arc::from("записать_строки")])
        .with_description("Записывает массив строк в файл (каждая строка на новой строке)")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value(
            "строки",
            TypeKind::Array(Box::new(TypeKind::String)),
        ))
        .as_procedure()
        .with_handler(|args| {
            let path = args
                .first()
                .and_then(|v| v.as_string())
                .ok_or_else(|| "Ожидается строковый аргумент 'путь'".to_string())?;
            let arr = args
                .get(1)
                .and_then(|v| v.as_array())
                .ok_or_else(|| "Ожидается массив строк".to_string())?;
            let lines: Vec<String> = arr
                .iter()
                .map(|v| v.as_string().unwrap_or_default())
                .collect();
            let content = lines.join("\n");
            std::fs::write(path.as_str(), content.as_bytes())
                .map_err(|e| format!("Ошибка записи файла '{}': {}", path, e))?;
            Ok(Value::Null)
        })
}

/// Replace a text file only after the complete write succeeds. The temporary
/// file must be on the same filesystem as the destination.
pub fn atomic_text_fn() -> LibFunctionDef {
    use std::{io::Write, path::Path};
    LibFunctionDef::new("запись_атомарно")
        .with_aliases(vec![Arc::from("atomic_write_text")])
        .with_description("Атомарная замена текстового файла, нет при ошибке записи")
        .with_param(LibParamDef::value("путь", TypeKind::String))
        .with_param(LibParamDef::value("текст", TypeKind::String))
        .returns(TypeKind::Bool)
        .with_handler(|args| {
            let [Value::String(path), Value::String(text)] = args else {
                return Err("Нужны путь и текст".into());
            };
            let path = Path::new(path);
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let save = || -> std::io::Result<()> {
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                file.write_all(text.as_bytes())?;
                file.as_file().sync_all()?;
                file.persist(path)?;
                Ok(())
            };
            Ok(save().is_ok().into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_writes_validate_before_replacing_file() {
        let path = std::env::temp_dir().join(format!("kumir-bytes-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let file = path.join("bytes");
        let name = Value::from(file.to_str().unwrap());
        let write = write_bytes_fn();
        write
            .call(&[name.clone(), Value::Array(vec![0i64.into(), 255i64.into()])])
            .unwrap();
        for invalid in [(-1i64).into(), 256i64.into(), 1.5f64.into(), true.into()] {
            assert!(
                write
                    .call(&[name.clone(), Value::Array(vec![invalid])])
                    .is_err()
            );
            assert_eq!(std::fs::read(&file).unwrap(), [0, 255]);
        }
        write
            .call(&[name.clone(), Value::Bytes(vec![128, 0])])
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), [128, 0]);
        std::fs::remove_dir_all(path).unwrap();
    }
}
