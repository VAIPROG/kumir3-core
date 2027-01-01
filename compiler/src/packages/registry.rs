//! The index selects a commit. Only the local keyring or an explicit key grants trust.
use super::{git, keyring};
use serde::{Deserialize, Serialize};
use shared::types::{Version, VersionSpec};
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const LIMIT: u64 = 4 * 1024 * 1024;

#[derive(clap::Subcommand)]
pub enum Action {
    /// Проверить подписанный коммит и записать его версию в локальный индекс
    Publish {
        name: String,
        repository: String,
        #[arg(long)]
        rev: String,
        #[arg(long)]
        key: Option<PathBuf>,
        #[arg(long)]
        index: Option<String>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Index {
    format: u32,
    package: Vec<Release>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Release {
    name: String,
    version: String,
    repository: String,
    rev: String,
}

fn location(index: Option<&str>) -> Result<String> {
    if let Some(path) = index {
        return Ok(path.to_owned());
    }
    if let Some(path) = std::env::var_os("KUMIR_PKG_INDEX") {
        return path
            .into_string()
            .map_err(|_| "Неверный KUMIR_PKG_INDEX".into());
    }
    Ok(dirs::config_dir()
        .ok_or("Нет каталога конфигурации")?
        .join("kumir3/index.toml")
        .to_str()
        .ok_or("Путь не в UTF-8")?
        .to_owned())
}

fn version(text: &str) -> Result<Version> {
    let v = Version::parse(text)?;
    if v.is_prerelease() || v.build_meta.is_some() || v.to_string() != text {
        return Err("Нужна версия вида 1.2.3 без суффиксов".into());
    }
    Ok(v)
}

fn validate(index: &Index, remote: bool) -> Result<()> {
    if index.format != 1 {
        return Err("Неизвестный формат реестра".into());
    }
    let mut seen = BTreeSet::new();
    for entry in &index.package {
        if !entry.name.starts_with(char::is_alphanumeric)
            || !entry
                .name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("Недопустимое имя пакета в реестре".into());
        }
        if !seen.insert((&entry.name, version(&entry.version)?)) {
            return Err("Версия уже опубликована".into());
        }
        if entry.rev.len() != 40 || !entry.rev.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("Нужен полный SHA коммита".into());
        }
        keyring::source(&entry.repository)?;
        if !entry.repository.starts_with("https://")
            && (remote || !Path::new(&entry.repository).is_absolute())
        {
            return Err(
                "Для сетевого реестра нужен HTTPS, локальный путь должен быть абсолютным".into(),
            );
        }
    }
    Ok(())
}

fn load(source: &str) -> Result<Index> {
    let remote = source.starts_with("https://");
    let bytes = if remote {
        keyring::source(source)?;
        let client: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        let mut response = client.get(source).call()?;
        if response.status() != 200 {
            return Err("Реестр не вернул HTTP 200".into());
        }
        response
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_vec()?
    } else {
        if source.contains("://") {
            return Err("Нужен HTTPS или путь к индексу".into());
        }
        let mut data = Vec::new();
        if !Path::new(source).is_file() {
            return Err(format!(
                "Не найден файл индекса {source}. Укажите --index или KUMIR_PKG_INDEX"
            )
            .into());
        }
        fs::File::open(source)
            .map_err(|e| format!("Индекс {source}: {e}"))?
            .take(LIMIT + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > LIMIT {
            return Err("Индекс больше 4 МиБ".into());
        }
        data
    };
    let index = toml::from_str(std::str::from_utf8(&bytes)?)?;
    validate(&index, remote)?;
    Ok(index)
}

pub(super) fn publish(action: &Action) -> Result<()> {
    let Action::Publish {
        name,
        repository,
        rev,
        key,
        index,
    } = action;
    let source = location(index.as_deref())?;
    if source.contains("://") {
        return Err("Публикация доступна только в локальный индекс".into());
    }
    let path = std::path::absolute(&source)?;
    let dir = path.parent().ok_or("Нет каталога индекса")?;
    let repository = keyring::source(repository)?;
    let rev = rev.to_ascii_lowercase();
    let release = Release {
        name: name.clone(),
        version: git::published_version(name, &repository, &rev, key.as_deref())?,
        repository,
        rev,
    };
    fs::create_dir_all(dir)?;
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".kumir-index.lock"))?;
    guard.lock()?;
    if path.is_symlink() {
        return Err("Индекс не должен быть ссылкой".into());
    }
    let mut data = if path.try_exists()? {
        load(&source)?
    } else {
        Index {
            format: 1,
            package: Vec::new(),
        }
    };
    data.package.push(release);
    validate(&data, false)?;
    let text = toml::to_string(&data)?;
    if text.len() as u64 > LIMIT {
        return Err("Индекс больше 4 МиБ".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    println!("Обновлён индекс {}", source);
    Ok(())
}

pub(super) fn search(query: &str, index: Option<&str>) -> Result<()> {
    let mut packages = load(&location(index)?)?.package;
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    for entry in packages.iter().filter(|e| e.name.contains(query)) {
        println!("{}\t{}\t{}", entry.name, entry.version, entry.rev);
    }
    Ok(())
}

pub(super) fn install(
    name: &str,
    require: Option<&str>,
    index: Option<&str>,
    key: Option<&Path>,
) -> Result<()> {
    let spec = VersionSpec::parse(require.unwrap_or("*"))?;
    let data = load(&location(index)?)?;
    let selected = data
        .package
        .iter()
        .filter(|e| e.name == name)
        .filter_map(|e| version(&e.version).ok().map(|v| (v, e)))
        .filter(|(v, _)| spec.matches(v))
        .max_by(|a, b| a.0.cmp(&b.0))
        .ok_or("Нет подходящей версии в реестре")?
        .1;
    git::install(
        name.to_owned(),
        &selected.repository,
        &selected.rev,
        key,
        Some((&selected.version, require)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_index_only_references_https_and_canonical_releases() {
        let mut index = Index {
            format: 1,
            package: vec![Release {
                name: "math".into(),
                version: "1.2.3".into(),
                rev: "b".repeat(40),
                repository: std::env::current_dir()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            }],
        };
        assert!(validate(&index, false).is_ok());
        assert!(validate(&index, true).is_err());
        index.package[0].repository = "https://example.org/math.git".into();
        assert!(validate(&index, true).is_ok());
        for bad in ["1", "1.2.3.4", "1.2.3-rc.1", "1.2.3+extra"] {
            index.package[0].version = bad.into();
            assert!(validate(&index, true).is_err());
        }
    }
}
