//! KITE 11. Specialize inherited bodies for each concrete receiver.
//! The lexical owner controls visibility and super, while this keeps the
//! concrete type. The receiver is an ordinary copy-in/copy-out parameter.
use super::*;
use shared::oop::{Layout, Member};
use shared::types::{ClassKind, Parameter, Visibility};
use std::collections::BTreeMap;

pub(super) const THIS: &str = "@this";
#[derive(Default)]
pub(super) struct Objects {
    pub layouts: BTreeMap<String, Layout>,
    pub slots: HashMap<VarId, String>,
    pub owners: HashMap<String, String>,
    pub owner: Option<String>,
    pub parent_calls: HashMap<String, (String, Vec<Expr>)>,
}

pub(crate) fn class_symbol(name: &str) -> String {
    if name.contains('<') || name.starts_with("generic_") {
        format!(
            "generic_{}",
            name.as_bytes().iter().fold(String::new(), |mut s, b| {
                use std::fmt::Write;
                write!(s, "{b:02x}").unwrap();
                s
            })
        )
    } else {
        name.to_owned()
    }
}

pub(super) fn static_name(owner: &str, kind: &str, name: &str) -> String {
    let owner = class_symbol(owner);
    let prefix = if kind == "field" { "@" } else { "" };
    format!("{prefix}__kite11_{}_{owner}_{kind}_{name}", owner.len())
}

fn symbol(class: &str, kind: &str, index: usize) -> String {
    let class = class_symbol(class);
    format!("__kite11_{}_{class}_{kind}_{index}", class.len())
}

impl Objects {
    pub fn prepare(
        &mut self,
        program: &Program,
        module: &mut IrModule,
    ) -> Result<Vec<Algorithm>, String> {
        self.layouts = shared::oop::resolve(program)?;
        self.owners.clear();
        self.parent_calls.clear();
        let mut algorithms = vec![];
        for (index, (name, layout)) in self.layouts.iter().enumerate() {
            module.structs.insert(
                format!("object:{name}"),
                layout
                    .fields
                    .iter()
                    .map(|(_, f)| Ok((f.name.to_string(), scalar_type(&f.type_kind)?)))
                    .collect::<Result<_, String>>()?,
            );
            module
                .dispatch
                .ancestors
                .insert(name.clone(), layout.chain.clone());
            for (owner, m) in &layout.static_methods {
                if owner != name {
                    continue;
                }
                let mut alg = m.algorithm.clone();
                let id = static_name(owner, "static", &alg.name);
                self.owners.insert(id.clone(), owner.clone());
                alg.name = id.into();
                algorithms.push(alg);
            }
            if layout.abstract_class {
                continue;
            }
            for (owner, f) in &layout.fields {
                if f.visibility != Visibility::Public {
                    module.dispatch.restricted.insert(
                        (format!("object:{name}"), f.name.to_string()),
                        (owner.clone(), f.visibility),
                    );
                }
            }
            for (field, property) in &layout.properties {
                if let Some(i) = property.read {
                    let (owner, m) = &layout.methods[i];
                    let key = (format!("object:{name}"), field.clone());
                    if m.visibility != Visibility::Public {
                        module
                            .dispatch
                            .restricted
                            .insert(key.clone(), (owner.clone(), m.visibility));
                    }
                    module
                        .dispatch
                        .getters
                        .insert(key, symbol(name, "method", i));
                }
            }
            let type_id = 1024 + index;
            module.dispatch.classes.insert(name.clone(), type_id);
            for base in layout.chain.iter().chain(&layout.interfaces) {
                module
                    .dispatch
                    .subtypes
                    .entry(base.clone())
                    .or_default()
                    .push(type_id);
            }
            let mut seen = HashSet::new();
            for (i, (_, m)) in layout.methods.iter().enumerate() {
                if !m.is_abstract && seen.insert(&m.algorithm.name) {
                    if m.visibility != Visibility::Public {
                        module
                            .dispatch
                            .method_visibility
                            .insert(symbol(name, "method", i), m.visibility);
                    }
                    module
                        .dispatch
                        .methods
                        .entry(m.algorithm.name.to_string())
                        .or_default()
                        .push((type_id, symbol(name, "method", i)));
                }
            }
            let methods = layout
                .methods
                .iter()
                .enumerate()
                .filter(|(_, (_, m))| !m.is_abstract)
                .map(|(i, (owner, m))| (owner, &m.algorithm, symbol(name, "method", i)));
            let mut constructors = vec![];
            for (i, chain) in layout.constructors.iter().enumerate() {
                let mut id = symbol(name, "init", i);
                for (depth, (owner, ctor)) in chain.iter().enumerate() {
                    let next = symbol(name, &format!("init_{i}_parent"), depth);
                    if depth + 1 < chain.len()
                        && let Some(args) = &ctor.super_call
                    {
                        self.parent_calls
                            .insert(id.clone(), (next.clone(), args.clone()));
                    }
                    constructors.push((owner, &ctor.algorithm, id));
                    id = next;
                }
            }
            for (owner, alg, id) in methods.chain(constructors) {
                module.dispatch.receivers.insert(id.clone());
                let mut alg = alg.clone();
                self.owners.insert(id.clone(), owner.clone());
                alg.name = id.into();
                alg.params.insert(
                    0,
                    Parameter {
                        id: Default::default(),
                        name: THIS.into(),
                        type_kind: Some(TypeKind::Object(name.clone())),
                        mode: ParamMode::InOut,
                        default: None,
                        attributes: vec![],
                        span: None,
                    },
                );
                algorithms.push(alg);
            }
        }
        module.dispatch.owners.clone_from(&self.owners);
        Ok(algorithms)
    }

