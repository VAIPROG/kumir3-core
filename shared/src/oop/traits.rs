//! Resolve trait requirements and defaults only after class and extension lookup.
use super::{Layout, conforms};
use crate::types::{
    Algorithm, AlgorithmKind, CallConvention, ClassDef, ImplDef, Method, TraitDef, TraitMethod,
    Visibility,
};
use std::collections::{BTreeMap, HashSet};

type Definitions<'a> = BTreeMap<&'a str, &'a TraitDef>;

fn method(item: &TraitMethod) -> Method {
    let sig = &item.signature;
    Method {
        algorithm: Algorithm {
            id: Default::default(),
            name: sig.name.clone(),
            kind: AlgorithmKind::Method,
            type_params: sig.type_params.clone(),
            return_type: sig.return_type.clone(),
            params: sig.params.clone(),
            precondition: None,
            postcondition: None,
            body: item.default_impl.clone(),
            effects: Default::default(),
            attributes: sig.attributes.clone(),
            call_conv: CallConvention::Kumir,
            span: item.span.clone(),
            doc: None,
        },
        visibility: Visibility::Public,
        is_static: false,
        is_virtual: true,
        is_override: false,
        is_final: false,
        is_abstract: false,
        attributes: item.attributes.clone(),
        span: item.span.clone(),
    }
}

// Postorder gives each trait the transitive set of its ancestors. A diamond
// contributes a single implementation, even when reached along both edges.
#[derive(Default)]
pub(super) struct Traits<'a> {
    pub defs: Definitions<'a>,
    parents: BTreeMap<&'a str, HashSet<&'a str>>,
}

impl<'a> Traits<'a> {
    pub fn validate(&mut self) -> Result<(), String> {
        for name in self.defs.keys().copied().collect::<Vec<_>>() {
            self.visit(name, &mut HashSet::new())?;
        }
        Ok(())
    }

    fn visit(&mut self, name: &'a str, path: &mut HashSet<&'a str>) -> Result<(), String> {
        if self.parents.contains_key(name) {
            return Ok(());
        }
        if !path.insert(name) {
            return Err(format!("Цикл наследования типажа '{name}'"));
        }
        let def = *self
            .defs
            .get(name)
            .ok_or_else(|| format!("Неизвестный типаж '{name}'"))?;
        let mut parents = HashSet::new();
        for parent in &def.supertraits {
            self.visit(parent, path)?;
            parents.insert(parent.as_ref());
            parents.extend(&self.parents[parent.as_ref()]);
        }
        path.remove(name);
        self.parents.insert(name, parents);
        Ok(())
    }

    pub fn apply(
        &self,
        lineage: &[&ClassDef],
        extensions: &[&ImplDef],
        layout: &mut Layout,
    ) -> Result<(), String> {
        let mut bound = BTreeMap::new();
        for class in lineage {
            let declared = class
                .interfaces
                .iter()
                .filter(|n| self.defs.contains_key(n.as_ref()));
            let explicit = extensions
                .iter()
                .filter(|e| e.target == class.name)
                .filter_map(|e| e.trait_name.as_ref());
            for name in declared.chain(explicit) {
                let parents = self
                    .parents
                    .get(name.as_ref())
                    .ok_or_else(|| format!("Неизвестный типаж '{name}'"))?;
                for t in std::iter::once(name.as_ref()).chain(parents.iter().copied()) {
                    bound.entry(t).or_insert(class.name.as_ref());
                    layout.interfaces.insert(t.to_owned());
                }
            }
        }
        let mut requirements = BTreeMap::<_, Vec<_>>::new();
        for (name, owner) in bound {
            for item in &self.defs[name].methods {
                requirements
                    .entry(item.signature.name.as_ref())
                    .or_default()
                    .push((name, owner, item));
            }
        }
        let class = &lineage[0].name;
        for (name, items) in requirements {
            let existing = layout
                .methods
                .iter()
                .find(|(_, m)| m.algorithm.name.as_ref() == name);
            let mut selected = existing.map(|(_, m)| m);
            if selected.is_none() {
                let mut candidates = items.iter().filter(|(t, _, item)| {
                    item.default_impl.is_some()
                        && !items
                            .iter()
                            .any(|(other, _, _)| self.parents[other].contains(t))
                });
                if let Some((_, owner, item)) = candidates.next() {
                    if candidates.next().is_some() {
                        return Err(format!(
                            "Неоднозначный метод '{name}' типажей класса '{class}'. Укажите явную реализацию"
                        ));
                    }
                    layout.methods.push((owner.to_string(), method(item)));
                    selected = layout.methods.last().map(|(_, m)| m);
                }
            }
            if !layout.abstract_class {
                for (t, _, item) in items {
                    if let Some(m) = selected.filter(|m| conforms(m, &item.signature)) {
                        if let Some(op) = super::Operator::resolve(t, m)? {
                            layout.operators.push(op);
                        }
                    } else {
                        return Err(format!(
                            "Класс '{class}' должен реализовать метод '{name}' типажа '{t}' с указанной сигнатурой"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}
