//! Edit only the requested dependency, preserving the rest of kumir.toml.
use shared::{module_path, types::KumirConfig};
mod cache;
mod git;
mod keyring;
mod lock;
mod pq;
mod registry;
mod scaffold;
mod workspace;
use std::{fs, io::Write, path::Path};
use toml_edit::{DocumentMut, InlineTable, Item, Table};

#[derive(clap::Subcommand)]
pub enum Action {
    /// Создать библиотеку в новом каталоге с именем пакета
    New {
        name: String,
        /// Создать приложение с main.kum вместо библиотеки
        #[arg(long)]
        bin: bool,
    },
    /// Инициализировать проект в текущем каталоге
    Init {
        name: String,
        /// Создать приложение с main.kum вместо библиотеки
        #[arg(long)]
        bin: bool,
        /// Создать только манифест для существующего .kum файла
        #[arg(long)]
        from: Option<String>,
    },
    /// Сверить подписи с ключами из репозитория без предоставления доверия
    InspectGit {
        repository: String,
        #[arg(long)]
        rev: String,
    },
    /// Вывести данные из индекса Git для подписи ML-DSA-65
    SigningInput,
    /// Локальные ключи издателей Git-пакетов
    #[command(subcommand)]
    Keyring(keyring::Action),
    /// Управлять общим кэшем Git-пакетов
    #[command(subcommand)]
    Cache(cache::Action),
    /// Управлять несколькими проектами из общего корня
    #[command(subcommand, visible_alias = "ws")]
    Workspace(workspace::Action),
    /// Добавить проверенный выпуск в локальный индекс
    #[command(subcommand)]
    Registry(registry::Action),
    /// Найти пакеты по части имени
    Search {
        #[arg(default_value = "")]
        query: String,
        #[arg(long)]
        index: Option<String>,
    },
    /// Добавить библиотеку по имени из реестра или указать локальный путь
    Add {
        name: String,
        path: Option<String>,
        #[arg(long, conflicts_with = "path")]
        index: Option<String>,
        #[arg(long, conflicts_with = "path")]
        key: Option<std::path::PathBuf>,
        /// Локальное имя для импорта
        #[arg(long)]
        alias: Option<String>,
        /// Ограничение версии пакета
        #[arg(long)]
        require: Option<String>,
    },
    /// Показать прямые зависимости без загрузки и разбора исходников
    List,
    /// Подключить подписанный SSH-коммит из HTTPS-репозитория или локальной копии
    AddGit {
        name: String,
        repository: String,
        #[arg(long)]
        rev: String,
        #[arg(long)]
        key: Option<std::path::PathBuf>,
    },
    /// Восстановить отсутствующие Git-пакеты и проверить kumir.lock
    Install {
        #[arg(long)]
        key: Option<std::path::PathBuf>,
        /// Отдельный ключ издателя для пакета. Можно повторять.
        #[arg(long, value_name = "ИМЯ=ФАЙЛ", conflicts_with = "key")]
        key_for: Vec<String>,
        #[arg(long)]
        offline: bool,
    },
    /// Обновить подписанный Git-пакет до указанного коммита
    Update {
        name: String,
        #[arg(long)]
        rev: String,
        #[arg(long)]
        key: Option<std::path::PathBuf>,
    },
    /// Удалить запись из манифеста, сохранив файлы библиотеки
    Remove { name: String },
    /// Проверить прямые зависимости и вывести пути
    Check {
        /// Сравнить локальный граф с kumir.lock без записи
        #[arg(long)]
        locked: bool,
    },
    /// Зафиксировать версии и контрольные суммы локальных зависимостей
    Lock,
}

pub fn run(action: Action) -> Result<(), String> {
    run_with_origin(action, None)
}

fn dependency_section(doc: &DocumentMut) -> &'static str {
    if !doc.contains_key("dependencies") && doc.contains_key("зависимости") {
        "зависимости"
    } else {
        "dependencies"
    }
}

