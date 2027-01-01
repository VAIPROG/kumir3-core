//! Resolve explicit workspace members without changing the process working directory.
use super::{KumirConfig, lock, resolve};
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    io::Write,
    path::{Component, Path},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(clap::Subcommand)]
pub enum Action {
    /// Создать корневой kumir.toml для существующих каталогов
    Init {
        #[arg(required = true)]
        members: Vec<String>,
    },
    /// Вывести имена, версии и каталоги участников
    List,
    /// Проверить зависимости каждого участника
    Check {
        /// Сверить каждый kumir.lock
        #[arg(long)]
        locked: bool,
    },
    /// Обновить kumir.lock каждого участника
    Lock,
}

fn members(text: &str) -> Result<Vec<(KumirConfig, String)>> {
    // Parse relative to an empty base to validate paths before joining them.
    let ws = KumirConfig::parse(text, Path::new("kumir.toml"))?.workspace;
    let root = fs::canonicalize(".")?;
    let mut names = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut projects = Vec::new();
    for path in ws.members.iter().chain(&ws.exclude) {
        if path
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err(format!(
                "Нужен относительный путь внутри workspace: {}",
                path.display()
            )
            .into());
        }
    }
    let excluded: BTreeSet<_> = ws.exclude.iter().map(|p| root.join(p)).collect();
    for path in &ws.members {
        if excluded.contains(&root.join(path)) {
            continue;
        }
        let dir = root
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if !dir.starts_with(&root) || !dirs.insert(dir.clone()) {
            return Err(
                format!("Повтор или выход за пределы workspace: {}", path.display()).into(),
            );
        }
        let file = dir.join("kumir.toml");
        if file.is_symlink() || !file.is_file() {
            return Err(format!("Нужен обычный файл {}", file.display()).into());
        }
        let manifest = fs::read_to_string(&file)?;
        let config =
            KumirConfig::parse(&manifest, &file).map_err(|e| format!("{}: {e}", file.display()))?;
        let name = &config.metadata.name;
        if name.trim().is_empty() || !names.insert(name.clone()) {
            return Err(format!(
                "{}: пустое или повторное имя пакета '{name}'",
                file.display()
            )
            .into());
        }
        projects.push((config, manifest));
    }
    if projects.is_empty() {
        return Err("Нет участников в [workspace].members".into());
    }
    Ok(projects)
}

pub(super) fn run(action: Action) -> Result<()> {
    if let Action::Init { members: paths } = action {
        let mut workspace = toml::Table::new();
        workspace.insert("members".into(), toml::Value::try_from(paths)?);
        let mut doc = toml::Table::new();
        doc.insert("workspace".into(), workspace.into());
        let text = toml::to_string(&doc)?;
        members(&text)?;
        let mut tmp = tempfile::NamedTempFile::new_in(".")?;
        tmp.write_all(text.as_bytes())?;
        tmp.persist_noclobber("kumir.toml")?;
        return Ok(());
    }
    let projects = members(&fs::read_to_string("kumir.toml")?)?;
    let write = matches!(action, Action::Lock);
    let snapshot = write || matches!(action, Action::Check { locked: true });
    let mut pending = Vec::new();
    for (project, manifest) in &projects {
        let name = &project.metadata.name;
        if matches!(action, Action::List) {
            println!(
                "{}\t{}\t{}",
                name.escape_debug(),
                project.metadata.version,
                project.project_root.display()
            );
            continue;
        }
        let (_, expected) =
            resolve(project, manifest, snapshot).map_err(|e| format!("{name}: {e}"))?;
        if let Some(expected) = expected {
            pending.push((project, expected));
        }
    }
    // Validate every graph before writing the first lock.
    for (project, expected) in pending {
        lock::process(project, expected, write)
            .map_err(|e| format!("{}: {e}", project.metadata.name))?;
    }
    if !matches!(action, Action::List) {
        println!("Проектов: {}", projects.len());
    }
    Ok(())
}