    pub fn receiver(&self, vars: &HashMap<String, VarId>, expr: &Expr) -> Option<(VarId, String)> {
        let name = match expr {
            Expr::SelfRef | Expr::SuperRef => THIS,
            Expr::Variable(n) => n,
            _ => return None,
        };
        let slot = *vars.get(name)?;
        Some((slot, self.slots.get(&slot)?.clone()))
    }

    pub fn class_receiver<'a>(
        &self,
        vars: &HashMap<String, VarId>,
        expr: &'a Expr,
    ) -> Option<&'a str> {
        if let Expr::Variable(name) = expr
            && !vars.contains_key(name)
            && self.layouts.contains_key(name)
        {
            Some(name)
        } else {
            None
        }
    }

    pub fn static_member(
        &self,
        class: &str,
        name: &str,
        method: bool,
        write: bool,
    ) -> Result<String, String> {
        let layout = &self.layouts[class];
        let (owner, visibility, kind) = if method {
            let (owner, m) = layout
                .static_methods
                .iter()
                .find(|(_, m)| m.algorithm.name.as_ref() == name)
                .ok_or_else(|| format!("Нет статического метода '{class}.{name}'"))?;
            (owner, m.visibility, "static")
        } else {
            let (owner, f) = layout
                .static_fields
                .iter()
                .find(|(_, f)| f.name.as_ref() == name)
                .ok_or_else(|| format!("Нет статического поля '{class}.{name}'"))?;
            if write && !f.is_mutable {
                return Err(format!("Нельзя изменить поле-константу '{name}'"));
            }
            (owner, f.visibility, "field")
        };
        self.check_visibility(
            owner,
            if method {
                Member::Method(name)
            } else {
                Member::Field(name)
            },
            visibility,
        )?;
        Ok(static_name(owner, kind, name))
    }

    pub fn check_field(&self, class: &str, field: &str) -> Result<(), String> {
        if let Some(layout) = self.layouts.get(class)
            && let Some(p) = layout.properties.get(field)
        {
            let i = p
                .read
                .ok_or_else(|| format!("Свойство '{field}' недоступно для чтения"))?;
            let (owner, m) = &layout.methods[i];
            return self.check_visibility(owner, Member::Method(&m.algorithm.name), m.visibility);
        }
        let (owner, f) = self
            .layouts
            .get(class)
            .and_then(|c| c.fields.iter().find(|(_, f)| f.name.as_ref() == field))
            .ok_or_else(|| format!("Поле '{field}' не найдено в классе '{class}'"))?;
        self.check_visibility(owner, Member::Field(field), f.visibility)
    }
    fn check_visibility(
        &self,
        owner: &String,
        member: Member<'_>,
        visibility: Visibility,
    ) -> Result<(), String> {
        let caller = self.owner.as_ref();
        match visibility {
            Visibility::Private if caller != Some(owner) => Err(member.denied(owner, visibility)),
            Visibility::Protected
                if !caller.is_some_and(|n| self.layouts[n].chain.contains(owner)) =>
            {
                Err(member.denied(owner, visibility))
            }
            _ => Ok(()),
        }
    }
}

impl AstToIr {
    pub(super) fn track_object_result(&mut self, target: &str, dest: VarId) {
        if let Some((_, IrType::Struct(t))) = self.signatures.get(target)
            && let Some(class) = t.strip_prefix("object:")
        {
            self.objects.slots.insert(dest, class.to_string());
        }
    }

