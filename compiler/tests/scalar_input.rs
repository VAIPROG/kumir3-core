include!("../../examples/input/check.rs");

#[test]
fn native_scalar_input() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("input{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = kumir3_compiler::Compiler::new();
    for level in [0, 3] {
        compiler.set_opt_level(level);
        compiler
            .compile_to_exe(include_str!("../../examples/input/scalars.kum"), &exe)
            .unwrap();
        verify_input(Command::new(&exe));
    }
}
