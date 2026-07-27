//! [KITE 2 § 3.5] Владение: `перемещение`, `заимствовать`, `клонировать`, `копировать`.
//!
//! ## Как эти операции попадают сюда
//!
//! По KITE 12 § 3.16 все четыре — **унарные операции выражения**
//! (`перемещение x`, `заимствовать [измен] x`, `клонировать x`, `копировать x`),
//! а не инструкции. Разбор (`shared/src/parser/expr.rs`) приводит их к вызову
//! внутренней функции с именем из [`intrinsics`]: имя начинается с `@`, поэтому
//! записать такой вызов руками нельзя — `@` не входит в идентификатор КуМира.
//!
//! Аргумент нужен **неразобранным**: `перемещение x` обязано узнать *имя* `x`,
//! чтобы пометить связывание перемещённым, а `копировать x` — прочитать само
//! связывание, не разрешая ссылку. Диспетчер встроенных функций отдаёт
//! `&[Expr]`, поэтому это возможно.
//!
//! ## Что здесь наблюдаемо, а что нет
//!
//! * `перемещение` — наблюдаемо: источник перестаёт читаться;
//! * `заимствовать` / `заимствовать измен` — наблюдаемо: через ссылку видно
//!   текущее значение источника, а запись через `измен`-ссылку меняет источник;
//! * `клонировать` против `копировать` — наблюдаемо **только на ссылках**.
//!   Всё остальное в этом интерпретаторе и так копируется по значению: `Value` —
//!   дерево данных, а `Value::clone` — уже глубокая копия. Для числа, строки,
//!   таблицы, кортежа и объекта `клонировать x`, `копировать x` и обычное
//!   присваивание `y := x` дают ровно одно и то же.

use shared::types::{Expr, Value};

use super::super::environment::{Environment, ownership as own};
use super::super::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};
use super::super::evaluator::ExprEvaluator;
use super::Builtins;

/// Имена внутренних функций, в которые разбор приводит операции владения.
///
/// **Обязаны совпадать** с константами в `shared/src/parser/expr.rs`; связь
/// закреплена тестом [`tests::imena_sovpadayut_s_razborom`].
pub mod intrinsics {
    /// `перемещение x`
    pub const MOVE: &str = "@переместить";
    /// `заимствовать x`
    pub const BORROW: &str = "@заимствовать";
    /// `заимствовать измен x`, `&измен x`
    pub const BORROW_MUT: &str = "@заимствовать_измен";
    /// `клонировать x`
    pub const CLONE: &str = "@клонировать";
    /// `копировать x`
    pub const COPY: &str = "@копировать";
}

use intrinsics::{BORROW, BORROW_MUT, CLONE, COPY, MOVE};

/// Предел вложенности при глубоком копировании.
///
/// Ссылка внутри значения может привести обратно к нему же
/// (`таб[1] := заимствовать т`), и обход зациклился бы.
const MAX_CLONE_DEPTH: usize = 64;

impl Builtins {
    /// Диспетчер операций владения. `None` — имя не наше.
    pub(super) fn try_call_ownership(
        name: &str,
        args: &[Expr],
        env: &mut Environment,
    ) -> RuntimeResult<Option<Value>> {
        let operation = match name {
            MOVE => "перемещение",
            BORROW | BORROW_MUT => "заимствовать",
            CLONE => "клонировать",
            COPY => "копировать",
            _ => return Ok(None),
        };
        if args.len() != 1 {
            return Err(RuntimeError::argument_count(operation, 1, args.len()));
        }
        let arg = &args[0];

        let value = match name {
            MOVE => Self::own_move(arg, env)?,
            BORROW => Self::own_borrow(arg, env, false)?,
            BORROW_MUT => Self::own_borrow(arg, env, true)?,
            CLONE => Self::own_clone(arg, env)?,
            COPY => Self::own_copy(arg, env)?,
            _ => unreachable!("имя проверено выше"),
        };
        Ok(Some(value))
    }

    // =========================================================================
    //                            ПЕРЕМЕЩЕНИЕ
    // =========================================================================

    /// `перемещение x` — отдаёт значение `x` и делает `x` недоступным.
    ///
    /// Передавать владение может только имя: у выражения `f(1) + 2` нет
    /// владельца, у которого можно было бы его отобрать.
    fn own_move(arg: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        let name = Self::require_variable(arg, "перемещение")?;
        let value = {
            let source = env.get_binding_raw(name)?;
            if own::borrow_marker(source).is_some() {
                return Err(RuntimeError::new(
                    format!(
                        "Нельзя переместить значение через ссылку '{name}': \
                         заимствование не владеет значением"
                    ),
                    RuntimeErrorKind::Other,
                ));
            }
            source.clone()
        };
        env.mark_moved(name)?;
        Ok(value)
    }

