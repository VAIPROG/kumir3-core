//! Conditionals, error handling, and field assignment.

use super::super::environment::Environment;
use super::super::error::{ControlFlow, RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::evaluator::ExprEvaluator;
use super::Executor;
use shared::types::{Expr, Stmt, Value};

impl Executor {
    // =============================================================================
    //                         IF STATEMENT
    // =============================================================================

    pub(crate) fn execute_if(
        condition: &Expr,
        then_branch: &[Stmt],
        else_branch: Option<&[Stmt]>,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let cond_value = ExprEvaluator::evaluate(condition, env)?;

        if ExprEvaluator::is_truthy(&cond_value) {
            Self::execute_stmts(then_branch, env)
        } else if let Some(else_stmts) = else_branch {
            Self::execute_stmts(else_stmts, env)
        } else {
            Ok(ControlFlow::None)
        }
    }

    // =============================================================================
    //                           ASSERTIONS
    // =============================================================================

    pub(crate) fn execute_assert(expr: &Expr, env: &mut Environment) -> RuntimeResult<ControlFlow> {
        let value = ExprEvaluator::evaluate(expr, env)?;

        if !ExprEvaluator::is_truthy(&value) {
            return Err(RuntimeError::assertion_failed(&format!("{:?}", expr)));
        }

        Ok(ControlFlow::None)
    }

    // =============================================================================
    //                       ERROR HANDLING
    // =============================================================================

    pub(crate) fn execute_try_catch(
        try_block: &[Stmt],
        catch_var: Option<&str>,
        catch_block: &[Stmt],
        finally_block: Option<&[Stmt]>,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let result = Self::execute_stmts(try_block, env);

        let control_flow = match result {
            Ok(flow) => flow,
            Err(error) => {
                // [KITE 4] Block scope: catch sees algorithm locals + error variable.
                env.push_scope();

                if let Some(var) = catch_var {
                    env.define_local(var.to_string(), Value::String(error.message));
                }

                let catch_result = Self::execute_stmts(catch_block, env);
                env.pop_scope();

                catch_result?
            }
        };

        // Execute finally if present.
        if let Some(finally_stmts) = finally_block {
            Self::execute_stmts(finally_stmts, env)?;
        }

        Ok(control_flow)
    }

    // =============================================================================
    //                     OOP: FIELD ASSIGNMENT
    // =============================================================================

    pub(crate) fn execute_field_assignment(
        object: &Expr,
        field: &str,
        value_expr: &Expr,
        env: &mut Environment,
    ) -> RuntimeResult<ControlFlow> {
        let value = ExprEvaluator::evaluate(value_expr, env)?;

        if let Some(class) = ExprEvaluator::class_receiver(object, env) {
            let (key, f) = ExprEvaluator::static_key(class, field, true, env)?;
            env.set_variable(&key, ExprEvaluator::fit_field(value, f)?)?;
            return Ok(ControlFlow::None);
        }
        let object_value = match object {
            Expr::Variable(name) => env.get_variable(name)?,
            Expr::SelfRef => env
                .get_this()
                .ok_or_else(|| RuntimeError::user_exception("это вне метода"))?,
            _ => {
                return Err(RuntimeError::user_exception(
                    "Ожидалась переменная для присваивания полю",
                ));
            }
        };
        let Value::Object { type_id, fields } = object_value else {
            return Err(RuntimeError::type_mismatch("объект", "не объект"));
        };
        let value = if let Some(class) = env.class_name_by_type_id(*type_id) {
            if let Some(property) = env
                .resolved
                .get(&class)
                .and_then(|r| r.properties.get(field))
            {
                if property.write.is_none() {
                    return Err(RuntimeError::new(
                        format!("Свойство '{field}' доступно только для чтения"),
                        RuntimeErrorKind::Other,
                    ));
                }
                let arg = Expr::Literal(ExprEvaluator::fit_scalar(value, &property.ty)?);
                ExprEvaluator::call_on_value(
                    object,
                    object_value.clone(),
                    &shared::oop::Accessor::Write.symbol(field),
                    &[arg],
                    env,
                )?;
                return Ok(ControlFlow::None);
            }
            let (_, f) = ExprEvaluator::check_field_access(&class, field, true, env)?;
            ExprEvaluator::fit_field(value, f)?
        } else {
            value
        };
        if !fields.contains_key(field) {
            return Err(RuntimeError::new(
                format!("Поле '{field}' не найдено"),
                RuntimeErrorKind::Other,
            ));
        }
        let mut updated = object_value.clone();
        if let Value::Object { fields, .. } = &mut updated {
            fields.insert(field.into(), value);
        }
        if let Expr::Variable(name) = object {
            env.set_variable(name, updated)?;
        } else if let Some(frame) = env.current_frame_mut() {
            frame.this = Some(updated);
        }
        Ok(ControlFlow::None)
    }
}
