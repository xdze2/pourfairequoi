//! App state and key handling. Everything a keystroke touches is in memory;
//! the file is written after each change and polled for changes from other devices.

use chrono::NaiveDate;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::model::{self, Graph};
use crate::vault::{MergeReport, Vault};
use crate::view::{self, Role, Row};

// ── One-line text input ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub chars: Vec<char>,
    pub pos: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        Input {
            pos: chars.len(),
            chars,
        }
    }
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }
    /// Returns true if the key was an editing key.
    fn handle(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if ctrl => {
                self.chars.drain(..self.pos);
                self.pos = 0;
            }
            KeyCode::Char('a') if ctrl => self.pos = 0,
            KeyCode::Char('e') if ctrl => self.pos = self.chars.len(),
            KeyCode::Char(c) if !ctrl => {
                self.chars.insert(self.pos, c);
                self.pos += 1;
            }
            KeyCode::Backspace if self.pos > 0 => {
                self.pos -= 1;
                self.chars.remove(self.pos);
            }
            KeyCode::Delete if self.pos < self.chars.len() => {
                self.chars.remove(self.pos);
            }
            KeyCode::Left => self.pos = self.pos.saturating_sub(1),
            KeyCode::Right => self.pos = (self.pos + 1).min(self.chars.len()),
            KeyCode::Home => self.pos = 0,
            KeyCode::End => self.pos = self.chars.len(),
            _ => return false,
        }
        true
    }
}

// ── State ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum Mode {
    Normal,
    Edit {
        id: String,
        field: &'static str,
        input: Input,
    },
    Append {
        parent: Option<String>,
        input: Input,
    },
    Link {
        id: String,
        as_parent: bool,
        input: Input,
        sel: usize,
        matches: Vec<String>,
        error: Option<String>,
    },
    Delete {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Sync,
    Warn,
}

pub struct App {
    pub vault: Vault,
    pub graph: Graph,
    pub rows: Vec<Row>,
    pub view: Option<String>,
    history: Vec<Option<String>>,
    pub cursor: usize,
    pub mode: Mode,
    pub status: Option<(String, Level)>,
    pub quit: bool,
    pub today: NaiveDate,
}

pub fn field_label(field: &str) -> &'static str {
    match field {
        "description" => "description",
        "comment" => "mood",
        "estimated_closing_date" => "target date (YYYY-MM-DD, empty clears)",
        "update_period" => "check-in every N days (empty clears)",
        _ => "value",
    }
}

impl App {
    pub fn new(vault: Vault, opened: MergeReport) -> Self {
        let mut app = App {
            graph: Graph::default(),
            rows: Vec::new(),
            view: None,
            history: Vec::new(),
            cursor: 0,
            mode: Mode::Normal,
            status: None,
            quit: false,
            today: chrono::Local::now().date_naive(),
            vault,
        };
        app.refresh();
        app.report(&opened);
        if app.status.is_none() {
            let n = app.graph.nodes.len();
            app.status = Some((
                format!("{n} nodes · saved on every change · merges what other devices write"),
                Level::Info,
            ));
        }
        app
    }

    pub fn cursor_row(&self) -> Option<&Row> {
        self.rows.get(self.cursor)
    }

    fn cursor_id(&self) -> Option<String> {
        self.cursor_row().and_then(|r| r.id.clone())
    }

    pub fn label(&self, id: &str) -> String {
        self.graph
            .node(id)
            .map(|n| n.label().to_string())
            .unwrap_or_else(|| id.to_string())
    }

    /// Rebuild graph + rows, keeping the cursor on the same node.
    pub fn refresh(&mut self) {
        let keep = self.cursor_id();
        self.graph = model::read_graph(&self.vault.doc);
        if let Some(v) = &self.view
            && self.graph.node(v).is_none()
        {
            self.status = Some((
                "the node on screen was deleted on another device".into(),
                Level::Warn,
            ));
            self.view = None;
        }
        self.rows = match &self.view {
            Some(v) => view::build_node_view(&self.graph, v),
            None => view::build_home_view(&self.graph),
        };
        if let Some(k) =
            keep.and_then(|id| self.rows.iter().position(|r| r.id.as_deref() == Some(&id)))
        {
            self.cursor = k;
        }
        self.clamp();
    }

    fn clamp(&mut self) {
        let first = usize::from(self.rows.first().is_some_and(|r| r.role == Role::Sentinel));
        let last = self.rows.len().saturating_sub(1);
        self.cursor = self.cursor.clamp(first.min(last), last);
    }

