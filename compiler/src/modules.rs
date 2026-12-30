//! Link imports of algorithm libraries before IR lowering.
use shared::{
    module_path::{self, ImportView},
    types::{Program, Stmt},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub(super) fn link(
    program: &mut Program,
    base: &Path,
    inputs: &mut Vec<PathBuf>,
) -> Result<HashMap<String, String>, String> {
    let mut views: HashMap<PathBuf, Vec<ImportView>> = HashMap::new();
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
    let imports = std::mem::take(&mut program.imports);
    for import in &imports {
        let Stmt::Import { path, alias, items } = import else {
            continue;
        };
        let Some(file) = module_path::resolve(base, path)? else {
            program.imports.push(import.clone());
            continue;
        };
        if let Some(alias) = alias
            && owners
                .insert(alias, file.file.clone())
                .is_some_and(|old| old != file.file)
        {
            return Err(format!("Конфликт псевдонима '{alias}'"));
        }
        if alias.is_some() || items.is_some() {
            views
                .entry(file.file.clone())
                .or_default()
                .push(ImportView {
                    alias: alias.as_deref(),
                    items: items.as_deref(),
                });
        } else {
            plain.insert(file.file.clone());
        }
        let manifest = base.join(path).join("kumir.toml");
        if manifest.is_file() {
            inputs.push(manifest);
        }
        roots.push(file);
    }
    let mut next = 0;
    let graph = module_path::graph(roots, |source| {
        next += 1;
        let qualified = views.contains_key(&source.file);
        let result = module_path::parse_module(source, next, qualified)?;
        if qualified && !result.1.is_empty() {
            return Err(format!(
                "{}: нужен полный импорт без псевдонима",
                source.file.display()
            ));
        }
        Ok(result)
    })?;
    inputs.extend(graph.manifests);
    inputs.extend(graph.modules.iter().map(|(file, _)| file.clone()));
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
        let requests = views.get(&file).map(Vec::as_slice).unwrap_or_default();
        for request in requests {
            request.validate(&file, |name| {
                library
                    .algorithms
                    .iter()
                    .any(|alg| module_path::qualified_member(&alg.name) == Some(name))
            })?;
        }
        for alg in library.algorithms {
            if let Some(member) = module_path::qualified_member(&alg.name) {
                let mut unqualified = plain.contains(&file);
                for request in requests.iter().filter(|r| r.includes(member)) {
                    if let Some(alias) = request.alias {
                        bindings.insert(format!("{alias}::{member}"), alg.name.to_string());
                    } else {
                        unqualified = true;
                    }
                }
                if unqualified {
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