    // =========================================================================
    //                           ЗАИМСТВОВАНИЕ
    // =========================================================================

    /// `заимствовать [измен] x` — второе имя для той же переменной.
    fn own_borrow(arg: &Expr, env: &mut Environment, mutable: bool) -> RuntimeResult<Value> {
        let name = Self::require_variable(arg, "заимствовать")?;

        // Заимствование только читает, но проверить существование имени надо
        // сразу: ссылка на несуществующее имя обнаружилась бы много позже,
        // при чтении, и объяснить её было бы уже нечем.
        let source = env.get_binding_raw(name)?;

        if mutable {
            if let Some((_, source_mutable)) = own::borrow_marker(source)
                && !source_mutable
            {
                return Err(RuntimeError::new(
                    format!(
                        "Нельзя изменяемо заимствовать через неизменяемую ссылку '{name}': \
                         большего доступа, чем есть у неё самой, ссылка дать не может"
                    ),
                    RuntimeErrorKind::Other,
                ));
            }
            if env.is_const(name) {
                return Err(RuntimeError::new(
                    format!(
                        "Нельзя изменяемо заимствовать константу '{name}': \
                         это открыло бы обход защиты константы"
                    ),
                    RuntimeErrorKind::Other,
                ));
            }
        }
        Ok(own::make_borrow(name, mutable))
    }

    // =========================================================================
    //                      КОПИРОВАНИЕ И КЛОНИРОВАНИЕ
    // =========================================================================

    /// `копировать x` — поверхностная копия.
    ///
    /// Для имени берётся само связывание, без разрешения ссылок: поверхностная
    /// копия ссылки — это снова ссылка на тот же источник.
    fn own_copy(arg: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        match arg {
            Expr::Variable(name) => Ok(env.get_binding_raw(name)?.clone()),
            other => ExprEvaluator::evaluate(other, env),
        }
    }

    /// `клонировать x` — глубокая копия: ссылки внутри заменяются значениями.
    ///
    /// Результат ни от чего не зависит: изменение источников, на которые
    /// ссылалось исходное значение, на клоне не отражается.
    fn own_clone(arg: &Expr, env: &mut Environment) -> RuntimeResult<Value> {
        let value = match arg {
            Expr::Variable(name) => env.get_binding_raw(name)?.clone(),
            other => ExprEvaluator::evaluate(other, env)?,
        };
        Self::deep_clone(&value, env, 0)
    }

