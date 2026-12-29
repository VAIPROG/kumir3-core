//! KITE 19. Compile exact routes and one trailing path parameter into two
//! lookup tables. User algorithms execute in the bounded CPU pool.
pub mod context;
mod cors;
mod openapi;
use crate::types::{Algorithm, Expr, Number, ParamMode, Stmt, Token, TypeKind, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use tokio::io::AsyncWriteExt;

const LITERAL_LIMIT: usize = 4096;

#[derive(Clone, Debug)]
pub struct Route {
    pub method: String,
    pub path: String,
    pub algorithm: String,
    pub documentation: String,
    pub parameter: bool,
    pub body: bool,
    pub literal_get: Option<String>,
    pub template_get: Option<(String, String)>,
}

// Accept only literal concatenation with a single path substitution.
// No methods, context access, branches or repeated expansion on the I/O loop.
fn template(expr: &Expr, parameter: &str) -> Option<(String, String)> {
    fn collect(
        expr: &Expr,
        parameter: &str,
        parts: &mut [String; 2],
        slot: &mut usize,
    ) -> Option<()> {
        match expr {
            Expr::BinaryOp(left, Token::Plus, right) => {
                collect(left, parameter, parts, slot)?;
                collect(right, parameter, parts, slot)?;
            }
            Expr::Variable(name) if *slot == 0 && name.as_str() == parameter => *slot = 1,
            Expr::Literal(Value::String(text))
                if parts[0].len() + parts[1].len() + text.len() < LITERAL_LIMIT =>
            {
                parts[*slot].push_str(text)
            }
            _ => return None,
        }
        Some(())
    }
    let mut parts = [String::new(), String::new()];
    let mut slot = 0;
    collect(expr, parameter, &mut parts, &mut slot)?;
    let [prefix, suffix] = parts;
    (slot == 1).then_some((prefix, suffix))
}

fn safe(expr: &Expr, names: &HashSet<String>) -> bool {
    match expr {
        Expr::Literal(Value::String(_)) => true,
        Expr::Variable(name) => names.contains(name.as_str()),
        Expr::BinaryOp(a, Token::Plus, b) => safe(a, names) && safe(b, names),
        Expr::Call(name, args) => {
            let valid = match context::operation(name) {
                Some("$http.header" | "$http.query" | "$http.quote" | "$http.cookie") => {
                    args.len() == 1
                }
                Some("$http.field" | "$http.fragment") => args.len() == 2,
                Some("$http.object" | "$http.compose") => args.len().is_multiple_of(2),
                _ => false,
            };
            valid && args.iter().all(|arg| safe(arg, names))
        }
        Expr::MethodCall {
            object,
            method,
            args,
        } => {
            args.is_empty()
                && matches!(
                    method.as_str(),
                    "обрезать" | "trim" | "верхний_регистр" | "upper" | "нижний_регистр" | "lower"
                )
                && safe(object, names)
        }
        _ => false,
    }
}

// Status and headers are allowed only at the root of a result. A local
// binding or an unselected expression must never modify the response.
fn response(expr: &Expr, names: &HashSet<String>) -> bool {
    if let Expr::Call(name, args) = expr {
        match (context::operation(name), args.as_slice()) {
            (
                Some("$http.json" | "$http.reply"),
                [Expr::Literal(Value::Number(Number::I64(status))), body],
            ) => {
                return matches!(
                    status,
                    200 | 201
                        | 202
                        | 400
                        | 401
                        | 403
                        | 404
                        | 409
                        | 413
                        | 415
                        | 422
                        | 429
                        | 500
                        | 503
                ) && safe(body, names);
            }
            (Some("$http.with" | "$http.set_cookie"), [reply, header, value]) => {
                return safe(header, names) && safe(value, names) && response(reply, names);
            }
            _ => {}
        }
    }
    safe(expr, names)
}

fn predicate(expr: &Expr, names: &HashSet<String>) -> bool {
    match expr {
        Expr::BinaryOp(a, Token::Equal | Token::NotEqual, b) => safe(a, names) && safe(b, names),
        Expr::BinaryOp(a, Token::And | Token::Or, b) => predicate(a, names) && predicate(b, names),
        _ => false,
    }
}

// Each path must end in a result. Only validated initializers introduce names,
// and sibling branches cannot see each other's locals.
fn isolated_block(stmts: &[Stmt], mut names: HashSet<String>) -> bool {
    let Some((last, bindings)) = stmts.split_last() else {
        return false;
    };
    for stmt in bindings {
        let (name, init) = match stmt {
            Stmt::VarDecl {
                type_kind: TypeKind::String,
                names: vars,
                init: Some(init),
                ..
            } if vars.len() == 1 => (&vars[0], init),
            Stmt::AutoVarDecl { name, init, .. } => (name, init),
            _ => return false,
        };
        if !safe(init, &names) || !names.insert(name.clone()) {
            return false;
        }
    }
    match last {
        Stmt::ResultAssign(expr) => response(expr, &names),
        Stmt::If {
            condition,
            then_branch,
            else_branch: Some(other),
        } => {
            predicate(condition, &names)
                && isolated_block(then_branch, names.clone())
                && isolated_block(other, names)
        }
        _ => false,
    }
}

impl Route {
    pub fn parse(alg: &Algorithm) -> Result<Self, String> {
        let [attr] = alg.attributes.as_slice() else {
            return Err("Требуется один декоратор маршрута".into());
        };
        let method = match attr.name.as_ref() {
            "get" | "получить" => "GET",
            "post" | "отправить" => "POST",
            "put" | "заменить" => "PUT",
            "patch" | "изменить" => "PATCH",
            "delete" | "удалить" => "DELETE",
            _ => return Err(format!("Неизвестный декоратор @{}", attr.name)),
        };
        let [Expr::Literal(Value::String(path))] = attr.args.as_slice() else {
            return Err("Декоратору нужен строковый путь".into());
        };
        let (base, last) = path.rsplit_once('/').ok_or("Путь должен начинаться с /")?;
        let param = last.strip_prefix('{').and_then(|v| v.strip_suffix('}'));
        if !path.starts_with('/')
            || path.len() > 2048
            || base.contains(['{', '}'])
            || path.contains(['?', '#'])
            || path.chars().any(|c| c.is_control() || c.is_whitespace())
            || (param.is_none() && last.contains(['{', '}']))
        {
            return Err(format!("Неверный путь {path}"));
        }
        let body = matches!(method, "POST" | "PUT" | "PATCH");
        if alg.effects.is_async
            || alg.name.is_empty()
            || alg.name.as_ref() == "главный"
            || alg.return_type != Some(TypeKind::String)
            || alg.params.len() != usize::from(param.is_some()) + usize::from(body)
            || alg.params.iter().any(|p| {
                p.type_kind != Some(TypeKind::String)
                    || !matches!(p.mode, ParamMode::In)
                    || p.default.is_some()
            })
            || param.is_some_and(|p| {
                p != alg.params[0].name.as_ref() || body && p == alg.params[1].name.as_ref()
            })
        {
            return Err(format!(
                "{method} {path}: нужны результат лит, параметр пути с тем же именем и тело лит для POST/PUT/PATCH"
            ));
        }
        if alg.precondition.is_some()
            || alg.postcondition.is_some()
            || !alg.body.as_deref().is_some_and(|body| {
                isolated_block(
                    body,
                    alg.params.iter().map(|p| p.name.to_string()).collect(),
                )
            })
        {
            return Err(format!(
                "{path}: допустимы локальные строки и сравнения, каждая ветвь должна завершаться строковым знач"
            ));
        }
        // Only a single literal result is independent of the request and
        // has no observable side effects. Keep work on the I/O loop bounded.
        let literal_get = match (method, param, alg.body.as_deref()) {
            ("GET", None, Some([Stmt::ResultAssign(Expr::Literal(Value::String(text)))]))
                if text.len() <= LITERAL_LIMIT =>
            {
                Some(text.clone())
            }
            _ => None,
        };
        let template_get = match (method, param, alg.body.as_deref()) {
            ("GET", Some(name), Some([Stmt::ResultAssign(expr)])) => template(expr, name),
            _ => None,
        };
        Ok(Self {
            template_get,
            literal_get,
            method: method.into(),
            path: if param.is_some() {
                base.into()
            } else {
                path.clone()
            },
            algorithm: alg.name.to_string(),
            documentation: openapi::describe(alg, method, path, body),
            parameter: param.is_some(),
            body,
        })
    }
}

#[derive(Default)]
struct Reply {
    status: u16,
    body: String,
    head: bool,
    allow: Option<String>,
    extra: String,
    json: bool,
}

type Callback = Arc<dyn Fn(String, String) -> Result<String, String> + Send + Sync>;
enum Handler {
    Worker(Callback),
    Template(String, String, Callback),
    Literal(String),
}
type Methods = HashMap<String, Handler>;
fn allowed_methods(methods: &Methods) -> Vec<&'static str> {
    let mut allow = vec!["OPTIONS"];
    for key in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        if methods.contains_key(key) {
            allow.push(key);
            if key == "GET" {
                allow.push("HEAD");
            }
        }
    }
    allow
}

