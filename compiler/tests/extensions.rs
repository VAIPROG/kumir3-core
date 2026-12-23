include!("../../examples/extensions/check.rs");

#[test]
fn compiled_extension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join(format!("main{}", std::env::consts::EXE_SUFFIX));
    kumir3_compiler::Compiler::new()
        .compile_to_exe(include_str!("../../examples/extensions/demo.kum"), &path)
        .unwrap();
    verify(Command::new(path), dir.path());
}
