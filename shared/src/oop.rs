//! KITE 11. Resolve declarations before executing or lowering a program.
mod operators;
pub use operators::Operator;
mod properties;
mod traits;
use crate::types::{
    ClassDef, ClassKind, Constructor, Field, Method, MethodSignature, Program, Stmt,
};
pub use properties::{Accessor, Property};
use std::collections::{BTreeMap, HashSet};

/// A diagnostic shared by the interpreter and the native compiler.
pub enum Member<'a> {
    Field(&'a str),
    Method(&'a str),
    Constructor,
}

impl Member<'_> {
    pub fn denied(&self, owner: &str, visibility: crate::types::Visibility) -> String {
        let private = visibility == crate::types::Visibility::Private;
        let reason = if private {
            "закрыт"
        } else {
            "защищён"
        };
        match self {
            Self::Field(name) => {
                let reason = if private {
                    "закрыто"
                } else {
                    "защищено"
                };
                format!("Поле '{name}' {reason} (класс '{owner}')")
            }
            Self::Method(name) => {
                if let Some((kind, field)) = Accessor::parse(name) {
                    let action = match kind {
                        Accessor::Read => "чтение",
                        Accessor::Write => "запись",
                    };
                    format!("Доступ на {action} свойства '{field}' {reason} (класс '{owner}')")
                } else {
                    format!("Метод '{name}' {reason} (класс '{owner}')")
                }
            }
            Self::Constructor => format!("Конструктор класса '{owner}' {reason}"),
        }
    }
}

#[derive(Clone)]
pub struct Layout {
    pub kind: ClassKind,
    pub abstract_class: bool,
    /// Actual type first, then each ancestor.
    pub chain: Vec<String>,
    pub interfaces: HashSet<String>,
    pub static_fields: Vec<(String, Field)>,
    pub static_methods: Vec<(String, Method)>,
    pub operators: Vec<Operator>,
    pub properties: BTreeMap<String, Property>,
    pub fields: Vec<(String, Field)>,
    pub constructors: Vec<ConstructorChain>,
    /// Class methods precede extensions, most derived first in each group.
    pub extension_start: usize,
    pub methods: Vec<(String, Method)>,
}

/// One entry per externally selectable arity. Parent steps are only reachable
/// from the preceding constructor, never directly via new.
pub type ConstructorChain = Vec<(String, Constructor)>;

pub fn constructor_chains(lineage: &[&ClassDef]) -> Result<Vec<ConstructorChain>, String> {
    let Some((start, owner)) = lineage
        .iter()
        .enumerate()
        .find(|(_, c)| !c.constructors.is_empty())
    else {
        return Ok(vec![]);
    };
    let mut chains = vec![];
    let mut arities = HashSet::new();
    for entry in &owner.constructors {
        if !arities.insert(entry.algorithm.params.len()) {
            return Err(format!(
                "Неоднозначный конструктор класса '{}' для {} аргументов",
                owner.name,
                entry.algorithm.params.len()
            ));
        }
        let mut chain = vec![];
        let mut index = start;
        let mut ctor = entry;
        loop {
            let class = lineage[index];
            chain.push((class.name.to_string(), ctor.clone()));
            let Some(args) = &ctor.super_call else { break };
            let rest = &lineage[index + 1..];
            if rest.is_empty() {
                return Err(format!(
                    "У класса '{}' нет предка для вызова предок(...)",
                    class.name
                ));
            }
            let Some(offset) = rest.iter().position(|c| !c.constructors.is_empty()) else {
                if args.is_empty() {
                    break;
                }
                return Err(format!(
                    "У предка '{}' нет конструктора для {} аргументов",
                    rest[0].name,
                    args.len()
                ));
            };
            index += offset + 1;
            let parent = lineage[index];
            ctor = parent
                .constructors
                .iter()
                .find(|c| c.algorithm.params.len() == args.len())
                .ok_or_else(|| {
                    format!(
                        "У предка '{}' нет конструктора для {} аргументов",
                        parent.name,
                        args.len()
                    )
                })?;
            if ctor.visibility == crate::types::Visibility::Private {
                return Err(Member::Constructor.denied(&parent.name, ctor.visibility));
            }
        }
        chains.push(chain);
    }
    Ok(chains)
}

fn conforms(method: &Method, signature: &MethodSignature) -> bool {
    let alg = &method.algorithm;
    !method.is_abstract
        && alg.return_type == signature.return_type
        && alg.params.len() == signature.params.len()
        && alg
            .params
            .iter()
            .zip(&signature.params)
            .all(|(a, b)| a.type_kind == b.type_kind && a.mode == b.mode)
}

