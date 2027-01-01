//! Serialize publication and pruning. Never traverse directories inside the cache.
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const MIB: u64 = 1024 * 1024;

#[derive(clap::Subcommand)]
pub enum Action {
    /// Показать число файлов, размер и лимит кэша Git
    Info,
    /// Удалить самые старые записи до заданного размера
    Prune {
        /// Разовый лимит в МиБ. Ноль очищает весь кэш пакетов
        #[arg(long)]
        max_mib: Option<u32>,
        /// Только показать число файлов и объём удаления
        #[arg(long)]
        dry_run: bool,
    },
}

pub(super) fn directory() -> io::Result<PathBuf> {
    let base = dirs::cache_dir()
        .ok_or_else(|| io::Error::other("Нет каталога кэша"))?
        .join("kumir3");
    let dir = base.join("git-v1");
    if base.is_symlink() || dir.is_symlink() {
        return Err(io::Error::other("Ссылка на каталог кэша запрещена"));
    }
    Ok(dir)
}

fn limit() -> io::Result<u32> {
    match std::env::var("KUMIR_PKG_CACHE_MIB") {
        Err(std::env::VarError::NotPresent) => Ok(512),
        v => v.ok().and_then(|s| s.parse().ok()).ok_or_else(|| {
            io::Error::other("KUMIR_PKG_CACHE_MIB должен быть целым числом от 0 до 4294967295")
        }),
    }
}

fn lock(dir: &Path) -> io::Result<fs::File> {
    let path = dir.join("cache.lock");
    if path.is_symlink() {
        return Err(io::Error::other("Недопустимая ссылка на файл блокировки"));
    }
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    guard.lock()?;
    Ok(guard)
}

fn managed(name: &str) -> bool {
    let Some((id, rev)) = name.strip_suffix(".pack").and_then(|s| s.split_once('-')) else {
        return false;
    };
    id.len() == 64
        && rev.len() == 40
        && id.bytes().chain(rev.bytes()).all(|c| c.is_ascii_hexdigit())
}

type Entry = (SystemTime, PathBuf, u64);

fn scan(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    if !dir.try_exists()? {
        return Ok(entries);
    }
    for item in fs::read_dir(dir)? {
        let item = item?;
        if item.file_name().to_str().is_some_and(managed) {
            let meta = item.metadata()?;
            if meta.is_file() {
                entries.push((meta.modified()?, item.path(), meta.len()));
            }
        }
    }
    Ok(entries)
}

fn prune(mut entries: Vec<Entry>, target: u64, dry: bool) -> io::Result<(usize, u64)> {
    let total: u64 = entries.iter().map(|e| e.2).sum();
    let mut freed = 0;
    let mut count = 0;
    if total > target || target == 0 {
        entries.sort_unstable();
        for (_, path, size) in entries {
            if target != 0 && total - freed <= target {
                break;
            }
            if !dry {
                fs::remove_file(path)?;
            }
            freed += size;
            count += 1;
        }
    }
    Ok((count, freed))
}

pub(super) fn publish(tmp: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    let max = u64::from(limit()?) * MIB;
    if tmp.as_file().metadata()?.len() > max {
        return Ok(());
    }
    let dir = directory()?;
    let _guard = lock(&dir)?;
    tmp.persist(path)?;
    prune(scan(&dir)?, max, false)?;
    Ok(())
}

pub(super) fn run(action: Action) -> io::Result<()> {
    let dir = directory()?;
    match action {
        Action::Info => {
            let entries = scan(&dir)?;
            println!("{}", dir.display());
            println!(
                "Файлов {}. Байт {}. Лимит {} МиБ",
                entries.len(),
                entries.iter().map(|e| e.2).sum::<u64>(),
                limit()?
            );
        }
        Action::Prune { max_mib, dry_run } => {
            let max = match max_mib {
                Some(n) => n,
                None => limit()?,
            };
            if !dir.try_exists()? {
                println!("Кэш пуст");
                return Ok(());
            }
            let _guard = if dry_run { None } else { Some(lock(&dir)?) };
            let (count, bytes) = prune(scan(&dir)?, u64::from(max) * MIB, dry_run)?;
            let label = if dry_run {
                "К удалению"
            } else {
                "Удалено"
            };
            println!("{label} файлов {count}, байт {bytes}");
        }
    }
    Ok(())
}
