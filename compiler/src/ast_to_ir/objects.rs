//! KITE 11. Specialize inherited bodies for each concrete receiver.
//! The lexical owner controls visibility and super, while this keeps the
//! concrete type. The receiver is an ordinary copy-in/copy-out parameter.
use super::*;
use shared::oop::Layout;
use shared::types::{ClassKind, Parameter, Visibility};
use std::collections::BTreeMap;

pub(super) const THIS: &str = "@this";
#[derive(Default)]
pub(super) struct Objects {
    pub layouts: BTreeMap<String, Layout>,
    pub slots: HashMap<VarId, String>,
    pub owners: HashMap<String, String>,
    pub owner: Option<String>,
}

fn symbol(class: &str, kind: &str, index: usize) -> String {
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
            let constructors = layout
                .constructors
                .iter()
                .enumerate()
                .map(|(i, (owner, c))| (owner, &c.algorithm, symbol(name, "init", i)));
            for (owner, alg, id) in methods.chain(constructors) {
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

    pub fn check_field(&self, class: &str, field: &str) -> Result<(), String> {
        let (owner, f) = self
            .layouts
            .get(class)
            .and_then(|c| c.fields.iter().find(|(_, f)| f.name.as_ref() == field))
            .ok_or_else(|| format!("Поле '{field}' не найдено в классе '{class}'"))?;
        let caller = self.owner.as_ref();
        match f.visibility {
            Visibility::Private if caller != Some(owner) => {
                Err(format!("Поле '{field}' закрыто (класс '{owner}')"))
            }
            Visibility::Protected
                if !caller.is_some_and(|n| self.layouts[n].chain.contains(owner)) =>
            {
                Err(format!("Поле '{field}' защищено (класс '{owner}')"))
            }
            _ => Ok(()),
        }
    }
}

impl AstToIr {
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
            .position(|(_, c)| c.algorithm.params.len() == args.len());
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
        let receiver = self.alloc_var();
        func.push_to_block(
            block,
            IrInstruction::Load {
                dest: receiver,
                src: object,
            },
        );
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
