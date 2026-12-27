//! Resolve the name and validate arity before evaluating any argument.
use super::super::environment::Environment;
use super::super::error::{RuntimeError, RuntimeResult};
use super::Builtins;
use shared::{
    math::builtins,
    types::{Expr, Value},
};
impl Builtins {
    pub(crate) fn try_call_math(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        let Some(op) = builtins::resolve(name) else {
            return Ok(None);
        };
        let arity = builtins::arity(op);
        if !arity.contains(&args.len()) {
            return Err(RuntimeError::argument_count(
                name,
                args.len().clamp(*arity.start(), *arity.end()),
                args.len(),
            ));
        }
        let values = Self::eval_args(args, env)?;
        builtins::call(op, &values)
            .map(Some)
            .map_err(RuntimeError::from)
    }
}
