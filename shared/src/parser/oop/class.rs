//! Kumir 3 Parser — Class & Struct Declarations
//!
//! [STABLE] Parses `класс` / `структура` declarations together with their
//! inheritance clauses (`расширяет`, `реализует`) and dispatches the body
//! members to the parsers in [`super::members`].

use std::sync::Arc;

use crate::parser::core::Parser;
use crate::parser::error::{ParseError, ParseErrorKind, ParseResult};
use crate::types::{ClassDef, ClassKind, Method, NodeId, SourceSpan, Token, Visibility};

impl Parser {
    // =========================================================================
    //         SECTION: CLASS DECLARATION
    // =========================================================================

    /// Parses a class or struct declaration.
    ///
    /// ```text
    /// [абстрактный] [финальный] класс Name [<T, U>] [расширяет Parent]
    ///                                      [реализует Iface1, Trait1]
    ///   [открытый:  ]
    ///     поля / методы / конструкторы / деструктор
    /// кон
    /// ```
    ///
    /// Struct syntax uses `структура` instead of `класс` and produces
    /// `ClassKind::Struct`.
    pub fn parse_class_decl(&mut self) -> ParseResult<ClassDef> {
        let m = self.mark();

        // ── Pre-modifiers ───────────────────────────────────────────
        let is_abstract = self.match_token(&Token::Abstract);
        let is_final = self.match_token(&Token::Final);

        // ── Class vs Struct ─────────────────────────────────────────
        let kind = if self.match_token(&Token::Class) {
            ClassKind::Class
        } else if self.match_token(&Token::Struct) {
            ClassKind::Struct
        } else {
            return Err(ParseError::new(
                ParseErrorKind::InvalidClassMember,
                "expected 'класс' or 'структура'",
                self.span(),
            )
            .into());
        };

        let name: Arc<str> = Arc::from(self.expect_ident("имя класса")?.as_str());

        // ── Generic type parameters: <T, U: Trait> ──────────────────
        let mut type_params = Vec::new();
        if self.match_token(&Token::Less) {
            loop {
                let param = self.expect_ident("имя параметра типа")?;
                if self.check(&Token::Colon) {
                    return Err(ParseError::custom(
                        "Ограничения параметров класса пока не поддерживаются",
                        self.span(),
                    )
                    .into());
                }
                type_params.push(crate::types::TypeParam {
                    name: param.into(),
                    constraints: Vec::new(),
                    span: None,
                });
                if !self.match_token(&Token::Comma) {
                    break;
                }
            }
            self.expect(&Token::Greater, ">")?;
        }

        // ── Inheritance: расширяет Parent ────────────────────────────
        let parent: Option<Arc<str>> = if self.match_token(&Token::Extends) {
            Some(Arc::from(self.expect_ident("имя класса-предка")?.as_str()))
        } else {
            None
        };

        // ── Interfaces / Traits: реализует Iface1, Iface2 ─────────────
        // At parse time we cannot distinguish interfaces from traits,
        // so all names go into `interfaces`. The semantic analysis pass
        // moves trait names to `traits` once it resolves the declarations.
        let mut interfaces: Vec<Arc<str>> = Vec::new();
        let traits: Vec<Arc<str>> = Vec::new();

        if self.match_token(&Token::Implements) {
            loop {
                interfaces.push(Arc::from(
                    self.expect_ident("имя интерфейса или типажа")?.as_str(),
                ));
                if !self.match_token(&Token::Comma) {
                    break;
                }
            }
        }

        self.skip_newlines();

        // ── Body ────────────────────────────────────────────────────
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut constructors = Vec::new();
        let mut destructor: Option<Method> = None;
        let mut current_visibility = Visibility::Public;

        while !self.check(&Token::End) && !self.is_eof() {
            self.skip_newlines();
            if self.check(&Token::End) {
                break;
            }

            // ── Visibility sections: открытый: / закрытый: / защищённый:
            if let Some(vis) = self.try_parse_visibility_section() {
                current_visibility = vis;
                continue;
            }

            // ── Member modifiers ────────────────────────────────────
            let visibility = match self.peek() {
                Token::Public => Some(Visibility::Public),
                Token::Private => Some(Visibility::Private),
                Token::Protected => Some(Visibility::Protected),
                _ => None,
            };
            if visibility.is_some() {
                self.advance();
            }
            let visibility = visibility.unwrap_or(current_visibility);
            let mods = self.parse_member_modifiers();
            // запись also denotes a struct outside a class. Only consume
            // contextual accessor markers immediately before алг.
            if matches!(self.peek_n(1), Token::Alg) {
                use crate::oop::Accessor;
                let kind = match self.peek() {
                    Token::Ident(s) if matches!(s.as_str(), "чтение" | "get") => {
                        Some(Accessor::Read)
                    }
                    Token::Ident(s) if s == "set" => Some(Accessor::Write),
                    Token::Struct => Some(Accessor::Write),
                    _ => None,
                };
                if let Some(kind) = kind {
                    self.advance();
                    let mut method = self.parse_method(visibility, &mods)?;
                    method.algorithm.name = kind.symbol(&method.algorithm.name).into();
                    methods.push(method);
                    continue;
                }
            }

            match self.peek() {
                // ── Constructor ──────────────────────────────────────
                Token::Constructor => {
                    constructors.push(self.parse_constructor(visibility)?);
                }

                // ── Destructor ──────────────────────────────────────
                Token::Destructor => {
                    if destructor.is_some() {
                        return Err(ParseError::custom(
                            format!("Повторный деструктор класса '{name}'"),
                            self.span(),
                        )
                        .into());
                    }
                    if mods.is_static
                        || mods.is_async
                        || mods.is_abstract
                        || mods.is_virtual
                        || mods.is_override
                        || mods.is_final
                    {
                        return Err(ParseError::custom(
                            "Деструктор допускает только модификатор видимости",
                            self.span(),
                        )
                        .into());
                    }
                    let declared = self.parse_destructor(visibility)?;
                    let (guard, method) = destructor_members(&name, &declared);
                    fields.push(guard);
                    methods.push(method);
                    destructor = Some(declared);
                }

                // ── Method (алг) ────────────────────────────────────
                Token::Alg => {
                    methods.push(self.parse_method(visibility, &mods)?);
                }

                // ── Field (type-led) ────────────────────────────────
                _ if self.is_type_start_with_custom()
                    || matches!(self.peek(), Token::Const | Token::Mut) =>
                {
                    let new_fields = self.parse_fields(visibility, &mods)?;
                    fields.extend(new_fields);
                }

                // ── Unknown member ──────────────────────────────────
                _ => {
                    self.report_error(ParseError::new(
                        ParseErrorKind::InvalidClassMember,
                        "expected field, method, constructor, or destructor",
                        self.span(),
                    ));
                    self.advance(); // skip to avoid infinite loop
                }
            }
        }

        self.expect(&Token::End, "кон")?;
        let span = self.since(m);
        self.skip_newlines();

        Ok(ClassDef {
            id: NodeId::default(),
            name,
            kind,
            type_params,
            parent,
            interfaces,
            traits,
            fields,
            methods,
            constructors,
            destructor,
            is_abstract,
            is_final,
            attributes: Vec::new(),
            span: Some(SourceSpan {
                file_id: None,
                start: span.start.offset,
                end: span.end.offset,
            }),
            doc: None,
        })
    }
}