fn enabled(key: &str) -> Result<bool, String> {
    match std::env::var(key).as_deref() {
        Ok("1" | "true") => Ok(true),
        Ok("0" | "false" | "") | Err(std::env::VarError::NotPresent) => Ok(false),
        _ => Err(format!("{key}: требуется 0 или 1")),
    }
}

#[derive(Default)]
pub struct Router {
    cors: cors::Policy,
    docs: Vec<String>,
    exact: HashMap<String, Methods>,
    prefixes: HashMap<String, Methods>,
}
impl Router {
    pub fn add(
        &mut self,
        method: &str,
        path: &str,
        parameter: bool,
        handler: impl Fn(String, String) -> Result<String, String> + Send + Sync + 'static,
    ) {
        let map = if parameter {
            &mut self.prefixes
        } else {
            &mut self.exact
        };
        map.entry(path.into())
            .or_default()
            .insert(method.into(), Handler::Worker(Arc::new(handler)));
    }
    pub fn add_template_get(
        &mut self,
        path: &str,
        prefix: &str,
        suffix: &str,
        fallback: impl Fn(String, String) -> Result<String, String> + Send + Sync + 'static,
    ) {
        self.prefixes.entry(path.into()).or_default().insert(
            "GET".into(),
            Handler::Template(prefix.into(), suffix.into(), Arc::new(fallback)),
        );
    }

