//! A single HTTP/1 request per TCP connection. Parsing is bounded even if the
//! client sends only a byte at a time. Unsupported framing ends the connection.
use crate::types::Value;
use std::{
    io::{IoSlice, Read, Write},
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

pub(super) type Request = Result<[String; 3], u16>;

/// Shared incremental framing for synchronous TCP and concurrent HTTP.
#[derive(Default)]
pub(super) struct Frame {
    pub(super) headers: Option<super::web::context::Headers>,
    pub(super) persistent: bool,
    bytes: Vec<u8>,
    head: Option<(String, String, usize)>,
}

impl Frame {
    // Only after a complete message. The next read may already be buffered.
    pub(super) fn take_tail(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    pub(super) fn feed(&mut self, chunk: &[u8]) -> Result<Option<[String; 3]>, u16> {
        if self.head.is_none() {
            let offset = self.bytes.len().saturating_sub(3);
            // Most requests fit in one read. Parse those headers in place.
            let fresh = self.bytes.is_empty();
            let data = if fresh {
                chunk
            } else {
                self.bytes.extend_from_slice(chunk);
                &self.bytes
            };
            let Some(pos) = data[offset..].windows(4).position(|w| w == b"\r\n\r\n") else {
                return if data.len() >= HEADER_LIMIT {
                    Err(431)
                } else {
                    if fresh {
                        self.bytes.extend_from_slice(chunk);
                    }
                    Ok(None)
                };
            };
            let end = offset + pos + 4;
            if end > HEADER_LIMIT {
                return Err(431);
            }
            self.head = Some(parse_head(
                &data[..end],
                self.headers.as_mut(),
                &mut self.persistent,
            )?);
            if fresh {
                self.bytes.extend_from_slice(&chunk[end..]);
            } else {
                self.bytes.drain(..end);
            }
        } else {
            self.bytes.extend_from_slice(chunk);
        }
        let (_, _, size) = self.head.as_ref().unwrap();
        if self.bytes.len() < *size {
            return Ok(None);
        }
        let body = if *size == 0 {
            String::new()
        } else {
            let mut bytes = std::mem::take(&mut self.bytes);
            if bytes.len() > *size {
                self.bytes = bytes.split_off(*size);
            }
            String::from_utf8(bytes).map_err(|_| 400u16)?
        };
        let (method, target, _) = self.head.take().unwrap();
        Ok(Some([method, target, body]))
    }
}

fn parse_head(
    bytes: &[u8],
    mut captured: Option<&mut super::web::context::Headers>,
    persistent: &mut bool,
) -> Result<(String, String, usize), u16> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if req.parse(bytes).map_err(|_| 400u16)? != httparse::Status::Complete(bytes.len()) {
        return Err(400);
    }
    let method = req.method.ok_or(400u16)?;
    let target = req.path.filter(|s| s.starts_with('/')).ok_or(400u16)?;
    let mut length = None;
    let mut host = false;
    *persistent = req.version == Some(1);
    for h in req.headers.iter() {
        if let Some(headers) = captured.as_mut() {
            headers.push((
                h.name.to_owned(),
                String::from_utf8_lossy(h.value).into_owned(),
            ));
        }
        if h.name.eq_ignore_ascii_case("Connection")
            && h.value
                .split(|&b| b == b',')
                .any(|token| token.trim_ascii().eq_ignore_ascii_case(b"close"))
        {
            *persistent = false;
        }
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
    Ok((method.to_owned(), target.to_owned(), size))
}

fn parse(stream: &TcpStream) -> Request {
    let start = Instant::now();
    let mut frame = Frame::default();
    let mut buf = [0; 4096];
    loop {
        let n = read_chunk(stream, start, &mut buf)?;
        if let Some(request) = frame.feed(&buf[..n])? {
            return Ok(request);
        }
    }
}

pub(super) fn request(stream: &TcpStream) -> Value {
    deliver(stream, parse(stream))
}

pub(super) fn deliver(stream: &TcpStream, result: Request) -> Value {
    match result {
        Ok(fields) => Value::Array(fields.into_iter().map(Value::String).collect()),
        Err(code) => {
            let _ = respond(stream, code, "text/plain", "");
            Value::Array(Vec::new())
        }
    }
}

pub(super) fn valid_mime(mime: &str) -> bool {
    !mime.is_empty() && mime.bytes().all(|b| (32..=126).contains(&b))
}

pub(super) fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        417 => "Expectation Failed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Response",
    }
}
pub(super) fn respond(mut stream: &TcpStream, code: u16, mime: &str, body: &str) -> bool {
    let reason = reason(code);
    let ok = if matches!(code, 204 | 304) {
        let header = format!("HTTP/1.1 {code} {reason}\r\nConnection: close\r\n\r\n");
        stream.write_all(header.as_bytes()).is_ok()
    } else {
        let header = format!(
            "HTTP/1.1 {code} {reason}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        write_response(&mut stream, header.as_bytes(), body.as_bytes()).is_ok()
    };
    let _ = stream.shutdown(Shutdown::Both);
    ok
}

// One scatter/gather write on the common path. Do not copy large bodies
// or assume that the platform writes more than the first slice.
fn write_response(out: &mut impl Write, header: &[u8], body: &[u8]) -> std::io::Result<()> {
    let mut parts = &mut [IoSlice::new(header), IoSlice::new(body)][..];
    while !parts.is_empty() {
        match out.write_vectored(parts) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => IoSlice::advance_slices(&mut parts, n),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_writes_preserve_body_and_handle_empty_responses() {
        struct Short(Vec<u8>);
        impl Write for Short {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.extend_from_slice(&bytes[..bytes.len().min(2)]);
                Ok(bytes.len().min(2))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        for body in ["", "ёж"] {
            let mut sink = Short(Vec::new());
            write_response(&mut sink, b"abc", body.as_bytes()).unwrap();
            assert_eq!(sink.0, format!("abc{body}").as_bytes());
        }
    }

    #[test]
    fn every_split_preserves_the_utf8_body_and_header_boundary() {
        let request =
            "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\nёж".as_bytes();
        for i in 0..request.len() {
            let mut frame = Frame::default();
            assert!(frame.feed(&request[..i]).unwrap().is_none());
            assert_eq!(
                frame.feed(&request[i..]).unwrap().unwrap(),
                ["POST", "/echo", "ёж"]
            );
        }
    }

    #[test]
    fn pipeline_keeps_every_prefix_of_the_next_request() {
        let next = b"GET /next HTTP/1.1\r\nHost: local\r\nConnection: keep-alive, CLOSE\r\n\r\n";
        for body in ["", "ёж"] {
            let first = format!(
                "POST / HTTP/1.1\r\nHost: local\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            for i in 0..=next.len() {
                let mut frame = Frame::default();
                let data = [first.as_bytes(), &next[..i]].concat();
                assert_eq!(frame.feed(&data).unwrap().unwrap()[2], body);
                assert!(frame.persistent);
                let tail = frame.take_tail();
                assert_eq!(tail, &next[..i]);
                let second = frame
                    .feed(&tail)
                    .unwrap()
                    .or_else(|| frame.feed(&next[i..]).unwrap())
                    .unwrap();
                assert_eq!(second[1], "/next");
                assert!(!frame.persistent);
                assert!(frame.take_tail().is_empty());
            }
        }
    }

    #[test]
    fn reject_oversize_or_ambiguous_framing() {
        assert_eq!(Frame::default().feed(&vec![b'a'; HEADER_LIMIT]), Err(431));
        for (header, code) in [
            ("Content-Length: 1048577", 413),
            ("Content-Length: 1\r\nContent-Length: 1", 400),
            ("Transfer-Encoding: chunked", 400),
            ("Expect: 100-continue", 417),
        ] {
            let bytes = format!("POST / HTTP/1.1\r\nHost: local\r\n{header}\r\n\r\n");
            assert_eq!(Frame::default().feed(bytes.as_bytes()), Err(code));
        }
    }
}
