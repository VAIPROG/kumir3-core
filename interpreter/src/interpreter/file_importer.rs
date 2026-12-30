//! Module import system for .kum files.
//!
//! Supports:
//! - Relative paths: `"./neighbor.kum"`
//! - Library search: `"module"`
//! - Aliases: `использовать ./module как m`

use std::collections::HashMap;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

use shared::module_path::Source;
use shared::types::{Algorithm, ClassDef, Program, Stmt, Value};

// =============================================================================
//                    IMPORTED MODULE (.kum FILE)
// =============================================================================

/// An imported module from a .kum file.
#[derive(Debug, Clone)]
pub struct ImportedModule {
    /// Module name (filename without extension or alias).
    pub name: String,

    /// Path to the file.
    pub path: PathBuf,

    pub(super) imports: Vec<Stmt>,
    manifest_exports: Option<Vec<String>>,

    /// Exported algorithms.
    pub algorithms: HashMap<String, Algorithm>,

    /// Exported classes.
    pub classes: HashMap<String, ClassDef>,

    /// Exported variables (global).
    pub globals: HashMap<String, Value>,

    /// Explicit export list (if specified).
    pub exports: Option<Vec<String>>,
}

impl ImportedModule {
    /// Checks if a name is exported.
    pub fn is_exported(&self, name: &str) -> bool {
        match &self.exports {
            Some(exports) => exports.iter().any(|e| e == name),
            None => true, // If no explicit export list, everything is public.
        }
    }

    /// Gets an algorithm by name (with export check).
    pub fn get_algorithm(&self, name: &str) -> Option<&Algorithm> {
        if self.is_exported(name) {
            self.algorithms.get(name)
        } else {
            None
        }
    }

    /// Gets a class by name.
    pub fn get_class(&self, name: &str) -> Option<&ClassDef> {
        if self.is_exported(name) {
            self.classes.get(name)
        } else {
            None
        }
    }

    /// Gets all public algorithms.
    pub fn public_algorithms(&self) -> impl Iterator<Item = (&String, &Algorithm)> {
        self.algorithms
            .iter()
            .filter(|(name, _)| self.is_exported(name))
    }

    /// Gets all public classes.
    pub fn public_classes(&self) -> impl Iterator<Item = (&String, &ClassDef)> {
        self.classes
            .iter()
            .filter(|(name, _)| self.is_exported(name))
    }
}

// =============================================================================
//                      FILE IMPORT MANAGER
// =============================================================================

/// Manages imports of .kum files with caching and cycle detection.
#[derive(Debug, Clone)]
pub struct FileImporter {
    /// Cache of loaded modules (path -> module).
    loaded: HashMap<PathBuf, Arc<ImportedModule>>,

    /// Module aliases (alias -> path).
    aliases: HashMap<String, PathBuf>,

    /// Base directory for relative paths.
    base_dir: PathBuf,

    /// Module search directories.
    search_paths: Vec<PathBuf>,

    /// Import stack for cycle detection.
    import_stack: Vec<PathBuf>,
}

