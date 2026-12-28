//! Kumir 3 Parser — Type Parsing
//!
//! [STABLE] Parses type annotations in declarations, parameters,
//! return types, casts, and generic arguments.
//!
//! ## Architecture
//!
//! ```text
//! Type grammar (EBNF-ish):
//!
//!   type          = builtin_type | composite_type | function_type | custom_type
//!   builtin_type  = "цел" | "вещ" | "лог" | "сим" | "лит" | "авто" | "пусто"
//!                 | sized_numeric
//!   sized_numeric = "цел_8" | "цел_16" | "цел_32" | "цел_64" | "цел_128"
//!                 | "нат" | "нат_8" | "нат_16" | "нат_32" | "нат_64" | "нат_128"
//!                 | "вещ_32" | "вещ_64" | "вещ_128"
//!   composite_type = array_type | pointer_type | optional_type | result_type
//!   array_type    = "таб" type?
//!   pointer_type  = "указатель" type?
//!   optional_type = "необязательно" ("<" type ">" | type)
//!   result_type   = "результат" "<" type "," type ">"
//!   function_type = "(" type_list? ")" "->" type
//!   custom_type   = ident type_args?
//!   type_args     = "<" type ("," type)* ">"
//! ```
//!
//! ## Token → TypeKind Mapping
//!
//! | Token          | TypeKind       | Note                       |
//! |----------------|----------------|----------------------------|
//! | `IntType`      | `Int64`        | Default integer width      |
//! | `FloatType`    | `Float64`      | Default float width        |
//! | `цел_8` … `вещ_128` | `Int8` … `Float128` | Sized numeric spellings (§ 3.1) |
//! | `BoolType`     | `Bool`         |                            |
//! | `CharType`     | `Char`         |                            |
//! | `StringType`   | `String`       |                            |
//! | `AutoType`     | `Auto`         | Type inference placeholder |
//! | `AnyType`      | `Any`          | Dynamic/any (top) type     |
//! | `NoneType`     | `Null`         | Absence-of-value type      |
//! | `ArrayType`    | `Array(elem)`  | Element type follows       |
//! | `PointerType`  | `Pointer(t)`   | Pointee type follows       |
//! | `OptionalType` | `Option(t)`    | Inner type follows         |
//! | identifier     | `Object(name)` | User-defined / class type  |

use super::core::Parser;
use super::error::{ParseError, ParseResult};
use crate::types::{Token, TypeKind};

// =============================================================================
//         SECTION: SIZED NUMERIC TYPE SPELLINGS (KITE 2 § 3.1)
// =============================================================================

/// [KITE 2 § 3.1] `TypeKind` для написания размерного числового типа.
///
/// ## Почему это не ключевые слова
///
/// Написания `цел_8` … `вещ_128` **не** внесены в `KEYWORDS` (`shared/build.rs`)
/// и остаются обычными идентификаторами. Ключевое слово — это новый вариант
/// `Token`, а каждый такой вариант надо перечислить ещё в четырёх местах разбора
/// (`parse_stmt`, `at_stmt_start`, `at_decl_start`, разбор глобальных
/// объявлений и объявлений модуля). Тринадцать новых лексем размножились бы по
/// пятидесяти строкам сопоставления, и ни одна из них не дала бы языку ничего,
/// чего не даёт эта таблица: тип узнаётся по написанию ровно там, где разбирается
/// тип. Побочная выгода — совместимость: программа, где `нат` было именем
/// переменной, продолжает разбираться.
///
/// ## Почему нет английских синонимов
///
/// `Int8`, `UInt64`, `Float32` — обычные по виду имена классов, и объявление
/// `класс Float32` перестало бы быть возможным. KITE 2 § 2 прямо говорит, что
/// столбец «En» — «устойчивое англоязычное имя дескриптора, применяемое в
/// **других документах серии**», то есть имя для текста спецификаций, а не
/// запись в программе. Английские синонимы есть только у тех типов, где они
/// были в КуМир 2 (`int`, `float`), и расширять этот список без нужды незачем.
fn sized_numeric_type(name: &str) -> Option<TypeKind> {
    Some(match name {
        "цел_8" => TypeKind::Int8,
        "цел_16" => TypeKind::Int16,
        "цел_32" => TypeKind::Int32,
        // `цел_64` — синоним `цел`, `вещ_64` — синоним `вещ`.
        "цел_64" => TypeKind::Int64,
        "цел_128" => TypeKind::Int128,
        "нат" | "нат_64" => TypeKind::UInt64,
        "нат_8" => TypeKind::UInt8,
        "нат_16" => TypeKind::UInt16,
        "нат_32" => TypeKind::UInt32,
        "нат_128" => TypeKind::UInt128,
        "вещ_32" => TypeKind::Float32,
        "вещ_64" => TypeKind::Float64,
        "вещ_128" => TypeKind::Float128,
        _ => return None,
    })
}

