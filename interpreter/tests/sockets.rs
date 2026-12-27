#[test]
fn sockets_on_loopback() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"))
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/set/sockets.kum"
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "4\nёж\n2\nok\n8\nтест\n4\npong\n"
    );
}

#[test]
fn binary_socket_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..=255).cycle().take(1024).collect();
    std::fs::write(dir.path().join("in.bin"), &data).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"))
        .current_dir(dir.path())
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../compiler/tests/fixtures/binary.kum"
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "2 4\nёж\n1024\n1024\n"
    );
    assert_eq!(std::fs::read(dir.path().join("out.bin")).unwrap(), data);
}
