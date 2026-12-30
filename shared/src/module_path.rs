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
