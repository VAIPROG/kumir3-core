//! Kumir 3 Parser — Simple Statements
//!
//! [STABLE] Parses the single-line statement forms that need a dedicated
//! sub-parser: I/O (`ввод` / `вывод`), generator/async statements
//! (`yield`, `отложить`), ownership statements (`перемещение`,
//! `заимствовать`, `клонировать`) and `экспорт`.

use crate::parser::core::Parser;
use crate::parser::error::ParseResult;
use crate::parser::expr::{
    INTRINSIC_BORROW, INTRINSIC_BORROW_MUT, INTRINSIC_CLONE, INTRINSIC_MOVE, intrinsic_call,
};
use crate::types::{Expr, Stmt, Token, VarModifiers, YieldParam};

/// `авто <цель> := <операция> <источник>` — объявление имени со значением
/// операции владения.
fn bind_intrinsic(target: String, intrinsic: &str, source: String) -> Stmt {
    Stmt::AutoVarDecl {
        name: target,
        init: intrinsic_call(intrinsic, Expr::Variable(source)),
        modifiers: VarModifiers::default(),
    }
}

impl Parser {
    // =========================================================================
    //         SECTION: I/O
    // =========================================================================

    /// Parses `ввод x, y, z`.
    pub(super) fn parse_input(&mut self) -> ParseResult<Stmt> {
        self.expect(&Token::Input, "ввод")?;
        let mut vars = Vec::new();
        loop {
            vars.push(self.expect_ident("имя переменной")?);
            if !self.match_token(&Token::Comma) {
                break;
            }
        }
        self.expect_eol()?;
        Ok(Stmt::Input(vars))
    }

    /// Parses `вывод expr, expr, ...` or empty `вывод` (newline).
    pub(super) fn parse_output(&mut self) -> ParseResult<Stmt> {
        self.expect(&Token::Output, "вывод")?;

        // Empty output (just newline)
        if matches!(self.peek(), Token::Newline | Token::EOF | Token::Comment(_)) {
            self.expect_eol()?;
            return Ok(Stmt::Output(Vec::new()));
        }

        let exprs = self.comma_sep_until_eol(|p| p.parse_expr())?;
        self.expect_eol()?;
        Ok(Stmt::Output(exprs))
    }

    // =========================================================================
    //         SECTION: ASYNC / GENERATORS
    // =========================================================================

    /// Parses `yield expr` or `yield* expr` (delegation).
    pub(super) fn parse_yield(&mut self) -> ParseResult<Stmt> {
        self.expect(&Token::Yield, "выдать")?;

        if matches!(self.peek(), Token::Newline | Token::EOF | Token::Comment(_)) {
            self.expect_eol()?;
            return Ok(Stmt::YieldNow);
        }
        let delegate = self.match_token(&Token::Star);
        let value = self.parse_expr()?;
        self.expect_eol()?;

        Ok(Stmt::Yield(YieldParam { value, delegate }))
    }

    /// Parses `отложить нач ... кон` or `отложить stmt`.
    pub(super) fn parse_defer(&mut self) -> ParseResult<Stmt> {
        self.advance(); // consume `defer`

        if self.match_token(&Token::Begin) {
            self.skip_newlines();
            let stmts = self.parse_stmts_until(&[Token::End])?;
            self.expect(&Token::End, "кон")?;
            self.skip_newlines();
            Ok(Stmt::Block(stmts))
        } else {
            // Single deferred statement
            let stmt = self.parse_stmt()?;
            Ok(Stmt::Block(vec![stmt]))
        }
    }

    // =========================================================================
    //         SECTION: OWNERSHIP STATEMENTS (KITE 2 § 3.5)
    // =========================================================================
    //
    // Внимание: инструкционных форм `перемещение x в y`, `заимствовать x как y`
    // и `клонировать x в y` в грамматике (KITE 12 § 3.10) **нет** — там
    // перечислены только унарные операции выражения (§ 3.16). Формы ниже
    // разбирались и раньше, но исполнения у них не было («не реализовано:
    // данная инструкция»). Здесь они приведены к объявлению нового имени со
    // значением соответствующей операции — то есть к ровно тому, что в них
    // написано, — чтобы разобранное не расходилось с исполняемым.
    //
    // Правильная запись, за которой стоит грамматика:
    //     цел y := перемещение x
    //     авто r := заимствовать измен x
    //     цел y := клонировать x

    /// Parses `перемещение x в y` → `авто y := перемещение x`.
    pub(super) fn parse_move_stmt(&mut self) -> ParseResult<Stmt> {
        self.advance(); // consume `move`
        let from = self.expect_ident("имя исходной переменной")?;
        self.expect_keyword("в")?;
        let to = self.expect_ident("имя целевой переменной")?;
        self.expect_eol()?;
        Ok(bind_intrinsic(to, INTRINSIC_MOVE, from))
    }

    /// Parses `заимствовать [измен] x как y` → `авто y := заимствовать [измен] x`.
    pub(super) fn parse_borrow_stmt(&mut self) -> ParseResult<Stmt> {
        self.advance(); // consume `borrow`
        let mutable = self.match_token(&Token::Mut);
        let source = self.expect_ident("имя исходной переменной")?;
        self.expect_keyword("как")?;
        let target = self.expect_ident("имя целевой переменной")?;
        self.expect_eol()?;
        let intrinsic = if mutable {
            INTRINSIC_BORROW_MUT
        } else {
            INTRINSIC_BORROW
        };
        Ok(bind_intrinsic(target, intrinsic, source))
    }

    /// Parses `клонировать x в y` → `авто y := клонировать x`.
    pub(super) fn parse_clone_stmt(&mut self) -> ParseResult<Stmt> {
        self.advance(); // consume `clone`
        let source = self.expect_ident("имя исходной переменной")?;
        self.expect_keyword("в")?;
        let target = self.expect_ident("имя целевой переменной")?;
        self.expect_eol()?;
        Ok(bind_intrinsic(target, INTRINSIC_CLONE, source))
    }

    // =========================================================================
    //         SECTION: EXPORT
    // =========================================================================

    /// Parses `экспорт name1, name2`.
    pub(super) fn parse_export(&mut self) -> ParseResult<Stmt> {
        self.advance(); // consume `export`
        let mut names = Vec::new();
        loop {
            names.push(self.expect_ident("имя экспортируемого")?);
            if !self.match_token(&Token::Comma) {
                break;
            }
        }
        self.expect_eol()?;
        Ok(Stmt::Export { names })
    }
}
