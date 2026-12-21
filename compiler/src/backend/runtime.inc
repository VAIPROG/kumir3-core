use shared::types::Value;
thread_local! {
    static LIBRARIES: Vec<shared::types::library::LibraryDef> = shared::libraries::registry::builtins();
}

fn library_error(symbol: &str, message: &str) -> ! {
    eprintln!("{}: {}", symbol, message);
    std::process::exit(1)
}

pub fn library_call(symbol: &str, args: &[Value]) -> Value {
    let (lib, name) = symbol.split_once("::").expect("library symbol");
    if lib == "core" {
        return match (name, args) {
            ("bytes", [Value::String(text)]) => Value::Bytes(text.as_bytes().to_vec()),
            ("bytes", [v]) => Value::Bytes(v.checked_bytes()
                .unwrap_or_else(|e| library_error(symbol, &e)).into_owned()),
            ("text", [Value::Bytes(data)]) => Value::String(String::from_utf8_lossy(data).into_owned()),
            ("len", [Value::String(text)]) => Value::from(text.chars().count() as i64),
            ("len", [v]) => Value::from(v.len().unwrap_or_else(|| library_error(symbol, "Нет длины")) as i64),
            _ => library_error(symbol, "Неверные аргументы"),
        };
    }
    LIBRARIES.with(|libs| {
        let f = libs.iter().find(|l| l.id.as_ref() == lib)
            .and_then(|l| l.find_function(name))
            .unwrap_or_else(|| library_error(symbol, "Нет обработчика"));
        f.call(args).unwrap_or_else(|error| library_error(symbol, &error))
    })
}

fn table_index(index: i64, len: usize) -> usize {
    usize::try_from(index).ok().filter(|&i| i < len).unwrap_or_else(|| {
        library_error("таблица", &format!("Индекс {index} вне границ таблицы длины {len}"))
    })
}

pub fn table_read(table: &Value, index: i64) -> Value {
    let Value::Array(row) = table else { library_error("таблица", "Ожидается таблица") };
    row[table_index(index, row.len())].clone()
}

pub fn table_write(mut table: &mut Value, indices: &[i64], value: Value) {
    for &index in indices {
        let Value::Array(row) = table else { library_error("таблица", "Ожидается таблица") };
        let i = table_index(index, row.len());
        table = &mut row[i];
    }
    *table = value;
}