/// Lower explicit cleanup into an ordinary method so both engines use the
/// same visibility, inheritance and commit-on-success rules. Each declaring
/// class owns its own flag. The source cannot spell an identifier with '@'.
fn destructor_members(owner: &str, declared: &Method) -> (crate::types::Field, Method) {
    use crate::types::{AlgorithmKind, Expr, Field, Stmt, TypeKind, Value};
    let flag = format!("@destroyed:{owner}");
    let field = Field {
        id: NodeId::default(),
        name: flag.clone().into(),
        type_kind: TypeKind::Bool,
        visibility: Visibility::Private,
        default: Some(Expr::Literal(Value::Boolean(false))),
        is_static: false,
        is_mutable: true,
        attributes: Vec::new(),
        span: declared.span.clone(),
        doc: None,
    };
    let mut method = declared.clone();
    method.algorithm.name = "деструктор".into();
    method.algorithm.kind = AlgorithmKind::Method;
    let mut body = method.algorithm.body.take().unwrap_or_default();
    // Mark before entering the body, including recursive calls through this.
    body.insert(
        0,
        Stmt::FieldAssignment {
            object: Expr::SelfRef,
            field: flag.clone(),
            value: Expr::Literal(Value::Boolean(true)),
        },
    );
    method.algorithm.body = Some(vec![Stmt::If {
        condition: Expr::UnaryOp(
            Token::Not,
            Box::new(Expr::FieldAccess(Box::new(Expr::SelfRef), flag)),
        ),
        then_branch: body,
        else_branch: None,
    }]);
    (field, method)
}
