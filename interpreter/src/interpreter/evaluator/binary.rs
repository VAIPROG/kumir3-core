use super::ExprEvaluator;

use shared::types::{Expr, Token, Value};

use super::super::environment::Environment;
use super::super::error::RuntimeResult;
use super::super::ops::TypeOps;

impl ExprEvaluator {
    // =============================================================================
    //         SECTION: BINARY OPERATIONS
    // =============================================================================

    fn operator_value(
        value: Value,
        ty: &shared::types::TypeKind,
        env: &Environment,
    ) -> RuntimeResult<Value> {
        if let shared::types::TypeKind::Object(expected) = ty {
            if let Value::Object { type_id, .. } = &value
                && Self::find_class_name_by_type_id(type_id, env).as_ref() == Some(expected)
            {
                return Ok(value);
            }
            return Err(super::super::error::RuntimeError::type_mismatch(
                expected,
                &value.type_kind().russian_name(),
            ));
        }
        Self::fit_scalar(value, ty)
    }

    pub(crate) fn eval_binary_op(
        left: &Expr,
        op: &Token,
        right: &Expr,
        env: &mut Environment,
    ) -> RuntimeResult<Value> {
        // Lazy evaluation for logical operations.
        match op {
            Token::And => {
                let left_val = Self::evaluate(left, env)?;
                if !Self::is_truthy(&left_val) {
                    return Ok(Value::Boolean(false));
                }
                let right_val = Self::evaluate(right, env)?;
                return Ok(Value::Boolean(Self::is_truthy(&right_val)));
            }
            Token::Or => {
                let left_val = Self::evaluate(left, env)?;
                if Self::is_truthy(&left_val) {
                    return Ok(Value::Boolean(true));
                }
                let right_val = Self::evaluate(right, env)?;
                return Ok(Value::Boolean(Self::is_truthy(&right_val)));
            }
            _ => {}
        }

        // Evaluate both operands.
        let left_val = Self::evaluate(left, env)?;
        let right_val = Self::evaluate(right, env)?;

        if let Value::Object { type_id, .. } = &left_val
            && let Some(class) = Self::find_class_name_by_type_id(type_id, env)
            && let Some(members) = env.resolved.get(&class)
            && let Some(overload) = shared::oop::Operator::lookup(&members.operators, op)
        {
            let right_val = Self::operator_value(right_val, &overload.input, env)?;
            // An operator receives a temporary, never a writable variable.
            let result = Self::call_on_value(
                &Expr::Literal(Value::Null),
                left_val,
                overload.method,
                &[Expr::Literal(right_val)],
                env,
            )?;
            let result = Self::operator_value(result, &overload.output, env)?;
            return if overload.comparison() {
                TypeOps::binary(op, result, Value::Number(shared::types::Number::I64(0)))
            } else {
                Ok(result)
            };
        }
        TypeOps::binary(op, left_val, right_val)
    }
}
