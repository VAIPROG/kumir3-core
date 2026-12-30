//! Import handling for libraries and .kum modules.

use super::Interpreter;
use super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::file_importer::ImportedModule;
use super::library_bridge;
use shared::{module_path::ImportView, types::Stmt};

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
        let mut views = Vec::new();
        let mut system = Vec::new();
        for stmt in &program.imports {
            let Stmt::Import { path, alias, items } = stmt else {
                continue;
            };
            if let Some(file) = importer.resolve_source(path, false)? {
                if alias.is_some() || items.is_some() {
                    let view = ImportView {
                        alias: alias.as_deref(),
                        items: items.as_deref(),
                    };
                    let module = importer.import_resolved(file, view.alias, true)?;
                    view.validate(&module.path, |name| module.get_algorithm(name).is_some())
                        .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))?;
                    if !module.imports.is_empty() {
                        return Err(RuntimeError::new(
                            format!("{path}: нужен полный импорт без псевдонима"),
                            RuntimeErrorKind::Other,
                        ));
                    }
                    views.push((module, view));
                } else {
                    roots.push(file);
                }
            } else {
                system.push(stmt);
            }
        }
        let graph = shared::module_path::graph(roots, |file| {
            let module = importer
                .import_resolved(file.to_owned(), None, false)
                .map_err(|e| e.to_string())?;
            let imports = module.imports.clone();
            Ok((module, imports))
        })
        .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))?;
        views.extend(
            graph
                .modules
                .into_iter()
                .map(|(_, module)| (module, ImportView::default())),
        );
        let mut names: std::collections::HashMap<&str, _> = program
            .algorithms
            .iter()
            .chain(&program.main)
            .map(|alg| (alg.name.as_ref(), None))
            .collect();
        for (module, view) in &views {
            if view.alias.is_some() {
                continue;
            }
            for (name, _) in module.public_algorithms() {
                if view.includes(name)
                    && names
                        .insert(name, Some(&module.path))
                        .is_some_and(|old| old != Some(&module.path))
                {
                    return Err(RuntimeError::new(
                        format!(
                            "{}: конфликт имени алгоритма '{name}'",
                            module.path.display()
                        ),
                        RuntimeErrorKind::Other,
                    ));
                }
            }
        }
        for stmt in system {
            self.process_system_import(stmt)?;
        }
        *self.file_importer.write().map_err(|_| unavailable())? = importer;
        for (module, view) in views {
            self.register_imported_module(module, view);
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
        view: ImportView,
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
            if !view.includes(name) {
                continue;
            }
            // A cached module may have been loaded through a different alias.
            // Never extend that alias with names from a later selection.
            let prefix = view.alias.or_else(|| {
                (view.items.is_none() && shared::module_path::qualified_member(&alg.name).is_none())
                    .then_some(module.name.as_str())
            });
            if let Some(prefix) = prefix {
                self.env
                    .define_algorithm_with_name(&format!("{prefix}.{name}"), alg.clone());
            }
            if view.alias.is_none() {
                self.env.define_algorithm_with_name(name, alg.clone());
            }
        }
        if view.items.is_some() {
            return;
        }
        for (name, class) in module.public_classes() {
            let full_name = match view.alias {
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
