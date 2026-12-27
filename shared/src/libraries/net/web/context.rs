//! A handler runs synchronously on one worker. The request scope never spans
//! an await, and is removed even when a handler panics.
use super::Reply;
use std::cell::RefCell;

pub(crate) type Headers = Vec<(String, String)>;

struct Context {
    target: String,
    headers: Headers,
    reply: Reply,
    error: Option<u16>,
}

thread_local! {
    static CURRENT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.take();
    }
}

pub(super) fn run(
    target: String,
    headers: Headers,
    handler: impl FnOnce() -> Result<String, String>,
) -> Result<Reply, u16> {
    let context = Context {
        target,
        headers,
        reply: Reply {
            status: 200,
            ..Reply::default()
        },
        error: None,
    };
    CURRENT.set(Some(context));
    let _guard = Scope;
    let body = handler().map_err(|_| 500u16)?;
    let mut ctx = CURRENT.take().unwrap();
    if let Some(status) = ctx.error {
        return Err(status);
    }
    if body.len() > 1024 * 1024 {
        return Err(500);
    }
    ctx.reply.body = body;
    Ok(ctx.reply)
}

pub(super) fn mark_json() {
    CURRENT.with_borrow_mut(|slot| slot.as_mut().expect("HTTP handler scope").reply.json = true);
}

pub fn active() -> bool {
    CURRENT.with_borrow(Option::is_some)
}

pub fn operation(name: &str) -> Option<&'static str> {
    Some(match name {
        "http_заголовок" | "http_header" => "$http.header",
        "http_с_куки" | "http_with_cookie" => "$http.set_cookie",
        "http_куки" | "http_cookie" => "$http.cookie",
        "http_параметр" | "http_query" => "$http.query",
        "http_поле" | "http_field" => "$http.field",
        "http_объект" | "http_object" => "$http.object",
        "http_фрагмент" | "http_fragment" => "$http.fragment",
        "http_строка" | "http_quote" => "$http.quote",
        "http_собрать" | "http_compose" => "$http.compose",
        "http_json" => "$http.json",
        "http_ответ" | "http_reply" => "$http.reply",
        "http_с_заголовком" | "http_with_header" => "$http.with",
        _ => return None,
    })
}

fn decode(s: &str) -> Result<String, u16> {
    let mut bytes = s.bytes();
    let mut out = Vec::with_capacity(s.len());
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let mut digit = || {
                    bytes
                        .next()
                        .and_then(|c| (c as char).to_digit(16))
                        .ok_or(400u16)
                };
                (digit()? * 16 + digit()?) as u8
            }
            _ => b,
        });
    }
    String::from_utf8(out).map_err(|_| 400)
}

fn query(target: &str, key: &str) -> Result<String, u16> {
    if let Some((_, query)) = target.split_once('?') {
        for item in query.split('&') {
            let (k, v) = item.split_once('=').unwrap_or((item, ""));
            if decode(k)? == key {
                return decode(v);
            }
        }
    }
    Ok(String::new())
}

// No control characters or server-managed framing fields. Limit the entire
// extension block independently of the response body.
fn add_header(reply: &mut Reply, name: &str, value: &str) -> Result<(), u16> {
    if name.len() <= 2
        || !name
            .get(..2)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("X-"))
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !value.bytes().all(|b| (32..=126).contains(&b))
        || reply.extra.len() + name.len() + value.len() + 4 > 8192
    {
        return Err(500);
    }
    use std::fmt::Write;
    write!(reply.extra, "{name}: {value}\r\n").unwrap();
    Ok(())
}

// Values are never interpolated into arbitrary cookie attributes. An empty
// value expires the host-only cookie using the same path and security flags.
fn set_cookie(reply: &mut Reply, name: &str, value: &str) -> Result<(), u16> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || !value
            .bytes()
            .all(|b| matches!(b,0x21|0x23..=0x2b|0x2d..=0x3a|0x3c..=0x5b|0x5d..=0x7e))
    {
        return Err(500);
    }
    let expires = if value.is_empty() { "; Max-Age=0" } else { "" };
    let suffix = "; Path=/; Secure; HttpOnly; SameSite=Lax";
    let size = name.len() + 1 + value.len() + expires.len() + suffix.len();
    if size > 4096 || reply.extra.len() + size + "Set-Cookie: \r\n".len() > 8192 {
        return Err(500);
    }
    use std::fmt::Write;
    write!(
        reply.extra,
        "Set-Cookie: {name}={value}{expires}{suffix}\r\n"
    )
    .unwrap();
    Ok(())
}

