//! Variable scope (local scope inside a block or frame).

use std::collections::{HashMap, HashSet};

use shared::iostream::scalar::{ScalarReader, scalar_reader};
use shared::types::Value;

// =============================================================================
//                              SCOPE
// =============================================================================

/// A scope (lexical binding region) for variables and constants.
#[derive(Debug, Clone)]
pub struct Scope {
    /// Variables in this scope
    // Input follows the declaration even if a later assignment changes
    // the dynamic value (for example, вещ x := 0 initially stores I64).
    variables: HashMap<String, (Value, Option<ScalarReader>)>,
    /// Constants (immutable)
    constants: HashMap<String, Value>,
    /// [KITE 2 § 3.5] Имена, чьё значение перемещено (`перемещение x`).
    ///
    /// Перемещение — свойство *связывания*, а не значения: само значение уже
    /// уехало новому владельцу, а прежнее имя обязано перестать читаться.
    /// Хранить это в самом `Value` нельзя — значения здесь копируются при
    /// каждом присваивании, и признак разъехался бы по копиям.
    moved: HashSet<String>,
}

impl Scope {
    /// Creates a new, empty scope.
    pub fn new() -> Self {
        Self {
            variables: HashMap::new(),
            constants: HashMap::new(),
            moved: HashSet::new(),
        }
    }

    /// Defines a variable in this scope.
    pub fn define(&mut self, name: String, value: Value) {
        self.moved.remove(&name);
        self.variables.insert(name, (value, None));
    }

    pub(super) fn define_scalar(&mut self, name: String, value: Value, read: ScalarReader) {
        self.moved.remove(&name);
        self.variables.insert(name, (value, Some(read)));
    }

    pub(super) fn input_reader(&self, name: &str) -> Option<ScalarReader> {
        let (value, declared) = self.variables.get(name)?;
        declared.or_else(|| scalar_reader(&value.type_kind()))
    }

    /// Defines a constant in this scope.
    pub fn define_const(&mut self, name: String, value: Value) {
        self.moved.remove(&name);
        self.constants.insert(name, value);
    }

    /// Looks up a variable or constant by name.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.variables
            .get(name)
            .map(|(value, _)| value)
            .or_else(|| self.constants.get(name))
    }

    /// Looks up a mutable reference to a variable.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.variables.get_mut(name).map(|(value, _)| value)
    }

    /// Присваивает значение существующей переменной этой области.
    ///
    /// Возвращает `false`, если имени в области нет (или оно — константа).
    /// Присваивание снимает признак «перемещено»: имя снова получило значение,
    /// и читать его законно.
    pub fn assign(&mut self, name: &str, value: Value) -> bool {
        if let Some(var) = self.get_mut(name) {
            *var = value;
            self.moved.remove(name);
            return true;
        }
        false
    }

    /// [KITE 2 § 3.5] Помечает имя как перемещённое.
    pub fn mark_moved(&mut self, name: &str) {
        if self.contains(name) {
            self.moved.insert(name.to_string());
        }
    }

    /// [KITE 2 § 3.5] Перемещено ли значение этого имени.
    pub fn is_moved(&self, name: &str) -> bool {
        self.moved.contains(name)
    }

    /// Checks if a name is defined (variable or constant).
    pub fn contains(&self, name: &str) -> bool {
        self.variables.contains_key(name) || self.constants.contains_key(name)
    }

    /// Есть ли имя среди *изменяемых* переменных этой области (не константа).
    pub fn has_variable(&self, name: &str) -> bool {
        self.variables.contains_key(name)
    }

    /// Iterates over all bindings: (name, value, is_const).
    ///
    /// Needed for interactive mode to display program state without guessing variable names.
    pub fn entries(&self) -> impl Iterator<Item = (&String, &Value, bool)> {
        self.constants
            .iter()
            .map(|(n, v)| (n, v, true))
            .chain(self.variables.iter().map(|(n, (v, _))| (n, v, false)))
    }

    /// Checks if a name is a constant.
    pub fn is_const(&self, name: &str) -> bool {
        self.constants.contains_key(name)
    }
}

impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}
