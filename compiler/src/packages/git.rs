//! Import an explicitly trusted SSH-signed Git snapshot. Never check out a worktree.
use super::{keyring::Trust, pq};
use shared::module_path;
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Repository(PathBuf);

impl Repository {
    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.git_input(args, std::process::Stdio::null())
    }

    fn git_input(&self, args: &[&str], input: std::process::Stdio) -> Result<Vec<u8>> {
        let mut command = Command::new("git");
        command.stdin(input);
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                command.env_remove(key);
            }
        }
        let output = command
            .current_dir(&self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.0.join("empty-config"))
            .env("GIT_TERMINAL_PROMPT", "0")
            .env(
                "GIT_ALLOW_PROTOCOL",
                if args.iter().any(|a| a.starts_with("https://")) {
                    "https"
                } else {
                    "file"
                },
            )
            .args([
                "-c",
                "http.followRedirects=false",
                "-c",
                "core.hooksPath=disabled-hooks",
            ])
            .args(args)
            .output()?;
        if !output.status.success() {
            return Err(format!("Git: ошибка команды {}", args[0]).into());
        }
        Ok(output.stdout)
    }

    fn published_key(&self, rev: &str) -> Result<String> {
        let entry = self.git(&["ls-tree", "-lz", rev, "--", "kumir.pub"])?;
        let fields: Vec<_> = std::str::from_utf8(&entry)?.split_whitespace().collect();
        if !matches!(
            fields.as_slice(),
            ["100644" | "100755", "blob", _, _, "kumir.pub\0"]
        ) || fields[3].parse::<usize>()? > 4096
        {
            return Err("Нужен обычный файл kumir.pub до 4096 байт в корне пакета".into());
        }
        let bytes = self.git(&["cat-file", "blob", fields[2]])?;
        super::keyring::normalize(std::str::from_utf8(&bytes)?)
    }

    fn download(&self, url: &str, rev: &str) -> Result<()> {
        self.git(&["init", "--bare", "--template=", "."])?;
        let local;
        let remote = if url.starts_with("https://") {
            url
        } else {
            local = Path::new(url).canonicalize()?;
            local.to_str().ok_or("Путь не в UTF-8")?
        };
        self.git(&[
            "fetch",
            "--keep",
            "--no-tags",
            "--depth=1",
            "--no-recurse-submodules",
            "--",
            remote,
            rev,
        ])?;
        Ok(())
    }

    fn verify(&self, rev: &str, trust: Trust) -> Result<()> {
        let key = match trust {
            Trust::Key(key) => key,
            Trust::Discover(fp) => super::keyring::check_published(&self.published_key(rev)?, &fp)?,
        };
        self.verify_commit(rev, &key)
    }

    fn verify_commit(&self, rev: &str, key: &str) -> Result<()> {
        fs::write(self.0.join("allowed"), format!("publisher {key}\n"))?;
        // %G? is G only for a valid signature by a trusted signer. Require the
        // fetched object itself to be the requested commit, not an annotated tag.
        let status = self.git(&[
            "-c",
            "gpg.ssh.allowedSignersFile=allowed",
            "-c",
            "gpg.program=false",
            "-c",
            "gpg.x509.program=false",
            "log",
            "-1",
            "--format=%H:%G?",
            "FETCH_HEAD",
        ])?;
        if std::str::from_utf8(&status)?.trim_end() != format!("{rev}:G") {
            return Err("Подпись коммита не подтверждена указанным SSH-ключом".into());
        }
        Ok(())
    }

    fn files(&self, rev: &str, dual: bool) -> Result<pq::Files> {
        let mut files = pq::Files::new();
        let tree = self.git(&["ls-tree", "-rlz", rev])?;
        let mut remaining = 32 * 1024 * 1024usize;
        for row in tree.split(|b| *b == 0).filter(|row| !row.is_empty()) {
            let (info, name) = std::str::from_utf8(row)?
                .split_once('\t')
                .ok_or("Некорректное дерево Git")?;
            if !(pq::source(name)
                || (dual && matches!(name, "kumir.pub" | pq::PUBLIC | pq::SIGNATURE)))
            {
                continue;
            }
            let fields: Vec<_> = info.split_whitespace().collect();
            if !matches!(fields.as_slice(), ["100644" | "100755", "blob", _, _])
                || name.contains(['\\', ':'])
                || name
                    .split('/')
                    .any(|s| s.is_empty() || s.starts_with('.') || s.ends_with(['.', ' ']))
            {
                return Err(format!("Недопустимый файл пакета: {name}").into());
            }
            remaining = remaining
                .checked_sub(fields[3].parse()?)
                .ok_or("Исходники превышают 32 МиБ")?;
            let bytes = self.git(&["cat-file", "blob", fields[2]])?;
            files.insert(name.to_owned(), bytes);
        }
        Ok(files)
    }

    fn export(&self, root: &Path, rev: &str, pin: Option<&str>) -> Result<()> {
        let files = self.files(rev, pin.is_some())?;
        if let Some(pin) = pin {
            pq::verify(&files, pin)?;
        }
        for (name, bytes) in files {
            if !pq::source(&name) {
                continue;
            }
            let path = root.join(name);
            fs::create_dir_all(path.parent().ok_or("Нет каталога")?)?;
            fs::File::create_new(path)?.write_all(&bytes)?;
        }
        let source = module_path::resolve(root, "./")?.ok_or("Не найден пакет")?;
        let root = root.canonicalize()?;
        let mut id = 0;
        module_path::graph(vec![source], |source| {
            if !source.file.starts_with(&root)
                || source
                    .manifests
                    .iter()
                    .any(|m| !m.canonicalize().is_ok_and(|p| p.starts_with(&root)))
            {
                return Err("Импорт выходит за пределы подписанного пакета".into());
            }
            id += 1;
            module_path::parse_module(source, id, false)
        })?;
        Ok(())
    }
}