impl FileImporter {
    /// Creates a new importer.
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            loaded: HashMap::new(),
            aliases: HashMap::new(),
            base_dir: cwd,
            search_paths: Vec::new(),
            import_stack: Vec::new(),
        }
    }

    /// Creates an importer with a base directory.
    pub fn with_base_dir(base_dir: impl Into<PathBuf>) -> Self {
        let base = base_dir.into();
        Self {
            loaded: HashMap::new(),
            aliases: HashMap::new(),
            search_paths: Vec::new(),
            base_dir: base,
            import_stack: Vec::new(),
        }
    }

    /// Sets the base directory.
    pub fn set_base_dir(&mut self, dir: impl Into<PathBuf>) {
        self.base_dir = dir.into();
    }

    /// Base directory for resolving relative paths.
    pub fn base_dir(&self) -> &std::path::Path {
        &self.base_dir
    }

    /// Adds a module search directory.
    pub fn add_search_path(&mut self, path: impl Into<PathBuf>) {
        let p = path.into();
        if !self.search_paths.contains(&p) {
            self.search_paths.push(p);
        }
    }

    /// Imports a module from a path.
    pub fn import(
        &mut self,
        path: &str,
        alias: Option<&str>,
    ) -> RuntimeResult<Arc<ImportedModule>> {
        let resolved = self.resolve_source(path, true)?.ok_or_else(|| {
            RuntimeError::new(
                format!("Модуль '{path}' не найден"),
                RuntimeErrorKind::Other,
            )
        })?;
        self.import_resolved(resolved, alias, alias.is_some())
    }

    pub(super) fn import_resolved(
        &mut self,
        source: Source,
        alias: Option<&str>,
        scoped: bool,
    ) -> RuntimeResult<Arc<ImportedModule>> {
        let resolved = source.file.clone();
        if let Some(name) = alias
            && self
                .aliases
                .get(name)
                .is_some_and(|previous| previous != &resolved)
        {
            return Err(RuntimeError::new(
                format!("Конфликт псевдонима '{name}'"),
                RuntimeErrorKind::Other,
            ));
        }
        // Check for circular imports
        if self.import_stack.contains(&resolved) {
            return Err(RuntimeError::new(
                format!("Циклический импорт: {}", resolved.display()),
                RuntimeErrorKind::Other,
            ));
        }

        // Check cache
        if let Some(module) = self.loaded.get(&resolved) {
            if module.manifest_exports != source.exports {
                return Err(RuntimeError::new(
                    format!("{}: несовместимые списки exports", resolved.display()),
                    RuntimeErrorKind::Other,
                ));
            }
            // Register alias if provided
            if let Some(alias) = alias {
                self.aliases.insert(alias.to_string(), resolved.clone());
            }
            return Ok(module.clone());
        }

        // Load module
        self.import_stack.push(resolved.clone());
        let result = self.load_module(&source, alias, scoped);
        self.import_stack.pop();

        // Cache
        let module = Arc::new(result?);
        self.loaded.insert(resolved.clone(), module.clone());

        // Register alias
        if let Some(alias) = alias {
            self.aliases.insert(alias.to_string(), resolved);
        }

        Ok(module)
    }

    /// Explicit relative paths never fall back to a search directory.
    pub(super) fn resolve_source(
        &self,
        path: &str,
        file_only: bool,
    ) -> RuntimeResult<Option<Source>> {
        let mut base = &self.base_dir;
        if !Path::new(path).is_absolute()
            && !path.starts_with("./")
            && !path.starts_with("../")
            && (file_only || Self::is_kum_file(path))
        {
            for dir in std::iter::once(&self.base_dir).chain(&self.search_paths) {
                let candidate = dir.join(path);
                if candidate.exists()
                    || (candidate.extension().is_none()
                        && candidate.with_extension("kum").is_file())
                {
                    base = dir;
                    break;
                }
            }
        }
        let name = if file_only && !Self::is_kum_file(path) {
            format!("./{path}")
        } else {
            path.to_owned()
        };
        shared::module_path::resolve(base, &name)
            .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))
    }

    fn load_module(
        &self,
        source: &Source,
        alias: Option<&str>,
        scoped: bool,
    ) -> RuntimeResult<ImportedModule> {
        let path = &source.file;
        let (program, imports) =
            shared::module_path::parse_module(source, self.loaded.len(), scoped)
                .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))?;

        let name = alias.map(String::from).unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("модуль")
                .to_string()
        });

        let mut algorithms = HashMap::new();
        for alg in &program.algorithms {
            let name = shared::module_path::qualified_member(&alg.name).unwrap_or(&alg.name);
            algorithms.insert(name.to_owned(), alg.clone());
        }

        // Add overloaded algorithms; take the first overload as canonical
        for ov in &program.overloaded_algorithms {
            if let Some(first) = ov.overloads.first() {
                algorithms.insert(ov.name.to_string(), first.clone());
            }
        }

        let mut classes = HashMap::new();
        for class in &program.classes {
            classes.insert(class.name.to_string(), class.clone());
        }

        let exports = source
            .exports
            .clone()
            .or_else(|| self.extract_exports(&program));

        Ok(ImportedModule {
            manifest_exports: source.exports.clone(),
            imports,
            name,
            path: path.to_path_buf(),
            algorithms,
            classes,
            globals: HashMap::new(),
            exports,
        })
    }

    /// Extracts the export list from a program.
    fn extract_exports(&self, program: &Program) -> Option<Vec<String>> {
        for stmt in &program.globals {
            if let Stmt::Export { names } = stmt {
                return Some(names.clone());
            }
        }
        None
    }

    /// Gets a loaded module by alias.
    pub fn get_module(&self, alias: &str) -> Option<Arc<ImportedModule>> {
        self.aliases
            .get(alias)
            .and_then(|path| self.loaded.get(path))
            .cloned()
    }

    /// Gets an algorithm from a module.
    pub fn get_algorithm(&self, module_alias: &str, alg_name: &str) -> Option<Algorithm> {
        self.get_module(module_alias)
            .and_then(|m| m.get_algorithm(alg_name).cloned())
    }

    /// Gets a class from a module.
    pub fn get_class(&self, module_alias: &str, class_name: &str) -> Option<ClassDef> {
        self.get_module(module_alias)
            .and_then(|m| m.get_class(class_name).cloned())
    }

    /// Checks if a module is loaded.
    pub fn is_loaded(&self, alias: &str) -> bool {
        self.aliases.contains_key(alias)
    }

    /// Returns all loaded modules.
    pub fn loaded_modules(&self) -> impl Iterator<Item = &Arc<ImportedModule>> {
        self.loaded.values()
    }

    /// Checks if a path is a .kum file or file-like reference.
    pub fn is_kum_file(path: &str) -> bool {
        shared::module_path::is_file_import(path)
    }
}

