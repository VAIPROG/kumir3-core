//! Source imports are relative to the importing script, not the launch directory.
use crate::types::KumirConfig;
use std::path::{Path, PathBuf};

pub fn is_file_import(name: &str) -> bool {
    name.ends_with(".kum") || name.contains(['/', '\\'])
}

#[derive(Clone, Debug)]
pub struct Source {
    pub file: PathBuf,
    pub manifests: Vec<PathBuf>,
    pub exports: Option<Vec<String>>,
}

/// A bare name without a local manifest is left to the system library registry.
pub fn resolve(base: &Path, name: &str) -> Result<Option<Source>, String> {
    let mut manifests = Vec::new();
    if !is_file_import(name) {
        let absolute = std::path::absolute(base.join(".")).map_err(|e| e.to_string())?;
        if let Some(file) = absolute
            .ancestors()
            .map(|dir| dir.join("kumir.toml"))
            .find(|p| p.is_file())
        {
            let owner = KumirConfig::load(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            if let Some(dep) = owner.dependencies.get(name) {
                return resolve_dependency(&owner, dep).map(Some);
            }
            manifests.push(file);
        }
    }
    resolve_path(base.join(name), name, manifests, None)
}

pub fn resolve_dependency(
    owner: &KumirConfig,
    dep: &crate::types::DependencySpec,
) -> Result<Source, String> {
    let name = &dep.name;
    let Some(dir) = &dep.path else {
        return Err(format!("{name}: требуется локальная зависимость path"));
    };
    if dep.git.is_some() || dep.registry.is_some() || dep.url.is_some() {
        return Err(format!("{name}: конфликт источников зависимости"));
    }
    if let Ok(manifest) = dir.join("kumir.toml").canonicalize()
        && owner
            .config_path
            .canonicalize()
            .is_ok_and(|p| p == manifest)
    {
        return Err(format!("{name}: зависимость от самого проекта"));
    }
    resolve_path(
        dir.clone(),
        name,
        vec![owner.config_path.clone()],
        Some(dep),
    )?
    .ok_or_else(|| format!("{name}: не найден kumir.toml"))
}

fn resolve_path(
    path: PathBuf,
    name: &str,
    mut manifests: Vec<PathBuf>,
    dep: Option<&crate::types::DependencySpec>,
) -> Result<Option<Source>, String> {
    let manifest = path.join("kumir.toml");
    if dep.is_some() && !manifest.is_file() {
        return Err(format!("{name}: не найден {}", manifest.display()));
    }
    let mut exports = None;
    let source = if manifest.is_file() {
        let config =
            KumirConfig::load(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
        if let Some(dep) = dep {
            let expected = dep.package.as_ref().unwrap_or(&dep.name);
            if config.metadata.name != *expected {
                return Err(format!(
                    "{name}: ожидался пакет '{expected}', найден '{}'",
                    config.metadata.name
                ));
            }
            if !dep.version.matches(&config.metadata.version) {
                return Err(format!(
                    "{name}: несовместимая версия {}, требуется {}",
                    config.metadata.version, dep.version
                ));
            }
        }
        manifests.push(manifest);
        let main = config.main_file_path();
        exports = config.exports;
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
        .map(|file| {
            Some(Source {
                file,
                exports,
                manifests,
            })
        })
        .map_err(|e| format!("{}: {e}", source.display()))
}

/// Dependencies precede their users. Keep manifests too, including cases
/// where two project directories point at the same source file.
pub struct Graph<T> {
    pub modules: Vec<(PathBuf, T)>,
    pub manifests: Vec<PathBuf>,
    /// Nested imports always request unqualified public names.
    pub dependencies: std::collections::HashSet<PathBuf>,
}

/// Walk canonical source paths without using the native call stack.
pub fn graph<T>(
    roots: Vec<Source>,
    mut load: impl FnMut(&Source) -> Result<(T, Vec<crate::types::Stmt>), String>,
) -> Result<Graph<T>, String> {
    use crate::types::Stmt;
    use std::collections::HashMap;
    enum Step<T> {
        Enter(Source),
        Leave(T),
    }
    let mut steps: Vec<_> = roots.into_iter().rev().map(Step::Enter).collect();
    let mut active = HashMap::new();
    let mut chain: Vec<PathBuf> = Vec::new();
    let mut policies = HashMap::new();
    let mut graph = Graph {
        modules: Vec::new(),
        manifests: Vec::new(),
        dependencies: Default::default(),
    };
    while let Some(step) = steps.pop() {
        let source = match step {
            Step::Leave(module) => {
                let file = chain.pop().expect("matching module entry");
                active.remove(&file);
                graph.modules.push((file, module));
                continue;
            }
            Step::Enter(file) => file,
        };
        graph.manifests.extend(source.manifests.iter().cloned());
        let file = source.file.clone();
        if let Some(&start) = active.get(&file) {
            chain.push(file);
            let trace = chain[start..]
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>();
            return Err(format!("Циклический импорт: {}", trace.join(" -> ")));
        }
        if let Some(previous) = policies.get(&file) {
            if previous != &source.exports {
                return Err(format!("{}: несовместимые списки exports", file.display()));
            }
            continue;
        }
        active.insert(file.clone(), chain.len());
        let (module, imports) = load(&source)?;
        policies.insert(file.clone(), source.exports);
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
            graph.dependencies.insert(child.file.clone());
            steps.push(Step::Enter(child));
        }
        chain.push(file);
    }
    Ok(graph)
}

const PRIVATE_PREFIX: &str = "0module";
const QUALIFIED_PREFIX: &str = "0qualified";

/// Recover the public spelling of a function loaded into an explicit namespace.
pub fn qualified_member(symbol: &str) -> Option<&str> {
    symbol
        .strip_prefix(QUALIFIED_PREFIX)?
        .split_once('_')
        .map(|(_, name)| name)
}

pub fn is_private_symbol(name: &str) -> bool {
    name.starts_with(PRIVATE_PREFIX)
}

/// Assign private functions distinct names that cannot be spelled in source.
/// The Rust backend prefixes every algorithm with kumir_, so a leading digit is safe.
pub fn parse_module(
    source: &Source,
    id: usize,
    qualified: bool,
) -> Result<(crate::types::Program, Vec<crate::types::Stmt>), String> {
    let file = source.file.display();
    let text = std::fs::read_to_string(&source.file).map_err(|e| format!("{file}: {e}"))?;
    let mut parser = crate::parser::Parser::new(&text).map_err(|e| format!("{file}: {e}"))?;
    let start = parser.checkpoint();
    let mut program = parser.parse_program().map_err(|e| format!("{file}: {e}"))?;
    if qualified || source.exports.is_some() {
        let names: std::collections::HashSet<&str> = program
            .algorithms
            .iter()
            .map(|alg| alg.name.as_ref())
            .collect();
        let exports = source.exports.as_deref().unwrap_or_default();
        for name in exports {
            if !names.contains(name.as_str()) {
                return Err(format!("{file}: exports: алгоритм '{name}' не объявлен"));
            }
        }
        let public: std::collections::HashSet<_> = exports.iter().map(String::as_str).collect();
        let mut bindings = std::collections::HashMap::new();
        for name in names {
            let prefix = if source.exports.is_some() && !public.contains(name) {
                PRIVATE_PREFIX
            } else if qualified {
                QUALIFIED_PREFIX
            } else {
                continue;
            };
            bindings.insert(name.to_owned(), format!("{prefix}{id}_{name}"));
        }
        if !bindings.is_empty() {
            // Reuse tokens for forward and recursive references.
            parser.backtrack(start);
            program = parser
                .parse_bound_module(bindings)
                .map_err(|e| format!("{file}: {e}"))?;
        }
    }
    let imports = std::mem::take(&mut program.imports);
    Ok((program, imports))
}

/// A compilation owns its numbering, so repeated builds have identical symbols.
pub fn load_graph(roots: Vec<Source>) -> Result<Graph<crate::types::Program>, String> {
    let mut next = 0;
    graph(roots, |source| {
        next += 1;
        parse_module(source, next, false)
    })
}

/// Names exposed by one import statement, independent of the cached module.
#[derive(Clone, Copy, Default)]
pub struct ImportView<'a> {
    pub alias: Option<&'a str>,
    pub items: Option<&'a [String]>,
}

impl ImportView<'_> {
    pub fn includes(&self, name: &str) -> bool {
        self.items
            .is_none_or(|items| items.iter().any(|item| item == name))
    }

    pub fn validate(
        &self,
        file: &Path,
        mut public: impl FnMut(&str) -> bool,
    ) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for name in self.items.unwrap_or_default() {
            if !seen.insert(name) {
                return Err(format!(
                    "{}: повтор имени '{name}' в импорте",
                    file.display()
                ));
            }
            if !public(name) {
                return Err(format!(
                    "{}: нет публичного алгоритма '{name}'",
                    file.display()
                ));
            }
        }
        Ok(())
    }
}
