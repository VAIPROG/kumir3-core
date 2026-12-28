//! Real Kumir API on loopback. TLS termination is in this runner, not in Kumir.
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::PrivatePkcs8KeyDer,
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
const LIMIT: Duration = Duration::from_secs(5);
fn socket(s: TcpStream) -> TcpStream {
    s.set_read_timeout(Some(LIMIT)).unwrap();
    s.set_write_timeout(Some(LIMIT)).unwrap();
    s.set_nodelay(true).unwrap();
    s
}
fn direct(addr: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut connection = socket(TcpStream::connect_timeout(&addr, LIMIT).unwrap());
    connection.write_all(request).unwrap();
    let mut bytes = Vec::new();
    connection.read_to_end(&mut bytes).unwrap();
    bytes
}

// Fixed request size for a single case. No public listener or proxy routes.
fn tls(
    addr: SocketAddr,
    size: usize,
    n: usize,
) -> (SocketAddr, Arc<ClientConfig>, thread::JoinHandle<()>) {
    let key = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert = key.cert.der().clone();
    let mut roots = RootCertStore::empty();
    roots.add(cert.clone()).unwrap();
    let mut client = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    client.resumption = rustls::client::Resumption::disabled();
    let private = PrivatePkcs8KeyDer::from(key.signing_key.serialize_der());
    let server = Arc::new(
        ServerConfig::builder_with_provider(
            Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
        )
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], private.into())
        .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let local = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        for _ in 0..n {
            let tcp = socket(listener.accept().unwrap().0);
            let mut stream = StreamOwned::new(ServerConnection::new(server.clone()).unwrap(), tcp);
            let mut request = vec![0; size];
            stream.read_exact(&mut request).unwrap();
            stream.write_all(&direct(addr, &request)).unwrap();
            stream.conn.send_close_notify();
            stream.flush().unwrap();
        }
    });
    (local, Arc::new(client), worker)
}

