//! Snapshot the inputs of the same local module graph used by pkg check.
use sha2::{Digest, Sha256};
use shared::{
    module_path::Graph,
    types::{DependencySpec, KumirConfig, LockEntry, LockFile, Program},
};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn relative(root: &Path, path: &Path) -> Result<String, String> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let common = root
        .ancestors()
        .find(|dir| path.starts_with(dir))
        .ok_or("Пакет на другом диске")?;
    let mut parts = vec![".."; root.strip_prefix(common).unwrap().components().count()];
    for component in path.strip_prefix(common).unwrap().components() {
        parts.push(component.as_os_str().to_str().ok_or("Путь не в UTF-8")?);
    }
    Ok(parts.join("/"))
}

pub(super) fn render(
    config: &KumirConfig,
    entries: Vec<(&DependencySpec, PathBuf)>,
    graph: Graph<Program>,
    manifest: &str,
) -> Result<String, String> {
    let root = config
        .project_root
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let path = root.join("kumir.lock");
    if path.is_symlink() {
        return Err("kumir.lock не должен быть символической ссылкой".into());
    }
    let mut lock = LockFile::new(&path);
    let mut inputs = BTreeMap::new();
    // Updates render the candidate manifest before publishing either file.
    inputs.insert(
        relative(&root, &config.config_path)?,
        format!("sha256:{:x}", Sha256::digest(manifest.as_bytes())),
    );
    for file in graph
        .manifests
        .iter()
        .chain(graph.modules.iter().map(|(file, _)| file))
    {
        let key = relative(&root, file)?;
        if key == "kumir.lock" {
            return Err("kumir.lock используется как исходный файл".into());
        }
        if let std::collections::btree_map::Entry::Vacant(slot) = inputs.entry(key) {
            let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            slot.insert(format!("sha256:{:x}", Sha256::digest(bytes)));
        }
    }
    for (dep, source) in entries {
        let dir = dep.path.as_deref().ok_or("Не задан path")?;
        let metadata = KumirConfig::load(dir.join("kumir.toml"))
            .map_err(|e| e.to_string())?
            .metadata;
        lock.update(LockEntry {
            name: dep.name.clone(),
            version: metadata.version,
            source: format!("path:{}", relative(&root, dir)?),
            checksum: Some(
                inputs
                    .get(&relative(&root, &source)?)
                    .ok_or("Путь зависимости изменился")?
                    .clone(),
            ),
            dependencies: Vec::new(),
        });
    }
    let mut expected = lock.to_toml();
    expected.push_str("\n[inputs]\n");
    expected.push_str(&toml::to_string(&inputs).map_err(|e| e.to_string())?);
    Ok(expected)
}

pub(super) fn process(config: &KumirConfig, expected: String, write: bool) -> Result<(), String> {
    let root = &config.project_root;
    let path = root.join("kumir.lock");
    let existing = match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("kumir.lock: {e}")),
    };
    if !write {
        let current = existing.ok_or("Нет kumir.lock. Выполните pkg lock")?;
        let parse = |text: &str| {
            text.parse::<toml::Table>()
                .map_err(|e| format!("kumir.lock: {e}"))
        };
        if parse(&current)? != parse(&expected)? {
            return Err("kumir.lock устарел. Проверьте изменения и выполните pkg lock".into());
        }
        return Ok(());
    }
    if existing.as_deref() == Some(&expected) {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    tmp.write_all(expected.as_bytes())
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    if let Some(previous) = existing {
        if fs::read_to_string(&path).map_err(|e| e.to_string())? != previous {
            return Err("kumir.lock изменён другим процессом".into());
        }
        tmp.persist(path).map_err(|e| e.to_string())?;
    } else {
        tmp.persist_noclobber(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}