    /// Разворачивает все ссылки внутри значения до значений-источников.
    fn deep_clone(value: &Value, env: &Environment, depth: usize) -> RuntimeResult<Value> {
        if depth >= MAX_CLONE_DEPTH {
            return Err(RuntimeError::new(
                "Глубокая копия невозможна: значение ссылается само на себя",
                RuntimeErrorKind::Other,
            ));
        }
        let deeper = depth + 1;
        let clone_each = |items: &Vec<Value>| -> RuntimeResult<Vec<Value>> {
            items
                .iter()
                .map(|v| Self::deep_clone(v, env, deeper))
                .collect()
        };

        match value {
            // Ссылка — единственное место, где глубокая копия отличается от
            // поверхностной: клон отвязывается от источника.
            Value::Reference { .. } => {
                let Some((target, _)) = own::borrow_marker(value) else {
                    return Ok(value.clone());
                };
                let source = env.get_variable(target)?.clone();
                Self::deep_clone(&source, env, deeper)
            }

            Value::Array(items) => Ok(Value::Array(clone_each(items)?)),
            Value::Tuple(items) => Ok(Value::Tuple(clone_each(items)?)),
            Value::Pointer(inner) => Ok(Value::Pointer(Box::new(Self::deep_clone(
                inner, env, deeper,
            )?))),
            Value::Pair(a, b) => Ok(Value::Pair(
                Box::new(Self::deep_clone(a, env, deeper)?),
                Box::new(Self::deep_clone(b, env, deeper)?),
            )),
            Value::Triple(a, b, c) => Ok(Value::Triple(
                Box::new(Self::deep_clone(a, env, deeper)?),
                Box::new(Self::deep_clone(b, env, deeper)?),
                Box::new(Self::deep_clone(c, env, deeper)?),
            )),
            Value::Option(opt) => match opt.as_ref() {
                Some(inner) => Ok(Value::Option(Box::new(Some(Self::deep_clone(
                    inner, env, deeper,
                )?)))),
                None => Ok(value.clone()),
            },
            Value::Object { type_id, fields } => {
                let mut copied = std::collections::BTreeMap::new();
                for (key, field) in fields {
                    copied.insert(key.clone(), Self::deep_clone(field, env, deeper)?);
                }
                Ok(Value::Object {
                    type_id: *type_id,
                    fields: copied,
                })
            }
            Value::Enum {
                name,
                variant,
                data,
            } => Ok(Value::Enum {
                name: name.clone(),
                variant: variant.clone(),
                data: match data {
                    Some(inner) => Some(Box::new(Self::deep_clone(inner, env, deeper)?)),
                    None => None,
                },
            }),

            // Значения, за которыми стоит состояние среды исполнения. Копия
            // «поглубже» отдала бы тот же самый разделяемый объект под видом
            // независимого — молчать об этом хуже, чем отказать.
            Value::NativeObject { type_name, .. } => Err(Self::not_deep_copyable(type_name)),
            Value::Generator { .. } => Err(Self::not_deep_copyable("генератор")),
            Value::Channel { .. } => Err(Self::not_deep_copyable("канал")),
            Value::Promise { .. } => Err(Self::not_deep_copyable("промис")),

            // Множества и словари обходятся по ключам, а ключом ссылка быть не
            // может (`Value::Reference` не сравнивается по источнику), поэтому
            // здесь достаточно обычного копирования — как и для скаляров.
            _ => Ok(value.clone()),
        }
    }

    fn not_deep_copyable(what: &str) -> RuntimeError {
        RuntimeError::new(
            format!(
                "Глубокая копия значения вида '{what}' невозможна: \
                 за ним стоит состояние среды исполнения, а не данные"
            ),
            RuntimeErrorKind::Other,
        )
    }

    // =========================================================================
    //                              ПОМОЩНИК
    // =========================================================================

    /// Требует, чтобы операнд был именем переменной.
    fn require_variable<'a>(arg: &'a Expr, operation: &str) -> RuntimeResult<&'a str> {
        match arg {
            Expr::Variable(name) => Ok(name.as_str()),
            _ => Err(RuntimeError::new(
                format!(
                    "Операции '{operation}' нужна переменная: \
                     у промежуточного значения нет владельца"
                ),
                RuntimeErrorKind::TypeMismatch,
            )),
        }
    }
}

// =============================================================================
//                               ТЕСТЫ
// =============================================================================

#[cfg(test)]
mod tests {
    use super::intrinsics::{BORROW, BORROW_MUT, CLONE, COPY, MOVE};
    use crate::interpreter::run_and_get_output;
    use shared::parser::Parser;

    /// Исполняет тело алгоритма и возвращает вывод либо текст ошибки.
    fn run(body: &str) -> Result<String, String> {
        let source = format!("алг главный\nнач\n{body}\nкон\n");
        run_and_get_output(&source).map_err(|e| e.to_string())
    }

