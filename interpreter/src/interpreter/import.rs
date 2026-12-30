//! Import handling for libraries and .kum modules.

use super::Interpreter;
use super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::file_importer::ImportedModule;
use super::library_bridge;
use shared::types::Stmt;

impl Interpreter {
    // =============================================================================
    //                       IMPORT HANDLING
    // =============================================================================

    /// Stage the whole graph before publishing names or updating the REPL cache.
    pub(crate) fn process_imports(
        &mut self,
        program: &shared::types::Program,
    ) -> RuntimeResult<()> {
        if program.imports.is_empty() {
            return Ok(());
        }
        let unavailable = || RuntimeError::new("Нет доступа к импортеру", RuntimeErrorKind::Other);
        let mut importer = self
            .file_importer
            .read()
            .map_err(|_| unavailable())?
            .clone();
        let mut roots = Vec::new();
        let mut aliases = Vec::new();
        let mut system = Vec::new();
        for stmt in &program.imports {
            let Stmt::Import { path, alias, .. } = stmt else {
                continue;
            };
            if let Some(file) = importer.resolve_source(path, false)? {
                if alias.is_some() {
                    let module = importer.import_resolved(file, alias.as_deref())?;
                    if !module.imports.is_empty() {
                        return Err(RuntimeError::new(
                            format!("{path}: нужен полный импорт без псевдонима"),
                            RuntimeErrorKind::Other,
                        ));
                    }
                    aliases.push((module, alias));
                } else {
                    roots.push(file);
                }
            } else {
                system.push(stmt);
            }
        }
        let graph = shared::module_path::graph(roots, |file| {
            let module = importer
                .import_resolved(file.to_owned(), None)
                .map_err(|e| e.to_string())?;
            let imports = module.imports.clone();
            Ok((module, imports))
        })
        .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))?;
        let mut names: std::collections::HashSet<&str> = program
            .algorithms
            .iter()
            .chain(&program.main)
            .map(|alg| alg.name.as_ref())
            .collect();
        for (file, module) in &graph.modules {
            for (name, _) in module.public_algorithms() {
                if !names.insert(name) {
                    return Err(RuntimeError::new(
                        format!("{}: конфликт имени алгоритма '{name}'", file.display()),
                        RuntimeErrorKind::Other,
                    ));
                }
            }
        }
        for stmt in system {
            self.process_system_import(stmt)?;
        }
        *self.file_importer.write().map_err(|_| unavailable())? = importer;
        for (_, module) in graph.modules {
            self.register_imported_module(module, &None);
        }
        for (module, alias) in aliases {
            self.register_imported_module(module, alias);
        }
        Ok(())
    }

    fn process_system_import(&mut self, stmt: &Stmt) -> RuntimeResult<()> {
        if let Stmt::Import { path, alias, .. } = stmt {
            let path_obj = std::path::Path::new(path);
            if path_obj.is_dir() || path.contains('/') || path.contains('\\') {
                // User library (directory or file path)
                self.libraries
                    .write()
                    .map_err(|_| {
                        RuntimeError::new(
                            "Не удалось получить доступ к библиотекам",
                            RuntimeErrorKind::Other,
                        )
                    })?
                    .import(path, alias.as_deref())?;
                if self.debug_mode {
                    eprintln!(
                        "[DEBUG] Импортирована пользовательская библиотека: {}",
                        path
                    );
                }
            } else if let Some(lib_name) = library_bridge::resolve_import_path(path) {
                // Standard library
                self.libraries
                    .write()
                    .map_err(|_| {
                        RuntimeError::new(
                            "Не удалось получить доступ к библиотекам",
                            RuntimeErrorKind::Other,
                        )
                    })?
                    .import(&lib_name, alias.as_deref())?;
                if self.debug_mode {
                    eprintln!("[DEBUG] Импортирована библиотека: {}", lib_name);
                }
            } else {
                return Err(RuntimeError::new(
                    format!("Модуль или библиотека '{}' не найдены", path),
                    RuntimeErrorKind::Other,
                ));
            }
        }
        Ok(())
    }

    /// [KITE 5] Registers public algorithms and classes from an imported module into
    /// the environment (with module/alias prefix; without prefix if no alias).
    fn register_imported_module(
        &mut self,
        module: std::sync::Arc<ImportedModule>,
        alias: &Option<String>,
    ) {
        // Private symbols are callable only from their defining module.
        for (name, alg) in &module.algorithms {
            if shared::module_path::is_private_symbol(name)
                || shared::module_path::qualified_member(&alg.name).is_some()
            {
                self.env.define_algorithm(alg.clone());
            }
        }
        for (name, alg) in module.public_algorithms() {
            let full_name = match alias {
                Some(a) => format!("{}.{}", a, name),
                None => format!("{}.{}", module.name, name),
            };
            self.env.define_algorithm_with_name(&full_name, alg.clone());
            if alias.is_none() {
                self.env.define_algorithm_with_name(name, alg.clone());
            }
        }
        for (name, class) in module.public_classes() {
            let full_name = match alias {
                Some(a) => format!("{}.{}", a, name),
                None => name.clone(),
            };
            self.env.define_class_with_name(&full_name, class.clone());
        }
    }

    /// Imports a .kum file.
    pub fn import_file(
        &mut self,
        path: &str,
        alias: Option<&str>,
    ) -> RuntimeResult<std::sync::Arc<ImportedModule>> {
        let mut importer = self.file_importer.write().map_err(|_| {
            RuntimeError::new(
                "Не удалось получить доступ к импортеру",
                RuntimeErrorKind::Other,
            )
        })?;
        importer.import(path, alias)
    }

    /// Imports a library programmatically.
    pub fn import_library(&mut self, name: &str) -> RuntimeResult<()> {
        self.libraries
            .write()
            .map_err(|_| {
                RuntimeError::new(
                    "Не удалось получить доступ к библиотекам",
                    RuntimeErrorKind::Other,
                )
            })?
            .import(name, None)
    }

    /// Imports a library with an alias.
    pub fn import_library_as(&mut self, name: &str, alias: &str) -> RuntimeResult<()> {
        self.libraries
            .write()
            .map_err(|_| {
                RuntimeError::new(
                    "Не удалось получить доступ к библиотекам",
                    RuntimeErrorKind::Other,
                )
            })?
            .import(name, Some(alias))
    }
}
