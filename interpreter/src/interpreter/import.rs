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

    /// Processes an import statement.
    ///
    /// Supports:
    /// - Standard libraries: `использовать время`
    /// - File imports: `подключить "./module.kum"`
    /// - Project libraries: directories with `kumir.toml`
    pub(crate) fn process_import(&mut self, stmt: &Stmt) -> RuntimeResult<()> {
        if let Stmt::Import { path, alias, .. } = stmt {
            let path_obj = std::path::Path::new(path);

            let source = self
                .file_importer
                .read()
                .map_err(|_| RuntimeError::new("Нет доступа к импортеру", RuntimeErrorKind::Other))?
                .resolve_source(path, false)?;
            if let Some(source) = source {
                let module = self
                    .file_importer
                    .write()
                    .map_err(|_| {
                        RuntimeError::new("Нет доступа к импортеру", RuntimeErrorKind::Other)
                    })?
                    .import_resolved(source, alias.as_deref())?;
                self.register_imported_module(module, alias);
            } else if path_obj.is_dir() || path.contains('/') || path.contains('\\') {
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
        for (name, alg) in module.public_algorithms() {
            let full_name = match alias {
                Some(a) => format!("{}.{}", a, name),
                None => format!("{}.{}", module.name, name),
            };
            self.env.define_algorithm_with_name(&full_name, alg.clone());
            if alias.is_none() {
                self.env.define_algorithm(alg.clone());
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
