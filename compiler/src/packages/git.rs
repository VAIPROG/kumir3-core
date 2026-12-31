//! Import an explicitly trusted SSH-signed Git snapshot. Never check out a worktree.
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
        let mut command = Command::new("git");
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

    fn fetch(&self, url: &str, rev: &str, key: &Path) -> Result<()> {
        let text = fs::read_to_string(key)?;
        let mut fields = text.split_whitespace();
        let kind = fields.next().unwrap_or_default();
        let data = fields.next().unwrap_or_default();
        if text.trim().lines().count() != 1 || kind != "ssh-ed25519" || data.is_empty() {
            return Err("Нужен один открытый ключ ssh-ed25519".into());
        }
        fs::write(self.0.join("allowed"), format!("publisher {kind} {data}\n"))?;
        self.git(&["init", "--bare", "--template=", "."])?;
        let local;
        let remote = if let Some(rest) = url.strip_prefix("https://") {
            if rest.is_empty()
                || rest.contains(['@', '?', '#', '\\'])
                || rest.chars().any(char::is_whitespace)
            {
                return Err("Нужен HTTPS-адрес без реквизитов доступа".into());
            }
            url
        } else {
            if url.contains("://") {
                return Err("Поддерживаются HTTPS и локальные каталоги".into());
            }
            local = Path::new(url).canonicalize()?;
            local.to_str().ok_or("Путь не в UTF-8")?
        };
        self.git(&[
            "fetch",
            "--no-tags",
            "--depth=1",
            "--no-recurse-submodules",
            "--",
            remote,
            rev,
        ])?;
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

    fn export(&self, root: &Path, rev: &str) -> Result<()> {
        let tree = self.git(&["ls-tree", "-rlz", rev])?;
        let mut remaining = 32 * 1024 * 1024usize;
        for row in tree.split(|b| *b == 0).filter(|row| !row.is_empty()) {
            let (info, name) = std::str::from_utf8(row)?
                .split_once('\t')
                .ok_or("Некорректное дерево Git")?;
            if !(name.ends_with(".kum") || name.rsplit('/').next() == Some("kumir.toml")) {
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
            let path = root.join(name);
            fs::create_dir_all(path.parent().ok_or("Нет каталога")?)?;
            let bytes = self.git(&["cat-file", "blob", fields[2]])?;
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

pub(super) fn install(name: String, url: &str, rev: &str, key: &Path) -> Result<()> {
    if rev.len() != 40 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Нужен полный SHA коммита Git из 40 символов".into());
    }
    let rev = rev.to_ascii_lowercase();
    let path = format!("kumir-git-{rev}");
    if Path::new(&path).try_exists()? {
        return Err(format!("{path} уже существует").into());
    }
    let temp = tempfile::tempdir()?;
    let repo = Repository(temp.path().to_owned());
    repo.fetch(url, &rev, key)?;
    fs::create_dir(&path)?;
    let result = repo.export(Path::new(&path), &rev).and_then(|()| {
        super::run(super::Action::Add {
            name,
            path: path.clone(),
        })
        .map_err(Into::into)
    });
    if result.is_err() {
        fs::remove_dir_all(&path)?;
    }
    result
}
