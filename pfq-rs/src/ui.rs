//! Rendering — same look as the Python TUI (palette from pfq/config.py + render.py).

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row as TRow, Table, TableState};

use crate::app::{App, Input, Level, Mode, field_label};
use crate::view::{self, Role, Row, Tone};

const fn hex(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8 & 0xff) as u8, (c & 0xff) as u8)
}
const BAR: Color = hex(0x1c2733);
const FG: Color = hex(0xeaeaea);
const FG2: Color = hex(0xb4b4b4);
const DIM: Color = hex(0x808080);
const FAINT: Color = hex(0x505050);
const CURSOR_BG: Color = hex(0x2e2600);
const CURSOR_FG: Color = hex(0xf0ead0);
const ROW_BG: Color = hex(0x1b1b1b);
const KEY: Color = hex(0xf0a030);
const DONE: Color = hex(0x7ec87f);
const DISCARDED: Color = hex(0x555555);
const OVERDUE: Color = hex(0xc47a7a);
const ACTIVE: Color = hex(0x7ab8d4);
const TARGET: Color = hex(0x4fb3bf);

fn tone(t: Tone) -> Style {
    let c = match t {
        Tone::None => return Style::new(),
        Tone::Done => DONE,
        Tone::Discarded => DISCARDED,
        Tone::Target => TARGET,
        Tone::Overdue => OVERDUE,
        Tone::Active => ACTIVE,
    };
    Style::new().fg(c)
}

pub fn draw(f: &mut Frame, app: &App) {
    let prompt_h = match &app.mode {
        Mode::Normal => 0,
        Mode::Delete { .. } => 1,
        Mode::Link { matches, error, .. } => 2 + matches.len() as u16 + u16::from(error.is_some()),
        _ => 2,
    };
    let [top, table, prompt, status, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(prompt_h),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    draw_top(f, app, top);
    draw_table(f, app, table);
    draw_prompt(f, app, prompt);
    draw_status(f, app, status);
    draw_footer(f, footer);
}

fn draw_top(f: &mut Frame, app: &App, area: Rect) {
    let line = Line::from(vec![
        Span::styled(
            " p f q ",
            Style::new()
                .bg(hex(0xe8e8e8))
                .fg(hex(0x111111))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  vault: "),
        Span::raw(app.vault.path.display().to_string()),
        Span::styled("  one Loro file · rust", Style::new().fg(DIM)),
    ]);
    f.render_widget(
        Paragraph::new(line).style(Style::new().bg(BAR).fg(FG)),
        area,
    );
}

/// Description cell, as spans (port of render._desc_cell).
pub fn desc_spans(app: &App, r: &Row) -> Vec<Span<'static>> {
    let Some(id) = &r.id else {
        return vec![Span::styled("  - roots", Style::new().fg(FAINT))];
    };
    let node = app.graph.node(id).cloned().unwrap_or_default();
    let text = node.label().to_string();
    let b = if r.bullet.is_empty() {
        String::new()
    } else {
        format!("{} ", r.bullet)
    };
    let bold = Style::new().add_modifier(Modifier::BOLD);
    match r.role {
        Role::Selected => vec![Span::styled(format!("▶ {b}{text}"), bold)],
        Role::HomeRoot => vec![Span::raw("  "), Span::styled(format!("{b}{text}"), bold)],
        _ => {
            let mut spans = vec![Span::raw("  ")];
            for (seg, lvl) in view::tree_prefix(r) {
                let st = if lvl >= 2 {
                    Style::new().fg(FAINT)
                } else {
                    Style::new()
                };
                spans.push(Span::styled(seg, st));
            }
            let st = if node.is_closed() {
                Style::new().fg(DIM)
            } else if r.depth >= 2 {
                Style::new().fg(FG2)
            } else {
                Style::new().fg(FG)
            };
            let pad = if r.bullet.is_empty() { "" } else { " " };
            spans.push(Span::styled(format!("{pad}{text}"), st));
            if !r.also.is_empty() {
                spans.push(Span::styled(
                    format!("  ← {}", r.also.join(", ")),
                    Style::new().fg(FAINT),
                ));
            }
            spans
        }
    }
}

fn draw_table(f: &mut Frame, app: &App, area: Rect) {
    let rows: Vec<TRow> = app
        .rows
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let node = r.id.as_ref().and_then(|id| app.graph.node(id));
            let (pulse, pt) = node
                .map(|n| view::pulse_label(n, app.today))
                .unwrap_or_default();
            let (when, wt) = node
                .map(|n| view::when_label(n, app.today))
                .unwrap_or_default();
            let mood = node
                .and_then(|n| n.comment.as_deref())
                .and_then(|c| c.lines().next())
                .unwrap_or("");
            let mut desc = Cell::from(Line::from(desc_spans(app, r)));
            if k == app.cursor {
                desc = desc.style(Style::new().bg(CURSOR_BG).fg(CURSOR_FG));
            }
            TRow::new(vec![
                Cell::from(Span::styled(pulse, tone(pt))),
                desc,
                Cell::from(Span::styled(when, tone(wt))),
                Cell::from(Span::styled(mood.to_string(), Style::new().fg(DIM))),
            ])
        })
        .collect();
    let wide = area.width >= 90;
    let widths = if wide {
        vec![
            Constraint::Length(10),
            Constraint::Fill(3),
            Constraint::Length(16),
            Constraint::Fill(1),
        ]
    } else {
        vec![
            Constraint::Length(0),
            Constraint::Fill(1),
            Constraint::Length(14),
            Constraint::Length(0),
        ]
    };
    let header = TRow::new(["pulse", "description", "when", "mood"]).style(Style::new().fg(FAINT));
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .row_highlight_style(Style::new().bg(ROW_BG));
    let mut state = TableState::new().with_selected(Some(app.cursor));
    f.render_stateful_widget(table, area, &mut state);
}

