//! Console display rendering.
//!
//! Layout: header bar, main area, input line, key hints bar. The main area
//! contains output and (if not hidden) a right panel showing variables and
//! algorithms together, not alternating: no need to switch to see both.
//!
//! Borders are rounded and muted; focus goes to content — in the console you
//! watch the output, not the frame.

use ratatui::prelude::*;
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, Padding, Paragraph, Scrollbar,
    ScrollbarOrientation, ScrollbarState, Wrap,
};
use shared::types::Value;

use super::repl::{Panel, ReplApp};
use super::syntax;
use super::theme;

/// Side panel width. Enough for variable name and short value.
const PANEL_WIDTH: u16 = 32;
/// Below this width, the side panel would eat the output — it hides itself.
const MIN_WIDTH_FOR_PANEL: u16 = 76;

pub(crate) fn draw(frame: &mut Frame, app: &ReplApp) {
    if frame.area().height < 6 || frame.area().width < 20 {
        frame.render_widget(Paragraph::new("Кумир 3 · 20×6"), frame.area());
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1), // header bar
        Constraint::Min(0),    // output and panel
        Constraint::Length(3), // input
        Constraint::Length(1), // key hints bar
    ])
    .split(frame.area());

    header(frame, rows[0], app);
    dashboard(frame, rows[1], app);

    let show_panel =
        app.panel() != Panel::Hidden && rows[2].height >= 7 && rows[2].width >= MIN_WIDTH_FOR_PANEL;
    let body = if show_panel {
        Layout::horizontal([Constraint::Min(30), Constraint::Length(PANEL_WIDTH)]).split(rows[2])
    } else {
        Layout::horizontal([Constraint::Percentage(100)]).split(rows[2])
    };

    output(frame, body[0], app);
    if show_panel {
        side_panel(frame, body[1], app);
    }

    input(frame, rows[3], app);
    keys(frame, rows[4], app);

    if app.help_visible() {
        help(frame, app.help_offset);
    }
}

/// Rounded border with padding and title.
fn panel_block(title: &str, active: bool) -> Block<'_> {
    Block::default()
        .title(Span::styled(format!(" {title} "), theme::title(active)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border(active))
        .padding(Padding::horizontal(1))
}

// ---------------------------------------------------------------------------
//                            HEADER BAR
// ---------------------------------------------------------------------------

fn header(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let mut left = vec![
        Span::styled(
            " Кумир 3 ",
            Style::default()
                .fg(Color::Black)
                .bg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "  {}",
                app.file
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or("REPL".into())
            ),
            theme::key_hint(),
        ),
    ];
    if app.debug() {
        left.push(Span::styled(
            "  ·  отладка",
            Style::default().fg(theme::WARN),
        ));
    }

    // Right side: changing info — what is defined and whether we await closing.
    let mut right = Vec::new();
    if app.depth() > 0 {
        right.push(Span::styled(
            format!("не закрыто: {}  ", app.depth()),
            Style::default().fg(theme::WARN),
        ));
    }
    if area.width < 56 {
        frame.render_widget(Line::from(left), area);
        return;
    }
    let env = app.interpreter_env();
    right.push(Span::styled(
        format!(
            "перем.: {}   алг.: {} ",
            env.globals_snapshot().len(),
            env.algorithm_names().len()
        ),
        Style::default().fg(theme::MUTED),
    ));

    let columns =
        Layout::horizontal([Constraint::Min(10), Constraint::Length(width_of(&right))]).split(area);
    frame.render_widget(Line::from(left), columns[0]);
    frame.render_widget(Line::from(right).alignment(Alignment::Right), columns[1]);
}

fn width_of(spans: &[Span]) -> u16 {
    spans
        .iter()
        .map(|s| s.content.chars().count() as u16)
        .sum::<u16>()
}

// ---------------------------------------------------------------------------
//                                 OUTPUT
// ---------------------------------------------------------------------------

fn output(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let scrolled = app.scroll_back() > 0;
    let title = if scrolled {
        "Вывод (прокручен)"
    } else {
        "Вывод"
    };
    let block = panel_block(title, !scrolled);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let lines = app.output();
    if lines.is_empty() {
        frame.render_widget(welcome(), inner);
        return;
    }

    let visible = inner.height as usize;
    let total = lines.len();
    // Show tail: scrolling counts from the end, so new lines appear immediately.
    let end = total.saturating_sub(app.scroll_back());
    let start = end.saturating_sub(visible);

    let items: Vec<ListItem> = lines[start..end]
        .iter()
        .map(|line| ListItem::new(line.to_styled_line()))
        .collect();
    frame.render_widget(List::new(items), inner);

    if total > visible {
        let mut state = ScrollbarState::new(total).position(start);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .thumb_style(Style::default().fg(theme::MUTED))
                .track_symbol(None)
                .begin_symbol(None)
                .end_symbol(None),
            area.inner(Margin {
                horizontal: 0,
                vertical: 1,
            }),
            &mut state,
        );
    }
}

