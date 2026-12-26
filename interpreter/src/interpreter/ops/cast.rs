use shared::types::value::FitError;
use shared::types::{Number, TypeKind, Value};
use shared::typesys::{Coercion, TypeError, default_engine};

use super::TypeOps;
use crate::interpreter::error::{RuntimeError, RuntimeErrorKind, RuntimeResult};

impl TypeOps {
    /// Casts value to target type (`value as Type`).
    pub fn cast(value: Value, target: &TypeKind) -> RuntimeResult<Value> {
        // [typesys-seam: подключён] Engine conversion plan—before computation.
        let source = value.type_kind();
        let plan = default_engine().coercion(target, &source);
        if plan == Coercion::Forbidden && !Self::cast_extension(target, &source) {
            return Err(Self::cast_forbidden(target, &source));
        }

        Self::convert(value, target, plan)
    }

    /// Conversions defined by language WIDER than engine's structural rules.
    /// For these, engine's negative verdict is not veto.
    ///
    /// List exhaustively repeats KITE 13 § 3.16 "Coercion `as`" table
    /// in rows where source is NOT subtype of target:
    /// * `string` ← any — string representation defined for all values;
    /// * `bool` ← any — truthiness (§ 3.20) defined for all values;
    /// * `float` ← `string` — decimal notation parsing (`"2.5" as float`);
    /// * `char` ← integer (code point) | `string` (single character).
    ///
    /// Everything else engine expresses itself: numeric narrowing/widening
    /// via [`Coercion::Cast`]/[`Coercion::Widen`], `any` via top type,
    /// `Type ← same Type` via [`Coercion::Identity`].
    fn cast_extension(target: &TypeKind, source: &TypeKind) -> bool {
        match target {
            TypeKind::String | TypeKind::Bool => true,
            t if t.is_float() => matches!(source, TypeKind::String),
            TypeKind::Char => {
                matches!(source, TypeKind::String) || (source.is_numeric() && !source.is_float())
            }
            _ => false,
        }
    }

    /// Diagnostic for conversion forbidden by engine.
    ///
    /// Russian type names come from engine error, so target and source are named
    /// exactly as in other type messages.
    fn cast_forbidden(target: &TypeKind, source: &TypeKind) -> RuntimeError {
        let message = match default_engine().check_assignable(target, source) {
            Err(TypeError::NotAssignable { target, source }) => format!(
                "Приведение значения типа '{}' к типу '{}' не определено",
                source, target
            ),
            Err(other) => other.to_string(),
            // Unreachable: only incompatible pairs reach here.
            Ok(_) => format!(
                "Приведение значения типа '{}' к типу '{}' не определено",
                source.russian_name(),
                target.russian_name()
            ),
        };
        RuntimeError::new(message, RuntimeErrorKind::TypeMismatch)
    }