    /// Собирает тело алгоритма из отдельных инструкций.
    fn lines(stmts: &[&str]) -> String {
        stmts
            .iter()
            .map(|s| format!("  {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Отладочное представление тела главного алгоритма программы.
    fn main_body_debug(program: &str) -> String {
        let parsed = Parser::new(program)
            .and_then(|mut p| p.parse_program())
            .unwrap_or_else(|e| panic!("не разобралось: {e}"));
        format!("{:?}", parsed.main.and_then(|m| m.body.clone()))
    }

    /// Имена внутренних функций должны совпадать с теми, что ставит разбор:
    /// иначе операция молча превратится в «алгоритм не определён».
    #[test]
    fn imena_sovpadayut_s_razborom() {
        let cases = [
            ("перемещение x", MOVE),
            ("заимствовать x", BORROW),
            ("заимствовать измен x", BORROW_MUT),
            ("&измен x", BORROW_MUT),
            ("клонировать x", CLONE),
            ("копировать x", COPY),
        ];
        for (source, expected) in cases {
            let program = format!("алг главный\nнач\n  цел x := 1\n  цел y := {source}\nкон\n");
            let found = main_body_debug(&program);
            assert!(
                found.contains(expected),
                "«{source}» должно приводиться к вызову {expected}, а дало: {found}"
            );
        }
    }

    #[test]
    fn peremeshchenie_zapreshchaet_chtenie_istochnika() {
        let error = run("  цел x := 5\n  цел y := перемещение x\n  вывод y\n  вывод x")
            .expect_err("чтение перемещённой переменной обязано отказать");
        assert!(error.contains("перемещено"), "неожиданная ошибка: {error}");
    }

    #[test]
    fn povtornoe_prisvaivanie_ozhivlyaet_imya() {
        let output = run("  цел x := 5\n  цел y := перемещение x\n  x := 9\n  вывод x + y")
            .expect("после присваивания имя снова читается");
        assert_eq!(output.trim(), "14");
    }

    #[test]
    fn ssylka_vidit_tekushchee_znachenie() {
        let output = run("  цел x := 1\n  авто r := заимствовать x\n  x := 42\n  вывод r")
            .expect("через ссылку видно новое значение");
        assert_eq!(output.trim(), "42");
    }

    #[test]
    fn ukazatel_khranit_snimok() {
        // KITE 2 § 3.4: указатель хранит копию — этим он и отличается от ссылки.
        let output =
            run("  цел x := 1\n  авто п := &x\n  x := 42\n  вывод ^п").expect("указатель читается");
        assert_eq!(output.trim(), "1");
    }

    #[test]
    fn zapis_cherez_izmenyaemuyu_ssylku_menyaet_istochnik() {
        let output = run("  цел x := 1\n  авто r := заимствовать измен x\n  r := 7\n  вывод x")
            .expect("запись через изменяемую ссылку разрешена");
        assert_eq!(output.trim(), "7");
    }

    #[test]
    fn zapis_cherez_neizmenyaemuyu_ssylku_otkazyvaet() {
        let error = run("  цел x := 1\n  авто r := заимствовать x\n  r := 7")
            .expect_err("запись через неизменяемую ссылку обязана отказать");
        assert!(
            error.contains("неизменяемую ссылку"),
            "неожиданная ошибка: {error}"
        );
    }

    #[test]
    fn izmenyaemoe_zaimstvovanie_konstanty_otkazyvaet() {
        let error = run("  конст цел X := 1\n  авто r := заимствовать измен X")
            .expect_err("константу нельзя заимствовать изменяемо");
        assert!(error.contains("константу"), "неожиданная ошибка: {error}");
    }

    #[test]
    fn klonirovanie_otvyazyvaet_ot_istochnika_a_kopirovanie_net() {
        let output = run(&lines(&[
            "цел x := 1",
            "авто r := заимствовать измен x",
            "авто снимок := клонировать r",
            "авто ещё := копировать r",
            "x := 9",
            "вывод снимок",
            "вывод ещё",
        ]))
        .expect("клонирование и копирование ссылки исполняются");
        assert_eq!(output.lines().collect::<Vec<_>>(), vec!["1", "9"]);
    }

    #[test]
    fn klonirovanie_tablicy_ne_otlichaetsya_ot_prisvaivaniya() {
        // Таблицы здесь и так копируются по значению, поэтому наблюдаемой
        // разницы между глубокой и поверхностной копией на них нет.
        let output = run(&lines(&[
            "таб цел т := массив(1, 2)",
            "авто глубокая := клонировать т",
            "авто поверхностная := копировать т",
            "т[0] := 99",
            "вывод глубокая[0]",
            "вывод поверхностная[0]",
        ]))
        .expect("копирование таблицы исполняется");
        assert_eq!(output.lines().collect::<Vec<_>>(), vec!["1", "1"]);
    }

    #[test]
    fn peremeshchat_mozhno_tolko_peremennuyu() {
        let error =
            run("  цел y := перемещение (1 + 2)").expect_err("перемещение выражения бессмысленно");
        assert!(error.contains("нужна переменная"), "неожиданно: {error}");
    }

    /// Разбор обязан приводить операции к вызову, иначе они остаются
    /// «не реализовано»: у `ExprEvaluator` нет ветвей для `Expr::Move` и др.
    #[test]
    fn ast_ne_soderzhit_neispolnimykh_uzlov() {
        let body =
            main_body_debug("алг главный\nнач\n  цел x := 1\n  цел y := перемещение x\nкон\n");
        assert!(
            !body.contains("Move("),
            "в дереве остался Expr::Move: {body}"
        );
    }
}
