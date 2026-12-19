use shared::types::Value;
thread_local! {
    static LIBRARIES: Vec<shared::types::library::LibraryDef> = shared::libraries::registry::builtins();
}

fn library_error(symbol: &str, message: &str) -> ! {
    eprintln!("{}: {}", symbol, message);
    std::process::exit(1)
}

fn library_call(symbol: &str, args: &[Value]) -> Value {
    let (lib, name) = symbol.split_once("::").expect("library symbol");
    LIBRARIES.with(|libs| {
        let f = libs.iter().find(|l| l.id.as_ref() == lib)
            .and_then(|l| l.find_function(name))
            .unwrap_or_else(|| library_error(symbol, "Нет обработчика"));
        f.call(args).unwrap_or_else(|error| library_error(symbol, &error))
    })
}