    /// Computation kernel: how to get value of already-approved conversion.
    fn convert(value: Value, target: &TypeKind, plan: Coercion) -> RuntimeResult<Value> {
        match target {
            // `any` (top type): conversion to it is identity; accepts any value
            // and never errors. Everything is subtype of `any`.
            TypeKind::Any => Ok(value),
            TypeKind::Int64 => {
                let n = value
                    .as_int()
                    .ok_or_else(|| RuntimeError::type_mismatch("цел", "не число"))?;
                Ok(Value::Number(Number::I64(n)))
            }
            TypeKind::Float64 => match &value {
                Value::Number(n) => {
                    let f = n
                        .to_f64()
                        .ok_or_else(|| RuntimeError::type_mismatch("вещ", "не число"))?;
                    Ok(Value::Number(Number::F64(f)))
                }
                Value::String(s) => {
                    let f: f64 = s
                        .parse()
                        .map_err(|_| RuntimeError::type_mismatch("вещ", "не число"))?;
                    Ok(Value::Number(Number::F64(f)))
                }
                _ => Err(RuntimeError::type_mismatch("вещ", "не число")),
            },
            // [KITE 2 § 3.1] Размерные числовые типы: `x как цел_8`, `x как нат_16`,
            // `x как вещ_32`. Стоит после `цел`/`вещ` намеренно — те два стабильны
            // с КуМир 2 и своего давнего поведения не меняют.
            t if t.is_numeric() => Self::cast_to_sized_number(value, t),
            TypeKind::String => Ok(Value::String(value.to_string())),
            TypeKind::Bool => Ok(Value::Boolean(TypeOps::is_truthy(&value))),
            // [W0] `as char`: char ← integer (code) | string of length 1 | char.
            // Everything else—clear error (was not_implemented before).
            TypeKind::Char => Self::cast_to_char(value),
            // `T?`: engine plans wrapping ([`Coercion::Wrap`]); inner value
            // is cast to `T` the same way, `null` gives empty optional.
            TypeKind::Option(inner) => match value {
                Value::Null => Ok(Value::Option(Box::new(None))),
                Value::Option(_) => Ok(value),
                other => Ok(Value::Option(Box::new(Some(Self::cast(other, inner)?)))),
            },
            // Other types kernel does not convert. Identity conversion
            // (`value as ItsType`) is recognized by engine itself—it changes nothing
            // and is therefore allowed.
            _ => {
                if plan == Coercion::Identity {
                    Ok(value)
                } else {
                    Err(RuntimeError::not_implemented(&format!(
                        "приведение к типу {:?}",
                        target
                    )))
                }
            }
        }
    }

    /// [KITE 2 § 3.1] Реализация `значение как <размерный числовой тип>`.
    ///
    /// ## Почему отказ, а не усечение по модулю
    ///
    /// `300 как цел_8` даёт **ошибку**, а не `44`. Три причины, по возрастанию
    /// весомости:
    ///
    /// 1. Каст-матрица KITE 13 § 3.16 приведения к размерным типам не описывает
    ///    вовсе: строка «прочие типы» велит отказывать. Значит, усечение по
    ///    модулю ниоткуда не следует — его пришлось бы придумать.
    /// 2. KITE 13 § 3.18 объясняет, зачем нужен `как`: «сужение записывается
    ///    явным `как`». `как` — разрешение сузить, а не разрешение соврать.
    ///    Сужение, меняющее величину, — это уже другое число.
    /// 3. Линия языка: `цел_8 x := 300` в этом же выпуске стало ошибкой, и
    ///    приведение, тихо дающее `44`, вернуло бы через чёрный ход ровно то
    ///    молчаливое переполнение, которое мы убрали. Ученику, у которого
    ///    `44` появилось вместо `300`, язык не сказал ни слова — а сказать
    ///    было о чём.
    ///
    /// Дробную часть `как` при этом отбрасывает: так велит та же § 3.16
    /// («целое с усечением»), и `2.9 как цел_8` даёт `2`. Разница принципиальна:
    /// усечение дроби меняет *точность*, усечение по модулю — *величину*.
    fn cast_to_sized_number(value: Value, target: &TypeKind) -> RuntimeResult<Value> {
        let Value::Number(number) = &value else {
            return Err(RuntimeError::type_mismatch(
                &target.russian_name(),
                "не число",
            ));
        };
        let prepared = if target.is_float() {
            number.clone()
        } else {
            number.trunc()
        };
        prepared
            .fit_into(target)
            .map(Value::Number)
            .map_err(Self::fit_error)
    }

    /// Обращает отказ укладки в ошибку исполнения нужного вида (KITE 14 § 3.2).
    ///
    /// Выход за диапазон — переполнение; «не целое» — несовпадение типов.
    /// Текст сообщения целиком приходит из [`FitError`]: он один и тот же
    /// у объявления, присваивания и приведения, чтобы человек узнавал его.
    pub(crate) fn fit_error(error: FitError) -> RuntimeError {
        let kind = if error.is_out_of_range() {
            RuntimeErrorKind::Overflow
        } else {
            RuntimeErrorKind::TypeMismatch
        };
        RuntimeError::new(error.message(), kind)
    }

