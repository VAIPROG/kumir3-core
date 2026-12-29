//! Concrete scalar instances requested by explicit new expressions.
use super::core::Parser;
use super::error::{ParseError, ParseResult};
use crate::types::{ClassDef, Token, TypeKind};
use std::collections::{HashMap, HashSet};

pub(super) struct Request {
    span: crate::lexer::Span,
    base: String,
    name: String,
    args: Vec<TypeKind>,
}

impl Parser {
    pub(super) fn instance_name(&mut self, base: String) -> ParseResult<String> {
        if !self.check(&Token::Less) {
            return Ok(base);
        }
        // Keep the pointer expression 'new p < x' a comparison.
        let span = self.span();
        let cp = self.checkpoint();
        self.advance();
        let looks_generic = self.is_type_start()
            || (self.is_ident() && matches!(self.peek_n(1), Token::Greater | Token::Comma));
        self.backtrack(cp);
        if !looks_generic {
            return Ok(base);
        }
        let mut args = Vec::new();
        loop {
            self.advance();
            let ty = self.parse_type()?;
            if !ty.is_scalar() {
                return Err(
                    ParseError::custom("Ожидался скалярный аргумент типа", self.span()).into(),
                );
            }
            args.push(ty);
            if !self.check(&Token::Comma) {
                break;
            }
        }
        self.expect(&Token::Greater, ">")?;
        if !self.check(&Token::LParen) {
            return Err(ParseError::custom(
                "После аргументов типа нужен вызов конструктора",
                self.span(),
            )
            .into());
        }
        let name = format!(
            "{}<{}>",
            base,
            args.iter()
                .map(TypeKind::russian_name)
                .collect::<Vec<_>>()
                .join(",")
        );
        self.instances.push(Request {
            span,
            base,
            name: name.clone(),
            args,
        });
        Ok(name)
    }

    pub(super) fn specialize_classes(&mut self, classes: &mut Vec<ClassDef>) -> ParseResult<()> {
        if self.instances.is_empty() && classes.iter().all(|c| c.type_params.is_empty()) {
            return Ok(());
        }
        let mut names = HashSet::new();
        for c in classes.iter() {
            if !names.insert(c.name.clone()) {
                return Err(ParseError::custom(
                    format!("Повторное объявление класса '{}'", c.name),
                    self.span(),
                )
                .into());
            }
            let mut params = HashSet::new();
            for p in &c.type_params {
                if !params.insert(&p.name) {
                    return Err(ParseError::custom(
                        format!("Повторный параметр типа '{}'", p.name),
                        self.span(),
                    )
                    .into());
                }
            }
        }
        let mut templates = HashMap::new();
        for c in std::mem::take(classes) {
            if c.type_params.is_empty() {
                classes.push(c)
            } else {
                templates.insert(c.name.clone(), c);
            }
        }
        let mut seen = HashSet::new();
        for req in std::mem::take(&mut self.instances) {
            if !seen.insert(req.name.clone()) {
                continue;
            }
            let Some(template) = templates.get(req.base.as_str()) else {
                return Err(ParseError::custom(
                    format!("Не найден обобщённый класс '{}'", req.base),
                    req.span,
                )
                .into());
            };
            if req.args.len() != template.type_params.len() {
                return Err(ParseError::custom(
                    format!(
                        "Класс '{}' ожидает {} аргументов типа, получено {}",
                        req.base,
                        template.type_params.len(),
                        req.args.len()
                    ),
                    req.span,
                )
                .into());
            }
            let replace = |ty: &mut TypeKind| {
                if let TypeKind::Object(name) = ty
                    && let Some(i) = template
                        .type_params
                        .iter()
                        .position(|p| p.name.as_ref() == name)
                {
                    *ty = req.args[i].clone();
                }
            };
            let mut class = template.clone();
            class.name = req.name.into();
            class.type_params.clear();
            for f in &mut class.fields {
                replace(&mut f.type_kind);
            }
            for alg in class
                .methods
                .iter_mut()
                .map(|m| &mut m.algorithm)
                .chain(class.constructors.iter_mut().map(|c| &mut c.algorithm))
            {
                if !alg.type_params.is_empty() {
                    return Err(ParseError::custom(
                        "Обобщённые методы пока не поддерживаются",
                        req.span,
                    )
                    .into());
                }
                for ty in alg
                    .params
                    .iter_mut()
                    .filter_map(|p| p.type_kind.as_mut())
                    .chain(alg.return_type.iter_mut())
                {
                    replace(ty);
                }
            }
            classes.push(class);
        }
        Ok(())
    }
}