fn input_line(input: &Input) -> Line<'static> {
    let before: String = input.chars[..input.pos].iter().collect();
    let at: String = input
        .chars
        .get(input.pos)
        .map(|c| c.to_string())
        .unwrap_or_else(|| " ".into());
    let after: String = input
        .chars
        .get(input.pos + 1..)
        .map(|s| s.iter().collect())
        .unwrap_or_default();
    Line::from(vec![
        Span::styled("› ", Style::new().fg(KEY)),
        Span::raw(before),
        Span::styled(at, Style::new().bg(CURSOR_FG).fg(hex(0x111111))),
        Span::raw(after),
    ])
}

fn draw_prompt(f: &mut Frame, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let hint = Style::new().fg(DIM);
    let q = |id: &str| format!("“{}”", app.label(id));
    let mut lines: Vec<Line> = Vec::new();
    match &app.mode {
        Mode::Normal => return,
        Mode::Delete { id } => lines.push(Line::from(vec![
            Span::styled(format!("delete {}?", q(id)), Style::new().fg(OVERDUE)),
            Span::styled("  y / n", hint),
        ])),
        Mode::Edit { id, field, input } => {
            lines.push(Line::styled(
                format!(
                    "{} of {} · enter ok · esc cancel",
                    field_label(field),
                    q(id)
                ),
                hint,
            ));
            lines.push(input_line(input));
        }
        Mode::Append { parent, input } => {
            let what = parent
                .as_deref()
                .map(|p| format!("new child of {}", q(p)))
                .unwrap_or("new root".into());
            lines.push(Line::styled(
                format!("{what} · enter ok · esc cancel"),
                hint,
            ));
            lines.push(input_line(input));
        }
        Mode::Link {
            id,
            as_parent,
            input,
            sel,
            matches,
            error,
        } => {
            let what = if *as_parent {
                "pick a parent for"
            } else {
                "pick a child for"
            };
            let other = if *as_parent { "child" } else { "parent" };
            lines.push(Line::styled(
                format!(
                    "{what} {} · tab: pick a {other} · ↑↓ · enter ok · esc cancel",
                    q(id)
                ),
                hint,
            ));
            lines.push(input_line(input));
            for (j, m) in matches.iter().enumerate() {
                let st = if j == *sel {
                    Style::new().bg(CURSOR_BG).fg(CURSOR_FG)
                } else {
                    Style::new().fg(FG2)
                };
                lines.push(Line::styled(format!("  {}", app.label(m)), st));
            }
            if let Some(e) = error {
                lines.push(Line::styled(e.clone(), Style::new().fg(OVERDUE)));
            }
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let Some((msg, level)) = &app.status else {
        return;
    };
    let color = match level {
        Level::Info => DIM,
        Level::Sync => ACTIVE,
        Level::Warn => OVERDUE,
    };
    f.render_widget(
        Paragraph::new(Span::styled(format!(" {msg}"), Style::new().fg(color))),
        area,
    );
}

const KEYS: &[(&str, &str)] = &[
    ("q", "quit"),
    ("↑↓←→ ↵ esc", "nav"),
    ("h", "home"),
    ("e", "edit"),
    ("m", "mood"),
    ("t", "target"),
    ("p", "period"),
    ("x", "done"),
    ("a", "append"),
    ("z", "link"),
    ("u", "unlink"),
    ("d", "delete"),
    ("⇧↑↓/J K", "order"),
];

fn draw_footer(f: &mut Frame, area: Rect) {
    let mut spans = Vec::new();
    for (k, label) in KEYS {
        spans.push(Span::styled(
            format!(" {k}"),
            Style::new().fg(KEY).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(format!(" {label} ")));
    }
    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::new().bg(hex(0x101010))),
        area,
    );
}

/// Plain-text rendering of the current view (for `--print` and tests).
pub fn render_to_text(app: &App) -> String {
    app.rows
        .iter()
        .map(|r| {
            desc_spans(app, r)
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
