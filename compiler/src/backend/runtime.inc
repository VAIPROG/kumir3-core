use shared::types::Value;
thread_local! {
    static LIBRARIES: Vec<shared::types::library::LibraryDef> = shared::libraries::registry::builtins();
}

fn library_error(symbol: &str, message: &str) -> ! {
    shared::runtime::tasks::fail(format!("{symbol}: {message}"))
}

pub fn library_call(symbol: &str, args: &[Value]) -> Value {
    let (lib, name) = symbol.split_once("::").expect("library symbol");
    if lib == "core" {
        if let Some(op) = name.strip_prefix("math_") {
            return shared::math::builtins::call(op, args).unwrap_or_else(|e| library_error(symbol, &e.msg()));
        }
        use shared::strings::StringOperations as Strings;
        use Value::{String as Text, Array, Char};
        let integer = |v: &Value| v.as_int().unwrap_or_else(|| library_error(symbol, "Ожидается целое"));
        let checked = |r: shared::strings::StringResult<String>| Text(r.unwrap_or_else(|e| library_error(symbol, &e.msg())));
        return match (name, args) {
            ("pair", [a,b]) => Value::Pair(Box::new(a.clone()), Box::new(b.clone())),
            ("triple", [a,b,c]) => Value::Triple(Box::new(a.clone()), Box::new(b.clone()), Box::new(c.clone())),
            ("tuple", values) => Value::Tuple(values.to_vec()),
            ("error", [message, rest @ ..]) => Value::error(message.to_string(), rest.first().map(ToString::to_string).unwrap_or_else(|| "ошибка".into())),
            ("some", [v]) => Value::Option(Box::new(Some(v.clone()))),
            ("is_some", [Value::Option(v)]) => Value::Boolean(v.is_some()),
            ("unwrap", [Value::Option(v)]) => v.as_ref().clone().unwrap_or_else(|| library_error(symbol, "Попытка извлечь значение из пустой опции")),
            ("array", values) => Array(values.to_vec()),
            ("to_string", [x]) => Text(x.to_string()),
            ("to_bool", [x]) => Value::Boolean(x.is_truthy()),
            ("is_null", [x]) => Value::Boolean(x.is_null() || x.is_undefined()),
            ("to_int", [x]) => Value::from(x.as_int()
                .or_else(|| x.as_bool().map(i64::from))
                .or_else(|| x.as_str()?.parse().ok())
                .unwrap_or_else(|| library_error(symbol, "Ожидается целое"))),
            ("to_float", [x]) => Value::from(x.as_float()
                .or_else(|| x.as_str()?.parse().ok())
                .unwrap_or_else(|| library_error(symbol, "Ожидается число"))),
            ("stderr", values) => {
                eprintln!("{}", values.iter().map(ToString::to_string).collect::<String>());
                Value::Null
            }
            ("write" | "writeln", values) => {
                for (i,value) in values.iter().enumerate() {
                    if i != 0 { print!(" "); }
                    print!("{value}");
                }
                if name == "writeln" { println!(); }
                Value::Null
            }
            ("newline", []) => Text("\n".to_owned()),
            ("time", []) => Value::from(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()),
            ("sleep", [ms]) => {
                let millis = u64::try_from(integer(ms)).unwrap_or_else(|_| library_error(symbol, "Пауза не может быть отрицательной"));
                std::thread::sleep(std::time::Duration::from_millis(millis));
                Value::Null
            }
            ("is_number", [x]) => Value::Boolean(x.is_number()),
            ("is_string", [x]) => Value::Boolean(x.is_string()),
            ("is_array", [x]) => Value::Boolean(x.is_array()),
            ("type_of", [x]) => Text(x.builtin_type_name().to_owned()),
            ("array_len", [Array(items)]) => Value::from(items.len() as i64),
            ("empty", [Text(s)]) => Value::from(s.is_empty()),
            ("reverse", [Text(s)]) => Text(Strings::reverse(s)),
            ("unique", [Array(items)]) => shared::collections::unique(items),
            ("sort", [Array(items)]) => shared::collections::sorted(items),
            ("reverse", [Array(items)]) => Array(items.iter().rev().cloned().collect()),
            ("first" | "last", [Text(s)]) => {
                let ch = if name == "first" { s.chars().next() } else { s.chars().next_back() };
                Char(ch.unwrap_or_else(|| library_error(symbol, "Строка пуста")))
            }
            ("empty", [Array(items)]) => Value::from(items.is_empty()),
            ("push", [Array(items), item]) => {
                let mut result = Vec::with_capacity(items.len()+1);
                result.extend_from_slice(items);
                result.push(item.clone());
                Array(result)
            }
            ("first" | "last" | "pop", [Array(items)]) => {
                let item = if name == "first" { items.first() } else { items.last() };
                item.cloned().unwrap_or_else(|| library_error(symbol, "Массив пуст"))
            }
            ("sum" | "avg", [Array(items)]) => {
                if name == "avg" && items.is_empty() {
                    library_error(symbol, "Массив пуст");
                }
                let sum = items.iter().map(|v| v.as_float()
                    .unwrap_or_else(|| library_error(symbol, "Ожидается число"))).sum::<f64>();
                Value::from(if name == "avg" { sum / items.len() as f64 } else { sum })
            }
            ("chr", [n]) => Char(Strings::char_from_unicode(integer(n)).unwrap_or_else(|e| library_error(symbol, &e.msg()))),
            ("ord", [Char(c)]) => Value::from(*c as i64),
            ("ord", [Text(s)]) if s.chars().count() == 1 => Value::from(s.chars().next().unwrap() as i64),
            ("substring", [Text(s), i]) => checked(Strings::substring(s, integer(i), i64::MAX)),
            ("substring", [Text(s), i, n]) => checked(Strings::substring(s, integer(i), integer(n))),
            ("upper", [Text(s)]) => Text(s.to_uppercase()),
            ("lower", [Text(s)]) => Text(s.to_lowercase()),
            ("trim", [Text(s)]) => Text(s.trim().to_owned()),
            ("replace", [Text(s), Text(from), Text(to)]) => Text(s.replace(from, to)),
            ("left", [Text(s), n]) => checked(Strings::left(s, integer(n))),
            ("right", [Text(s), n]) => checked(Strings::right(s, integer(n))),
            ("repeat", [Text(s), n]) => checked(Strings::repeat(s, integer(n))),
            ("split", [Text(s), Text(sep)]) => Array(s.split(sep).map(Value::from).collect()),
            ("join", [Array(items), Text(sep)]) => Text(Strings::join_values(items, sep)),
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

pub fn present_value(value: Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::Option(item) => *item,
        other => Some(other),
    }
}

pub fn object_field(value: &Value, field: &str) -> Value {
    match value {
        Value::Object { fields, .. } => fields.get(field).cloned().unwrap_or_else(|| library_error(field, "Нет поля")),
        other => safe_field(other.clone(), field),
    }
}

pub fn safe_field(value: Value, field: &str) -> Value {
    match (value, field) {
        (Value::Object { mut fields, .. }, _) => fields.remove(field).unwrap_or_else(|| library_error(field, "Нет поля")),
        (Value::Pair(a, _) | Value::Triple(a, _, _), "первый" | "first" | "a") => *a,
        (Value::Pair(_, b) | Value::Triple(_, b, _), "второй" | "second" | "b") => *b,
        (Value::Triple(_, _, c), "третий" | "third" | "c") => *c,
        (object, _) => object.get_by_key(&Value::from(field)).cloned()
            .unwrap_or_else(|| library_error(field, "Нет поля")),
    }
}

pub fn read_key(value:&Value, key:Value)->Value{
    if let (Value::Array(_),Some(i))=(value,key.as_int()){return table_read(value,i)}
    value.get_by_key(&key).unwrap_or_else(||library_error("словарь","Ключ не найден")).clone()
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

pub fn real_div(a: shared::f128::F128, b: shared::f128::F128) -> shared::f128::F128 {
    if b.is_zero() {
        library_error("/", "Деление на ноль");
    }
    a / b
}

use shared::runtime::tasks::{Queue, Task};
thread_local! {
    static TASKS: std::cell::RefCell<Queue<()>> = std::cell::RefCell::default();
}

#[allow(dead_code)]
fn enqueue<T: Send + Sync + 'static>(run: impl FnOnce(&mut ()) -> T + Send + Sync + 'static) -> Task<T> {
    TASKS.with_borrow_mut(|queue| queue.submit(run))
        .unwrap_or_else(|err| library_error("запустить", err))
}

#[allow(dead_code)]
fn wait_for<T: Clone>(task: &Task<T>) -> T {
    loop {
        if let Some(value) = task.result().unwrap_or_else(|err| library_error("ждать",err)) {
            return value.clone();
        }
        let run = TASKS.with_borrow_mut(Queue::pop)
            .unwrap_or_else(|err| library_error("ждать", err))
            .unwrap_or_else(|| library_error("ждать", "Задача недоступна или ждёт саму себя"));
        run(&mut ());
    }
}

#[allow(dead_code)]
fn yield_now() {
    if let Some(run) = TASKS.with_borrow_mut(Queue::pop)
        .unwrap_or_else(|err| library_error("уступить", err)) {
        run(&mut ());
    }
}

#[allow(dead_code)]
fn compute<T: Send+Sync+'static>(run: impl FnOnce()->T+Send+'static) -> Task<T> {
    shared::runtime::parallel::submit(run).unwrap_or_else(|err| library_error("параллельно", err))
}

#[allow(dead_code)]
fn wait_ms<T>(task: &Task<T>, ms:i64)->bool {
    task.wait_for::<&str>(ms,||{
        let Some(run)=TASKS.with_borrow_mut(Queue::pop)? else {return Ok(false)};
        run(&mut ());
        Ok(true)
    }).unwrap_or_else(|err|library_error("ждать_до",err))
}

#[allow(dead_code)]
fn receive_int(id:i64)->i64{
    loop {
        if let Some(value)=TASKS.with_borrow_mut(|q|q.channels.receive(id))
            .unwrap_or_else(|err|library_error("канал",err)){return value;}
        let run=TASKS.with_borrow_mut(Queue::pop)
            .unwrap_or_else(|err|library_error("канал",err))
            .unwrap_or_else(||library_error("канал","Нет отправителя для пустого канала"));
        run(&mut ());
    }
}
