//! Info screen — shows Kumir 3 interpreter details.

use crate::terminal::{init_terminal, restore_terminal};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use std::io::Stdout;
use std::time::Duration;

pub(crate) fn run_info_tui() -> Result<(), String> {
    let mut terminal = init_terminal()?;
    let result = run_info_loop(&mut terminal);
    restore_terminal()?;
    result
}

fn run_info_loop(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<(), String> {
    loop {
        terminal.draw(draw_info).map_err(|e| e.to_string())?;

        if event::poll(Duration::from_millis(100)).map_err(|e| e.to_string())?
            && let Event::Key(key) = event::read().map_err(|e| e.to_string())?
            && key.kind == KeyEventKind::Press
        {
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => break,
                _ => {}
            }
        }
    }
    Ok(())
}

fn draw_info(frame: &mut Frame) {
    let compiler = if crate::cli::sibling("kumir3-compiler").is_ok() {
        "найден"
    } else {
        "нет рядом с TUI"
    };
    let block = Block::bordered()
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(super::theme::border(true))
        .title(" Кумир 3 · Инструменты ")
        .title_bottom(" Enter · назад ");
    let lines = vec![
        Line::styled(
            format!("  Версия {}", env!("CARGO_PKG_VERSION")),
            super::theme::key_hint(),
        ),
        Line::raw(format!(
            "  {} / {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
        Line::raw(""),
        Line::raw("  kumir3-interpreter   запуск .kum"),
        Line::raw("  kumir3-tui           консоль и диагностика"),
        Line::raw(format!("  kumir3-compiler      {compiler}")),
        Line::raw(""),
        Line::raw("  F5 запуск   F6 сборка   F8 статистика"),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(ratatui::widgets::Wrap { trim: false }),
        frame.area(),
    );
}