impl Parser {
    // =========================================================================
    //         SECTION: BUILTIN TYPE PARSING
    // =========================================================================

    /// Attempts to parse a **builtin** type keyword.
    ///
    /// Returns `None` if the current token is not a type keyword.
    /// Does **not** recognise identifiers as types — use
    /// [`Self::try_parse_type_with_custom`] for that.
    pub fn try_parse_type(&mut self) -> Option<TypeKind> {
        // Размерные числовые типы идут первыми: они записываются как обычные
        // имена (`цел_8`), и без этой проверки они достались бы
        // `try_parse_custom_type` как имя пользовательского типа.
        if let Some(kind) = self.try_parse_sized_numeric_type() {
            return Some(kind);
        }

        let kind = match self.peek() {
            // Scalar builtins
            Token::IntType => TypeKind::Int64,
            Token::FloatType => TypeKind::Float64,
            Token::BoolType => TypeKind::Bool,
            Token::CharType => TypeKind::Char,
            Token::StringType => TypeKind::String,
            Token::AutoType => TypeKind::Auto,
            Token::AnyType => TypeKind::Any,
            Token::NoneType => TypeKind::Null,

            // Composite builtins (consume keyword, then recurse for inner type)
            Token::ArrayType => {
                self.advance();
                let elem = if self.check(&Token::LParen) {
                    self.try_parse(|p| p.parse_function_type())
                } else {
                    self.try_parse_type()
                }
                .unwrap_or(TypeKind::Auto);
                return Some(TypeKind::Array(Box::new(elem)));
            }

            Token::PointerType => {
                self.advance();
                let pointee = self.try_parse_type().unwrap_or(TypeKind::Auto);
                return Some(TypeKind::Pointer(Box::new(pointee)));
            }

            Token::OptionalType => {
                self.advance();
                return Some(self.parse_optional_inner());
            }

            _ => return None,
        };

        self.advance();
        Some(kind)
    }

    /// [KITE 2 § 3.1] Разбирает написание размерного числового типа.
    ///
    /// Возвращает `None`, если текущая лексема — не одно из этих написаний;
    /// тогда разбор типа идёт обычным путём.
    fn try_parse_sized_numeric_type(&mut self) -> Option<TypeKind> {
        let name = match self.peek() {
            Token::Ident(s)
            | Token::TypeIdent(s)
            | Token::VarIdent(s)
            | Token::FuncIdent(s)
            | Token::ClassIdent(s) => s.as_str(),
            _ => return None,
        };
        // Заимствование лексемы кончается здесь: `kind` уже свой.
        let kind = sized_numeric_type(name)?;
        self.advance();
        Some(kind)
    }

    /// Parses the inner type of an optional/result wrapper.
    ///
    /// Supports both `Необязательно<T>` and `Необязательно T` syntaxes.
    fn parse_optional_inner(&mut self) -> TypeKind {
        // Generic bracket syntax: Необязательно<T>
        if self.match_token(&Token::Less) {
            if let Some(inner) = self.try_parse_type_with_custom() {
                let _ = self.match_token(&Token::Greater);
                return TypeKind::option(inner);
            }
            // Failed to parse inner type — fallback to Auto
            return TypeKind::option(TypeKind::Auto);
        }
        // Space syntax: Необязательно T
        let inner = self.try_parse_type().unwrap_or(TypeKind::Auto);
        TypeKind::option(inner)
    }

    // =========================================================================
    //         SECTION: FULL TYPE PARSING (builtins + custom)
    // =========================================================================

    /// Attempts to parse any type: builtin, function, or user-defined.
    ///
    /// Returns `None` if the current token cannot begin a type expression.
    pub fn try_parse_type_with_custom(&mut self) -> Option<TypeKind> {
        // 1. Function type: (T1, T2) -> R
        if self.check(&Token::LParen)
            && let Some(ft) = self.try_parse(|p| p.parse_function_type())
        {
            return Some(ft);
        }

        // 2. Builtin types
        if let Some(t) = self.try_parse_type() {
            return Some(t);
        }

        // 3. User-defined type (class, enum, generic)
        self.try_parse_custom_type()
    }

