//! Link programs using built-in libraries against the workspace runtime.
//! Cargo resolves dependencies offline from the workspace lock file.
use std::{fs, io, path::Path, process::Command};

/// Use only a runtime beside the installed compiler, never the program's directory.
/// Rust metadata and procedural macros must match the compiler and host.
fn compile_portable(code: &str, output: &Path, runtime: &Path) -> io::Result<()> {
    let rust = Command::new("rustc").arg("-vV").output()?;
    let info = String::from_utf8_lossy(&rust.stdout);
    let expected = fs::read_to_string(runtime.join("toolchain.txt"))?;
    if !rust.status.success() || expected.trim() != info.trim() {
        return Err(io::Error::other(format!(
            "Комплект не соответствует rustc. Требуется {}",
            expected
                .lines()
                .next()
                .unwrap_or("версия из runtime/toolchain.txt")
        )));
    }
    let shared = runtime.join("libshared.rlib");
    if !shared.is_file() {
        return Err(io::Error::other(
            "Нет runtime/libshared.rlib. Распакуйте комплект полностью.",
        ));
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("program.rs");
    fs::write(&source, code)?;
    let mut dependency = std::ffi::OsString::from("dependency=");
    dependency.push(runtime);
    let mut library = std::ffi::OsString::from("shared=");
    library.push(shared);
    let status = Command::new("rustc")
        .args(["--edition=2024", "-C", "opt-level=2", "-L"])
        .arg(dependency)
        .arg("--extern")
        .arg(library)
        .arg(&source)
        .arg("-o")
        .arg(output)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(
            "rustc не собрал программу с комплектом runtime",
        ));
    }
    Ok(())
}

pub(super) fn compile(code: &str, output: &Path) -> io::Result<()> {
    let override_root = std::env::var_os("KUMIR3_CORE");
    if override_root.is_none() {
        let runtime = std::env::current_exe()?.with_file_name("runtime");
        if runtime.try_exists()? {
            return compile_portable(code, output, &runtime);
        }
    }
    let root = override_root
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
[profile.release]
opt-level = 2
overflow-checks = true
debug = 0
incremental = false
"#
    );
    fs::write(dir.join("Cargo.toml"), manifest)?;
    fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
    fs::write(dir.join("main.rs"), code)?;
    let status = Command::new("cargo")
        .current_dir(dir)
        .args(["build", "--release", "--quiet", "--offline", "--target-dir"])
        .arg(&cache)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Cargo не собрал программу"));
    }
    let binary = cache
        .join("release")
        .join(format!("kumir_native{}", std::env::consts::EXE_SUFFIX));
    fs::copy(&binary, output)?;
    fs::remove_file(binary)?;
    Ok(())
}
