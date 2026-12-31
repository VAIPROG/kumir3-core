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
const REVOKED: &str = "revoked";

#[derive(clap::Subcommand)]
pub enum Action {
    /// Показать доверенные и отозванные привязки
    List,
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

fn source(repository: &str) -> Result<String> {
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

fn normalize(text: &str) -> Result<String> {
    let mut fields = text.split_whitespace();
    let kind = fields.next().unwrap_or_default();
    let data = fields.next().unwrap_or_default();
    if text.trim().lines().count() != 1 || kind != "ssh-ed25519" || data.is_empty() {
        return Err("Нужен один открытый ключ ssh-ed25519".into());
    }
    Ok(format!("{kind} {data}"))
}

fn fingerprint(key: &str) -> Result<String> {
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

pub(super) fn resolve(name: &str, repository: &str, explicit: Option<&Path>) -> Result<String> {
    let id = source(repository)?;
    let store = load(&location()?)?;
    let pinned = store.get(name).and_then(|sources| sources.get(&id));
    if pinned.is_some_and(|s| s == REVOKED) {
        return Err(format!("{name}: доверие отозвано").into());
    }
    let given = explicit
        .map(|p| -> Result<_> { normalize(&fs::read_to_string(p)?) })
        .transpose()?;
    if let Some(value) = pinned {
        let trusted = normalize(value)?;
        if given.is_some_and(|k| k != trusted) {
            return Err(format!("{name}: ключ не совпадает с доверенным").into());
        }
        return Ok(trusted);
    }
    given.ok_or_else(|| {
        format!("{name}: укажите доверенный открытый ключ через --key или --key-for").into()
    })
}

pub(super) fn run(action: Action) -> Result<()> {
    let path = location()?;
    if matches!(action, Action::List) {
        for (name, sources) in load(&path)? {
            for (repository, value) in sources {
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