pub(super) fn inspect(url: &str, rev: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    directory(rev)?;
    let temp = tempfile::tempdir()?;
    let repo = Repository(temp.path().to_owned());
    repo.download(url, rev)?;
    let key = repo.published_key(rev)?;
    repo.verify_commit(rev, &key)?;
    let ssh = super::keyring::fingerprint(&key)?;
    // An SSH-only inspection needs no source blobs.
    let pq_entries = repo.git(&["ls-tree", "-z", rev, "--", pq::PUBLIC, pq::SIGNATURE])?;
    let pq_pin = if !pq_entries.is_empty() {
        let files = repo.files(rev, true)?;
        let public = files.get(pq::PUBLIC).ok_or("Нет kumir.mldsa65.pub")?;
        let hash = format!("{:x}", Sha256::digest(public));
        pq::verify(&files, &hash)?;
        Some(hash)
    } else {
        None
    };
    println!("Ключи из Git. Личность издателя не подтверждена. Сверьте отпечатки независимо.");
    println!("SSH {ssh}");
    if let Some(hash) = pq_pin {
        println!("ML-DSA-65 {hash}");
    }
    Ok(())
}

pub(super) fn signing_input() -> Result<()> {
    let repo = Repository(std::env::current_dir()?);
    let tree = repo.git(&["write-tree"])?;
    let files = repo.files(std::str::from_utf8(&tree)?.trim(), true)?;
    std::io::stdout().lock().write_all(&pq::message(&files)?)?;
    Ok(())
}

fn directory(rev: &str) -> Result<String> {
    if rev.len() != 40 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Нужен полный SHA коммита Git из 40 символов".into());
    }
    Ok(format!("kumir-git-{rev}"))
}

// Cache only the pack, never repository config, refs, hooks or a trust decision.
const MAX_PACK: u64 = 64 * 1024 * 1024;

fn cache_path(url: &str, rev: &str) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    if std::env::var_os("KUMIR_PKG_NO_CACHE").is_some() {
        return None;
    }
    let source = super::keyring::source(url).ok()?;
    let id = Sha256::digest(source.as_bytes());
    Some(
        super::cache::directory()
            .ok()?
            .join(format!("{id:x}-{rev}.pack")),
    )
}

impl Repository {
    fn load_pack(&self, path: &Path, rev: &str) -> Result<()> {
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MAX_PACK {
            return Err("Недопустимый файл кэша".into());
        }
        self.git(&["init", "--bare", "--template=", "."])?;
        self.git_input(&["index-pack", "--stdin"], fs::File::open(path)?.into())?;
        fs::write(self.0.join("shallow"), format!("{rev}\n"))?;
        fs::write(self.0.join("FETCH_HEAD"), format!("{rev}\n"))?;
        self.git(&["cat-file", "-e", rev])?;
        Ok(())
    }

    fn save_pack(&self, path: &Path) -> Result<()> {
        let dir = path.parent().ok_or("Нет каталога кэша")?;
        for entry in fs::read_dir(self.0.join("objects/pack"))? {
            let file = entry?.path();
            if file.extension().is_some_and(|ext| ext == "pack")
                && file.metadata()?.len() <= MAX_PACK
            {
                fs::create_dir_all(dir)?;
                let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
                std::io::copy(&mut fs::File::open(file)?, &mut tmp)?;
                super::cache::publish(tmp, path)?;
                break;
            }
        }
        Ok(())
    }
}

