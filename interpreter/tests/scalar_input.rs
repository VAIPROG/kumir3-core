include!("../../examples/input/check.rs");

#[test]
fn interpreted_scalar_input() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kumir3-interpreter"));
    command.arg("../examples/input/scalars.kum");
    verify_input(command);
}