    fn report(&mut self, r: &MergeReport) {
        let mut parts = Vec::new();
        if r.merged_disk {
            parts.push("merged changes from another device".to_string());
        }
        if !r.conflict_files.is_empty() {
            parts.push(format!(
                "merged {} conflicted cop{}",
                r.conflict_files.len(),
                if r.conflict_files.len() == 1 {
                    "y"
                } else {
                    "ies"
                }
            ));
        }
        for (p, c) in &r.repaired {
            parts.push(format!(
                "the merge made a cycle — dropped the link “{}” → “{}”",
                self.label(p),
                self.label(c)
            ));
        }
        if !parts.is_empty() {
            let level = if r.repaired.is_empty() {
                Level::Sync
            } else {
                Level::Warn
            };
            self.status = Some((parts.join(" · "), level));
        }
    }

    /// After a local change: save (merging the file first) and redraw.
    fn changed(&mut self) {
        match self.vault.save() {
            Ok(r) => self.report(&r),
            Err(e) => self.status = Some((format!("save failed: {e:#}"), Level::Warn)),
        }
        self.refresh();
    }

    fn run(&mut self, f: impl FnOnce(&loro::LoroDoc) -> anyhow::Result<()>) {
        if let Err(e) = f(&self.vault.doc) {
            self.status = Some((format!("{e:#}"), Level::Warn));
        }
        self.changed();
    }

    /// Timer: pick up what a sync client wrote.
    pub fn tick(&mut self) {
        match self.vault.poll() {
            Ok(r) if !r.is_empty() => {
                self.report(&r);
                self.refresh();
            }
            Ok(_) => {}
            Err(e) => self.status = Some((format!("{e:#}"), Level::Warn)),
        }
    }

    // ── Navigation ──────────────────────────────────────────────────────────

    fn show(&mut self, view: Option<String>) {
        self.view = view;
        self.cursor = 0;
        self.refresh();
        if self.view.is_some()
            && let Some(k) = self.rows.iter().position(|r| r.role == Role::Selected)
        {
            self.cursor = k;
        }
    }

    fn navigate(&mut self, id: String) {
        self.history.push(self.view.clone());
        self.show(Some(id));
    }

    fn back(&mut self) {
        if let Some(prev) = self.history.pop() {
            self.show(prev);
        }
    }

    fn home(&mut self) {
        if self.view.is_some() {
            self.history.push(self.view.clone());
            self.show(None);
        }
    }

    // ── Keys ────────────────────────────────────────────────────────────────

