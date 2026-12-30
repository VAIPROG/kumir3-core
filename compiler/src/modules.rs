//! Link imports of algorithm libraries before IR lowering.
use shared::{
    module_path,
    types::{Program, Stmt},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub(super) fn link(program: &mut Program, base: &Path) -> Result<HashMap<String, String>, String> {
    let mut aliases: HashMap<PathBuf, Vec<String>> = HashMap::new();
    let mut owners = HashMap::new();
    let mut plain = HashSet::new();
    let mut bindings = HashMap::new();
    let mut roots = Vec::new();
    let mut names: HashSet<_> = program
        .algorithms
        .iter()
        .chain(&program.main)
        .map(|alg| alg.name.clone())
        .collect();
    for import in std::mem::take(&mut program.imports) {
        let Stmt::Import {
            ref path,
            ref alias,
            ref items,
        } = import
        else {
            continue;
        };
        let Some(file) = module_path::resolve(base, path)? else {
            program.imports.push(import);
            continue;
        };
        if items.is_some() {
            return Err(format!("{path}: поддерживается только полный импорт"));
        }
        if let Some(alias) = alias {
            if owners
                .insert(alias.clone(), file.file.clone())
                .is_some_and(|old| old != file.file)
            {
                return Err(format!("Конфликт псевдонима '{alias}'"));
            }
            aliases
                .entry(file.file.clone())
                .or_default()
                .push(alias.clone());
        } else {
            plain.insert(file.file.clone());
        }
        roots.push(file);
    }
    let mut next = 0;
    let graph = module_path::graph(roots, |source| {
        next += 1;
        let qualified = aliases.contains_key(&source.file);
        let result = module_path::parse_module(source, next, qualified)?;
        if qualified && !result.1.is_empty() {
            return Err(format!(
                "{}: нужен полный импорт без псевдонима",
                source.file.display()
            ));
        }
        Ok(result)
    })?;
    plain.extend(graph.dependencies);
    for (file, library) in graph.modules {
        let path = file.display();
        if !library.globals.is_empty()
            || !library.classes.is_empty()
            || !library.interfaces.is_empty()
            || !library.overloaded_algorithms.is_empty()
            || library.main.is_some()
            || library.algorithms.iter().any(|alg| {
                !alg.attributes.is_empty()
                    || matches!(alg.name.as_ref(), "Main" | "main" | "Главный" | "Тест")
            })
        {
            return Err(format!(
                "{path}: для нативного импорта нужна библиотека только с алгоритмами без точки входа"
            ));
        }
        for alg in library.algorithms {
            if let Some(member) = module_path::qualified_member(&alg.name) {
                for alias in &aliases[&file] {
                    bindings.insert(format!("{alias}::{member}"), alg.name.to_string());
                }
                if plain.contains(&file) {
                    if !names.insert(member.into()) {
                        return Err(format!("{path}: конфликт имени алгоритма '{member}'"));
                    }
                    bindings.insert(member.to_string(), alg.name.to_string());
                }
            }
            if !names.insert(alg.name.clone()) {
                return Err(format!("{path}: конфликт имени алгоритма '{}'", alg.name));
            }
            program.algorithms.push(alg);
        }
    }
    Ok(bindings)
}