    /// [KITE 2 § 3.1] Укладывает значение в объявленный тип переменной.
    ///
    /// Применяется к объявлению (`цел_8 x := 200`) и к присваиванию
    /// (`x := 200`). В отличие от `как`, **не** отбрасывает дробную часть:
    /// неявных сужений язык не делает (KITE 2 § 3.11), поэтому `цел_8 x := 2.5`
    /// — ошибка, а не двойка.
    ///
    /// Типы, ширину которых правило не охраняет, перечислены в
    /// [`Self::has_declared_width`]. Значение нечислового вида проходит
    /// насквозь: несовпадение типов при объявлении — отдельный вопрос, и
    /// решать его укладке чисел не поручено.
    pub(crate) fn fit_to_declared(value: Value, declared: &TypeKind) -> RuntimeResult<Value> {
        match declared {
            // `таб цел_8 t := [1, 2, 300]` — ширина объявлена у элементов.
            TypeKind::Array(element)
                if !matches!(element.as_ref(), TypeKind::Array(_))
                    && !Self::is_sized_numeric(element) =>
            {
                Ok(value)
            }
            TypeKind::Array(element) => match value {
                Value::Array(items) => items
                    .into_iter()
                    .map(|item| Self::fit_to_declared(item, element))
                    .collect::<RuntimeResult<Vec<_>>>()
                    .map(Value::Array),
                other => Ok(other),
            },
            _ if Self::is_sized_numeric(declared) => match value {
                Value::Number(number) => number
                    .fit_into(declared)
                    .map(Value::Number)
                    .map_err(Self::fit_error),
                other => Ok(other),
            },
            _ => Ok(value),
        }
    }

    /// Числовой тип, объявленный с шириной, — то есть любой, кроме `цел` и `вещ`.
    ///
    /// `цел` (`цел_64`) и `вещ` (`вещ_64`) стабильны с КуМир 2. То, что в
    /// `цел x` можно положить `2.5`, — их давнее поведение, и запрещать его
    /// заодно с введением размерных типов нельзя: это сломало бы работающие
    /// программы. `цел_64` и `вещ_64` — синонимы этих двух и ведут себя как они.
    pub(crate) fn is_sized_numeric(ty: &TypeKind) -> bool {
        ty.is_numeric() && !matches!(ty, TypeKind::Int64 | TypeKind::Float64)
    }

    /// Ширина, которую присваивание обязано сохранить у уже существующего значения.
    ///
    /// Отличается от [`Self::is_sized_numeric`] на один тип — `вещ_128`. Им язык
    /// считает деление, степень и корни (KITE 13 § 3.18), поэтому `F128`
    /// появляется у переменной сам, без всякого объявления: `авто x := 7/2`.
    /// Охраняя такую «ширину», мы заставили бы `x := 9223372036854775807`
    /// потерять младшие цифры на переменной, которую никто вещественной
    /// не объявлял. Наблюдаемой разницы между `вещ_128` и `вещ` в языке нет,
    /// а вред от охраны был бы вполне наблюдаемым.
    pub(crate) fn has_declared_width(ty: &TypeKind) -> bool {
        Self::is_sized_numeric(ty) && !matches!(ty, TypeKind::Float128)
    }

