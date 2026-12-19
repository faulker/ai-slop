//! Review TUI: ratatui interface for reviewing queued books, with state logic kept separate from rendering.

pub mod state;

use crate::google_books::GoogleBooksClient;
use crate::hardcover::HardcoverClient;
use crate::matcher::{rank, Scored};
use crate::model::BookMeta;
use crate::writer::WriteOptions;
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::backend::Backend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Row, Table, Wrap};
use ratatui::{Frame, Terminal};
use state::{write_accepted, Decision, Field, Mode, ReviewState, FIELDS};

/// Injected search function: (query, current metadata) to ranked candidates.
pub type SearchFn<'a> = dyn FnMut(&str, &BookMeta) -> Result<Vec<Scored>> + 'a;

/// What the event loop should do after a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Keep running.
    Continue,
    /// Exit without writing.
    Quit,
    /// Write accepted items, then exit.
    Write,
}

/// Runs the TUI on the real terminal (restored on error and on panic), then writes accepted items
/// if requested and prints a summary.
pub fn run(mut state: ReviewState, opts: WriteOptions) -> Result<()> {
    let mut search = hardcover_search();
    let mut terminal = ratatui::init();
    let flow = event_loop(&mut terminal, &mut state, &mut search);
    ratatui::restore();
    if flow? == Flow::Write {
        let done = write_accepted(&state, &opts)?;
        for (path, o) in &done {
            let verb = if opts.dry_run { "would write" } else { "wrote" };
            println!("{verb} {} ({} field changes)", path.display(), o.changes.len());
        }
        if done.is_empty() {
            println!("No accepted items to write.");
        }
    }
    Ok(())
}

/// Builds a search function that constructs its client lazily on first use: Hardcover when
/// `HARDCOVER_API_TOKEN` is set, else Google Books.
fn hardcover_search() -> impl FnMut(&str, &BookMeta) -> Result<Vec<Scored>> {
    enum Client {
        Hardcover(HardcoverClient),
        Google(GoogleBooksClient),
    }
    let mut client: Option<Client> = None;
    move |query, current| {
        if client.is_none() {
            client = Some(match HardcoverClient::from_env() {
                Ok(c) => Client::Hardcover(c),
                Err(_) => Client::Google(GoogleBooksClient::from_env()?),
            });
        }
        let hits = match client.as_ref().expect("client set above") {
            Client::Hardcover(c) => c.search(query, None)?,
            Client::Google(c) => c.search(query, None)?,
        };
        Ok(rank(current, hits))
    }
}

/// Draws and handles events until a key returns Quit or Write.
fn event_loop<B: Backend>(terminal: &mut Terminal<B>, state: &mut ReviewState, search: &mut SearchFn) -> Result<Flow>
{
    loop {
        terminal.draw(|f| render(f, state))?;
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match handle_key(state, key, search) {
                Flow::Continue => {}
                other => return Ok(other),
            }
        }
    }
}

/// Applies one key press to the state according to the current mode.
pub fn handle_key(state: &mut ReviewState, key: KeyEvent, search: &mut SearchFn) -> Flow {
    match state.mode.clone() {
        Mode::EditField { .. } => {
            match key.code {
                KeyCode::Enter => state.commit_edit(),
                KeyCode::Esc => state.cancel(),
                KeyCode::Tab => state.next_edit_field(),
                KeyCode::Backspace => state.backspace(),
                KeyCode::Char(c) => state.type_char(c),
                _ => {}
            }
            Flow::Continue
        }
        Mode::Search { .. } => {
            match key.code {
                KeyCode::Enter => {
                    if let Some(q) = state.commit_search() {
                        run_search(state, &q, search);
                    }
                }
                KeyCode::Esc => state.cancel(),
                KeyCode::Backspace => state.backspace(),
                KeyCode::Char(c) => state.type_char(c),
                _ => {}
            }
            Flow::Continue
        }
        Mode::List => handle_list_key(state, key),
    }
}

