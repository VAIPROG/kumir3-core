//! Edit only the requested dependency, preserving the rest of kumir.toml.
use shared::{module_path, types::KumirConfig};
use std::{fs, io::Write, path::Path};
use toml_edit::{DocumentMut, InlineTable, Item, Table};

#[derive(clap::Subcommand)]
pub enum Action {
    /// Добавить библиотеку из локального каталога
    Add { name: String, path: String },
    /// Удалить запись из манифеста, сохранив файлы библиотеки
    Remove { name: String },
    /// Проверить прямые зависимости и вывести пути
    Check,
}

pub fn run(action: Action) -> Result<(), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let file = root.join("kumir.toml");
    let original = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let removing = matches!(action, Action::Remove { .. });
    let edit = !matches!(action, Action::Check);
    let mut doc = original.parse::<DocumentMut>().map_err(|e| e.to_string())?;
    if edit {
        if file.is_symlink() {
            return Err("Нельзя заменить символическую ссылку kumir.toml".into());
        }
        let table = doc
            .entry("dependencies")
            .or_insert(Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or("Ожидается таблица dependencies")?;
        match action {
            Action::Add { name, path } => {
                if name.is_empty()
                    || name.trim() != name
                    || module_path::is_file_import(&name)
                    || matches!(name.as_str(), "." | "..")
                {
                    return Err("Недопустимое имя зависимости".into());
                }
                if table.contains_key(&name) {
                    return Err(format!("{name}: зависимость уже существует"));
                }
                let mut spec = InlineTable::new();
                spec.insert("path", path.into());
                table.insert(&name, toml_edit::value(spec));
            }
            Action::Remove { name } => {
                if table.remove(&name).is_none() {
                    return Err(format!("{name}: зависимость не найдена"));
                }
            }
            Action::Check => unreachable!(),
        }
    }
    let updated = doc.to_string();
    let config = KumirConfig::parse(&updated, &file).map_err(|e| e.to_string())?;
    // A broken second dependency must not prevent repairing the manifest.
    if removing {
        return save(&file, &original, &updated).map_err(|e| e.to_string());
    }
    let mut deps: Vec<_> = config.dependencies.values().collect();
    deps.sort_unstable_by_key(|dep| &dep.name);
    let mut lines = Vec::new();
    let mut roots = Vec::new();
    for dep in deps {
        let source = module_path::resolve_dependency(&config, dep)?;
        lines.push(format!("{} -> {}", dep.name, source.file.display()));
        roots.push(source);
    }
    module_path::load_graph(roots)?;
    if edit {
        save(&file, &original, &updated).map_err(|e| e.to_string())?;
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

fn save(file: &Path, original: &str, updated: &str) -> std::io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    tmp.write_all(updated.as_bytes())?;
    tmp.as_file()
        .set_permissions(fs::metadata(file)?.permissions())?;
    tmp.as_file().sync_all()?;
    if fs::read_to_string(file)? != original {
        return Err(std::io::Error::other("kumir.toml изменён другим процессом"));
    }
    tmp.persist(file)?;
    Ok(())
}