    pub fn on_key(&mut self, key: KeyEvent) {
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        self.mode = match mode {
            Mode::Normal => {
                self.normal_key(key);
                return;
            }
            Mode::Delete { id } => {
                if key.code == KeyCode::Char('y') {
                    let label = self.label(&id);
                    self.run(|doc| model::delete_node(doc, &id));
                    self.status = Some((format!("deleted “{label}”"), Level::Info));
                }
                Mode::Normal
            }
            Mode::Edit {
                id,
                field,
                mut input,
            } => match key.code {
                KeyCode::Esc => Mode::Normal,
                KeyCode::Enter => {
                    let text = input.text();
                    if let Some(err) = validate(field, &text) {
                        self.status = Some((err, Level::Warn));
                        Mode::Edit { id, field, input }
                    } else {
                        if !(field == "description" && text.trim().is_empty()) {
                            self.run(|doc| model::set_field(doc, &id, field, Some(&text)));
                        }
                        Mode::Normal
                    }
                }
                _ => {
                    input.handle(key);
                    Mode::Edit { id, field, input }
                }
            },
            Mode::Append { parent, mut input } => match key.code {
                KeyCode::Esc => Mode::Normal,
                KeyCode::Enter => {
                    let text = input.text();
                    if !text.trim().is_empty() {
                        let mut new_id = None;
                        self.run(|doc| {
                            new_id = Some(model::add_node(doc, text.trim(), parent.as_deref())?);
                            Ok(())
                        });
                        if let Some(k) = new_id.and_then(|n| {
                            self.rows.iter().position(|r| r.id.as_deref() == Some(&n))
                        }) {
                            self.cursor = k;
                        }
                    }
                    Mode::Normal
                }
                _ => {
                    input.handle(key);
                    Mode::Append { parent, input }
                }
            },
            Mode::Link {
                id,
                mut as_parent,
                mut input,
                mut sel,
                mut matches,
                mut error,
            } => {
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Tab | KeyCode::BackTab => {
                        as_parent = !as_parent;
                        error = None;
                    }
                    KeyCode::Up => sel = sel.saturating_sub(1),
                    KeyCode::Down => sel = (sel + 1).min(matches.len().saturating_sub(1)),
                    KeyCode::Enter => {
                        if let Some(other) = matches.get(sel).cloned() {
                            let (p, c) = if as_parent {
                                (other, id.clone())
                            } else {
                                (id.clone(), other)
                            };
                            match model::link(&self.vault.doc, &p, &c) {
                                Ok(true) => {
                                    self.status = Some((
                                        format!(
                                            "linked “{}” → “{}”",
                                            self.label(&p),
                                            self.label(&c)
                                        ),
                                        Level::Info,
                                    ));
                                    self.changed();
                                    return;
                                }
                                Ok(false) => {
                                    error = Some("refused: that link would make a cycle".into())
                                }
                                Err(e) => error = Some(format!("{e:#}")),
                            }
                        }
                    }
                    _ => {
                        if input.handle(key) {
                            error = None;
                            sel = 0;
                            matches = self.search(&input.text(), &id);
                        }
                    }
                }
                Mode::Link {
                    id,
                    as_parent,
                    input,
                    sel,
                    matches,
                    error,
                }
            }
        };
    }

    fn normal_key(&mut self, key: KeyEvent) {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let id = self.cursor_id();
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Up if shift => self.reorder(-1),
            KeyCode::Down if shift => self.reorder(1),
            KeyCode::Char('K') => self.reorder(-1),
            KeyCode::Char('J') => self.reorder(1),
            KeyCode::Up | KeyCode::Char('k') => {
                self.cursor = self.cursor.saturating_sub(1);
                self.clamp();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor += 1;
                self.clamp();
            }
            KeyCode::PageUp => {
                self.cursor = self.cursor.saturating_sub(10);
                self.clamp();
            }
            KeyCode::PageDown => {
                self.cursor += 10;
                self.clamp();
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(id) = id.filter(|i| Some(i) != self.view.as_ref()) {
                    self.navigate(id);
                }
            }
            KeyCode::Esc | KeyCode::Left | KeyCode::Backspace => self.back(),
            KeyCode::Char('h') => self.home(),
            KeyCode::Char(c @ ('e' | 'm' | 't' | 'p')) => {
                let Some(id) = id else { return };
                let field = match c {
                    'e' => "description",
                    'm' => "comment",
                    't' => "estimated_closing_date",
                    _ => "update_period",
                };
                let current = self
                    .graph
                    .node(&id)
                    .and_then(|n| model::field_value(n, field))
                    .unwrap_or_default();
                self.mode = Mode::Edit {
                    id,
                    field,
                    input: Input::new(&current),
                };
            }
            KeyCode::Char('a') => {
                self.mode = Mode::Append {
                    parent: self.view.clone(),
                    input: Input::default(),
                };
            }
            KeyCode::Char('z') => {
                let Some(id) = id else { return };
                let matches = self.search("", &id);
                self.mode = Mode::Link {
                    id,
                    as_parent: true,
                    input: Input::default(),
                    sel: 0,
                    matches,
                    error: None,
                };
            }
            KeyCode::Char('u') => {
                // unlink the cursor row from its visible parent
                if let Some(r) = self.cursor_row().filter(|r| r.role == Role::Child).cloned()
                    && let (Some(p), Some(c)) = (r.visible_parent, r.id)
                {
                    self.status = Some((
                        format!("unlinked “{}” from “{}”", self.label(&c), self.label(&p)),
                        Level::Info,
                    ));
                    self.run(|doc| model::unlink(doc, &p, &c));
                }
            }
            KeyCode::Char('x') => {
                if let Some(id) = id {
                    self.run(|doc| model::toggle_done(doc, &id));
                }
            }
            KeyCode::Char('d') => {
                if let Some(id) = id {
                    self.mode = Mode::Delete { id };
                }
            }
            _ => {}
        }
    }

    fn reorder(&mut self, step: i32) {
        let Some(r) = self.cursor_row().filter(|r| r.role == Role::Child).cloned() else {
            return;
        };
        let (Some(p), Some(c)) = (r.visible_parent, r.id) else {
            return;
        };
        self.run(|doc| model::reorder(doc, &p, &c, step).map(|_| ()));
    }

    fn search(&self, query: &str, exclude: &str) -> Vec<String> {
        let mut scored: Vec<(i64, &String)> = self
            .graph
            .nodes
            .iter()
            .filter(|(id, _)| id.as_str() != exclude)
            .filter_map(|(id, n)| {
                view::fuzzy_score(query, n.description.as_deref().unwrap_or("")).map(|s| (s, id))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        scored
            .into_iter()
            .take(8)
            .map(|(_, id)| id.clone())
            .collect()
    }
}

fn validate(field: &str, text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    match field {
        "estimated_closing_date" if NaiveDate::parse_from_str(t, "%Y-%m-%d").is_err() => {
            Some("use YYYY-MM-DD".into())
        }
        "update_period" if t.parse::<u32>().is_err() => Some("a number of days".into()),
        _ => None,
    }
}
