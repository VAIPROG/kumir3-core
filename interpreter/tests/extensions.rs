include!("../../examples/extensions/check.rs");

#[test]
fn interpreted_extension() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"));
    cmd.arg("../examples/extensions/demo.kum");
    verify(cmd, dir.path());
}
