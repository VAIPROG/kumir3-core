//! Blocking HTTP/1.1 with rustls. Decode text only after all bytes arrive.
use std::time::Duration;
use ureq::{
    Agent,
    http::{Request, Uri},
};

const MAX_BODY: u64 = 32 * 1024 * 1024;

pub(crate) struct Response {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

fn parse_url(input: &str) -> Result<Uri, String> {
    let input = input.trim().split('#').next().unwrap_or_default();
    let mut url = String::new();
    if !input.contains("://") {
        url.push_str("http://");
    }
    for byte in input.bytes() {
        if byte.is_ascii_control() {
            return Err("Недопустимый символ в адресе".into());
        }
        if byte.is_ascii_graphic() {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    let uri: Uri = url.parse().map_err(|_| "Неверный адрес HTTP")?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || uri.host().is_none_or(str::is_empty)
        || uri.authority().is_some_and(|a| a.as_str().contains('@'))
    {
        return Err("Ожидается адрес HTTP или HTTPS без учётных данных".into());
    }
    Ok(uri)
}

fn client() -> Agent {
    Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .max_redirects(5)
        .https_only(false)
        .user_agent("Kumir3")
        .build()
        .into()
}

pub(crate) fn request(
    method: &str,
    url: &str,
    body: Option<&str>,
    headers: &[(String, String)],
) -> Result<Response, String> {
    let mut req = Request::builder().method(method).uri(parse_url(url)?);
    for (name, value) in headers {
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "host" | "content-length" | "transfer-encoding" | "connection"
        ) {
            return Err(format!("Заголовок {name} задаёт HTTP-клиент"));
        }
        req = req.header(name, value);
    }
    let agent = client();
    let mut response = if let Some(data) = body {
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            req = req.header("Content-Type", "application/x-www-form-urlencoded");
        }
        agent.run(req.body(data).map_err(|e| e.to_string())?)
    } else {
        agent.run(req.body(()).map_err(|e| e.to_string())?)
    }
    .map_err(|e| format!("Ошибка HTTP: {e}"))?;
    let status = response.status();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| format!("Ошибка чтения HTTP (лимит 32 МиБ): {e}"))?;
    Ok(Response {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_owned(),
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn exchange(replies: Vec<&'static [u8]>) -> Result<Response, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            for reply in replies {
                let start = std::time::Instant::now();
                let (mut stream, _) = loop {
                    match listener.accept() {
                        Ok(pair) => break pair,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(5) =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let lines = BufReader::new(&stream)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                assert!(
                    lines
                        .iter()
                        .any(|line| line.eq_ignore_ascii_case(&format!("Host: {addr}")))
                );
                stream.write_all(reply).unwrap();
            }
        });
        let result = request("GET", &format!("http://{addr}/dir/start"), None, &[]);
        server.join().unwrap();
        result
    }

    #[test]
    fn tls_config_creates_client_without_network() {
        let _ = client();
    }
    #[test]
    fn parse_url_basic() {
        let uri = parse_url("https://example.org/путь?a=1").unwrap();
        assert_eq!(uri.host(), Some("example.org"));
        assert_eq!(uri.scheme_str(), Some("https"));
        assert_eq!(uri.path(), "/%D0%BF%D1%83%D1%82%D1%8C");
        assert_eq!(
            parse_url("example.org").unwrap().to_string(),
            "http://example.org/"
        );
        assert_eq!(
            parse_url("http://localhost:8080/api").unwrap().port_u16(),
            Some(8080)
        );
    }
    #[test]
    fn empty_url_rejected() {
        for url in [
            "",
            "http://",
            "ftp://example.org",
            "http://localhost/\r\nX:1",
        ] {
            assert!(parse_url(url).is_err());
        }
    }
    #[test]
    fn parse_response_with_headers() {
        let r=exchange(vec![b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nmissing"]).unwrap();
        assert_eq!(r.status, 404);
        assert_eq!(r.reason, "Not Found");
        assert_eq!(r.body, b"missing");
        assert!(
            r.headers
                .contains(&("content-type".into(), "text/plain".into()))
        );
    }
    #[test]
    fn chunked_body_reassembled() {
        let r=exchange(vec![b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n\xd1\r\n1\r\n\x8f\r\n0\r\n\r\n"]).unwrap();
        assert_eq!(r.body, "я".as_bytes());
    }
    #[test]
    fn chunk_extensions_ignored() {
        assert_eq!(exchange(vec![b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;name=value\r\nabc\r\n0\r\n\r\n"]).unwrap().body,b"abc");
    }
    #[test]
    fn truncated_body_rejected() {
        assert!(exchange(vec![b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nab"]).is_err());
    }
    #[test]
    fn redirect_resolved_relative_to_current() {
        assert_eq!(exchange(vec![b"HTTP/1.1 302 Found\r\nLocation: next\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"]).unwrap().body,b"ok");
    }
    #[test]
    fn nonstandard_port_preserved_in_redirect() {
        assert_eq!(exchange(vec![b"HTTP/1.1 301 Moved\r\nLocation: /next\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n\xff\0"]).unwrap().body,[255,0]);
    }
}