/// Empty screen is not empty: it shows where to start.
fn dashboard(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let b = &app.builds;
    let s = &app.stats;
    let mut items = Vec::new();
    if b.busy() {
        items.push(Span::styled(
            format!(" ● Сборка {:.1} с ", b.elapsed().as_secs_f64()),
            Style::default().fg(theme::WARN),
        ));
    }
    items.extend([
        Span::styled(format!(" ▶ {} ", s.runs), Style::default().fg(theme::OK)),
        Span::styled(
            format!(" {:.2?} ", s.last),
            Style::default().fg(theme::BUILTIN),
        ),
        Span::styled(
            format!(" Ошибки {} ", s.errors + b.errors),
            Style::default().fg(if s.errors + b.errors == 0 {
                theme::MUTED
            } else {
                theme::ERROR
            }),
        ),
        Span::styled(format!(" Вывод {} Б ", s.bytes), theme::key_label()),
        Span::styled(
            format!(" Сборки {} · O{} ", b.count, app.level),
            theme::key_hint(),
        ),
    ]);
    if let Some(bytes) = b.bytes {
        items.push(Span::styled(
            format!(" {:.2?} · {} Б", b.last, bytes),
            Style::default().fg(theme::OK),
        ))
    }
    frame.render_widget(Line::from(items), area);
}
fn welcome<'a>() -> Paragraph<'a> {
    let mut lines = vec![
        Line::styled("  Быстрый старт", theme::key_hint()),
        Line::raw(""),
    ];
    for (cmd, desc) in [
        ("вывод 2 + 3", "выполнить строку"),
        (".save demo.kum", "сохранить ввод"),
        (".open demo.kum", "выбрать без запуска"),
        ("F5  /  F6", "запустить / собрать"),
        ("F7", "собрать и запустить"),
        ("F8", "статистика сеанса"),
        ("Tab", "дополнить имя"),
    ] {
        lines.push(Line::from(vec![
            Span::styled(format!("  {cmd:<17}"), Style::default().fg(theme::BUILTIN)),
            Span::raw(desc),
        ]));
    }
    Paragraph::new(lines)
}