pub fn resolve(program: &Program) -> Result<BTreeMap<String, Layout>, String> {
    let mut classes = BTreeMap::new();
    let mut interfaces = BTreeMap::new();
    let mut traits = traits::Traits::default();
    let mut extensions = Vec::new();
    let mut all: Vec<&ClassDef> = program.classes.iter().collect();
    for stmt in &program.globals {
        match stmt {
            Stmt::StructDecl(c) => all.push(c),
            Stmt::InterfaceDecl(i) => {
                interfaces.insert(i.name.as_ref(), i);
            }
            Stmt::TraitDecl(t) => {
                if traits.defs.insert(t.name.as_ref(), t).is_some() {
                    return Err(format!("Повторное объявление типажа '{}'", t.name));
                }
            }
            Stmt::ImplBlock(i) => extensions.push(i),
            _ => {}
        }
    }
    traits.validate()?;
    for c in all {
        let mut names = HashSet::new();
        for field in &c.fields {
            if !names.insert(&field.name) {
                return Err(format!(
                    "Повторное поле '{}' в классе '{}'",
                    field.name, c.name
                ));
            }
        }
        if classes.insert(c.name.as_ref(), c).is_some() {
            return Err(format!("Повторное объявление класса '{}'", c.name));
        }
    }
    let mut layouts = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    for (&name, &class) in &classes {
        let mut lineage = vec![class];
        while let Some(parent) = lineage.last().unwrap().parent.as_deref() {
            if lineage.iter().any(|c| c.name.as_ref() == parent) {
                return Err(format!("Цикл наследования класса '{name}'"));
            }
            let base = *classes
                .get(parent)
                .ok_or_else(|| format!("Неизвестный предок '{parent}'"))?;
            if base.is_final {
                return Err(format!("Класс '{parent}' помечен 'финал'"));
            }
            lineage.push(base);
        }
        let mut layout = Layout {
            operators: Vec::new(),
            kind: class.kind,
            abstract_class: class.is_abstract,
            chain: lineage.iter().map(|c| c.name.to_string()).collect(),
            interfaces: HashSet::new(),
            static_fields: vec![],
            static_methods: vec![],
            properties: Default::default(),
            fields: vec![],
            constructors: constructor_chains(&lineage)?,
            extension_start: 0,
            methods: vec![],
        };
        for c in lineage.iter().rev() {
            for f in &c.fields {
                if !f.is_mutable && f.default.is_none() {
                    return Err(format!(
                        "Поле-константа '{}' требует начального значения",
                        f.name
                    ));
                }
                if f.is_static {
                    layout.static_fields.retain(|(_, prev)| prev.name != f.name);
                    layout.static_fields.push((c.name.to_string(), f.clone()));
                    continue;
                }
                layout.fields.retain(|(_, prev)| prev.name != f.name);
                layout.fields.push((c.name.to_string(), f.clone()));
            }
        }
        for c in &lineage {
            for m in &c.methods {
                if m.is_static
                    && let Some((_, property)) = Accessor::parse(&m.algorithm.name)
                {
                    return Err(format!(
                        "Статическое свойство '{property}' не поддерживается"
                    ));
                }
                if m.is_static {
                    if m.is_abstract || m.is_virtual || m.is_override {
                        return Err(format!(
                            "Статический метод '{}' не может быть виртуальным, абстрактным или переопределённым",
                            m.algorithm.name
                        ));
                    }
                    layout.static_methods.push((c.name.to_string(), m.clone()));
                    continue;
                }
                if m.is_final
                    && layout
                        .methods
                        .iter()
                        .any(|(_, d)| d.algorithm.name == m.algorithm.name)
                {
                    return Err(format!(
                        "Метод '{}' помечен 'финал' в классе '{}' и не может быть переопределён в '{name}'",
                        m.algorithm.name, c.name
                    ));
                }
                layout.methods.push((c.name.to_string(), m.clone()));
            }
        }
        layout.extension_start = layout.methods.len();
        for c in &lineage {
            for ext in extensions.iter().filter(|e| e.target == c.name) {
                layout
                    .methods
                    .extend(ext.methods.iter().map(|m| (c.name.to_string(), m.clone())));
            }
        }
        let first_default = layout.methods.len();
        traits.apply(&lineage, &extensions, &mut layout)?;
        if first_default < layout.methods.len() {
            defaults.insert(name, layout.methods[first_default..].to_vec());
        }
        if !class.is_abstract {
            let mut seen = HashSet::new();
            for (_, m) in &layout.methods {
                if seen.insert(&m.algorithm.name) && m.is_abstract {
                    return Err(format!(
                        "Класс '{name}' должен реализовать абстрактный метод '{}'",
                        m.algorithm.name
                    ));
                }
            }
        }
        let mut pending: Vec<_> = lineage.iter().flat_map(|c| c.interfaces.iter()).collect();
        while let Some(interface) = pending.pop() {
            if !layout.interfaces.insert(interface.to_string()) {
                continue;
            }
            let Some(def) = interfaces.get(interface.as_ref()) else {
                continue;
            };
            pending.extend(&def.extends);
            if !class.is_abstract {
                for sig in &def.methods {
                    let method = layout
                        .methods
                        .iter()
                        .find(|(_, m)| m.algorithm.name == sig.name);
                    if !method.is_some_and(|(_, m)| conforms(m, sig)) {
                        return Err(format!(
                            "Класс '{name}' должен реализовать метод '{}' интерфейса '{interface}' с указанной сигнатурой",
                            sig.name
                        ));
                    }
                }
            }
        }
        layout.resolve_properties()?;
        layouts.insert(name.to_owned(), layout);
    }
    // Keep overridden defaults reachable through предок, including when
    // a descendant was declared before its parent.
    for layout in layouts.values_mut() {
        for base in layout.chain.iter().skip(1) {
            if let Some(inherited) = defaults.get(base.as_str()) {
                for (owner, m) in inherited {
                    if !layout
                        .methods
                        .iter()
                        .any(|(o, other)| o == owner && other.algorithm.name == m.algorithm.name)
                    {
                        layout.methods.push((owner.clone(), m.clone()));
                    }
                }
            }
        }
    }
    Ok(layouts)
}
