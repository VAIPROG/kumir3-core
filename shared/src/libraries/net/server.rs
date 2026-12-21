//! A single HTTP/1 request per TCP connection. Parsing is bounded even if the
//! client sends only a byte at a time. Unsupported framing ends the connection.
use crate::types::Value;
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 1024 * 1024;

fn read_chunk(mut stream: &TcpStream, start: Instant, buf: &mut [u8]) -> Result<usize, u16> {
    let left = Duration::from_secs(10)
        .checked_sub(start.elapsed())
        .ok_or(408u16)?;
    stream.set_read_timeout(Some(left)).map_err(|_| 408u16)?;
    match stream.read(buf) {
        Ok(0) => Err(400),
        Ok(n) => Ok(n),
        Err(_) => Err(408),
    }
}

fn parse(stream: &TcpStream) -> Result<Value, u16> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    let mut buf = [0; 4096];
    let end = loop {
        let offset = bytes.len().saturating_sub(3);
        let n = read_chunk(stream, start, &mut buf)?;
        bytes.extend_from_slice(&buf[..n]);
        if let Some(pos) = bytes[offset..].windows(4).position(|w| w == b"\r\n\r\n") {
            break offset + pos + 4;
        }
        if bytes.len() >= HEADER_LIMIT {
            return Err(431);
        }
    };
    if end > HEADER_LIMIT {
        return Err(431);
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if req.parse(&bytes[..end]).map_err(|_| 400u16)? != httparse::Status::Complete(end) {
        return Err(400);
    }
    let method = req.method.ok_or(400u16)?;
    let target = req.path.filter(|s| s.starts_with('/')).ok_or(400u16)?;
    let mut length = None;
    let mut host = false;
    for h in req.headers.iter() {
        if h.name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Err(400);
        }
        if h.name.eq_ignore_ascii_case("Expect") {
            return Err(417);
        }
        if h.name.eq_ignore_ascii_case("Host") {
            if host || h.value.is_empty() {
                return Err(400);
            }
            host = true;
        }
        if h.name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() || h.value.is_empty() || !h.value.iter().all(u8::is_ascii_digit) {
                return Err(400);
            }
            length = Some(
                std::str::from_utf8(h.value)
                    .map_err(|_| 400u16)?
                    .parse::<usize>()
                    .map_err(|_| 413u16)?,
            );
        }
    }
    if req.version == Some(1) && !host {
        return Err(400);
    }
    let size = length.unwrap_or(0);
    if size > BODY_LIMIT {
        return Err(413);
    }
    let mut body = bytes[end..].to_vec();
    let mut used = body.len();
    body.resize(size, 0);
    while used < size {
        used += read_chunk(stream, start, &mut body[used..])?;
    }
    let text = String::from_utf8(body).map_err(|_| 400u16)?;
    Ok(Value::Array(vec![
        method.into(),
        target.into(),
        text.into(),
    ]))
}

pub(super) fn request(stream: &TcpStream) -> Value {
    match parse(stream) {
        Ok(v) => v,
        Err(code) => {
            let _ = respond(stream, code, "text/plain", "");
            Value::Array(Vec::new())
        }
    }
}

pub(super) fn respond(mut stream: &TcpStream, code: u16, mime: &str, body: &str) -> bool {
    let reason = match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        417 => "Expectation Failed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Response",
    };
    let mut header = format!("HTTP/1.1 {code} {reason}\r\nConnection: close\r\n");
    if !matches!(code, 204 | 304) {
        header.push_str(&format!(
            "Content-Type: {mime}\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    header.push_str("\r\n");
    let ok = stream.write_all(header.as_bytes()).is_ok()
        && (matches!(code, 204 | 304) || stream.write_all(body.as_bytes()).is_ok());
    let _ = stream.shutdown(Shutdown::Both);
    ok
}