fn side_panel(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let env = app.interpreter_env();
    let variables = env.globals_snapshot();
    let algorithms = env.algorithm_names();

    // Переменные меняются чаще и заслуживают больше места, но алгоритмам
    // всегда остаётся видимый минимум.
    let rows = Layout::vertical([
        Constraint::Min(4),
        Constraint::Length(algorithms_height(algorithms.len(), area.height)),
    ])
    .split(area);

    let block = panel_block("Переменные", false);
    let inner = block.inner(rows[0]);
    frame.render_widget(block, rows[0]);

    let lines: Vec<Line> = if variables.is_empty() {
        vec![Line::from(Span::styled(
            "пока ничего не объявлено",
            Style::default().fg(theme::MUTED),
        ))]
    } else {
        variables
            .iter()
            .map(|(name, value, is_const)| {
                let name_style = if *is_const {
                    Style::default()
                        .fg(theme::TYPE)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                Line::from(vec![
                    Span::styled(name.clone(), name_style),
                    Span::styled(" = ", Style::default().fg(theme::MUTED)),
                    Span::styled(
                        short_value(value, inner.width),
                        Style::default().fg(theme::OK),
                    ),
                ])
            })
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), inner);

    let block = panel_block("Алгоритмы", false);
    let inner = block.inner(rows[1]);
    frame.render_widget(block, rows[1]);

    let lines: Vec<Line> = if algorithms.is_empty() {
        vec![Line::from(Span::styled(
            "не объявлены",
            Style::default().fg(theme::MUTED),
        ))]
    } else {
        algorithms
            .iter()
            .map(|name| {
                Line::from(Span::styled(
                    name.clone(),
                    Style::default().fg(theme::BUILTIN),
                ))
            })
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Высота нижней части колонки: по содержимому, но не больше половины.
fn algorithms_height(count: usize, available: u16) -> u16 {
    let needed = count.max(1) as u16 + 2; // строки плюс рамка
    needed.min(available / 2).max(3)
}

/// Значение для колонки: длинное обрезается по её ширине.
fn short_value(value: &Value, width: u16) -> String {
    // Из ширины вычитается место под имя и знак равенства.
    let budget = width.saturating_sub(12).max(6) as usize;
    let text = value.to_string();
    if text.chars().count() > budget {
        let head: String = text.chars().take(budget.saturating_sub(1)).collect();
        format!("{head}…")
    } else {
        text
    }
}

// ---------------------------------------------------------------------------
//                                  ВВОД
// ---------------------------------------------------------------------------

fn input(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let continued = app.depth() > 0;
    let (prompt, color, title) = if continued {
        ("   ⋮ ", theme::WARN, "Продолжение")
    } else {
        (" › ", theme::OK, "Ввод")
    };

    let block = Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(color),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut spans = vec![Span::styled(
        prompt,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )];
    spans.extend(syntax::highlight(&app.input_text()));
    if inner.is_empty() {
        return;
    }
    let text = app.input_text();
    let col = Line::raw(text.chars().take(app.input_cursor()).collect::<String>()).width()
        + Line::raw(prompt).width();
    let offset = (col + 1).saturating_sub(inner.width as usize);
    frame.render_widget(
        Paragraph::new(Line::from(spans)).scroll((0, offset as u16)),
        inner,
    );

    frame.set_cursor_position((inner.x + (col - offset) as u16, inner.y));
}

// ---------------------------------------------------------------------------
//                             ПОЛОСА КЛАВИШ
// ---------------------------------------------------------------------------

fn keys(frame: &mut Frame, area: Rect, app: &ReplApp) {
    let panel_label = if app.panel() == Panel::Hidden {
        "панель"
    } else {
        "скрыть"
    };
    let keys = [
        ("F1", "помощь"),
        ("F4", "синтаксис"),
        ("F5", "запуск"),
        ("F6", "сборка"),
        ("F7", "нативно"),
        ("F8", "итоги"),
        ("^D", "выход"),
        ("F2", panel_label),
        ("Tab", "дополнить"),
        ("^L", "очистить"),
        ("^C", "прервать"),
    ];

    let mut spans = Vec::new();
    for (key, label) in keys {
        if width_of(&spans) as usize + key.len() + label.chars().count() + 3 > area.width as usize {
            break;
        }
        spans.push(Span::styled(format!(" {key} "), theme::key_hint()));
        spans.push(Span::styled(format!("{label} ",), theme::key_label()));
    }
    frame.render_widget(Line::from(spans), area);
}

// ---------------------------------------------------------------------------
//                                 ПОМОЩЬ
// ---------------------------------------------------------------------------

fn help(frame: &mut Frame, offset: usize) {
    let area = centered(70, 30, frame.area());
    frame.render_widget(Clear, area);

    let block = Block::default()
        .title(Span::styled(" Помощь ", theme::title(true)))
        .title_bottom(Span::styled(
            " ↑ ↓ прокрутка · Esc закрыть ",
            Style::default().fg(theme::MUTED),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border(true))
        .padding(Padding::horizontal(1));

    let section = |t: &str| {
        Line::from(Span::styled(
            t.to_string(),
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ))
    };
    let row = |k: &str, v: &str| {
        Line::from(vec![
            Span::styled(format!("{k:<16}"), theme::key_hint()),
            Span::raw(v.to_string()),
        ])
    };

    let text = vec![
        section("Программа"),
        row(".open файл", "выбрать без запуска"),
        row(".save файл", "сохранить ввод в новый .kum"),
        row("F4  .check", "проверить синтаксис"),
        row("F7  .native", "собрать и запустить"),
        row(".opt 0..3", "уровень оптимизации"),
        row("F5  .run", "выполнить выбранный файл"),
        row("F6  .compile", "собрать рядом с исходником"),
        row("F8  .stats", "показать статистику"),
        section("Клавиши"),
        row("F1", "эта справка"),
        row("F2", "показать или скрыть боковую колонку"),
        row("Tab", "дополнить имя; ещё раз — следующий вариант"),
        row("↑ ↓", "история ввода"),
        row("Ctrl+← →", "перемещение по словам"),
        row("Ctrl+W U K", "удалить слово · до начала · до конца"),
        row("PgUp PgDn", "прокрутка вывода"),
        row("Ctrl+C", "прервать незакрытую конструкцию"),
        row("Ctrl+L", "очистить вывод"),
        row("Ctrl+D", "выход"),
        Line::raw(""),
        section("Команды"),
        row(".очистить", "убрать вывод; объявленное сохраняется"),
        row(".сброс", "забыть переменные и алгоритмы"),
        row(".загрузить ф", "выполнить файл .kum"),
        row(".отладка", "включить или выключить отладку"),
        row(".выход", "выход"),
    ];

    let offset = offset.min(text.len().saturating_sub(1));
    frame.render_widget(
        Paragraph::new(text.into_iter().skip(offset).collect::<Vec<_>>())
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

/// Прямоугольник заданного размера по центру экрана.
fn centered(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::types::Number;

    #[test]
    fn dlinnoe_znachenie_obrezaetsya_po_shirine_kolonki() {
        let long = Value::String("а".repeat(100));
        let shown = short_value(&long, PANEL_WIDTH);
        assert!(shown.chars().count() <= PANEL_WIDTH as usize);
        assert!(shown.ends_with('…'), "обрезка должна быть видна");
    }

    #[test]
    fn korotkoe_znachenie_ne_trogaetsya() {
        let value = Value::Number(Number::I64(42));
        assert_eq!(short_value(&value, PANEL_WIDTH), "42");
    }

    #[test]
    fn vysota_spiska_algoritmov_ostavlyaet_mesto_peremennym() {
        // Много алгоритмов не должны отобрать больше половины колонки.
        assert!(algorithms_height(100, 20) <= 10);
        // И даже без алгоритмов остаётся видимая рамка.
        assert!(algorithms_height(0, 20) >= 3);
    }
}
