//! Export only metadata. Never load workspace libraries or invoke handlers.
use serde_json::json;
use shared::{constants::builtins::get_all_builtin_names, libraries::registry};

fn main() {
    let mut names = get_all_builtin_names();
    for (_, aliases) in shared::collections::OPERATIONS {
        names.extend_from_slice(aliases);
    }
    names.sort_unstable();
    names.dedup();
    let libraries = registry::builtins().into_iter().map(|lib| {
        let functions = lib.functions.iter().map(|f| {
            let params = f.params.iter().map(|p| {
                format!("{}{}: {}", p.name, if p.optional {"?"} else {""}, p.type_kind)
            }).collect::<Vec<_>>();
            json!({
                "names": std::iter::once(&f.name).chain(&f.aliases).map(|s| s.as_ref()).collect::<Vec<_>>(),
                "params": params,
                "result": f.returns.as_ref().map_or_else(|| "пусто".into(), ToString::to_string),
                "description": f.description.as_deref().unwrap_or_default(),
            })
        }).collect::<Vec<_>>();
        json!({
            "aliases": std::iter::once(&lib.id).chain(&lib.aliases).map(|s| s.as_ref()).collect::<Vec<_>>(),
            "functions": functions
        })
    }).collect::<Vec<_>>();
    println!("{}", json!({"builtins": names, "libraries": libraries}));
}