    pub fn add_literal_get(&mut self, path: &str, text: &str) {
        if text.len() > LITERAL_LIMIT {
            let text = text.to_owned();
            return self.add("GET", path, false, move |_, _| Ok(text.clone()));
        }
        self.exact
            .entry(path.into())
            .or_default()
            .insert("GET".into(), Handler::Literal(text.to_owned()));
    }

    pub fn describe(&mut self, entry: &str) {
        self.docs.push(entry.to_owned());
    }

    pub fn run(mut self, address: &str, limit: i64) -> Result<(), String> {
        if self.exact.is_empty() && self.prefixes.is_empty() {
            return Err("Нет маршрутов HTTP".into());
        }
        self.cors = cors::Policy::load()?;
        let docs = std::mem::take(&mut self.docs);
        if enabled("KUMIR_OPENAPI")? {
            if self.exact.contains_key("/openapi.json") {
                return Err("Путь /openapi.json уже занят".into());
            }
            let spec = openapi::document(docs)?;
            self.add("GET", "/openapi.json", false, move |_, _| {
                context::mark_json();
                Ok(spec.clone())
            });
        }
        super::concurrent::run_router(address, limit, self)
    }
    fn lookup<'a>(&self, target: &'a str) -> Result<(&Methods, &'a str), u16> {
        let path = target.split('?').next().unwrap();
        let (methods, param) = if let Some(methods) = self.exact.get(path) {
            (methods, "")
        } else {
            let (base, last) = path
                .rsplit_once('/')
                .filter(|(_, s)| !s.is_empty())
                .ok_or(404u16)?;
            (self.prefixes.get(base).ok_or(404u16)?, last)
        };
        Ok((methods, param))
    }

    async fn dispatch(
        &self,
        request: super::server::Request,
        headers: context::Headers,
    ) -> Result<Reply, u16> {
        let [method, target, body] = request?;
        let (methods, param) = self.lookup(&target)?;
        let head = method == "HEAD";
        let key = if head { "GET" } else { &method };
        let Some(handler) = methods.get(key) else {
            let allow = allowed_methods(methods);
            return Ok(Reply {
                status: if method == "OPTIONS" { 204 } else { 405 },
                allow: Some(allow.join(", ")),
                ..Reply::default()
            });
        };
        let handler = match handler {
            Handler::Literal(text) => {
                return Ok(Reply {
                    status: 200,
                    head,
                    body: text.clone(),
                    ..Reply::default()
                });
            }
            Handler::Template(prefix, suffix, _)
                if prefix.len() + param.len() + suffix.len() <= LITERAL_LIMIT =>
            {
                return Ok(Reply {
                    status: 200,
                    head,
                    body: [prefix.as_str(), param, suffix.as_str()].concat(),
                    ..Reply::default()
                });
            }
            Handler::Worker(handler) | Handler::Template(_, _, handler) => Arc::clone(handler),
        };
        let param = param.to_owned();
        let result = crate::runtime::parallel::dispatch(move || {
            context::run(target, headers, || handler(param, body))
        })
        .map_err(|_| 503u16)?;
        let mut reply = result.await.map_err(|_| 500u16)?.map_err(|_| 500u16)??;
        reply.head = head;
        Ok(reply)
    }
    pub(super) async fn respond(
        &self,
        stream: &mut tokio::net::TcpStream,
        request: super::server::Request,
        headers: context::Headers,
        keep: bool,
    ) -> bool {
        let mut cors = String::new();
        let (result, expose) = match self.cors.check(self, &request, &headers, &mut cors) {
            Ok(allowed) => (self.dispatch(request, headers).await, allowed),
            Err(status) => (Err(status), false),
        };
        let Reply {
            status,
            body,
            head,
            allow,
            json,
            extra,
        } = result.unwrap_or_else(|status| Reply {
            status,
            ..Reply::default()
        });
        let reason = super::server::reason(status);
        let mut header = String::with_capacity(160 + body.len().min(4096));
        use std::fmt::Write;
        write!(header, "HTTP/1.1 {status} {reason}\r\n").unwrap();
        if let Some(methods) = allow {
            write!(header, "Allow: {methods}\r\n").unwrap();
        }
        header.push_str(&cors);
        if expose && !extra.is_empty() {
            for line in extra.lines() {
                if let Some((name, _)) = line.split_once(':')
                    && name.to_ascii_lowercase().starts_with("x-")
                {
                    write!(header, "Access-Control-Expose-Headers: {name}\r\n").unwrap();
                }
            }
        }
        header.push_str(&extra);
        let mime = if json {
            "application/json"
        } else {
            "text/plain; charset=utf-8"
        };
        if status != 204 {
            write!(
                header,
                "Content-Type: {mime}\r\nContent-Length: {}\r\n",
                body.len()
            )
            .unwrap();
        }
        header.push_str(if keep {
            "Connection: keep-alive\r\n\r\n"
        } else {
            "Connection: close\r\n\r\n"
        });
        let body = if head { "" } else { body.as_str() };
        matches!(
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                // Keep short responses in one write without copying large bodies.
                if body.len() <= 4096 {
                    header.push_str(body);
                    return stream.write_all(header.as_bytes()).await;
                }
                stream.write_all(header.as_bytes()).await?;
                stream.write_all(body.as_bytes()).await
            })
            .await,
            Ok(Ok(()))
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_short_literal_gets_on_exact_paths_skip_the_pool() {
        let example = include_str!("../../../../examples/backend/routes.kum");
        let program = crate::parser::parse(example).unwrap();
        let literals: Vec<_> = program
            .algorithms
            .iter()
            .filter(|alg| !alg.attributes.is_empty())
            .map(|alg| super::Route::parse(alg).unwrap())
            .filter_map(|route| route.literal_get.map(|text| (route.path, text)))
            .collect();
        assert!(literals.contains(&("/hello/team".into(), "Kumir 3".into())));
        for (src, expected) in [
            (r#"@get("/x") алг лит тест"#, true),
            (r#"@get("/x/{id}") алг лит тест(лит id)"#, false),
            (r#"@post("/x") алг лит тест(лит тело)"#, false),
        ] {
            for n in [2048, 2049] {
                let text = "ё".repeat(n);
                let src = src.replace(" алг", "\nалг");
                let source =
                    format!("{src}\nнач\nзнач := \"{text}\"\nкон\nалг асинх главный\nнач\nкон\n");
                let program = crate::parser::parse(&source).unwrap();
                let route = super::Route::parse(&program.algorithms[0]).unwrap();
                assert_eq!(route.literal_get.is_some(), expected && n == 2048);
            }
        }
    }

    #[test]
    fn template_requires_exactly_one_unmodified_parameter() {
        for (expr, expected) in [
            ("id", Some(("", ""))),
            (r#""а" + ("б" + id) + "в""#, Some(("аб", "в"))),
            (r#""constant""#, None),
            ("id + id", None),
            ("id.обрезать()", None),
            (r#"http_reply(201, id)"#, None),
        ] {
            let source = format!(
                "@get(\"/x/{{id}}\")\nалг лит тест(лит id)\nнач\nзнач := {expr}\nкон\nалг асинх главный\nнач\nкон\n"
            );
            let program = crate::parser::parse(&source).unwrap();
            let route = super::Route::parse(&program.algorithms[0]).unwrap();
            assert_eq!(
                route.template_get,
                expected.map(|(a, b)| (a.to_owned(), b.to_owned())),
                "{expr}"
            );
        }
    }

    #[test]
    fn template_limit_counts_rendered_utf8_bytes_and_falls_back_to_worker() {
        let mut router = super::Router::default();
        router.add_template_get("/x", "ё", "!", |_, _| Ok("worker".into()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        for (n, inline) in [(4093, true), (4094, false)] {
            let param = "a".repeat(n);
            let request = Ok(["GET".into(), format!("/x/{param}?ignored"), String::new()]);
            let reply = runtime.block_on(router.dispatch(request, vec![])).unwrap();
            assert_eq!(
                reply.body,
                if inline {
                    format!("ё{param}!")
                } else {
                    "worker".into()
                }
            );
        }
    }

    #[test]
    fn validate_routes_before_execution() {
        let example = include_str!("../../../../examples/backend/routes.kum");
        assert!(crate::parser::parse(example).is_ok());
        let aliases = example
            .replace("@delete", "@удалить")
            .replace("@изменить", "@patch");
        assert!(crate::parser::parse(&aliases).is_ok());
        for (from, to) in [
            ("http_json(201,", "http_json(900,"),
            ("http_параметр(\"city\")", "http_параметр()"),
            ("http_заголовок(\"X-Request-Id\")", "http_ответ(200, имя)"),
            ("@изменить", "@put"),
            ("@delete", "@patch"),
            ("@get", "@unknown"),
            ("{имя}", "{другое}"),
            ("team", "{команда}"),
            ("команда", "приветствие"),
            ("асинх главный", "главный"),
            ("тело.обрезать()", "окружение(тело)"),
            ("@post", "@get"),
        ] {
            assert!(
                crate::parser::parse(&example.replace(from, to)).is_err(),
                "{to}"
            );
        }
    }

    #[test]
    fn reject_incomplete_or_nonlocal_paths() {
        let example = include_str!("../../../../examples/backend/routes.kum").replace("\r\n", "\n");
        for (from, to) in [
            ("лит гость :=", "лит тело :="),
            ("лит гость :=", "лит гость := гость +"),
            ("если гость =", "если чужой ="),
            ("если гость =", "если окружение(гость) ="),
            ("знач := \"Представься!\"", "знач := адресат"),
            ("знач := \"Представься!\"", "вывод гость"),
            ("иначе\n            знач := \"Hello, \" + адресат", ""),
            ("авто адресат :=", "авто адресат := чужой +"),
        ] {
            let source = example.replace(from, to);
            assert_ne!(source, example);
            assert!(crate::parser::parse(&source).is_err(), "{from} -> {to}");
        }
    }
}