    /// `[W0]` Implementation of `value as char`.
    ///
    /// * `Value::Char(c)` → char itself (identity);
    /// * integer → char with that Unicode code point (scalar value);
    /// * string of exactly one character → that character;
    /// * everything else (including string of other length, float, bool,
    ///   array, object) → clear runtime error.
    fn cast_to_char(value: Value) -> RuntimeResult<Value> {
        match &value {
            Value::Char(c) => Ok(Value::Char(*c)),
            Value::Number(n) if n.is_integer() => {
                let code = n
                    .to_i64()
                    .ok_or_else(|| Self::char_cast_error("код символа вне диапазона"))?;
                let ch = u32::try_from(code)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| {
                        Self::char_cast_error(&format!(
                            "{} не является кодом символа Unicode",
                            code
                        ))
                    })?;
                Ok(Value::Char(ch))
            }
            Value::String(s) => {
                let mut it = s.chars();
                match (it.next(), it.next()) {
                    (Some(c), None) => Ok(Value::Char(c)),
                    _ => Err(Self::char_cast_error(&format!(
                        "строка \"{}\" должна состоять ровно из одного символа",
                        s
                    ))),
                }
            }
            other => Err(Self::char_cast_error(&format!(
                "значение типа {} нельзя привести к символу",
                other.type_name_ru()
            ))),
        }
    }

    /// Unified error message for casting to `char`.
    fn char_cast_error(details: &str) -> RuntimeError {
        RuntimeError::type_mismatch("сим (символ: целое-код или строка длины 1)", details)
    }

    /// Checks if value conforms to given type (`value is Type`).
    ///
    /// The question "is value's type a subtype of checked type" belongs entirely
    /// to engine: subtyping, numeric widening (`float32` is `float`), array elements,
    /// and top type `any` (everything is its subtype, so `value is any` is always true)
    /// are expressed by its rules.
    pub fn type_check(value: &Value, check: &TypeKind) -> bool {
        // [typesys-seam: подключён] Conformance verdict entirely with engine.
        default_engine().is_subtype(&value.type_kind(), check)
    }
}

// =============================================================================
//         SECTION: TESTS — SIZED NUMERIC TYPES (KITE 2 § 3.1)
// =============================================================================

#[cfg(test)]
mod sized_numeric_tests {
    use super::*;
    use crate::interpreter::Interpreter;
    use crate::interpreter::error::RuntimeErrorKind;

    fn cast(value: Value, target: TypeKind) -> RuntimeResult<Value> {
        TypeOps::cast(value, &target)
    }

    /// Запускает программу и отдаёт либо весь вывод, либо сообщение об ошибке.
    fn run(source: &str) -> Result<String, (RuntimeErrorKind, String)> {
        let mut interpreter = Interpreter::new();
        match interpreter.run(source) {
            Ok(_) => Ok(interpreter.get_output().to_string()),
            Err(e) => Err((e.kind.clone(), e.message.clone())),
        }
    }

    fn program(body: &str) -> String {
        format!("алг главный\nнач\n{body}\nкон\n")
    }

    // -----------------------------------------------------------------------
    //         Приведение `как`
    // -----------------------------------------------------------------------

    #[test]
    fn casting_down_a_width_keeps_a_value_that_fits() {
        assert_eq!(
            cast(Value::int(100), TypeKind::Int8).unwrap(),
            Value::Number(Number::I8(100))
        );
        assert_eq!(
            cast(Value::int(127), TypeKind::Int8).unwrap(),
            Value::Number(Number::I8(127))
        );
        assert_eq!(
            cast(Value::int(255), TypeKind::UInt8).unwrap(),
            Value::Number(Number::U8(255))
        );
    }

    #[test]
    fn casting_down_a_width_refuses_instead_of_wrapping_around() {
        // Усечение по модулю дало бы 44 — именно этого здесь быть не должно.
        let err = cast(Value::int(300), TypeKind::Int8).unwrap_err();
        assert_eq!(err.kind, RuntimeErrorKind::Overflow);
        assert!(err.message.contains("цел_8"), "{}", err.message);
        assert!(err.message.contains("127"), "{}", err.message);
    }

    #[test]
    fn casting_to_an_unsigned_type_refuses_a_negative_value() {
        let err = cast(Value::int(-1), TypeKind::UInt8).unwrap_err();
        assert_eq!(err.kind, RuntimeErrorKind::Overflow);
        assert!(err.message.contains("нат_8"), "{}", err.message);
    }

