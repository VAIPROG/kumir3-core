#[test]
fn sockets_on_loopback() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_interpreter-cli"))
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