// Track only directories successfully created by this invocation.
#[derive(Default)]
struct Pending(Vec<String>);

impl Pending {
    fn fetch(
        &mut self,
        name: &str,
        url: &str,
        rev: &str,
        key: Option<&Path>,
        offline: bool,
    ) -> Result<String> {
        let path = directory(rev)?;
        if Path::new(&path).try_exists()? {
            return Err(format!("{path} уже существует").into());
        }
        let (key, pin) = super::keyring::resolve(name, url, key)?;
        let temp = tempfile::tempdir()?;
        let cache = cache_path(url, rev);
        let mut repo = Repository(temp.path().join("cached"));
        let hit = cache.as_ref().is_some_and(|file| {
            fs::create_dir(&repo.0).is_ok() && repo.load_pack(file, rev).is_ok()
        });
        if !hit {
            if offline {
                return Err(format!("{name}: нет пригодной копии в кэше (--offline)").into());
            }
            repo = Repository(temp.path().join("remote"));
            fs::create_dir(&repo.0)?;
            repo.download(url, rev)?;
        }
        repo.verify(rev, key)?;
        fs::create_dir(&path)?;
        self.0.push(path.clone());
        repo.export(Path::new(&path), rev, pin.as_deref())?;
        if !hit && let Some(file) = cache {
            // A read-only or full cache must not break a verified installation.
            let _ = repo.save_pack(&file);
        }
        Ok(path)
    }

    fn commit(mut self) {
        self.0.clear();
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        for path in &self.0 {
            if let Err(e) = fs::remove_dir_all(path) {
                eprintln!("Не удалось убрать неполную установку {path}: {e}");
            }
        }
    }
}

pub(super) fn published_version(
    name: &str,
    url: &str,
    rev: &str,
    key: Option<&Path>,
) -> Result<String> {
    directory(rev)?;
    let (trust, pin) = super::keyring::resolve(name, url, key)?;
    let tmp = tempfile::tempdir()?;
    let repo = Repository(tmp.path().to_owned());
    repo.download(url, rev)?;
    repo.verify(rev, trust)?;
    let src = tempfile::tempdir()?;
    repo.export(src.path(), rev, pin.as_deref())?;
    package_version(src.path(), name)
}

fn package_version(root: &Path, name: &str) -> Result<String> {
    let file = root.join("kumir.toml");
    let cfg = shared::types::KumirConfig::load(&file)?;
    if cfg.metadata.name != name {
        return Err("Имя пакета не совпадает с манифестом".into());
    }
    let doc = fs::read_to_string(file)?.parse::<toml::Table>()?;
    let package = doc
        .get("project")
        .or_else(|| doc.get("проект"))
        .or_else(|| doc.get("package"))
        .ok_or("Нет секции package")?;
    let version = package
        .get("version")
        .or_else(|| package.get("версия"))
        .and_then(|v| v.as_str())
        .ok_or("Нет версии пакета")?;
    Ok(version.to_owned())
}

pub(super) fn install(
    name: String,
    url: &str,
    rev: &str,
    key: Option<&Path>,
    selected: Option<(&str, Option<&str>)>,
) -> Result<()> {
    let rev = rev.to_ascii_lowercase();
    let mut pending = Pending::default();
    let path = pending.fetch(name.as_ref(), url, &rev, key, false)?;
    if let Some((version, _)) = selected
        && package_version(Path::new(&path), &name)? != version
    {
        return Err("Версия пакета не совпадает с реестром".into());
    }
    super::run_with_origin(
        super::Action::Add {
            name,
            path: Some(path),
            index: None,
            key: None,
            alias: None,
            require: selected.and_then(|(_, req)| req).map(str::to_owned),
        },
        Some((url, &rev)),
    )?;
    pending.commit();
    Ok(())
}

