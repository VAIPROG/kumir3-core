use std::process::Command;
#[test]
fn run_uses_temporary_binary_and_keeps_program_stdout_clean() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("тест 42.kum");
    std::fs::write(&path, "вывод 6 * 7").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_kumir3-compiler"))
        .args(["run", "--time", "-O", "1"])
        .arg(&path)
        .args(["--", "--example"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    assert!(String::from_utf8_lossy(&result.stderr).contains("Сборка"));
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}
