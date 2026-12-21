//! [KITE 2 § 3.5] Владение: перемещение и заимствование.
//!
//! ## Что здесь нормируется
//!
//! Раздел 3.5 стандарта описывает четыре понятия. Наблюдаемое поведение из них
//! имеют ровно два, и оба реализованы здесь:
//!
//! * **перемещение** — признак «значение уехало» на *связывании* (см.
//!   [`super::scope::Scope::mark_moved`]); чтение перемещённого имени отказывает;
//! * **заимствование** — второе имя для той же переменной; чтение через ссылку
//!   даёт текущее значение источника, запись через `измен`-ссылку меняет источник.
//!
//! ## Как устроена ссылка
//!
//! КуМир — язык со семантикой значений: `Value` — это дерево данных, которое
//! копируется при каждом присваивании и при каждой передаче в алгоритм.
//! «Места», на которое можно было бы указать, в `Value` нет. Поэтому ссылка
//! здесь — **именованная**: она хранит имя переменной-источника, а не её
//! значение, и разрешается в момент чтения обычным лексическим поиском.
//!
//! Носителем служит уже существующий вариант
//! `Value::Reference { target, mutable }`, где `target` — `Value::String(имя)`.
//! Это единственный способ построить `Value::Reference` в интерпретаторе, так
//! что двусмысленности «ссылка на строку или ссылка по имени» не возникает.
//! Отдельного варианта значения такая ссылка заслуживает, но `Value` объявлен
//! в `shared` и правится не отсюда — кодирование сосредоточено в этом файле,
//! чтобы замена представления была правкой одного места.
//!
//! Снимок значения — это `указатель` (`&x`, `новый x`): по KITE 2 § 3.4 он
//! хранит *копию*, и изменение источника на нём не отражается. Ссылка и
//! указатель различаются именно этим.

use shared::types::Value;

use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::Environment;

/// Предел длины цепочки ссылок.
///
/// Ссылка на ссылку законна, но `заимствовать r как r` замкнуло бы разрешение
/// на себя. Предел превращает зацикливание в понятную ошибку вместо зависания.
const MAX_BORROW_CHAIN: usize = 32;

// =============================================================================
//                     ПРЕДСТАВЛЕНИЕ ИМЕНОВАННОЙ ССЫЛКИ
// =============================================================================

/// Строит именованную ссылку на переменную `name`.
pub fn make_borrow(name: &str, mutable: bool) -> Value {
    Value::Reference {
        target: Box::new(Value::String(name.to_string())),
        mutable,
    }
}

/// Разбирает значение как именованную ссылку: `(имя источника, изменяемая ли)`.
pub fn borrow_marker(value: &Value) -> Option<(&str, bool)> {
    match value {
        Value::Reference { target, mutable } => match target.as_ref() {
            Value::String(name) => Some((name.as_str(), *mutable)),
            // Ссылку строит только `make_borrow`, поэтому иначе быть не может;
            // но молча выдавать «не ссылка» надёжнее, чем паниковать.
            _ => None,
        },
        _ => None,
    }
}

// =============================================================================
//                              ОШИБКИ
// =============================================================================

/// Чтение перемещённого имени.
pub(super) fn moved_error(name: &str) -> RuntimeError {
    RuntimeError::new(
        format!(
            "Значение переменной '{name}' перемещено: читать её больше нельзя. \
             Присвойте ей новое значение, если имя нужно снова"
        ),
        RuntimeErrorKind::Other,
    )
}

/// Ссылка ведёт на имя, которого больше нет.
fn dangling_error(reference: &str, target: &str) -> RuntimeError {
    RuntimeError::new(
        format!("Ссылка '{reference}' указывает на переменную '{target}', которой больше нет"),
        RuntimeErrorKind::UndefinedVariable,
    )
}

/// Цепочка ссылок замкнулась или слишком длинна.
fn cyclic_error(start: &str) -> RuntimeError {
    RuntimeError::new(
        format!(
            "Цепочка ссылок от '{start}' замкнулась сама на себя \
             или длиннее {MAX_BORROW_CHAIN} звеньев"
        ),
        RuntimeErrorKind::Other,
    )
}

// =============================================================================
//                       РАЗРЕШЕНИЕ ССЫЛОК В ОКРУЖЕНИИ
// =============================================================================

