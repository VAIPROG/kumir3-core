//! Link unqualified imports of algorithm libraries before IR lowering.
use shared::{
    module_path,
    types::{Program, Stmt},
};
use std::{collections::HashSet, path::Path};

pub(super) fn link(program: &mut Program, base: &Path) -> Result<(), String> {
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
        if alias.is_some() || items.is_some() {
            return Err(format!(
                "{path}: поддерживается только полный импорт без псевдонима"
            ));
        }
        roots.push(file);
    }
    for (file, library) in module_path::graph(roots, module_path::parse_module)?.modules {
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
            if !names.insert(alg.name.clone()) {
                return Err(format!("{path}: конфликт имени алгоритма '{}'", alg.name));
            }
            program.algorithms.push(alg);
        }
    }
    Ok(())
}