impl Default for FileImporter {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
//                            TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_import_can_be_retried() {
        let dir = std::env::temp_dir().join(format!("kumir-import-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut importer = FileImporter::with_base_dir(&dir);
        assert!(importer.import("./retry.kum", None).is_err());
        assert!(importer.import_stack.is_empty());
        fs::write(dir.join("retry.kum"), "алг Тест\nнач\nвывод 42\nкон\n").unwrap();
        importer.import("./retry.kum", None).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_file_importer_creation() {
        let importer = FileImporter::new();
        assert!(importer.loaded.is_empty());
    }

    #[test]
    fn test_is_kum_file() {
        assert!(FileImporter::is_kum_file("./module.kum"));
        assert!(FileImporter::is_kum_file("../parent/module.kum"));
        assert!(FileImporter::is_kum_file("path/to/module"));
        assert!(!FileImporter::is_kum_file("time"));
        assert!(!FileImporter::is_kum_file("files"));
    }

    #[test]
    fn test_module_export_check() {
        let module = ImportedModule {
            manifest_exports: None,
            imports: Vec::new(),
            name: "тест".to_string(),
            path: PathBuf::from("test.kum"),
            algorithms: HashMap::new(),
            classes: HashMap::new(),
            globals: HashMap::new(),
            exports: Some(vec!["публичная".to_string()]),
        };

        assert!(module.is_exported("публичная"));
        assert!(!module.is_exported("приватная"));
    }

    #[test]
    fn test_module_no_exports_all_public() {
        // Without an explicit export list, everything is public.
        let module = ImportedModule {
            manifest_exports: None,
            imports: Vec::new(),
            name: "тест".to_string(),
            path: PathBuf::from("test.kum"),
            algorithms: HashMap::new(),
            classes: HashMap::new(),
            globals: HashMap::new(),
            exports: None,
        };

        assert!(module.is_exported("любое_имя"));
    }
}