impl Environment {
    /// Значение, записанное в самом имени, **без** разрешения ссылок.
    ///
    /// Нужно тем, кто работает с самой ссылкой, а не с её источником:
    /// `копировать` (поверхностная копия сохраняет ссылку) и `заимствовать`
    /// (проверяет изменяемость звена, через которое заимствует).
    /// Признак «перемещено» проверяется и здесь: перемещённое имя не читается
    /// никаким способом.
    pub fn get_binding_raw(&self, name: &str) -> RuntimeResult<&Value> {
        let value = self
            .binding(name)
            .ok_or_else(|| RuntimeError::undefined_variable(name))?;
        if self.binding_is_moved(name) {
            return Err(moved_error(name));
        }
        Ok(value)
    }

    /// Значение имени без разрешения ссылок и без поиска в глобальной области
    /// — только связывание, найденное лексическим поиском.
    pub(super) fn binding(&self, name: &str) -> Option<&Value> {
        if let Some(frame) = self.call_stack.last()
            && let Some(value) = frame.get(name)
        {
            return Some(value);
        }
        self.globals.get(name)
    }

    /// Перемещено ли значение имени (в той области, где имя найдено).
    pub(super) fn binding_is_moved(&self, name: &str) -> bool {
        if let Some(frame) = self.call_stack.last()
            && frame.contains(name)
        {
            return frame.is_moved(name);
        }
        self.globals.is_moved(name)
    }

    /// Разрешает цепочку ссылок для **чтения**.
    ///
    /// Возвращает значение источника: через ссылку видно текущее значение
    /// переменной, а не снимок, сделанный в момент заимствования.
    pub(super) fn resolve_read(&self, name: &str) -> RuntimeResult<&Value> {
        let mut current: &str = name;
        let mut via: Option<&str> = None;

        for _ in 0..MAX_BORROW_CHAIN {
            let Some((value, moved)) = self
                .call_stack
                .last()
                .and_then(|f| f.binding_state(current))
                .or_else(|| {
                    self.globals
                        .get(current)
                        .map(|v| (v, self.globals.is_moved(current)))
                })
            else {
                return Err(match via {
                    Some(reference) => dangling_error(reference, current),
                    None => RuntimeError::undefined_variable(current),
                });
            };
            if moved {
                return Err(moved_error(current));
            }
            match borrow_marker(value) {
                Some((target, _)) => {
                    via = Some(current);
                    current = target;
                }
                None => return Ok(value),
            }
        }
        Err(cyclic_error(name))
    }

    /// Разрешает цепочку ссылок для **записи**.
    ///
    /// Возвращает имя переменной, которую присваивание должно изменить:
    /// запись через `измен`-ссылку меняет источник, а не саму ссылку.
    /// Неизменяемое заимствование запись отклоняет — в этом наблюдаемая
    /// разница между `заимствовать x` и `заимствовать измен x`.
    pub(super) fn resolve_write(&self, name: &str) -> RuntimeResult<String> {
        let mut current = name.to_string();
        let mut via: Option<String> = None;

        for _ in 0..MAX_BORROW_CHAIN {
            let Some(value) = self.binding(&current) else {
                // Присваивание неизвестному имени — законный случай (§ 3.4
                // KITE 4, неявное создание). Но если мы пришли сюда по ссылке,
                // то источник исчез, и создавать его заново нельзя.
                return match via {
                    Some(reference) => Err(dangling_error(&reference, &current)),
                    None => Ok(current),
                };
            };
            match borrow_marker(value) {
                None => return Ok(current),
                Some((target, mutable)) => {
                    if !mutable {
                        return Err(RuntimeError::new(
                            format!(
                                "Нельзя изменить значение через неизменяемую ссылку '{current}': \
                                 заимствование без 'измен' даёт только чтение"
                            ),
                            RuntimeErrorKind::Other,
                        ));
                    }
                    let target = target.to_string();
                    via = Some(std::mem::replace(&mut current, target));
                }
            }
        }
        Err(cyclic_error(name))
    }

    /// [KITE 2 § 3.5] Помечает значение имени перемещённым.
    pub fn mark_moved(&mut self, name: &str) -> RuntimeResult<()> {
        if let Some(frame) = self.call_stack.last_mut()
            && frame.mark_moved(name)
        {
            return Ok(());
        }
        if self.globals.contains(name) {
            self.globals.mark_moved(name);
            return Ok(());
        }
        Err(RuntimeError::undefined_variable(name))
    }

    /// Является ли имя константой (`конст`) в видимой области.
    pub fn is_const(&self, name: &str) -> bool {
        if let Some(frame) = self.call_stack.last()
            && frame.contains(name)
        {
            return frame.is_const(name);
        }
        self.globals.is_const(name)
    }
}