    pub(super) fn new_object(
        &mut self,
        name: &str,
        args: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        let layout = self
            .objects
            .layouts
            .get(name)
            .ok_or_else(|| format!("Неизвестный класс '{name}'"))?;
        if layout.abstract_class {
            return Err(format!(
                "Нельзя создать экземпляр абстрактного класса '{name}'"
            ));
        }
        let constructor = layout
            .constructors
            .iter()
            .position(|chain| chain[0].1.algorithm.params.len() == args.len());
        let positional = layout.constructors.is_empty()
            && layout.kind == ClassKind::Struct
            && !args.is_empty()
            && args.len() == layout.fields.len();
        if constructor.is_none()
            && (!layout.constructors.is_empty() || !args.is_empty() && !positional)
        {
            return Err(format!(
                "Нет конструктора '{name}' для {} аргументов",
                args.len()
            ));
        }
        if let Some(index) = constructor {
            let (owner, ctor) = &layout.constructors[index][0];
            self.objects
                .check_visibility(owner, Member::Constructor, ctor.visibility)?;
        }
        let fields = layout.fields.clone();
        let object = self.alloc_var();
        self.objects.slots.insert(object, name.to_owned());
        func.push_to_block(
            block,
            IrInstruction::Alloc {
                dest: object,
                typ: IrType::Struct(format!("object:{name}")),
            },
        );
        for (_, field) in &fields {
            let value = self.alloc_var();
            func.push_to_block(
                block,
                IrInstruction::Alloc {
                    dest: value,
                    typ: scalar_type(&field.type_kind)?,
                },
            );
            if let Some(init) = &field.default {
                let src = self.convert_expr(init, func, block)?;
                func.push_to_block(block, IrInstruction::Store { dest: value, src });
            }
            func.push_to_block(
                block,
                IrInstruction::FieldSet {
                    object,
                    field: field.name.to_string(),
                    value,
                },
            );
        }
        if positional {
            for ((_, field), expr) in fields.iter().zip(args) {
                let value = self.convert_expr(expr, func, block)?;
                func.push_to_block(
                    block,
                    IrInstruction::FieldSet {
                        object,
                        field: field.name.to_string(),
                        value,
                    },
                );
            }
        } else if let Some(index) = constructor {
            self.call_member(object, symbol(name, "init", index), args, func, block)?;
        }
        Ok(object)
    }

    pub(super) fn method_target(
        &self,
        class: &str,
        method: &str,
        parent: bool,
    ) -> Result<String, String> {
        let layout = self
            .objects
            .layouts
            .get(class)
            .ok_or_else(|| format!("Неизвестный класс '{class}'"))?;
        let start = if parent {
            layout
                .chain
                .iter()
                .position(|n| Some(n) == self.objects.owner.as_ref())
                .ok_or("предок вне метода")?
                + 1
        } else {
            0
        };
        let index = layout
            .methods
            .iter()
            .position(|(owner, m)| {
                layout.chain[start..].contains(owner)
                    && m.algorithm.name.as_ref() == method
                    && !m.is_abstract
            })
            .ok_or_else(|| format!("Метод '{method}' не найден в классе '{class}'"))?;
        let (owner, m) = &layout.methods[index];
        self.objects
            .check_visibility(owner, Member::Method(method), m.visibility)?;
        Ok(symbol(class, "method", index))
    }

    pub(super) fn call_member(
        &mut self,
        object: VarId,
        target: String,
        args: &[Expr],
        func: &mut IrFunction,
        block: BlockId,
    ) -> Result<VarId, String> {
        // Without argument evaluation a local receiver is already the
        // snapshot used for writeback. Globals can change inside the callee.
        let direct = args.is_empty() && !func.global_slots.contains_key(&object);
        let receiver = if direct { object } else { self.alloc_var() };
        let parent_call = self
            .objects
            .parent_calls
            .get(&func.name)
            .is_some_and(|(callee, _)| callee == &target);
        let load = IrInstruction::Load {
            dest: receiver,
            src: object,
        };
        if !direct && !parent_call {
            func.push_to_block(block, load.clone());
        }
        let mut inputs = vec![receiver];
        for (i, arg) in args.iter().enumerate() {
            let src = self.convert_expr(arg, func, block)?;
            if self.signatures[&target].0.get(i + 1) == Some(&IrType::Float) {
                let dest = self.alloc_var();
                func.push_to_block(
                    block,
                    IrInstruction::Alloc {
                        dest,
                        typ: IrType::Float,
                    },
                );
                func.push_to_block(block, IrInstruction::Store { dest, src });
                inputs.push(dest);
            } else {
                inputs.push(src);
            }
        }
        // A parent constructor receives this after argument side effects.
        if !direct && parent_call {
            func.push_to_block(block, load);
        }
        let mut write_back = vec![object];
        for &index in self.outputs[&target].iter().skip(1) {
            let Some(Expr::Variable(name)) = args.get(index - 1) else {
                return Err("Выходной аргумент должен быть переменной".into());
            };
            write_back.push(
                self.writable(name)?
                    .ok_or_else(|| format!("Неизвестное имя '{name}'"))?,
            );
        }
        let dest = self.alloc_var();
        self.track_object_result(&target, dest);
        func.push_to_block(
            block,
            IrInstruction::Call {
                dest: Some(dest),
                func: FuncId(target),
                args: inputs,
                write_back,
            },
        );
        Ok(dest)
    }
}
