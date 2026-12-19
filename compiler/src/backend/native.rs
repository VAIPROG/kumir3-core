//! Link programs using built-in libraries against the workspace runtime.
//! Cargo resolves dependencies offline from the workspace lock file.
use std::{fs, io, path::Path, process::Command};

pub(super) fn compile(code: &str, output: &Path) -> io::Result<()> {
    let root = std::env::var_os("KUMIR3_CORE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .to_owned()
        });
    let root = root.canonicalize()?;
    let shared = root.join("shared");
    if !shared.join("Cargo.toml").is_file() {
        return Err(io::Error::other("Укажите корень kumir3-core в KUMIR3_CORE"));
    }
    let cache = root.join("target/kumir-native");
    fs::create_dir_all(&cache)?;
    // Cargo releases its build lock before the caller copies the executable.
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(cache.join("compile.lock"))?;
    lock.lock()?;
    let stage = tempfile::tempdir_in(&cache)?;
    let dir = stage.path();
    let path = toml::Value::String(
        shared
            .to_str()
            .ok_or_else(|| io::Error::other("Для Cargo нужен путь UTF-8"))?
            .into(),
    );
    let manifest = format!(
        r#"[workspace]
[package]
name = "kumir_native"
version = "0.0.0"
edition = "2024"
[[bin]]
name = "kumir_native"
path = "main.rs"
[dependencies]
shared = {{ path = {path} }}
[profile.dev]
debug = 0
incremental = false
"#
    );
    fs::write(dir.join("Cargo.toml"), manifest)?;
    fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
    fs::write(dir.join("main.rs"), code)?;
    let status = Command::new("cargo")
        .current_dir(dir)
        .args(["build", "--quiet", "--offline", "--target-dir"])
        .arg(&cache)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Cargo не собрал программу"));
    }
    let binary = cache
        .join("debug")
        .join(format!("kumir_native{}", std::env::consts::EXE_SUFFIX));
    fs::copy(&binary, output)?;
    fs::remove_file(binary)?;
    Ok(())
}
