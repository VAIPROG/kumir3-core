use super::ExprEvaluator;

use shared::types::{Expr, TypeKind, Value};

use super::super::environment::Environment;
use super::super::error::RuntimeResult;
use super::super::ops::TypeOps;

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: TYPE CASTING AND CHECKING
    // =============================================================================

    pub(crate) fn eval_cast(
        expr: &Expr,
        target_type: &TypeKind,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        let value = Self::evaluate(expr, env)?;
        TypeOps::cast(value, target_type)
    }

    pub(crate) fn eval_type_check(
        expr: &Expr,
        check_type: &TypeKind,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        let value = Self::evaluate(expr, env)?;
        if let (Value::Object { type_id, .. }, TypeKind::Object(target)) = (&value, check_type)
            && let Some(actual) = env.class_name_by_type_id(*type_id)
        {
            if Self::is_subclass_of(&actual, target, env)
                || env
                    .resolved
                    .get(actual.as_str())
                    .is_some_and(|r| r.types.contains(target))
            {
                return Ok(Value::Boolean(true));
            }
            let mut pending = vec![actual.to_string()];
            let mut seen = std::collections::HashSet::new();
            while let Some(name) = pending.pop() {
                if name == *target {
                    return Ok(Value::Boolean(true));
                }
                if !seen.insert(name.clone()) {
                    continue;
                }
                if let Ok(c) = env.get_class(&name) {
                    pending.extend(
                        c.interfaces
                            .iter()
                            .chain(c.parent.iter())
                            .map(ToString::to_string),
                    );
                } else if let Ok(i) = env.get_interface(&name) {
                    pending.extend(i.extends.iter().map(ToString::to_string));
                }
            }
            return Ok(Value::Boolean(false));
        }
        Ok(Value::Boolean(TypeOps::type_check(&value, check_type)))
    }
}