    #[test]
    fn casting_to_an_integer_truncates_the_fraction_towards_zero() {
        // KITE 13 § 3.16 — «целое с усечением»; размерные типы это не меняют.
        assert_eq!(
            cast(Value::float(2.9), TypeKind::Int8).unwrap(),
            Value::Number(Number::I8(2))
        );
        assert_eq!(
            cast(Value::float(-2.9), TypeKind::Int8).unwrap(),
            Value::Number(Number::I8(-2))
        );
        // Дробь отбрасывается ДО проверки диапазона: 127.9 → 127 → проходит.
        assert_eq!(
            cast(Value::float(127.9), TypeKind::Int8).unwrap(),
            Value::Number(Number::I8(127))
        );
        // …но величину усечение дроби не спасает: 128.9 → 128 → отказ.
        assert!(cast(Value::float(128.9), TypeKind::Int8).is_err());
    }

    #[test]
    fn casting_up_a_width_never_fails() {
        assert_eq!(
            cast(Value::Number(Number::I8(-128)), TypeKind::Int128).unwrap(),
            Value::Number(Number::I128(-128))
        );
        assert_eq!(
            cast(Value::int(1), TypeKind::Float32).unwrap(),
            Value::Number(Number::F32(1.0))
        );
    }

    #[test]
    fn casting_to_a_real_type_loses_digits_without_an_error() {
        // KITE 13 § 3.19: у вещественных потеря точности ошибкой не считается.
        // 16777217 = 2^24 + 1 — первое целое, неразличимое для `вещ_32`.
        assert_eq!(
            cast(Value::int(16_777_217), TypeKind::Float32).unwrap(),
            Value::Number(Number::F32(16_777_216.0))
        );
    }

    // -----------------------------------------------------------------------
    //         Укладка в объявленный тип
    // -----------------------------------------------------------------------

    #[test]
    fn a_declared_width_covers_the_elements_of_a_table() {
        let table = Value::Array(vec![Value::int(1), Value::int(255)]);
        let fitted =
            TypeOps::fit_to_declared(table, &TypeKind::Array(Box::new(TypeKind::UInt8))).unwrap();
        assert_eq!(
            fitted,
            Value::Array(vec![
                Value::Number(Number::U8(1)),
                Value::Number(Number::U8(255))
            ])
        );

        let too_big = Value::Array(vec![Value::int(256)]);
        assert!(
            TypeOps::fit_to_declared(too_big, &TypeKind::Array(Box::new(TypeKind::UInt8))).is_err()
        );
    }

    #[test]
    fn the_stable_types_keep_their_old_permissive_behaviour() {
        // `цел` и `вещ` (и их синонимы `цел_64`/`вещ_64`) стабильны с КуМир 2:
        // в `цел x` можно положить `2.5`, и это не должно стать ошибкой.
        for stable in [TypeKind::Int64, TypeKind::Float64] {
            assert!(!TypeOps::is_sized_numeric(&stable), "{stable:?}");
            let kept = TypeOps::fit_to_declared(Value::float(2.5), &stable).unwrap();
            assert_eq!(kept, Value::float(2.5));
        }
    }

    #[test]
    fn a_declared_width_does_not_touch_a_non_numeric_value() {
        let text = Value::string("привет");
        assert_eq!(
            TypeOps::fit_to_declared(text.clone(), &TypeKind::Int8).unwrap(),
            text
        );
    }

    #[test]
    fn the_extended_real_width_is_declared_but_not_guarded() {
        // `вещ_128` объявляется (укладка его знает)…
        assert!(TypeOps::is_sized_numeric(&TypeKind::Float128));
        // …но при присваивании не охраняется: F128 возникает у переменной сам,
        // из деления и степени, и запирать её в этой «ширине» нельзя.
        assert!(!TypeOps::has_declared_width(&TypeKind::Float128));
    }

    // -----------------------------------------------------------------------
    //         Программы целиком
    // -----------------------------------------------------------------------