/// Runs a search and installs the results, reporting problems on the status line.
fn run_search(state: &mut ReviewState, query: &str, search: &mut SearchFn) {
    let Some(current) = state.current().map(|s| s.item.current.clone()) else { return };
    match search(query, &current) {
        Ok(r) if r.is_empty() => state.status = format!("No results for '{query}'"),
        Ok(r) => {
            state.status = format!("{} results for '{query}'", r.len());
            state.apply_search_results(r);
        }
        Err(e) => state.status = format!("Search failed: {e:#}"),
    }
}

/// Handles a key in list mode.
fn handle_list_key(state: &mut ReviewState, key: KeyEvent) -> Flow {
    let was_pending_quit = std::mem::take(&mut state.quit_pending);
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Flow::Quit;
    }
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => state.next_item(),
        KeyCode::Char('k') | KeyCode::Up => state.prev_item(),
        KeyCode::Char('l') | KeyCode::Char(']') | KeyCode::Right => state.next_candidate(),
        KeyCode::Char('h') | KeyCode::Char('[') | KeyCode::Left => state.prev_candidate(),
        KeyCode::Char('e') => state.start_edit(FIELDS[0]),
        KeyCode::Char('/') => state.start_search(),
        KeyCode::Char('a') => state.accept(),
        KeyCode::Char('s') => state.skip(),
        KeyCode::Char('w') => return Flow::Write,
        KeyCode::Char('q') | KeyCode::Esc => {
            let n = state.accepted_items().len();
            if n == 0 || was_pending_quit {
                return Flow::Quit;
            }
            state.status = format!("{n} accepted item(s) not written. Press q again to quit anyway, or w to write.");
            state.quit_pending = true;
        }
        _ => {}
    }
    Flow::Continue
}

/// Draws the whole screen.
pub fn render(f: &mut Frame, state: &ReviewState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(1), Constraint::Length(1)])
        .split(f.area());
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
        .split(rows[0]);
    render_list(f, state, cols[0]);
    render_detail(f, state, cols[1]);
    f.render_widget(Paragraph::new(state.status.as_str()).style(Style::default().fg(Color::Yellow)), rows[1]);
    f.render_widget(Paragraph::new(help_text(state)).style(Style::default().fg(Color::DarkGray)), rows[2]);
}

/// Footer help for the current mode.
fn help_text(state: &ReviewState) -> &'static str {
    match state.mode {
        Mode::List => "j/k item  h/l [ ] candidate  e edit  / search  a accept  s skip  w write+quit  q quit",
        Mode::EditField { .. } => "type to edit  Tab next field  Enter commit  Esc cancel",
        Mode::Search { .. } => "type a query  Enter search  Esc cancel",
    }
}

/// Draws the left pane: one row per item with decision marker, file name and best confidence.
fn render_list(f: &mut Frame, state: &ReviewState, area: Rect) {
    let items: Vec<ListItem> = state
        .items
        .iter()
        .map(|s| {
            let (mark, color) = match s.decision {
                Decision::Pending => ("[ ]", Color::White),
                Decision::Accepted => ("[x]", Color::Green),
                Decision::Skipped => ("[-]", Color::DarkGray),
            };
            let name = s.item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let conf = s.item.candidates.first().map(|c| format!("{:.0}%", c.confidence * 100.0)).unwrap_or_else(|| "--".into());
            ListItem::new(Line::from(vec![Span::styled(format!("{mark} {name} "), Style::default().fg(color)), Span::raw(conf)]))
        })
        .collect();
    let mut ls = ListState::default().with_selected((!state.items.is_empty()).then_some(state.selected));
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(format!("Books ({} pending)", state.pending_items().len())))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, area, &mut ls);
}

