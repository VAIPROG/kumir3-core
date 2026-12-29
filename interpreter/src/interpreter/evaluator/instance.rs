use std::collections::BTreeMap;

use super::ExprEvaluator;

use shared::types::{Expr, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: OOP OBJECT INSTANTIATION
    // =============================================================================

    pub(crate) fn eval_new_instance(
        class_name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // Get class definition.
        let class = env.get_class(class_name)?;
        let kind = class.kind;

        // [KITE 11] Cannot instantiate abstract class.
        if class.is_abstract {
            return Err(RuntimeError::new(
                format!(
                    "Нельзя создать экземпляр абстрактного класса '{}'",
                    class_name
                ),
                RuntimeErrorKind::Other,
            ));
        }

        // Share declarations, never field values. Each instance evaluates its
        // initializers exactly once, before any constructor frame is entered.
        let (fields_in_order, constructors) = if let Some(members) = env.resolved.get(class_name) {
            (members.fields.clone(), members.constructors.clone())
        } else {
            // A class loaded separately may have no program layout.
            let mut lineage = vec![class];
            while let Some(parent) = lineage.last().unwrap().parent.as_deref() {
                if lineage.iter().any(|c| c.name.as_ref() == parent) {
                    return Err(RuntimeError::user_exception("Цикл наследования"));
                }
                lineage.push(env.get_class(parent)?);
            }
            let fields = lineage
                .iter()
                .rev()
                .flat_map(|c| c.fields.iter().filter(|f| !f.is_static).cloned())
                .collect();
            let ctors = shared::oop::constructor_chains(&lineage)
                .map_err(|e| RuntimeError::new(e, RuntimeErrorKind::Other))?;
            (fields, ctors.into())
        };
        let mut fields = BTreeMap::new();
        for field in fields_in_order.iter() {
            let value = if let Some(default) = &field.default {
                Self::evaluate(default, env)?
            } else {
                Self::default_value_for_type(&field.type_kind)
            };
            fields.insert(field.name.to_string(), Self::fit_field(value, field)?);
        }
        if let Some(first) = constructors.first() {
            let chain = constructors
                .iter()
                .find(|c| c[0].1.algorithm.params.len() == args.len())
                .ok_or_else(|| {
                    RuntimeError::argument_count(
                        &format!("{class_name}::конструктор"),
                        first[0].1.algorithm.params.len(),
                        args.len(),
                    )
                })?;
            let obj = Value::Object {
                type_id: env.class_type_id(class_name),
                fields,
            };
            return Self::construct(chain, args, obj, env);
        }

        if !args.is_empty() {
            let count = if kind == shared::types::ClassKind::Struct {
                fields_in_order.len()
            } else {
                0
            };
            if args.len() != count {
                return Err(RuntimeError::argument_count(class_name, count, args.len()));
            }
            for (field, arg) in fields_in_order.iter().zip(args) {
                fields.insert(
                    field.name.to_string(),
                    Self::fit_field(Self::evaluate(arg, env)?, field)?,
                );
            }
        }
        // Return object without constructor [KITE 11: stable type_id].
        Ok(Value::Object {
            type_id: env.class_type_id(class_name),
            fields,
        })
    }

    fn construct(
        chain: &[(String, shared::types::Constructor)],
        args: &[Expr],
        object: Value,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        let depth = env.call_depth();
        let result = (|| {
            let mut receiver = Some(object);
            let mut inputs = args;
            // Evaluate arguments in the caller before transferring its receiver.
            for (owner, ctor) in chain {
                Self::check_visibility(
                    owner,
                    shared::oop::Member::Constructor,
                    ctor.visibility,
                    env,
                )?;
                let values = inputs
                    .iter()
                    .map(|e| Self::evaluate(e, env))
                    .collect::<RuntimeResult<Vec<_>>>()?;
                let this = receiver
                    .take()
                    .or_else(|| env.current_frame_mut()?.this.take())
                    .ok_or_else(|| RuntimeError::user_exception("Нет объекта конструктора"))?;
                env.push_method_frame(format!("{owner}::конструктор"), this)?;
                env.set_current_defining_class(owner);
                for (param, value) in ctor.algorithm.params.iter().zip(values) {
                    let value = if let Some(ty) = &param.type_kind {
                        Self::fit_scalar(value, ty)?
                    } else {
                        value
                    };
                    env.define_local(param.name.to_string(), value);
                }
                inputs = ctor.super_call.as_deref().unwrap_or_default();
            }
            // Run bodies from the oldest ancestor back down to the entry.
            for (_, ctor) in chain.iter().rev() {
                if let Some(updated) = receiver.take() {
                    env.current_frame_mut().expect("constructor frame").this = Some(updated);
                }
                let body = ctor.algorithm.body.as_deref().unwrap_or_default();
                if let Err(e) = super::super::executor::Executor::execute_stmts(body, env)
                    && !e.is_propagation()
                {
                    return Err(e);
                }
                receiver = env.pop_frame().and_then(|frame| frame.this);
            }
            receiver.ok_or_else(|| RuntimeError::user_exception("Нет объекта конструктора"))
        })();
        // A failing argument or body must not leave a partially built object.
        while env.call_depth() > depth {
            env.pop_frame();
        }
        result
    }

    // =============================================================================
    //         SECTION: ENUMERATIONS
    // =============================================================================

    pub(crate) fn eval_enum_construct(
        enum_name: &str,
        variant: &str,
        data: Option<&Expr>,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // Проверяем, что вариант существует
        if !env.is_valid_enum_variant(enum_name, variant) {
            return Err(RuntimeError::new(
                format!(
                    "Вариант '{}' не найден в перечислении '{}'",
                    variant, enum_name
                ),
                RuntimeErrorKind::Other,
            ));
        }

        let data_value = if let Some(expr) = data {
            Some(Box::new(Self::evaluate(expr, env)?))
        } else {
            None
        };

        Ok(Value::Enum {
            name: enum_name.to_string(),
            variant: variant.to_string(),
            data: data_value,
        })
    }
}