    #[test]
    fn a_declaration_beyond_the_range_stops_the_program() {
        let (kind, message) = run(&program("  цел_8 x := 200\n  вывод x")).unwrap_err();
        assert_eq!(kind, RuntimeErrorKind::Overflow);
        assert!(message.contains("цел_8"), "{message}");
        assert!(message.contains("от -128 до 127"), "{message}");
    }

    #[test]
    fn a_declaration_inside_the_range_keeps_the_declared_width() {
        let out = run(&program(
            "  цел_8 x := 100\n  вывод x\n  вывод x это цел_8\n  вывод x это цел",
        ))
        .unwrap();
        assert!(out.contains("100"), "{out}");
        // `это` спрашивает о подтипе: цел_8 годится там, где ждут цел.
        assert_eq!(out.matches("да").count(), 2, "{out}");
    }

    #[test]
    fn a_variable_of_declared_width_does_not_widen_on_assignment() {
        // Арифметика расширяет РЕЗУЛЬТАТ (254 печатается верно),
        // но переменная своей объявленной ширины не меняет.
        let out = run(&program("  цел_8 x := 127\n  вывод x + x")).unwrap();
        assert!(out.contains("254"), "{out}");

        let (kind, message) = run(&program("  цел_8 x := 127\n  x := x + x")).unwrap_err();
        assert_eq!(kind, RuntimeErrorKind::Overflow);
        assert!(message.contains("цел_8"), "{message}");
    }

    #[test]
    fn an_unsigned_variable_has_no_predecessor_of_zero() {
        let (kind, message) = run(&program("  нат x := 0\n  x := x - 1")).unwrap_err();
        assert_eq!(kind, RuntimeErrorKind::Overflow);
        assert!(message.contains("нат"), "{message}");
    }

    #[test]
    fn a_fractional_initial_value_is_not_silently_truncated() {
        let (kind, message) = run(&program("  цел_8 x := 2.5")).unwrap_err();
        assert_eq!(kind, RuntimeErrorKind::TypeMismatch);
        assert!(message.contains("не целое"), "{message}");
    }

    #[test]
    fn a_declaration_without_an_initial_value_gives_zero_of_that_width() {
        let out = run(&program(
            "  цел_8 x\n  вывод x\n  вывод x это цел_8\n  вещ_32 d\n  вывод d это вещ_32",
        ))
        .unwrap();
        assert!(out.contains('0'), "{out}");
        assert_eq!(out.matches("да").count(), 2, "{out}");
    }

    #[test]
    fn a_table_element_of_declared_width_is_guarded_on_write() {
        let (kind, message) =
            run(&program("  таб нат_8 t := [1, 2, 3]\n  t[0] := 256")).unwrap_err();
        assert_eq!(kind, RuntimeErrorKind::Overflow);
        assert!(message.contains("нат_8"), "{message}");
    }

    #[test]
    fn a_sized_type_works_as_a_parameter_and_as_a_result() {
        let out = run("алг цел_8 удвоить(цел_8 v)\nнач\n  знач := (v * 2) как цел_8\nкон\nалг главный\nнач\n  вывод удвоить(50)\nкон\n")
            .unwrap();
        assert!(out.contains("100"), "{out}");
    }

    #[test]
    fn sized_numeric_program_preserves_boundaries() {
        let out = run(include_str!("../../../../examples/set/widths.kum")).unwrap();
        assert_eq!(out.trim(), concat!(
            "-128 32767 2147483647 9223372036854775807 170141183460469231731687303715884105727\n",
            "255 65535 4294967295 18446744073709551615 340282366920938463463374607431768211455\n",
            "1.25 9007199254740993\n18446744073709551614 256 1\n-127\n",
            "-170141183460469231731687303715884105728 42 2.5 32767\n18446744073709551615 10 63\n"
        ).trim());
        for (kind, invalid) in [
            ("цел_128", "170141183460469231731687303715884105728"),
            ("нат_64", "18446744073709551616"),
            ("нат_8", "-1"),
        ] {
            assert!(run(&program(&format!("{kind} число := 0\nчисло := {invalid}"))).is_err());
        }
    }
}