fn run_with_origin(action: Action, origin: Option<(&str, &str)>) -> Result<(), String> {
    match &action {
        Action::New { name, bin } => return scaffold::create(name, *bin, true),
        Action::Init { name, bin, from } => {
            return match from {
                Some(file) => scaffold::existing(name, *bin, file),
                None => scaffold::create(name, *bin, false),
            };
        }
        Action::InspectGit { repository, rev } => {
            return git::inspect(repository, rev).map_err(|e| e.to_string());
        }
        _ => {}
    }
    if let Action::SigningInput = action {
        return git::signing_input().map_err(|e| e.to_string());
    }
    match &action {
        Action::Registry(command) => return registry::publish(command).map_err(|e| e.to_string()),
        Action::Search { query, index } => {
            return registry::search(query, index.as_deref()).map_err(|e| e.to_string());
        }
        Action::Add {
            name,
            path: None,
            alias,
            require,
            index,
            key,
        } => {
            if alias.is_some() {
                return Err("--alias доступен для локального пути".into());
            }
            return registry::install(name, require.as_deref(), index.as_deref(), key.as_deref())
                .map_err(|e| e.to_string());
        }
        _ => {}
    }
    if let Action::Workspace(command) = action {
        return workspace::run(command).map_err(|e| e.to_string());
    }
    if let Action::Cache(command) = action {
        return cache::run(command).map_err(|e| e.to_string());
    }
    if let Action::Keyring(command) = action {
        return keyring::run(command).map_err(|e| e.to_string());
    }
    if let Action::AddGit {
        name,
        repository,
        rev,
        key,
    } = action
    {
        return git::install(name, &repository, &rev, key.as_deref(), None)
            .map_err(|e| e.to_string());
    }
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let file = root.join("kumir.toml");
    let original = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if matches!(action, Action::List) {
        let config = KumirConfig::parse(&original, &file).map_err(|e| e.to_string())?;
        let mut deps: Vec<_> = config.dependencies.values().collect();
        deps.sort_unstable_by_key(|dep| &dep.name);
        for dep in deps {
            let package = dep.package.as_ref().unwrap_or(&dep.name);
            println!(
                "{}\t{}\t{}",
                dep.name.escape_debug(),
                package.escape_debug(),
                dep.version
            );
        }
        return Ok(());
    }
    let removing = matches!(action, Action::Remove { .. });
    let edit = matches!(action, Action::Add { .. } | Action::Remove { .. });
    let write_lock = matches!(action, Action::Lock);
    let verify_lock = matches!(action, Action::Check { locked: true });
    // Read-only commands need no editable TOML tree or serialization.
    if write_lock || matches!(action, Action::Check { .. }) {
        let config = KumirConfig::parse(&original, &file).map_err(|e| e.to_string())?;
        let (lines, rendered) = resolve(&config, &original, write_lock || verify_lock)?;
        if let Some(expected) = rendered {
            lock::process(&config, expected, write_lock)?;
        }
        for line in lines {
            println!("{line}");
        }
        return Ok(());
    }
    let mut doc = original.parse::<DocumentMut>().map_err(|e| e.to_string())?;
    if let Action::Update { name, rev, key } = action {
        return git::update(&file, &original, doc, &name, &rev, key.as_deref())
            .map_err(|e| e.to_string());
    }
    if let Action::Install {
        key,
        key_for,
        offline,
    } = action
    {
        return git::restore(&original, &doc, key.as_deref(), &key_for, offline)
            .map_err(|e| e.to_string());
    }
    if edit {
        if file.is_symlink() {
            return Err("Нельзя заменить символическую ссылку kumir.toml".into());
        }
        let section = dependency_section(&doc);
        let table = doc
            .entry(section)
            .or_insert(Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or("Ожидается таблица dependencies")?;
        match action {
            Action::Add {
                name: package,
                path: Some(path),
                alias,
                require,
                ..
            } => {
                let name = alias.unwrap_or_else(|| package.clone());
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
                if package != name {
                    spec.insert("package", package.into());
                }
                if let Some(version) = require {
                    spec.insert("version", version.into());
                }
                if let Some((repository, rev)) = origin {
                    spec.insert("repository", repository.into());
                    spec.insert("rev", rev.into());
                }
                table.insert(&name, toml_edit::value(spec));
            }
            Action::Remove { name } => {
                if table.remove(&name).is_none() {
                    return Err(format!("{name}: зависимость не найдена"));
                }
            }
            Action::Registry(_)
            | Action::Search { .. }
            | Action::Add { path: None, .. }
            | Action::New { .. }
            | Action::Init { .. }
            | Action::InspectGit { .. }
            | Action::SigningInput
            | Action::Workspace(_)
            | Action::Cache(_)
            | Action::Keyring(_)
            | Action::Check { .. }
            | Action::List
            | Action::Lock
            | Action::AddGit { .. }
            | Action::Update { .. }
            | Action::Install { .. } => unreachable!(),
        }
    }
    let updated = doc.to_string();
    let config = KumirConfig::parse(&updated, &file).map_err(|e| e.to_string())?;
    // A broken second dependency must not prevent repairing the manifest.
    if removing {
        return save(&file, &original, &updated).map_err(|e| e.to_string());
    }
    let (lines, _) = resolve(&config, &original, false)?;
    if edit {
        save(&file, &original, &updated).map_err(|e| e.to_string())?;
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

fn resolve(
    config: &KumirConfig,
    manifest: &str,
    snapshot: bool,
) -> Result<(Vec<String>, Option<String>), String> {
    let mut deps: Vec<_> = config.dependencies.values().collect();
    deps.sort_unstable_by_key(|dep| &dep.name);
    let mut lines = Vec::new();
    let mut roots = Vec::new();
    let mut entries = Vec::new();
    for dep in deps {
        let source = module_path::resolve_dependency(config, dep)?;
        lines.push(format!("{} -> {}", dep.name, source.file.display()));
        if snapshot {
            entries.push((dep, source.file.clone()));
        }
        roots.push(source);
    }
    let graph = module_path::load_graph(roots)?;
    let rendered = if snapshot {
        Some(lock::render(config, entries, graph, manifest)?)
    } else {
        None
    };
    Ok((lines, rendered))
}

fn save(file: &Path, original: &str, updated: &str) -> std::io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    tmp.write_all(updated.as_bytes())?;
    tmp.as_file()
        .set_permissions(fs::metadata(file)?.permissions())?;
    tmp.as_file().sync_all()?;
    if file.is_symlink() || fs::read_to_string(file)? != original {
        return Err(std::io::Error::other(format!(
            "{} изменён другим процессом",
            file.display()
        )));
    }
    tmp.persist(file)?;
    Ok(())
}
