//! Object-oriented programming validation and library function calls.

use super::Interpreter;
use super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use shared::types::Value;

impl Interpreter {
    /// Calls a library function.
    pub fn call_library_function(
        &self,
        name: &str,
        args: &[Value],
    ) -> RuntimeResult<Option<Value>> {
        self.libraries
            .read()
            .map_err(|_| {
                RuntimeError::new(
                    "Не удалось получить доступ к библиотекам",
                    RuntimeErrorKind::Other,
                )
            })?
            .call_function(name, args)
    }

    /// Checks if a name is a library function.
    pub fn is_library_function(&self, name: &str) -> bool {
        self.libraries
            .read()
            .map(|m| m.is_library_function(name))
            .unwrap_or(false)
    }
}
