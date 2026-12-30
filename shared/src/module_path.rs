//! Source imports are relative to the importing script, not the launch directory.
use crate::types::KumirConfig;
use std::path::{Path, PathBuf};

pub fn is_file_import(name: &str) -> bool {
    name.ends_with(".kum") || name.contains(['/', '\\'])
}

/// A bare name without a local manifest is left to the system library registry.
pub fn resolve(base: &Path, name: &str) -> Result<Option<PathBuf>, String> {
    let path = base.join(name);
    let manifest = path.join("kumir.toml");
    let source = if manifest.is_file() {
        let config =
            KumirConfig::load(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
        let main = config.main_file_path();
        if main.is_file() {
            main
        } else if config.build.main_file == Path::new("main.kum") {
            ["src/lib.kum", "lib.kum", "src/main.kum"]
                .iter()
                .map(|file| path.join(file))
                .find(|file| file.is_file())
                .ok_or_else(|| format!("В библиотеке '{name}' не найден главный файл"))?
        } else {
            return Err(format!("Не найден главный файл {}", main.display()));
        }
    } else if !is_file_import(name) {
        return Ok(None);
    } else if path.extension().is_none() && path.with_extension("kum").is_file() {
        path.with_extension("kum")
    } else if path.is_dir() {
        path.join("index.kum")
    } else {
        path
    };
    if !source.is_file() {
        return Err(format!("Модуль '{name}' не найден"));
    }
    source
        .canonicalize()
        .map(Some)
        .map_err(|e| format!("{}: {e}", source.display()))
}

/// Dependencies precede their users. Keep manifests too, including cases
/// where two project directories point at the same source file.
pub struct Graph<T> {
    pub modules: Vec<(PathBuf, T)>,
    pub manifests: Vec<PathBuf>,
}

/// Walk canonical source paths without using the native call stack.
pub fn graph<T>(
    roots: Vec<PathBuf>,
    mut load: impl FnMut(&Path) -> Result<(T, Vec<crate::types::Stmt>), String>,
) -> Result<Graph<T>, String> {
    use crate::types::Stmt;
    use std::collections::{HashMap, HashSet};
    enum Step<T> {
        Enter(PathBuf),
        Leave(T),
    }
    let mut steps: Vec<_> = roots.into_iter().rev().map(Step::Enter).collect();
    let mut active = HashMap::new();
    let mut chain: Vec<PathBuf> = Vec::new();
    let mut done = HashSet::new();
    let mut graph = Graph {
        modules: Vec::new(),
        manifests: Vec::new(),
    };
    while let Some(step) = steps.pop() {
        let file = match step {
            Step::Leave(module) => {
                let file = chain.pop().expect("matching module entry");
                active.remove(&file);
                done.insert(file.clone());
                graph.modules.push((file, module));
                continue;
            }
            Step::Enter(file) => file,
        };
        if done.contains(&file) {
            continue;
        }
        if let Some(start) = active.insert(file.clone(), chain.len()) {
            chain.push(file);
            let trace = chain[start..]
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>();
            return Err(format!("Циклический импорт: {}", trace.join(" -> ")));
        }
        let (module, imports) = load(&file)?;
        steps.push(Step::Leave(module));
        let base = file
            .parent()
            .ok_or_else(|| format!("Нет каталога для {}", file.display()))?;
        for import in imports.into_iter().rev() {
            let Stmt::Import { path, alias, items } = import else {
                continue;
            };
            if alias.is_some() || items.is_some() {
                return Err(format!(
                    "{}: нужен полный импорт без псевдонима: {path}",
                    file.display()
                ));
            }
            let child = resolve(base, &path)
                .map_err(|e| format!("{}: {e}", file.display()))?
                .ok_or_else(|| {
                    format!(
                        "{}: вложенный импорт системной библиотеки '{path}' пока не поддерживается",
                        file.display()
                    )
                })?;
            let manifest = base.join(path).join("kumir.toml");
            if manifest.is_file() {
                graph.manifests.push(manifest);
            }
            steps.push(Step::Enter(child));
        }
        chain.push(file);
    }
    Ok(graph)
}

pub fn parse_module(
    file: &Path,
) -> Result<(crate::types::Program, Vec<crate::types::Stmt>), String> {
    let source = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut program =
        crate::parser::parse(&source).map_err(|e| format!("{}: {e}", file.display()))?;
    let imports = std::mem::take(&mut program.imports);
    Ok((program, imports))
}