fn start_server(
    index: usize,
    bin: &Path,
    source: &Path,
    health: &[u8],
    expected: &str,
) -> (Server, SocketAddr) {
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let start = Instant::now();
    let mut process = Server(
        Command::new(bin)
            .arg(source)
            .env("KUMIR_BIND", addr.to_string())
            .env_remove("KUMIR_WEB")
            .env_remove("KUMIR_DATA")
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    loop {
        assert!(
            process.0.try_wait().unwrap().is_none() && start.elapsed() < LIMIT,
            "API startup failed"
        );
        if let Ok(s) = TcpStream::connect(addr) {
            let mut s = socket(s);
            s.write_all(health).unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            assert!(answer.ends_with(expected));
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    println!(
        "[{index}] HTTP first success {:.3}ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    (process, addr)
}

pub fn routes(index: usize, bin: &Path, source: &Path, runs: usize) {
    let request = b"GET /hello/Astolfo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let expected = "Привет, Astolfo!";
    let (_server, addr) = start_server(index, bin, source, request, expected);
    burst(index, addr, "hello", request, expected, runs, false);
    let persistent = b"GET /hello/Astolfo HTTP/1.1\r\nHost: localhost\r\n\r\n";
    burst(
        index,
        addr,
        "hello-keep-alive",
        persistent,
        expected,
        runs,
        true,
    );
    burst(
        index,
        addr,
        "literal-keep-alive",
        b"GET /hello/team HTTP/1.1\r\nHost: localhost\r\n\r\n",
        "Kumir 3",
        runs,
        true,
    );
    let expected = "ёж".repeat(16 * 1024);
    let post = format!(
        "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n  {expected}  ",
        expected.len() + 4
    );
    burst(
        index,
        addr,
        "echo-64k-keep-alive",
        post.as_bytes(),
        &expected,
        runs.div_ceil(10).max(2),
        true,
    );
}

pub fn bench(index: usize, bin: &Path, source: &Path, runs: usize, only_tls: bool) {
    let health = b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let (_server, addr) = start_server(index, bin, source, health, r#"{"ok":true}"#);
    let json = format!(r#"{{"message":"{}"}}"#, "ёж".repeat(1024));
    let echo = format!(
        "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    for (path, req, expected) in [
        ("health", health.as_slice(), r#"{"ok":true}"#),
        ("echo", echo.as_bytes(), json.as_str()),
    ] {
        if !only_tls {
            burst(index, addr, path, req, expected, runs, false);
        }
        for secure in [false, true] {
            if only_tls && !secure {
                continue;
            }
            let proxy = secure.then(|| tls(addr, req.len(), runs + 1));
            let mut times = Vec::new();
            for i in 0..=runs {
                let start = Instant::now();
                let bytes = if let Some((endpoint, conf, _)) = &proxy {
                    let tcp = socket(TcpStream::connect_timeout(endpoint, LIMIT).unwrap());
                    let conn = ClientConnection::new(conf.clone(), "localhost".try_into().unwrap())
                        .unwrap();
                    let mut stream = StreamOwned::new(conn, tcp);
                    stream.write_all(req).unwrap();
                    let mut bytes = Vec::new();
                    stream.read_to_end(&mut bytes).unwrap();
                    bytes
                } else {
                    direct(addr, req)
                };
                let elapsed = start.elapsed();
                let (headers, body) = std::str::from_utf8(&bytes)
                    .unwrap()
                    .split_once("\r\n\r\n")
                    .unwrap();
                assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
                assert_eq!(body, expected);
                if i > 0 {
                    times.push(elapsed);
                }
            }
            if let Some((_, _, worker)) = proxy {
                worker.join().unwrap();
            }
            let protocol = if secure { "TLS-proxy" } else { "HTTP" };
            super::report(&format!("[{index}] {protocol}/{path}"), times, vec![]);
        }
    }
}

// Both modes use the same response reader. Reconnect on an explicit close.
fn roundtrip(
    connection: &mut Option<BufReader<TcpStream>>,
    addr: SocketAddr,
    request: &[u8],
    expected: &str,
    reuse: bool,
) {
    let stream = connection.get_or_insert_with(|| {
        BufReader::new(socket(TcpStream::connect_timeout(&addr, LIMIT).unwrap()))
    });
    stream.get_mut().write_all(request).unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 200 "));
    let mut len = None;
    let mut close = false;
    loop {
        line.clear();
        assert!(stream.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(size) = line.strip_prefix("Content-Length: ") {
            len = Some(size.trim().parse::<usize>().unwrap());
        }
        if line.eq_ignore_ascii_case("Connection: close\r\n") {
            close = true;
        }
    }
    assert_eq!(len, Some(expected.len()));
    let mut body = vec![0; expected.len()];
    stream.read_exact(&mut body).unwrap();
    assert_eq!(body, expected.as_bytes());
    if !reuse || close {
        *connection = None;
    }
}

// Time the group from a shared barrier, not the sum of client latencies.
fn burst(
    index: usize,
    addr: SocketAddr,
    path: &str,
    request: &[u8],
    expected: &str,
    runs: usize,
    reuse: bool,
) {
    const CLIENTS: usize = 32;
    let gate = std::sync::Barrier::new(CLIENTS + 1);
    thread::scope(|scope| {
        let clients: Vec<_> = (0..CLIENTS)
            .map(|_| {
                scope.spawn(|| {
                    let mut samples = Vec::with_capacity(runs);
                    let mut connection = None;
                    let mut reused = false;
                    gate.wait();
                    for _ in 0..runs {
                        let start = Instant::now();
                        reused |= connection.is_some();
                        roundtrip(&mut connection, addr, request, expected, reuse);
                        samples.push(start.elapsed());
                    }
                    if reuse && runs > 1 {
                        assert!(reused, "server did not reuse connections");
                    }
                    (Instant::now(), samples)
                })
            })
            .collect();
        let start = Instant::now();
        gate.wait();
        let mut end = start;
        let mut samples = Vec::with_capacity(CLIENTS * runs);
        for client in clients {
            let (finish, times) = client.join().unwrap();
            end = end.max(finish);
            samples.extend(times);
        }
        println!(
            "[{index}] HTTP/{path} clients={CLIENTS} {:.0} req/s",
            samples.len() as f64 / (end - start).as_secs_f64()
        );
        super::report(&format!("[{index}] HTTP/burst/{path}"), samples, vec![]);
    });
}
