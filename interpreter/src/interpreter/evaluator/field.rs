use super::ExprEvaluator;

use shared::types::{Expr, Value};

use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: OOP FIELD ACCESS
    // =============================================================================

    pub(crate) fn eval_field_access(
        object: &Expr,
        field: &str,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        if let Some(class) = Self::class_receiver(object, env) {
            let (key, _) = Self::static_key(class, field, false, env)?;
            return env.get_variable(&key).cloned();
        }
        // A plain field needs only its own value. Getters still run on a
        // snapshot, and nontrivial receivers are evaluated exactly once.
        let borrowed = match object {
            Expr::Variable(name) => Some(env.get_variable(name)?),
            Expr::SelfRef => env.get_this(),
            _ => None,
        };
        if let Some(Value::Object { type_id, fields }) = borrowed
            && let Some(value) = fields.get(field)
        {
            if let Some(class) = Self::find_class_name_by_type_id(type_id, env)
                .or_else(|| Self::find_class_by_fields(fields, env))
            {
                Self::check_field_access(&class, field, false, env)?;
            }
            return Ok(value.clone());
        }
        let obj = Self::evaluate(object, env)?;

        match obj {
            Value::Object {
                type_id,
                mut fields,
            } => {
                let class = Self::find_class_name_by_type_id(&type_id, env)
                    .or_else(|| Self::find_class_by_fields(&fields, env));
                if let Some(value) = fields.remove(field) {
                    if let Some(cn) = class {
                        Self::check_field_access(&cn, field, false, env)?;
                    }
                    return Ok(value);
                }
                let property = class
                    .as_ref()
                    .and_then(|cn| env.resolved.get(cn))
                    .and_then(|r| r.properties.get(field))
                    .ok_or_else(|| {
                        RuntimeError::new(
                            format!("Поле '{field}' не найдено"),
                            RuntimeErrorKind::Other,
                        )
                    })?;
                if property.read.is_none() {
                    return Err(RuntimeError::new(
                        format!("Свойство '{field}' недоступно для чтения"),
                        RuntimeErrorKind::Other,
                    ));
                }
                let ty = property.ty.clone();
                let result = Self::call_on_value(
                    object,
                    Value::Object { type_id, fields },
                    &shared::oop::Accessor::Read.symbol(field),
                    &[],
                    env,
                )?;
                Self::fit_scalar(result, &ty)
            }
            Value::Pair(a, b) => match field {
                "первый" | "first" | "a" => Ok(*a),
                "второй" | "second" | "b" => Ok(*b),
                _ => Err(RuntimeError::new(
                    format!("Неизвестное поле пары: {}", field),
                    RuntimeErrorKind::Other,
                )),
            },
            Value::Triple(a, b, c) => match field {
                "первый" | "first" | "a" => Ok(*a),
                "второй" | "second" | "b" => Ok(*b),
                "третий" | "third" | "c" => Ok(*c),
                _ => Err(RuntimeError::new(
                    format!("Неизвестное поле тройки: {}", field),
                    RuntimeErrorKind::Other,
                )),
            },
            _ => Err(RuntimeError::type_mismatch("объект", "не объект")),
        }
    }

    pub(crate) fn class_receiver<'a>(expr: &'a Expr, env: &Environment) -> Option<&'a str> {
        if let Expr::Variable(name) = expr
            && env.has_class(name)
            && !env.has_variable(name)
        {
            Some(name)
        } else {
            None
        }
    }

    pub(super) fn check_visibility(
        owner: &str,
        member: shared::oop::Member<'_>,
        visibility: shared::types::Visibility,
        env: &Environment,
    ) -> RuntimeResult<()> {
        use shared::types::Visibility;
        let caller = env.current_defining_class();
        let allowed = match visibility {
            Visibility::Public => true,
            Visibility::Private => caller.as_deref() == Some(owner),
            Visibility::Protected => caller.is_some_and(|c| Self::is_subclass_of(&c, owner, env)),
        };
        if allowed {
            Ok(())
        } else {
            Err(RuntimeError::new(
                member.denied(owner, visibility),
                RuntimeErrorKind::Other,
            ))
        }
    }

    pub(crate) fn fit_field(value: Value, f: &shared::types::Field) -> RuntimeResult<Value> {
        Self::fit_scalar(value, &f.type_kind)
    }
    pub(crate) fn fit_scalar(value: Value, ty: &shared::types::TypeKind) -> RuntimeResult<Value> {
        if !ty.is_scalar() || value.type_kind() == *ty {
            return Ok(value);
        }
        if let Value::Number(n) = &value
            && ty.is_numeric()
            && (!ty.is_integer() || value.type_kind().is_integer())
        {
            return n
                .fit_into(ty)
                .map(Value::Number)
                .map_err(super::super::ops::TypeOps::fit_error);
        }
        Err(RuntimeError::type_mismatch(
            &ty.russian_name(),
            &value.type_kind().russian_name(),
        ))
    }

    pub(crate) fn static_key<'a>(
        class: &str,
        field: &str,
        write: bool,
        env: &'a Environment,
    ) -> RuntimeResult<(String, &'a shared::types::Field)> {
        let (owner, f) = Self::check_field_access(class, field, write, env)?;
        if !f.is_static {
            return Err(RuntimeError::new(
                format!("Нет статического поля '{class}.{field}'"),
                RuntimeErrorKind::Other,
            ));
        }
        Ok((format!("@static:{owner}:{field}"), f))
    }

    pub(crate) fn check_field_access<'a>(
        object_class: &str,
        field: &str,
        write: bool,
        env: &'a Environment,
    ) -> RuntimeResult<(String, &'a shared::types::Field)> {
        let mut current = object_class;
        loop {
            let class = env.get_class(current)?;
            if let Some(f) = class.fields.iter().find(|f| f.name.as_ref() == field) {
                Self::check_visibility(
                    current,
                    shared::oop::Member::Field(field),
                    f.visibility,
                    env,
                )?;
                if write && !f.is_mutable {
                    return Err(RuntimeError::new(
                        format!("Нельзя изменить поле-константу '{field}'"),
                        RuntimeErrorKind::Other,
                    ));
                }
                return Ok((current.to_string(), f));
            }
            current = class.parent.as_deref().ok_or_else(|| {
                RuntimeError::new(
                    format!("Поле '{field}' не найдено"),
                    RuntimeErrorKind::Other,
                )
            })?;
        }
    }
}