impl Context {
    fn apply(&mut self, op: &str, status: i64, args: &[&str]) -> Result<String, u16> {
        match (op, args) {
            ("$http.query", [key]) => query(&self.target, key),
            ("$http.cookie", [name]) => Ok(self
                .headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("Cookie"))
                .flat_map(|(_, value)| value.split(';'))
                .filter_map(|pair| pair.trim().split_once('='))
                .find(|(key, _)| key == name)
                .map_or_else(String::new, |(_, value)| value.to_owned())),
            ("$http.header", [name]) => Ok(self
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.clone())
                .unwrap_or_default()),
            ("$http.field" | "$http.fragment", [text, pointer]) => {
                let doc: serde_json::Value = serde_json::from_str(text).map_err(|_| 400u16)?;
                Ok(match doc.pointer(pointer) {
                    None => String::new(),
                    Some(serde_json::Value::String(s)) if op == "$http.field" => s.clone(),
                    Some(other) => other.to_string(),
                })
            }
            ("$http.quote", [text]) => {
                Ok(serde_json::Value::String((*text).to_owned()).to_string())
            }
            ("$http.object" | "$http.compose", pairs) if pairs.len().is_multiple_of(2) => {
                let mut obj = serde_json::Map::new();
                for [key, value] in pairs.as_chunks::<2>().0 {
                    let field = if op == "$http.compose" {
                        serde_json::from_str(value).map_err(|_| 400u16)?
                    } else {
                        serde_json::Value::String((*value).to_owned())
                    };
                    obj.insert((*key).to_owned(), field);
                }
                Ok(serde_json::Value::Object(obj).to_string())
            }
            ("$http.json" | "$http.reply", [body]) => {
                self.reply.status = status as u16;
                self.reply.json = op == "$http.json";
                if self.reply.json {
                    serde_json::from_str::<serde_json::Value>(body).map_err(|_| 400u16)?;
                }
                Ok((*body).to_owned())
            }
            ("$http.set_cookie", [body, name, value]) => {
                set_cookie(&mut self.reply, name, value)?;
                Ok((*body).to_owned())
            }
            ("$http.with", [body, name, value]) => {
                add_header(&mut self.reply, name, value)?;
                Ok((*body).to_owned())
            }
            _ => Err(500),
        }
    }
}

/// Called only by validated, decorated algorithms. Keep failures local to
/// this request, including invalid client JSON and malformed query encoding.
pub fn invoke(op: &str, status: i64, args: &[&str]) -> String {
    CURRENT.with_borrow_mut(|slot| {
        let ctx = slot.as_mut().expect("HTTP handler scope");
        if ctx.error.is_some() {
            return String::new();
        }
        ctx.apply(op, status, args).unwrap_or_else(|code| {
            ctx.error = Some(code);
            String::new()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_bounded_and_cannot_change_framing() {
        let mut reply = Reply::default();
        for name in ["Content-Length", "Transfer-Encoding", "X-", "X-Bad:Name"] {
            assert!(add_header(&mut reply, name, "x").is_err());
        }
        for val in ["bad\r\nX-Other: 1", "bad\0", &"x".repeat(8192)] {
            assert!(add_header(&mut reply, "X-Test", val).is_err());
        }
        assert!(reply.extra.is_empty());
    }

    #[test]
    fn cookie_attributes_cannot_be_injected() {
        let mut reply = Reply::default();
        for value in [
            "bad\r\nX: 1",
            "a; Domain=example.org",
            "a,b",
            &"x".repeat(4096),
        ] {
            assert!(set_cookie(&mut reply, "theme", value).is_err());
        }
        assert!(set_cookie(&mut reply, "a=b", "x").is_err());
        assert!(reply.extra.is_empty());
    }

    #[test]
    fn worker_scope_ends_on_error_and_panic() {
        let _ = std::panic::catch_unwind(|| run("/".into(), vec![], || panic!("handler failed")));
        assert!(!active());
        let result = run("/".into(), vec![], || Ok(invoke("$http.json", 201, &["{"])));
        assert!(matches!(result, Err(400)));
        assert!(!active());
        let reply = run("/?a=1".into(), vec![], || {
            Ok(invoke("$http.query", 200, &["a"]))
        })
        .unwrap();
        assert_eq!(reply.body, "1");
        assert!(!reply.json);
        assert_eq!(reply.status, 200);
    }
}