/// Draws the right pane: candidate header, Current vs Proposed table, reasons, and the edit/search prompt.
fn render_detail(f: &mut Frame, state: &ReviewState, area: Rect) {
    let Some(s) = state.current() else {
        f.render_widget(Block::default().borders(Borders::ALL).title("Details"), area);
        return;
    };
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5), Constraint::Length(4)])
        .split(area);

    let n = s.item.candidates.len();
    let header = match s.item.candidates.get(s.candidate) {
        Some(c) => format!("Candidate {}/{}  confidence {:.0}%", s.candidate + 1, n, c.confidence * 100.0),
        None => "No candidates (press / to search)".to_string(),
    };
    let path = s.item.path.display().to_string();
    f.render_widget(
        Paragraph::new(header).block(Block::default().borders(Borders::ALL).title(path)),
        parts[0],
    );

    let editing = match &state.mode {
        Mode::EditField { field, .. } => Some(*field),
        _ => None,
    };
    let table_rows: Vec<Row> = FIELDS
        .iter()
        .map(|fld| {
            let cur = fld.get(&s.item.current);
            let prop = match &state.mode {
                Mode::EditField { field, buffer } if field == fld => format!("{buffer}_"),
                _ => fld.get(&s.draft),
            };
            let src = s
                .draft
                .provenance_of(fld.key())
                .map(|p| format!("{:?} {:.0}%", p.source, p.confidence * 100.0))
                .unwrap_or_default();
            let changed = cur != prop;
            let mut style = if changed { Style::default().fg(Color::Cyan) } else { Style::default() };
            if editing == Some(*fld) {
                style = style.add_modifier(Modifier::BOLD).bg(Color::DarkGray);
            }
            Row::new(vec![label(*fld).to_string(), one_line(&cur), one_line(&prop), src]).style(style)
        })
        .collect();
    let table = Table::new(
        table_rows,
        [Constraint::Length(12), Constraint::Percentage(35), Constraint::Percentage(40), Constraint::Min(10)],
    )
    .header(Row::new(vec!["Field", "Current", "Proposed", "Source"]).style(Style::default().add_modifier(Modifier::BOLD)))
    .block(Block::default().borders(Borders::ALL).title("Metadata"));
    f.render_widget(table, parts[1]);

    let bottom = match &state.mode {
        Mode::Search { buffer } => Line::from(format!("Search: {buffer}_")),
        _ => {
            let reasons = s.item.candidates.get(s.candidate).map(|c| c.reasons.join("; ")).unwrap_or_default();
            Line::from(reasons)
        }
    };
    f.render_widget(
        Paragraph::new(bottom).wrap(Wrap { trim: true }).block(Block::default().borders(Borders::ALL).title("Reasons")),
        parts[2],
    );
}

/// Human label for a field.
fn label(f: Field) -> &'static str {
    match f {
        Field::SeriesIndex => "series #",
        other => other.key(),
    }
}

/// Collapses a value to one line for table cells.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review_queue::{ReviewCandidate, ReviewItem, ReviewQueue};
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;

    /// Builds a one-item state for rendering and key tests.
    fn state() -> ReviewState {
        let meta = BookMeta { title: Some("The Hound".into()), authors: vec!["Doyle".into()], ..Default::default() };
        let item = ReviewItem {
            path: PathBuf::from("/books/junk.epub"),
            current: BookMeta { title: Some("junk".into()), ..Default::default() },
            candidates: vec![ReviewCandidate { meta, confidence: 0.77, reasons: vec!["title match".into()] }],
        };
        ReviewState::new(ReviewQueue::new(vec![item]), PathBuf::from("/nonexistent/q.json"))
    }

    /// A frame draws without panicking and shows the file name and key help.
    #[test]
    fn render_smoke() {
        let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
        let s = state();
        term.draw(|f| render(f, &s)).unwrap();
        let text: String = term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
        assert!(text.contains("junk.epub"));
        assert!(text.contains("The Hound"));
        assert!(text.contains("accept"));
    }

    /// Keys drive accept, edit and the inline quit confirmation; a failing search shows on the status line.
    #[test]
    fn keys_and_quit_confirmation() {
        let mut s = state();
        let mut fail = |_: &str, _: &BookMeta| -> Result<Vec<Scored>> { anyhow::bail!("no token") };
        let k = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        handle_key(&mut s, k('a'), &mut fail);
        assert_eq!(handle_key(&mut s, k('q'), &mut fail), Flow::Continue);
        assert!(s.status.contains("not written"));
        assert_eq!(handle_key(&mut s, k('q'), &mut fail), Flow::Quit);
        assert_eq!(handle_key(&mut s, k('w'), &mut fail), Flow::Write);

        handle_key(&mut s, k('/'), &mut fail);
        handle_key(&mut s, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut fail);
        assert!(s.status.contains("no token"));
        assert_eq!(s.mode, Mode::List);
    }
}