pub(super) fn restore(
    manifest: &str,
    doc: &toml_edit::DocumentMut,
    key: Option<&Path>,
    key_for: &[String],
    offline: bool,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    let file = Path::new("kumir.lock");
    if file.is_symlink() || !file.is_file() {
        return Err("Нужен обычный файл kumir.lock".into());
    }
    let lock = fs::read_to_string(file)?
        .parse::<toml::Table>()
        .map_err(|e| format!("kumir.lock: {e}"))?;
    // Authenticate the source declarations against the trusted snapshot before any fetch.
    let expected = format!("sha256:{:x}", Sha256::digest(manifest.as_bytes()));
    if lock
        .get("inputs")
        .and_then(|v| v.get("kumir.toml"))
        .and_then(|v| v.as_str())
        != Some(expected.as_str())
    {
        return Err("kumir.toml не соответствует kumir.lock".into());
    }
    let mut keys = std::collections::HashMap::new();
    for entry in key_for {
        let (name, filename) = entry
            .split_once('=')
            .filter(|(n, f)| !n.is_empty() && !f.is_empty())
            .ok_or("Ожидается --key-for ИМЯ=ФАЙЛ")?;
        if doc
            .get(super::dependency_section(doc))
            .and_then(|deps| deps.get(name))
            .and_then(|spec| spec.get("repository"))
            .is_none()
        {
            return Err(format!("Нет Git-пакета '{name}'").into());
        }
        if keys.insert(name, Path::new(filename)).is_some() {
            return Err(format!("{name}: ключ задан повторно").into());
        }
    }
    let mut pending = Pending::default();
    if let Some(deps) = doc
        .get(super::dependency_section(doc))
        .and_then(|v| v.as_table_like())
    {
        for (name, spec) in deps.iter() {
            let Some(url) = spec.get("repository").and_then(|v| v.as_str()) else {
                continue;
            };
            let rev = spec
                .get("rev")
                .and_then(|v| v.as_str())
                .ok_or("Нет rev для Git-пакета")?;
            let path = directory(rev)?;
            if spec.get("path").and_then(|v| v.as_str()) != Some(path.as_str())
                || Path::new(&path).is_symlink()
            {
                return Err(format!("{name}: недопустимый путь Git-пакета").into());
            }
            if Path::new(&path).try_exists()? {
                continue;
            }
            pending.fetch(
                name,
                url,
                rev,
                key.or_else(|| keys.get(name).copied()),
                offline,
            )?;
        }
    }
    super::run(super::Action::Check { locked: true })?;
    pending.commit();
    Ok(())
}

pub(super) fn update(
    file: &Path,
    original: &str,
    mut doc: toml_edit::DocumentMut,
    name: &str,
    rev: &str,
    key: Option<&Path>,
) -> Result<()> {
    use shared::types::KumirConfig;
    let snapshot = |text: &str| -> Result<String> {
        let config = KumirConfig::parse(text, file)?;
        super::resolve(&config, text, true)?
            .1
            .ok_or_else(|| "Нет снимка зависимостей".into())
    };
    if file.is_symlink() {
        return Err("Нельзя заменить ссылку kumir.toml".into());
    }
    let lock = file.with_file_name("kumir.lock");
    if lock.is_symlink() {
        return Err("Нельзя заменить ссылку kumir.lock".into());
    }
    let previous = fs::read_to_string(&lock).map_err(|e| format!("kumir.lock: {e}"))?;
    let verify = || -> Result<()> {
        if snapshot(original)?.parse::<toml::Table>()? != previous.parse::<toml::Table>()? {
            return Err("kumir.lock устарел. Сначала проверьте локальные изменения".into());
        }
        Ok(())
    };
    verify()?;
    let section = super::dependency_section(&doc);
    let spec = doc
        .get_mut(section)
        .and_then(|d| d.get_mut(name))
        .and_then(|s| s.as_table_like_mut())
        .ok_or("Нет такой Git-зависимости")?;
    let field = |k: &str| {
        spec.get(k)
            .and_then(|v| v.as_str())
            .ok_or("Нужна зависимость из pkg add-git")
    };
    let url = field("repository")?;
    let old = field("rev")?;
    let rev = rev.to_ascii_lowercase();
    if field("path")? != directory(old)? {
        return Err("Неверный путь Git-пакета".into());
    }
    if old == rev {
        println!("{name}: уже установлен {rev}");
        return Ok(());
    }
    let mut pending = Pending::default();
    let path = pending.fetch(name, url, &rev, key, false)?;
    spec.insert("path", toml_edit::value(path));
    spec.insert("rev", toml_edit::value(&rev));
    let updated = doc.to_string();
    let expected = snapshot(&updated)?;
    // Fetch may take time. Do not accept drift in other dependencies.
    verify()?;
    super::save(&lock, &previous, &expected)?;
    if let Err(error) = super::save(file, original, &updated) {
        super::save(&lock, &expected, &previous)?;
        return Err(error.into());
    }
    pending.commit();
    println!("{name}: установлен {rev}");
    Ok(())
}
