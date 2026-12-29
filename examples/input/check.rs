use std::io::Write;
use std::process::{Command, Stdio};

fn verify_input(mut command: Command) {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut run = |data: &str| {
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    for (input, expected) in [
        (
            "0012\r\n7\r\n4.5\r\nда\r\n😀\r\n-128\r\n",
            "[0012] 7 4.5 да 😀 -128\n",
        ),
        (
            " 000 \n-1\n1.25\nfalse\nж\n127",
            "[ 000 ] -1 1.25 нет ж 127\n",
        ),
        ("\n0\n0.5\ntrue\n!\n0\n", "[] 0 0.5 да ! 0\n"),
    ] {
        let out = run(input);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    }
    for input in [
        "",
        "test\nabc\n",
        "test\n1\ninf\n",
        "test\n1\n1.5\nmaybe\n",
        "test\n1\n1.5\nнет\nаб\n",
        "test\n1\n1.5\nда\nx\n128\n",
    ] {
        let out = run(input);
        assert!(!out.status.success(), "{input:?}");
        assert!(out.stdout.is_empty(), "{input:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("Ошибка ввода"), "{input:?}: {error}");
    }
}
