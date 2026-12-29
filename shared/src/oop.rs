//! KITE 11. Resolve declarations before executing or lowering a program.
mod traits;
use crate::types::{
    ClassDef, ClassKind, Constructor, Field, Method, MethodSignature, Program, Stmt,
};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone)]
pub struct Layout {
    pub kind: ClassKind,
    pub abstract_class: bool,
    /// Actual type first, then each ancestor.
    pub chain: Vec<String>,
    pub interfaces: HashSet<String>,
    pub fields: Vec<(String, Field)>,
    pub constructors: Vec<(String, Constructor)>,
    /// Class methods precede extensions, most derived first in each group.
    pub extension_start: usize,
    pub methods: Vec<(String, Method)>,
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
            kind: class.kind,
            abstract_class: class.is_abstract,
            chain: lineage.iter().map(|c| c.name.to_string()).collect(),
            interfaces: HashSet::new(),
            fields: vec![],
            constructors: vec![],
            extension_start: 0,
            methods: vec![],
        };
        for c in lineage.iter().rev() {
            for f in &c.fields {
                layout.fields.retain(|(_, prev)| prev.name != f.name);
                layout.fields.push((c.name.to_string(), f.clone()));
            }
        }
        for c in &lineage {
            if layout.constructors.is_empty() {
                layout.constructors.extend(
                    c.constructors
                        .iter()
                        .map(|ctor| (c.name.to_string(), ctor.clone())),
                );
            }
            for m in &c.methods {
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