    /// Parses a user-defined type: identifier with optional generic args.
    ///
    /// Examples: `Точка`, `Список<цел>`, `Словарь<лит, цел>`.
    fn try_parse_custom_type(&mut self) -> Option<TypeKind> {
        let name = match self.peek() {
            Token::Ident(s)
            | Token::TypeIdent(s)
            | Token::ClassIdent(s)
            | Token::VarIdent(s)
            | Token::FuncIdent(s)
            | Token::NamespaceIdent(s) => s.clone(),
            _ => return None,
        };
        self.advance();

        // Generic arguments: Тип<A, B>
        if self.match_token(&Token::Less) {
            let type_args = self.parse_generic_args();
            if !type_args.is_empty() {
                return Some(TypeKind::Generic { name, type_args });
            }
        }

        Some(TypeKind::Object(name))
    }

    /// Parses comma-separated type arguments inside `<...>`.
    ///
    /// Handles nested `<>` via depth tracking.  Returns the parsed
    /// types (may be empty if parsing fails).
    fn parse_generic_args(&mut self) -> Vec<TypeKind> {
        let mut args = Vec::new();
        let mut depth = 1u32;

        // Try to parse proper type args
        loop {
            if self.is_eof() || depth == 0 {
                break;
            }

            // Check for closing `>`
            if self.check(&Token::Greater) {
                depth -= 1;
                if depth == 0 {
                    self.advance();
                    break;
                }
            }

            // Try to parse a type argument
            if let Some(t) = self.try_parse_type_with_custom() {
                args.push(t);
            } else {
                // Skip unknown tokens inside <...>
                match self.peek() {
                    Token::Less => {
                        depth += 1;
                        self.advance();
                    }
                    Token::Greater => {
                        depth -= 1;
                        self.advance();
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {
                        self.advance();
                    }
                }
                continue;
            }

            // Separator or end
            if !self.match_token(&Token::Comma) {
                // Expect closing >
                if self.check(&Token::Greater) {
                    self.advance();
                    break;
                }
                // Broken generic — skip to >
                self.skip_until(|t| matches!(t, Token::Greater | Token::Newline | Token::EOF));
                let _ = self.match_token(&Token::Greater);
                break;
            }
        }

        args
    }

    // =========================================================================
    //         SECTION: REQUIRED TYPE PARSING
    // =========================================================================

    /// Parses a type expression (required — returns error if absent).
    ///
    /// Recognises builtins, function types, and user-defined types.
    pub fn parse_type(&mut self) -> ParseResult<TypeKind> {
        self.try_parse_type_with_custom()
            .ok_or_else(|| ParseError::expected_type(self.span()).into())
    }

    // =========================================================================
    //         SECTION: FUNCTION TYPE
    // =========================================================================

    /// Parses a function type: `(T1, T2) -> R`.
    ///
    /// Called speculatively via `try_parse()` — safe to fail.
    fn parse_function_type(&mut self) -> ParseResult<TypeKind> {
        self.expect(&Token::LParen, "(")?;
        let params = self.comma_sep(&Token::RParen, |p| p.parse_type())?;
        self.expect(&Token::RParen, ")")?;
        self.expect(&Token::Arrow, "->")?;
        let result = self.parse_type()?;
        Ok(TypeKind::Function {
            params,
            result: Some(Box::new(result)),
        })
    }

    // =========================================================================
    //         SECTION: TYPE START PREDICATES
    // =========================================================================

    /// `true` if the current token is a builtin type keyword.
    ///
    /// Includes the sized numeric spellings (`цел_8`, `нат`, `вещ_32`, …):
    /// they are lexed as identifiers, but [`Self::try_parse_type`] accepts them,
    /// and the predicate must agree with the parser it describes.
    #[inline]
    pub fn is_type_start(&self) -> bool {
        if let Token::Ident(s)
        | Token::TypeIdent(s)
        | Token::VarIdent(s)
        | Token::FuncIdent(s)
        | Token::ClassIdent(s) = self.peek()
            && sized_numeric_type(s).is_some()
        {
            return true;
        }
        matches!(
            self.peek(),
            Token::IntType
                | Token::FloatType
                | Token::BoolType
                | Token::CharType
                | Token::StringType
                | Token::ArrayType
                | Token::AutoType
                | Token::AnyType
                | Token::PointerType
                | Token::OptionalType
                | Token::NoneType
        )
    }

    /// `true` if the current token can begin any type (builtin or custom).
    #[inline]
    pub fn is_type_start_with_custom(&self) -> bool {
        self.is_type_start() || self.is_ident() || self.check(&Token::LParen)
    }

    /// [KITE 2 § 3.1] `true`, если здесь начинается объявление переменной
    /// размерного числового типа: `цел_8 x`, `нат y`, `вещ_32 доля`.
    ///
    /// Второе условие — имя вслед за типом — обязательно. Без него одинокое
    /// `нат` в позиции инструкции перестало бы быть обращением к переменной
    /// или алгоритму с таким именем, и совместимость, которую даёт разбор
    /// этих написаний как идентификаторов, была бы потеряна.
    ///
    /// Живёт здесь, а не в разборе инструкций: таблица написаний одна, и
    /// предикаты о ней должны стоять рядом с ней.
    #[inline]
    pub fn at_sized_numeric_decl(&self) -> bool {
        let is_sized = matches!(
            self.peek(),
            Token::Ident(s)
            | Token::TypeIdent(s)
            | Token::VarIdent(s)
            | Token::FuncIdent(s)
            | Token::ClassIdent(s) if sized_numeric_type(s).is_some()
        );
        is_sized
            && matches!(
                self.peek_n(1),
                Token::Ident(_)
                    | Token::TypeIdent(_)
                    | Token::VarIdent(_)
                    | Token::FuncIdent(_)
                    | Token::ClassIdent(_)
            )
    }
}

// =============================================================================
//         SECTION: TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Option<TypeKind> {
        Parser::new(source).unwrap().try_parse_type()
    }

    #[test]
    fn every_sized_spelling_of_kite_2_gives_its_own_width() {
        let expected = [
            ("цел_8", TypeKind::Int8),
            ("цел_16", TypeKind::Int16),
            ("цел_32", TypeKind::Int32),
            ("цел_64", TypeKind::Int64),
            ("цел_128", TypeKind::Int128),
            ("нат", TypeKind::UInt64),
            ("нат_64", TypeKind::UInt64),
            ("нат_8", TypeKind::UInt8),
            ("нат_16", TypeKind::UInt16),
            ("нат_32", TypeKind::UInt32),
            ("нат_128", TypeKind::UInt128),
            ("вещ_32", TypeKind::Float32),
            ("вещ_64", TypeKind::Float64),
            ("вещ_128", TypeKind::Float128),
        ];
        for (spelling, kind) in expected {
            assert_eq!(parse(spelling), Some(kind.clone()), "написание {spelling}");
        }
    }

    #[test]
    fn the_synonyms_of_the_stable_types_are_the_stable_types() {
        // KITE 2 § 3.1: `цел_64` — синоним `цел`, `вещ_64` — синоним `вещ`.
        assert_eq!(parse("цел_64"), parse("цел"));
        assert_eq!(parse("вещ_64"), parse("вещ"));
    }

    #[test]
    fn a_spelling_and_its_russian_name_are_one_pair() {
        // Разбор и `russian_name` — два конца одной таблицы; если они разойдутся,
        // сообщение об ошибке начнёт называть тип не тем именем, каким его пишут.
        for kind in [
            TypeKind::Int8,
            TypeKind::Int16,
            TypeKind::Int32,
            TypeKind::Int128,
            TypeKind::UInt8,
            TypeKind::UInt16,
            TypeKind::UInt32,
            TypeKind::UInt64,
            TypeKind::UInt128,
            TypeKind::Float32,
            TypeKind::Float128,
        ] {
            let spelling = kind.russian_name();
            assert_eq!(parse(&spelling), Some(kind.clone()), "имя {spelling}");
        }
    }

    #[test]
    fn an_unknown_name_is_still_a_user_type() {
        // Правило KITE 2 § 3.1 для имён вне таблицы сохраняется.
        assert_eq!(parse("цел_7"), None);
        assert_eq!(parse("Точка"), None);
        assert_eq!(parse("нат_"), None);
    }

    #[test]
    fn function_table_element_keeps_the_full_signature() {
        assert_eq!(
            parse("таб (цел, лит) -> лог"),
            Some(TypeKind::Array(Box::new(TypeKind::Function {
                params: vec![TypeKind::Int64, TypeKind::String],
                result: Some(Box::new(TypeKind::Bool)),
            })))
        );
    }

    #[test]
    fn a_sized_element_type_of_a_table_is_recognised() {
        assert_eq!(
            parse("таб цел_8"),
            Some(TypeKind::Array(Box::new(TypeKind::Int8)))
        );
        assert_eq!(
            parse("таб таб нат_16"),
            Some(TypeKind::Array(Box::new(TypeKind::Array(Box::new(
                TypeKind::UInt16
            )))))
        );
    }

    #[test]
    fn the_type_start_predicate_agrees_with_the_parser() {
        for source in ["цел_8", "нат", "вещ_128", "цел", "таб"] {
            let p = Parser::new(source).unwrap();
            assert!(p.is_type_start(), "начало типа: {source}");
        }
        for source in ["Точка", "x", "5"] {
            let p = Parser::new(source).unwrap();
            assert!(!p.is_type_start(), "не начало типа: {source}");
        }
    }
}
