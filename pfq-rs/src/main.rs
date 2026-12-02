use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use pfq_rs::app::App;
use pfq_rs::ui;
use pfq_rs::vault::Vault;

const USAGE: &str = "\
pfq-rs — pfq on a single Loro file

usage:
  pfq-rs [FILE.loro]          open the TUI (default: pfq.loro, created on first change)
  pfq-rs FILE.loro --print    print the home view and exit
";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return Ok(());
    }
    let print = args.iter().any(|a| a == "--print");
    let path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("pfq.loro"));

    let (vault, report) = Vault::open(&path)?;
    let mut app = App::new(vault, report);

    if print {
        println!("{}", ui::render_to_text(&app));
        return Ok(());
    }

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<()> {
    const POLL: Duration = Duration::from_millis(700);
    let mut last_poll = Instant::now();
    while !app.quit {
        terminal.draw(|f| ui::draw(f, app))?;
        let wait = POLL.saturating_sub(last_poll.elapsed());
        if event::poll(wait)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            app.on_key(key);
        }
        if last_poll.elapsed() >= POLL {
            app.tick();
            last_poll = Instant::now();
        }
    }
    Ok(())
}
