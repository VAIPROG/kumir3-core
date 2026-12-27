//! Extract a contract from the validated route subset once. Never include
//! literal response bodies, header values or environment data in the schema.
use super::context::operation;
use crate::types::{Algorithm, Expr, Number, Stmt, Value};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Contract {
    parameters: BTreeSet<(&'static str, String)>,
    responses: Json,
    json_body: bool,
    pointers: BTreeSet<String>,
}

// Only describe literal keys. Never infer values from example payloads.
fn schema(expr: &Expr, locals: &BTreeMap<String, Json>) -> Json {
    if let Expr::Variable(key) = expr {
        return locals.get(key).cloned().unwrap_or_else(|| json!({}));
    }
    if let Expr::Call(name, args) = expr {
        match operation(name) {
            Some("$http.quote") => return json!({"type":"string"}),
            Some(op @ ("$http.object" | "$http.compose")) => {
                let mut properties = json!({});
                for [key, _] in args.as_chunks::<2>().0 {
                    let Expr::Literal(Value::String(k)) = key else {
                        return json!({"type":"object"});
                    };
                    properties[k] = if op == "$http.object" {
                        json!({"type":"string"})
                    } else {
                        json!({})
                    };
                }
                return json!({"type":"object","properties":properties});
            }
            _ => {}
        }
    }
    json!({})
}

impl Contract {
    fn visit(&mut self, e: &Expr, body: Option<&str>) {
        match e {
            Expr::Call(name, args) => {
                let op = operation(name);
                if let Some(Expr::Literal(Value::String(key))) = args.first() {
                    let location = match op {
                        Some("$http.header")
                            if !["content-type", "accept", "authorization"]
                                .iter()
                                .any(|h| key.eq_ignore_ascii_case(h)) =>
                        {
                            Some("header")
                        }
                        Some("$http.query") => Some("query"),
                        Some("$http.cookie") => Some("cookie"),
                        _ => None,
                    };
                    if let Some(location) = location
                        && !key.is_empty()
                    {
                        self.parameters.insert((location, key.clone()));
                    }
                }
                if matches!(op, Some("$http.field" | "$http.fragment"))
                    && matches!(args.first(),Some(Expr::Variable(v)) if Some(v.as_str())==body)
                {
                    self.json_body = true;
                    if let Some(Expr::Literal(Value::String(pointer))) = args.get(1) {
                        self.pointers.insert(pointer.clone());
                    }
                }
                for arg in args {
                    self.visit(arg, body);
                }
            }
            Expr::MethodCall { object, .. } | Expr::UnaryOp(_, object) => self.visit(object, body),
            Expr::BinaryOp(a, _, b) => {
                self.visit(a, body);
                self.visit(b, body);
            }
            _ => {}
        }
    }

    fn result(&mut self, mut expr: &Expr, locals: &BTreeMap<String, Json>) {
        let mut status = 200;
        let mut json_schema = None;
        let mut headers = Vec::new();
        while let Expr::Call(name, args) = expr {
            match (operation(name), args.as_slice()) {
                (Some("$http.with"), [inner, key, _]) => {
                    if let Expr::Literal(Value::String(k)) = key {
                        headers.push(k.as_str());
                    }
                    expr = inner;
                }
                (Some("$http.set_cookie"), [inner, ..]) => {
                    headers.push("Set-Cookie");
                    expr = inner;
                }
                (
                    Some(op @ ("$http.json" | "$http.reply")),
                    [Expr::Literal(Value::Number(Number::I64(code))), payload],
                ) => {
                    status = *code;
                    if op == "$http.json" {
                        json_schema = Some(schema(payload, locals));
                    }
                    break;
                }
                _ => break,
            }
        }
        let response = &mut self.responses[status.to_string()];
        response["description"] = json!(super::super::server::reason(status as u16));
        for header in headers {
            response["headers"][header] = json!({"schema":{"type":"string"}});
        }
        if let Some(shape) = json_schema {
            let dst = &mut response["content"]["application/json"]["schema"];
            // Different branches may produce different objects for one status.
            if dst.is_null() {
                *dst = shape;
            } else if *dst != shape {
                *dst = json!({});
            }
        } else {
            response["content"]["text/plain"] = json!({"schema":{"type":"string"}});
        }
    }

    fn block(&mut self, block: &[Stmt], body: Option<&str>, mut locals: BTreeMap<String, Json>) {
        for stmt in block {
            match stmt {
                Stmt::VarDecl {
                    names,
                    init: Some(expr),
                    ..
                } => {
                    self.visit(expr, body);
                    locals.insert(names[0].clone(), schema(expr, &locals));
                }
                Stmt::AutoVarDecl { name, init, .. } => {
                    self.visit(init, body);
                    locals.insert(name.clone(), schema(init, &locals));
                }
                Stmt::ResultAssign(expr) => {
                    self.visit(expr, body);
                    self.result(expr, &locals);
                }
                Stmt::If {
                    condition,
                    then_branch,
                    else_branch: Some(other),
                } => {
                    self.visit(condition, body);
                    self.block(then_branch, body, locals.clone());
                    self.block(other, body, locals.clone());
                }
                _ => {}
            }
        }
    }
}

pub(super) fn describe(alg: &Algorithm, method: &str, path: &str, has_body: bool) -> String {
    let mut contract = Contract::default();
    let body = if has_body {
        alg.params.last().map(|p| p.name.as_ref())
    } else {
        None
    };
    contract.block(
        alg.body.as_deref().unwrap_or_default(),
        body,
        BTreeMap::new(),
    );
    let mut op = json!({"operationId":alg.name.as_ref(),"responses":contract.responses});
    if !contract.parameters.is_empty() {
        op["parameters"] = Json::Array(
            contract
                .parameters
                .into_iter()
                .map(|(location, name)| {
                    json!({
                        "in":location,"name":name,"required":false,"schema":{"type":"string"}
                    })
                })
                .collect(),
        );
    }
    if has_body {
        let content = &mut op["requestBody"]["content"];
        if contract.json_body {
            content["application/json"] = json!({"schema":{}});
            if !contract.pointers.is_empty() {
                op["requestBody"]["description"] = json!(format!(
                    "JSON Pointer: {}",
                    contract.pointers.into_iter().collect::<Vec<_>>().join(", ")
                ));
            }
            if op["responses"]["400"].is_null() {
                op["responses"]["400"] = json!({"description":"Bad Request"});
            }
        } else {
            content["text/plain"] = json!({"schema":{"type":"string"}});
        }
    }
    json!([path, method.to_ascii_lowercase(), op]).to_string()
}

pub(super) fn document(entries: Vec<String>) -> Result<String, String> {
    let title = std::env::var("KUMIR_OPENAPI_TITLE").unwrap_or_else(|_| "Kumir 3 API".into());
    let version = std::env::var("KUMIR_OPENAPI_VERSION").unwrap_or_else(|_| "1.0.0".into());
    let mut paths = json!({});
    // Merge paths whose only difference is the last parameter's name.
    let mut templates = BTreeMap::new();
    let mut entries = entries;
    entries.sort();
    for entry in entries {
        let (mut path, method, op): (String, String, Json) =
            serde_json::from_str(&entry).map_err(|e| e.to_string())?;
        if let Some((prefix, param)) = path.rsplit_once("/{") {
            let name = param.trim_end_matches('}');
            let canonical = templates
                .entry(prefix.to_owned())
                .or_insert_with(|| name.to_owned());
            path = format!("{prefix}/{{{canonical}}}");
            paths[&path]["parameters"] = json!([{"in":"path","name":canonical,"required":true,"schema":{"type":"string","minLength":1}}]);
        }
        paths[&path][method] = op;
    }
    let spec = json!({"openapi":"3.1.0","info":{"title":title,"version":version},"paths":paths})
        .to_string();
    if spec.len() > 1024 * 1024 {
        return Err("OpenAPI превышает 1 МиБ".into());
    }
    Ok(spec)
}
