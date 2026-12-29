//! Accessors reuse method bodies, lexical ownership and virtual dispatch.
//! Their internal names cannot collide with source identifiers.
use super::Layout;
use crate::types::{Method, ParamMode, TypeKind};
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub enum Accessor {
    Read,
    Write,
}

impl Accessor {
    pub fn symbol(self, name: &str) -> String {
        let prefix = match self {
            Self::Read => "@get:",
            Self::Write => "@set:",
        };
        format!("{prefix}{name}")
    }
    pub fn parse(name: &str) -> Option<(Self, &str)> {
        name.strip_prefix("@get:")
            .map(|s| (Self::Read, s))
            .or_else(|| name.strip_prefix("@set:").map(|s| (Self::Write, s)))
    }

    fn value_type(self, m: &Method, name: &str) -> Result<TypeKind, String> {
        let alg = &m.algorithm;
        if m.is_static || m.is_abstract || alg.body.is_none() || alg.effects.is_async {
            return Err(format!(
                "Для свойства '{name}' нужен обычный метод экземпляра с телом"
            ));
        }
        let ty = match (self, alg.params.as_slice(), &alg.return_type) {
            (Self::Read, [], Some(ty)) => ty,
            (Self::Write, [p], None) if p.mode == ParamMode::In && p.default.is_none() => p
                .type_kind
                .as_ref()
                .ok_or_else(|| format!("Укажите тип свойства '{name}'"))?,
            (Self::Read, ..) => {
                return Err(format!(
                    "Чтение '{name}' требует тип результата и не принимает аргументы"
                ));
            }
            (Self::Write, ..) => {
                return Err(format!(
                    "Запись '{name}' требует один входной параметр и не возвращает значение"
                ));
            }
        };
        if !ty.is_scalar() {
            return Err(format!("Для свойства '{name}' нужен скалярный тип"));
        }
        Ok(ty.clone())
    }
}

#[derive(Clone)]
pub struct Property {
    pub ty: TypeKind,
    /// Indices into Layout::methods, most derived implementation first.
    pub read: Option<usize>,
    pub write: Option<usize>,
}

impl Layout {
    pub(super) fn resolve_properties(&mut self) -> Result<(), String> {
        let mut seen = HashSet::new();
        for (index, (owner, m)) in self.methods.iter().enumerate() {
            let Some((kind, name)) = Accessor::parse(&m.algorithm.name) else {
                continue;
            };
            if !seen.insert((owner, &m.algorithm.name)) {
                return Err(format!(
                    "Повторное объявление доступа к свойству '{name}' в классе '{owner}'"
                ));
            }
            if self
                .fields
                .iter()
                .chain(&self.static_fields)
                .any(|(_, f)| f.name.as_ref() == name)
            {
                return Err(format!("Имя свойства '{name}' уже занято полем"));
            }
            let ty = kind.value_type(m, name)?;
            let property = self
                .properties
                .entry(name.to_owned())
                .or_insert_with(|| Property {
                    ty: ty.clone(),
                    read: None,
                    write: None,
                });
            if property.ty != ty {
                return Err(format!("Несовместимые типы свойства '{name}'"));
            }
            let slot = match kind {
                Accessor::Read => &mut property.read,
                Accessor::Write => &mut property.write,
            };
            slot.get_or_insert(index);
        }
        Ok(())
    }
}
