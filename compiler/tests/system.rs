//! End-to-end native tests. Loopback only, port picked by the OS.
use kumir3_compiler::Compiler;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    time::Duration,
};

#[test]
fn native_system_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("native{}", std::env::consts::EXE_SUFFIX));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let sockets = include_str!("../../examples/set/sockets.kum")
        .trim_end()
        .strip_suffix("кон")
        .unwrap();
    let source = format!(
        r#"использовать файлы
использовать время
использовать система
{sockets}
    запись_текста("check.txt", "Кумир")
    вывод чтение_текста("check.txt")
    вывод now_sec() > 0
    вывод os_family()
    таб ответ
    ответ := http_получить("http://{address}/get")
    вывод ответ["код"], " ", ответ["успех"], " ", ответ["заголовки"]["content-length"]
    вывод ответ["тело"]
    вывод http_download("http://{address}/binary", "download.bin")
кон"#
    );
    Compiler::new().compile_to_exe(&source, &exe).unwrap();
    let mut process = Command::new(exe)
        .current_dir(dir.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    listener.set_nonblocking(true).unwrap();
    for data in ["я".as_bytes(), b"\xff\0"] {
        let start = std::time::Instant::now();
        let mut stream = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(15) =>
                {
                    assert!(
                        process.try_wait().unwrap().is_none(),
                        "program stopped before HTTP request"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        for line in BufReader::new(&stream).lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n")
            .unwrap();
        stream.write_all(data).unwrap();
    }
    let out = process.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!(
            "4\nёж\n2\nok\n8\nтест\n4\npong\nКумир\nда\n{}\n200 да 2\nя\n2\n",
            std::env::consts::FAMILY
        )
    );
    assert_eq!(
        std::fs::read(dir.path().join("download.bin")).unwrap(),
        [255, 0]
    );
}

#[test]
fn invalid_imports_and_calls_fail_before_codegen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("invalid.rs");
    for (import, call) in [
        ("", "tcp_open(\"localhost:0\")"),
        ("использовать сеть", "tcp_open(1)"),
        ("использовать сеть", "tcp_open()"),
        (
            "использовать сеть",
            "http_fetch(\"example.org\")[\"нет_поля\"]",
        ),
        ("использовать сеть", "now_sec()"),
    ] {
        let source = format!("{import}\nалг Главный\nнач\nвывод {call}\nкон");
        assert!(
            Compiler::new().compile_to_rust(&source, &file).is_err(),
            "{source}"
        );
        assert!(!file.exists());
    }
}

#[test]
fn binary_socket_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..=255).cycle().take(1024).collect();
    std::fs::write(dir.path().join("in.bin"), &data).unwrap();
    let exe = dir
        .path()
        .join(format!("binary{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Compiler::new();
    compiler.set_opt_level(3);
    compiler
        .compile_to_exe(include_str!("fixtures/binary.kum"), &exe)
        .unwrap();
    let output = Command::new(exe).current_dir(dir.path()).output().unwrap();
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
