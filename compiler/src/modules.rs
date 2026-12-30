//! Link direct, unqualified imports of algorithm libraries before IR lowering.
use shared::{
    module_path,
    parser::parse,
    types::{Program, Stmt},
};
use std::{collections::HashSet, path::Path};

pub(super) fn link(program: &mut Program, base: &Path) -> Result<(), String> {
    let mut loaded = HashSet::new();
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
        if !loaded.insert(file.clone()) {
            continue;
        }
        let source =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let library = parse(&source).map_err(|e| format!("{}: {e}", file.display()))?;
        if !library.imports.is_empty()
            || !library.globals.is_empty()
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
