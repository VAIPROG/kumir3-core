use std::process::Command;

fn verify(mut command: Command, dir: &std::path::Path) {
    let plugin = dir.join(format!("demo{}", std::env::consts::DLL_SUFFIX));
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/extensions/demo.rs");
    let status = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=cdylib"])
        .arg(source)
        .arg("-o")
        .arg(&plugin)
        .status()
        .unwrap();
    assert!(status.success());
    let key = "KUMIR3_PLUGIN_DEMO";
    for invalid in [None, Some("demo.dll")] {
        command.env_remove(key);
        if let Some(path) = invalid {
            command.env(key, path);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success(), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
    let output = command.env(key, plugin).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "5\n3\n"
    );
}
