//! User-managed trust for signed Git imports. No trust material comes from kumir.toml.
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Store = BTreeMap<String, BTreeMap<String, String>>;
// Source keys are absolute paths or HTTPS URLs. This slot cannot be a source.
const PUBLISHER: &str = "publisher:";
const REVOKED: &str = "revoked";

#[derive(clap::Subcommand)]
pub enum Action {
    /// Показать доверенные и отозванные привязки
    List,
    /// Закрепить отпечаток для семейства пакетов ИЗДАТЕЛЬ-*
    TrustPublisher {
        publisher: String,
        #[arg(long)]
        fingerprint: String,
        /// SHA-256 открытого ключа ML-DSA-65 в DER, 64 шестнадцатеричных символа
        #[arg(long)]
        ml_dsa_sha256: Option<String>,
    },
    /// Заменить отпечатки после независимой сверки старых и новых ключей
    RotatePublisher {
        publisher: String,
        #[arg(long)]
        old_fingerprint: String,
        #[arg(long)]
        fingerprint: String,
        #[arg(long, requires = "ml_dsa_sha256")]
        old_ml_dsa_sha256: Option<String>,
        #[arg(long)]
        ml_dsa_sha256: Option<String>,
    },
    /// Запретить новые загрузки семейства ИЗДАТЕЛЬ-*
    RevokePublisher { publisher: String },
    /// Доверять издателю после независимой сверки отпечатка
    Trust {
        name: String,
        repository: String,
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        fingerprint: String,
    },
    /// Запретить новые загрузки до явного подтверждения доверия
    Revoke { name: String, repository: String },
}

fn location() -> Result<PathBuf> {
    let base = dirs::config_dir()
        .filter(|dir| dir.is_absolute())
        .ok_or("Нет каталога конфигурации пользователя")?;
    Ok(base.join("kumir3").join("publishers.toml"))
}

pub(super) fn source(repository: &str) -> Result<String> {
    if let Some(rest) = repository.strip_prefix("https://") {
        if rest.is_empty()
            || rest.contains(['@', '?', '#', '\\'])
            || rest.chars().any(char::is_whitespace)
        {
            return Err("Нужен HTTPS-адрес без реквизитов доступа".into());
        }
        return Ok(repository.to_owned());
    }
    if repository.contains("://") {
        return Err("Поддерживаются HTTPS и локальные каталоги".into());
    }
    Ok(std::path::absolute(repository)?
        .to_str()
        .ok_or("Путь не в UTF-8")?
        .to_owned())
}

