//! Browser permission policy for decorated routes. CORS is not authentication.
use super::{Router, context::Headers};
use std::{collections::HashSet, fmt::Write};
use ureq::http::{HeaderName, uri::Authority};

#[derive(Default)]
pub(super) struct Policy {
    origins: HashSet<String>,
    headers: HashSet<String>,
    credentials: bool,
}

fn valid_origin(origin: &str) -> bool {
    let Some(host) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    let Ok(authority) = host.parse::<Authority>() else {
        return false;
    };
    !host.contains(['@', '*', '%', ','])
        && !authority.host().is_empty()
        && (host == authority.host() || authority.port_u16().is_some())
}

fn single<'a>(headers: &'a Headers, name: &str) -> Result<Option<&'a str>, u16> {
    let mut values = headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name));
    let value = values.next().map(|(_, v)| v.as_str());
    if values.next().is_some() {
        return Err(400);
    }
    Ok(value)
}

impl Policy {
    pub(super) fn load() -> Result<Self, String> {
        let origins = std::env::var("KUMIR_CORS_ORIGINS").unwrap_or_default();
        let headers = std::env::var("KUMIR_CORS_HEADERS")
            .unwrap_or_else(|_| "Content-Type, Authorization, X-Request-Id, X-Tag".into());
        Self::new(
            &origins,
            &headers,
            super::enabled("KUMIR_CORS_CREDENTIALS")?,
        )
    }

    fn new(origins: &str, headers: &str, credentials: bool) -> Result<Self, String> {
        let mut policy = Self {
            credentials,
            ..Self::default()
        };
        if origins.trim().is_empty() {
            return Ok(policy);
        }
        for origin in origins.split(',').map(str::trim) {
            if !valid_origin(origin) {
                return Err(format!(
                    "KUMIR_CORS_ORIGINS: недопустимый источник {origin:?}"
                ));
            }
            policy.origins.insert(origin.to_owned());
        }
        if !headers.trim().is_empty() {
            for name in headers.split(',').map(str::trim) {
                if name == "*" || name.parse::<HeaderName>().is_err() {
                    return Err(format!("KUMIR_CORS_HEADERS: недопустимое имя {name:?}"));
                }
                policy.headers.insert(name.to_ascii_lowercase());
            }
        }
        Ok(policy)
    }

    // Build permission headers before dispatch so error responses carry the
    // same policy, and failed preflights never enter the handler pool.
    pub(super) fn check(
        &self,
        router: &Router,
        request: &super::super::server::Request,
        headers: &Headers,
        out: &mut String,
    ) -> Result<bool, u16> {
        if self.origins.is_empty() {
            return Ok(false);
        }
        let Ok([method, target, _]) = request else {
            return Ok(false);
        };
        if method == "OPTIONS" {
            out.push_str(
                "Vary: Origin, Access-Control-Request-Method, Access-Control-Request-Headers\r\n",
            );
        } else {
            out.push_str("Vary: Origin\r\n");
        }
        let Some(origin) = single(headers, "Origin")? else {
            return Ok(false);
        };
        let preflight = if method == "OPTIONS" {
            single(headers, "Access-Control-Request-Method")?
        } else {
            None
        };
        if !self.origins.contains(origin) {
            return if preflight.is_some() {
                Err(403)
            } else {
                Ok(false)
            };
        }
        if let Some(wanted) = preflight {
            let (methods, _) = router.lookup(target)?;
            let allowed = super::allowed_methods(methods);
            if !allowed.contains(&wanted) {
                return Err(403);
            }
            let mut requested = Vec::new();
            for (_, list) in headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("Access-Control-Request-Headers"))
            {
                for name in list.split(',').map(str::trim) {
                    let name = name.to_ascii_lowercase();
                    if !self.headers.contains(&name) {
                        return Err(403);
                    }
                    requested.push(name);
                }
            }
            write!(
                out,
                "Access-Control-Allow-Methods: {}\r\nAccess-Control-Max-Age: 600\r\n",
                allowed.join(", ")
            )
            .unwrap();
            if !requested.is_empty() {
                write!(
                    out,
                    "Access-Control-Allow-Headers: {}\r\n",
                    requested.join(", ")
                )
                .unwrap();
            }
        }
        write!(out, "Access-Control-Allow-Origin: {origin}\r\n").unwrap();
        if self.credentials {
            out.push_str("Access-Control-Allow-Credentials: true\r\n");
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_opt_in_and_origins_cannot_repeat() {
        let policy = Policy::new("https://app.example", "", false).unwrap();
        let router = Router::default();
        let request = Ok(["GET".into(), "/".into(), String::new()]);
        let mut headers = vec![("Origin".into(), "https://app.example".into())];
        let mut out = String::new();
        assert_eq!(
            policy.check(&router, &request, &headers, &mut out),
            Ok(true)
        );
        assert!(!out.contains("Allow-Credentials"));
        headers.push(("origin".into(), "https://evil.invalid".into()));
        assert_eq!(
            policy.check(&router, &request, &headers, &mut String::new()),
            Err(400)
        );
    }

    #[test]
    fn exact_origins_only() {
        for s in [
            "*",
            "null",
            "https://*.app",
            "https://x/path",
            "http://a@b",
            "https://a:65536",
            "https://x/",
            "https://x\r\nX: a",
        ] {
            assert!(!valid_origin(s), "{s}");
        }
        for s in [
            "https://app.example",
            "http://localhost:8080",
            "http://[::1]:8080",
        ] {
            assert!(valid_origin(s), "{s}");
        }
        assert!(Policy::new("https://app.example", "X-A,*", false).is_err());
    }
}