fn load(path: &Path) -> Result<Store> {
    if path.is_symlink() {
        return Err("Недопустимая ссылка на хранилище ключей".into());
    }
    match fs::read_to_string(path) {
        Ok(text) => Ok(toml::from_str(&text)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Store::new()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn normalize(text: &str) -> Result<String> {
    let mut fields = text.split_whitespace();
    let kind = fields.next().unwrap_or_default();
    let data = fields.next().unwrap_or_default();
    if text.trim().lines().count() != 1 || kind != "ssh-ed25519" || data.is_empty() {
        return Err("Нужен один открытый ключ ssh-ed25519".into());
    }
    Ok(format!("{kind} {data}"))
}

pub(super) fn fingerprint(key: &str) -> Result<String> {
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "{key}")?;
    let output = Command::new("ssh-keygen")
        .args(["-l", "-E", "sha256", "-f"])
        .arg(file.path())
        .output()?;
    if !output.status.success() {
        return Err("Ошибка чтения открытого ключа".into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_whitespace()
        .nth(1)
        .filter(|s| s.starts_with("SHA256:"))
        .ok_or("Нет отпечатка SHA256")?
        .to_owned())
}

pub(super) enum Trust {
    Key(String),
    // Only a locally pinned fingerprint can enable discovery from Git.
    Discover(String),
}

pub(super) fn check_published(text: &str, expected: &str) -> Result<String> {
    let key = normalize(text)?;
    if fingerprint(&key)? != expected {
        return Err("Отпечаток ключа издателя не совпадает".into());
    }
    Ok(key)
}

pub(super) fn resolve(
    name: &str,
    repository: &str,
    explicit: Option<&Path>,
) -> Result<(Trust, Option<String>)> {
    let id = source(repository)?;
    let store = load(&location()?)?;
    let pinned = store.get(name).and_then(|sources| sources.get(&id));
    let publisher = name
        .split_once('-')
        .and_then(|(prefix, _)| store.get(prefix))
        .and_then(|sources| sources.get(PUBLISHER));
    if [pinned, publisher]
        .into_iter()
        .flatten()
        .any(|s| s == REVOKED)
    {
        return Err(format!("{name}: доверие отозвано").into());
    }
    let given = explicit
        .map(|p| -> Result<_> { normalize(&fs::read_to_string(p)?) })
        .transpose()?;
    let known = if let Some(value) = pinned {
        let trusted = normalize(value)?;
        if given.is_some_and(|k| k != trusted) {
            return Err(format!("{name}: ключ не совпадает с доверенным").into());
        }
        Some(trusted)
    } else {
        given
    };
    // Keep both pins in a single record. Legacy readers fail the SSH
    // fingerprint comparison instead of silently ignoring the second pin.
    let (ssh, pq) = match publisher {
        Some(pin) => match pin.split_once("|ml-dsa-65:") {
            Some((ssh, pq)) => (Some(ssh), Some(pq.to_owned())),
            None => (Some(pin.as_str()), None),
        },
        None => (None, None),
    };
    let trust = match (known, ssh) {
        (Some(key), Some(fp)) => Trust::Key(check_published(&key, fp)?),
        (Some(key), None) => Trust::Key(key),
        (None, Some(fp)) => Trust::Discover(fp.to_owned()),
        (None, None) => {
            return Err(format!(
                "{name}: укажите доверенный открытый ключ через --key или --key-for"
            )
            .into());
        }
    };
    Ok((trust, pq))
}

fn validate_publisher(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    {
        return Err("Имя издателя: строчные латинские буквы и цифры".into());
    }
    Ok(())
}

fn publisher_pin(fp: &str, ml_dsa_sha256: Option<String>) -> Result<String> {
    if !fp.strip_prefix("SHA256:").is_some_and(|s| {
        s.len() == 43
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/')
    }) {
        return Err("Нужен полный SSH-отпечаток SHA256".into());
    }
    let pin = if let Some(hash) = ml_dsa_sha256 {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Нужен SHA-256 ключа ML-DSA-65".into());
        }
        format!("{fp}|ml-dsa-65:{}", hash.to_ascii_lowercase())
    } else {
        fp.to_owned()
    };
    Ok(pin)
}

pub(super) fn run(action: Action) -> Result<()> {
    let path = location()?;
    if matches!(action, Action::List) {
        for (name, sources) in load(&path)? {
            for (repository, value) in sources {
                if repository == PUBLISHER {
                    println!("{name}-* {value}");
                    continue;
                }
                let label = if value == REVOKED {
                    "отозван".to_owned()
                } else {
                    fingerprint(&normalize(&value)?)?
                };
                println!("{name:?} {repository:?} {label}");
            }
        }
        return Ok(());
    }
    let dir = path.parent().ok_or("Нет каталога ключей")?;
    fs::create_dir_all(dir)?;
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("publishers.lock"))?;
    guard.lock()?;
    let mut store = load(&path)?;
    match action {
        Action::TrustPublisher {
            publisher,
            fingerprint: fp,
            ml_dsa_sha256,
        } => {
            validate_publisher(&publisher)?;
            let pin = publisher_pin(&fp, ml_dsa_sha256)?;
            let sources = store.entry(publisher).or_default();
            if sources
                .get(PUBLISHER)
                .is_some_and(|old| old != REVOKED && old != &fp && old != &pin)
            {
                return Err("Сначала отзовите прежний ключ издателя".into());
            }
            sources.insert(PUBLISHER.into(), pin);
        }
        Action::RotatePublisher {
            publisher,
            old_fingerprint,
            fingerprint,
            old_ml_dsa_sha256,
            ml_dsa_sha256,
        } => {
            validate_publisher(&publisher)?;
            let expected = publisher_pin(&old_fingerprint, old_ml_dsa_sha256)?;
            let next = publisher_pin(&fingerprint, ml_dsa_sha256)?;
            let current = store
                .get_mut(&publisher)
                .and_then(|sources| sources.get_mut(PUBLISHER))
                .ok_or("Издатель не найден")?;
            if current != &expected {
                return Err("Прежние отпечатки не совпадают или доверие отозвано".into());
            }
            *current = next;
        }
        Action::RevokePublisher { publisher } => {
            validate_publisher(&publisher)?;
            *store
                .get_mut(&publisher)
                .and_then(|s| s.get_mut(PUBLISHER))
                .ok_or("Издатель не найден")? = REVOKED.into();
        }
        Action::Trust {
            name,
            repository,
            key,
            fingerprint: expected,
        } => {
            let key = normalize(&fs::read_to_string(key)?)?;
            if fingerprint(&key)? != expected {
                return Err("Отпечаток ключа не совпадает".into());
            }
            let sources = store.entry(name).or_default();
            let id = source(&repository)?;
            if sources.get(&id).is_some_and(|v| v != REVOKED && v != &key) {
                return Err("Сначала отзовите прежний ключ".into());
            }
            sources.insert(id, key);
        }
        Action::Revoke { name, repository } => {
            let id = source(&repository)?;
            *store
                .get_mut(&name)
                .and_then(|m| m.get_mut(&id))
                .ok_or("Привязка не найдена")? = REVOKED.into();
        }
        Action::List => unreachable!(),
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(toml::to_string(&store)?.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
