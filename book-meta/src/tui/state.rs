//! Review state: pure data and transitions for the review TUI, with no terminal dependencies.

use crate::matcher::Scored;
use crate::model::{BookMeta, Source};
use crate::review_queue::{ReviewCandidate, ReviewItem, ReviewQueue};
use crate::scan::{fill_from_local, propose};
use crate::writer::{apply, WriteOptions, WriteOutcome};
use anyhow::{Context, Result};
use std::path::PathBuf;

/// Maximum candidates kept per item after a custom search.
const MAX_CANDIDATES: usize = 5;

/// An editable metadata field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Book title.
    Title,
    /// Authors (comma-separated when editing).
    Authors,
    /// Series name.
    Series,
    /// Series position.
    SeriesIndex,
    /// Publisher.
    Publisher,
    /// Publication date.
    Date,
    /// ISBN-13.
    Isbn13,
    /// Language code.
    Language,
    /// Description.
    Description,
}

/// Fields in display and Tab-cycle order.
pub const FIELDS: [Field; 9] = [
    Field::Title,
    Field::Authors,
    Field::Series,
    Field::SeriesIndex,
    Field::Publisher,
    Field::Date,
    Field::Isbn13,
    Field::Language,
    Field::Description,
];

impl Field {
    /// Key used in `BookMeta::provenance`.
    pub fn key(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Authors => "authors",
            Field::Series => "series",
            Field::SeriesIndex => "series_index",
            Field::Publisher => "publisher",
            Field::Date => "date",
            Field::Isbn13 => "isbn13",
            Field::Language => "language",
            Field::Description => "description",
        }
    }

    /// Returns the field's value as display/edit text (empty when unset).
    pub fn get(self, m: &BookMeta) -> String {
        let o = |v: &Option<String>| v.clone().unwrap_or_default();
        match self {
            Field::Title => o(&m.title),
            Field::Authors => m.authors.join(", "),
            Field::Series => o(&m.series),
            Field::SeriesIndex => m.series_index.map(|v| v.to_string()).unwrap_or_default(),
            Field::Publisher => o(&m.publisher),
            Field::Date => o(&m.date),
            Field::Isbn13 => o(&m.isbn13),
            Field::Language => o(&m.language),
            Field::Description => o(&m.description),
        }
    }

    /// Parses `text` into the field (empty clears it). Authors split on commas and are trimmed.
    pub fn set(self, m: &mut BookMeta, text: &str) -> Result<(), String> {
        let t = text.trim();
        let opt = || (!t.is_empty()).then(|| t.to_string());
        match self {
            Field::Title => m.title = opt(),
            Field::Authors => {
                m.authors = t.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
            }
            Field::Series => m.series = opt(),
            Field::SeriesIndex => {
                m.series_index = if t.is_empty() {
                    None
                } else {
                    Some(t.parse::<f64>().map_err(|_| format!("'{t}' is not a number"))?)
                }
            }
            Field::Publisher => m.publisher = opt(),
            Field::Date => m.date = opt(),
            Field::Isbn13 => m.isbn13 = opt(),
            Field::Language => m.language = opt(),
            Field::Description => m.description = opt(),
        }
        Ok(())
    }
}

/// The user's decision for one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Not yet reviewed.
    Pending,
    /// Will be written on `w`.
    Accepted,
    /// Left in the queue untouched.
    Skipped,
}

/// Interaction mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Browsing items.
    List,
    /// Editing one field of the draft.
    EditField {
        /// Field being edited.
        field: Field,
        /// Text typed so far.
        buffer: String,
    },
    /// Typing a custom search query.
    Search {
        /// Query typed so far.
        buffer: String,
    },
}

/// Per-item review state.
#[derive(Debug, Clone)]
pub struct ItemState {
    /// The queued item (candidates may be replaced by a custom search).
    pub item: ReviewItem,
    /// Selected candidate index.
    pub candidate: usize,
    /// Metadata that will be written if accepted.
    pub draft: BookMeta,
    /// Review decision.
    pub decision: Decision,
}

impl ItemState {
    /// Rebuilds the draft from the selected candidate merged with the current metadata.
    fn rebuild_draft(&mut self) {
        self.draft = match self.item.candidates.get(self.candidate) {
            Some(c) => fill_from_local(c.meta.clone(), &self.item.current),
            None => self.item.current.clone(),
        };
    }
}

/// Whole review session state.
#[derive(Debug, Clone)]
pub struct ReviewState {
    /// Items in queue order.
    pub items: Vec<ItemState>,
    /// Selected item index.
    pub selected: usize,
    /// Current interaction mode.
    pub mode: Mode,
    /// Message for the status line.
    pub status: String,
    /// True after a first `q` with accepted unwritten items; a second `q` quits.
    pub quit_pending: bool,
    /// Where the queue is saved after writing.
    pub queue_path: PathBuf,
}

impl ReviewState {
    /// Builds state from a loaded queue; every item starts Pending with its best candidate as draft.
    pub fn new(queue: ReviewQueue, queue_path: PathBuf) -> Self {
        let items = queue
            .items
            .into_iter()
            .map(|item| {
                let mut s = ItemState { item, candidate: 0, draft: BookMeta::default(), decision: Decision::Pending };
                s.rebuild_draft();
                s
            })
            .collect();
        Self { items, selected: 0, mode: Mode::List, status: String::new(), quit_pending: false, queue_path }
    }

    /// Returns the selected item, if any.
    pub fn current(&self) -> Option<&ItemState> {
        self.items.get(self.selected)
    }

    /// Moves to the next item (stops at the end).
    pub fn next_item(&mut self) {
        if self.selected + 1 < self.items.len() {
            self.selected += 1;
        }
    }

    /// Moves to the previous item (stops at the start).
    pub fn prev_item(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    /// Switches to the next candidate of the selected item and rebuilds its draft (dropping edits).
    pub fn next_candidate(&mut self) {
        if let Some(s) = self.items.get_mut(self.selected) {
            if s.candidate + 1 < s.item.candidates.len() {
                s.candidate += 1;
                s.rebuild_draft();
            }
        }
    }

    /// Switches to the previous candidate of the selected item and rebuilds its draft (dropping edits).
    pub fn prev_candidate(&mut self) {
        if let Some(s) = self.items.get_mut(self.selected) {
            if s.candidate > 0 {
                s.candidate -= 1;
                s.rebuild_draft();
            }
        }
    }

    /// Enters edit mode for `field`, prefilled with the draft's value.
    pub fn start_edit(&mut self, field: Field) {
        if let Some(s) = self.current() {
            self.mode = Mode::EditField { field, buffer: field.get(&s.draft) };
        }
    }

    /// Moves edit mode to the next field in Tab order (no-op outside edit mode).
    pub fn next_edit_field(&mut self) {
        if let Mode::EditField { field, .. } = self.mode {
            let i = FIELDS.iter().position(|f| *f == field).unwrap_or(0);
            self.start_edit(FIELDS[(i + 1) % FIELDS.len()]);
        }
    }

    /// Appends a character to the edit or search buffer.
    pub fn type_char(&mut self, c: char) {
        match &mut self.mode {
            Mode::EditField { buffer, .. } | Mode::Search { buffer } => buffer.push(c),
            Mode::List => {}
        }
    }

    /// Removes the last character of the edit or search buffer.
    pub fn backspace(&mut self) {
        match &mut self.mode {
            Mode::EditField { buffer, .. } | Mode::Search { buffer } => {
                buffer.pop();
            }
            Mode::List => {}
        }
    }

    /// Commits the edit into the draft, marking the field Source::User at confidence 1.0.
    /// On a parse error the status line explains and edit mode stays open.
    pub fn commit_edit(&mut self) {
        let Mode::EditField { field, buffer } = self.mode.clone() else { return };
        let Some(s) = self.items.get_mut(self.selected) else { return };
        match field.set(&mut s.draft, &buffer) {
            Ok(()) => {
                s.draft.set_provenance(field.key(), Source::User, 1.0);
                self.mode = Mode::List;
                self.status.clear();
            }
            Err(e) => self.status = e,
        }
    }

    /// Leaves edit or search mode without changing anything.
    pub fn cancel(&mut self) {
        self.mode = Mode::List;
    }

    /// Enters search mode, prefilled with the draft title.
    pub fn start_search(&mut self) {
        let buffer = self.current().and_then(|s| s.draft.title.clone()).unwrap_or_default();
        self.mode = Mode::Search { buffer };
    }

    /// Leaves search mode and returns the query to run (None when blank or not searching).
    pub fn commit_search(&mut self) -> Option<String> {
        let Mode::Search { buffer } = std::mem::replace(&mut self.mode, Mode::List) else {
            return None;
        };
        let q = buffer.trim().to_string();
        (!q.is_empty()).then_some(q)
    }

    /// Marks the selected item Accepted and advances.
    pub fn accept(&mut self) {
        self.decide(Decision::Accepted);
    }

    /// Marks the selected item Skipped and advances.
    pub fn skip(&mut self) {
        self.decide(Decision::Skipped);
    }

    /// Sets the decision on the selected item and moves to the next one.
    fn decide(&mut self, d: Decision) {
        if let Some(s) = self.items.get_mut(self.selected) {
            s.decision = d;
            self.next_item();
        }
    }

    /// Indices of items still Pending.
    pub fn pending_items(&self) -> Vec<usize> {
        self.indices(Decision::Pending)
    }

    /// Indices of Accepted items.
    pub fn accepted_items(&self) -> Vec<usize> {
        self.indices(Decision::Accepted)
    }

    /// Indices of items with decision `d`.
    fn indices(&self, d: Decision) -> Vec<usize> {
        self.items.iter().enumerate().filter(|(_, s)| s.decision == d).map(|(i, _)| i).collect()
    }

    /// Replaces the selected item's candidates with search results (best first, capped at 5),
    /// resets to the first candidate and Pending, and rebuilds the draft.
    pub fn apply_search_results(&mut self, results: Vec<Scored>) {
        let Some(s) = self.items.get_mut(self.selected) else { return };
        s.item.candidates = results
            .iter()
            .take(MAX_CANDIDATES)
            .map(|r| ReviewCandidate { meta: propose(r, &s.item.current), confidence: r.confidence, reasons: r.reasons.clone() })
            .collect();
        s.candidate = 0;
        s.decision = Decision::Pending;
        s.rebuild_draft();
    }
}

/// Writes every Accepted item's draft with [`apply`], then saves the queue without the written items
/// (Skipped and Pending items stay). On a dry run nothing is written or saved. If a write fails, the
/// items already written are still removed from the saved queue before the error is returned.
pub fn write_accepted(state: &ReviewState, opts: &WriteOptions) -> Result<Vec<(PathBuf, WriteOutcome)>> {
    let mut done: Vec<(PathBuf, WriteOutcome)> = Vec::new();
    let mut failure = None;
    for i in state.accepted_items() {
        let s = &state.items[i];
        match apply(&s.item.path, &s.draft, opts) {
            Ok(o) => done.push((s.item.path.clone(), o)),
            Err(e) => {
                failure = Some(e.context(format!("writing {}", s.item.path.display())));
                break;
            }
        }
    }
    if !opts.dry_run {
        let written: Vec<&PathBuf> = done.iter().map(|(p, _)| p).collect();
        let remaining = state.items.iter().filter(|s| !written.contains(&&s.item.path)).map(|s| s.item.clone()).collect();
        ReviewQueue::new(remaining)
            .save(&state.queue_path)
            .with_context(|| "saving the remaining review queue")?;
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardcover::Candidate;

    /// Builds a meta with a title and one author.
    fn meta(title: &str) -> BookMeta {
        BookMeta { title: Some(title.into()), authors: vec!["A".into()], ..Default::default() }
    }

    /// Builds an item with the given candidate titles.
    fn item(path: &str, titles: &[&str]) -> ReviewItem {
        ReviewItem {
            path: PathBuf::from(path),
            current: BookMeta { publisher: Some("Local Pub".into()), ..meta("junk") },
            candidates: titles
                .iter()
                .enumerate()
                .map(|(i, t)| ReviewCandidate { meta: meta(t), confidence: 0.8 - i as f32 * 0.1, reasons: vec![] })
                .collect(),
        }
    }

    /// Builds a state with two items (2 and 1 candidates).
    fn state() -> ReviewState {
        let q = ReviewQueue::new(vec![item("/a.epub", &["One", "Two"]), item("/b.epub", &["Three"])]);
        ReviewState::new(q, PathBuf::from("/nonexistent/q.json"))
    }

    /// Item navigation stops at both ends.
    #[test]
    fn item_navigation_bounds() {
        let mut s = state();
        s.prev_item();
        assert_eq!(s.selected, 0);
        s.next_item();
        s.next_item();
        assert_eq!(s.selected, 1);
    }

    /// Candidate switching stops at the ends, updates the draft and fills gaps from current.
    #[test]
    fn candidate_switch_updates_draft() {
        let mut s = state();
        assert_eq!(s.current().unwrap().draft.title.as_deref(), Some("One"));
        assert_eq!(s.current().unwrap().draft.publisher.as_deref(), Some("Local Pub"));
        s.prev_candidate();
        assert_eq!(s.current().unwrap().candidate, 0);
        s.next_candidate();
        s.next_candidate();
        assert_eq!(s.current().unwrap().candidate, 1);
        assert_eq!(s.current().unwrap().draft.title.as_deref(), Some("Two"));
    }

    /// Committing an edit sets the field and User provenance; cancel leaves the draft alone.
    #[test]
    fn edit_commit_and_cancel() {
        let mut s = state();
        s.start_edit(Field::Title);
        for _ in 0..3 {
            s.backspace();
        }
        "New".chars().for_each(|c| s.type_char(c));
        s.commit_edit();
        let d = &s.current().unwrap().draft;
        assert_eq!(d.title.as_deref(), Some("New"));
        let p = d.provenance_of("title").unwrap();
        assert_eq!((p.source, p.confidence), (Source::User, 1.0));
        assert_eq!(s.mode, Mode::List);

        s.start_edit(Field::Title);
        s.type_char('x');
        s.cancel();
        assert_eq!(s.current().unwrap().draft.title.as_deref(), Some("New"));
        assert_eq!(s.mode, Mode::List);
    }

    /// Authors split on commas and trim; a bad series index keeps edit mode open.
    #[test]
    fn authors_split_and_bad_index() {
        let mut s = state();
        s.start_edit(Field::Authors);
        for _ in 0..10 {
            s.backspace();
        }
        " X Y ,Z,, ".chars().for_each(|c| s.type_char(c));
        s.commit_edit();
        assert_eq!(s.current().unwrap().draft.authors, vec!["X Y", "Z"]);

        s.start_edit(Field::SeriesIndex);
        s.type_char('q');
        s.commit_edit();
        assert!(matches!(s.mode, Mode::EditField { .. }));
        assert!(s.status.contains("not a number"));
    }

    /// Tab cycles through fields and wraps.
    #[test]
    fn tab_cycles_fields() {
        let mut s = state();
        s.start_edit(Field::Description);
        s.next_edit_field();
        assert!(matches!(s.mode, Mode::EditField { field: Field::Title, .. }));
    }

    /// Accept and skip set decisions, advance, and feed pending_items.
    #[test]
    fn accept_skip_pending() {
        let mut s = state();
        assert_eq!(s.pending_items(), vec![0, 1]);
        s.accept();
        assert_eq!(s.selected, 1);
        s.skip();
        assert_eq!(s.items[0].decision, Decision::Accepted);
        assert_eq!(s.items[1].decision, Decision::Skipped);
        assert!(s.pending_items().is_empty());
        assert_eq!(s.accepted_items(), vec![0]);
    }

    /// Search results replace candidates and reset the draft.
    #[test]
    fn search_results_replace_candidates() {
        let mut s = state();
        s.accept();
        s.selected = 0;
        let cand = Candidate { title: "Found".into(), authors: vec!["B".into()], ..Default::default() };
        s.apply_search_results(vec![Scored { candidate: cand, confidence: 0.9, reasons: vec!["r".into()] }]);
        let it = s.current().unwrap();
        assert_eq!(it.item.candidates.len(), 1);
        assert_eq!(it.draft.title.as_deref(), Some("Found"));
        assert_eq!(it.decision, Decision::Pending);
    }

    /// commit_search returns the trimmed query and leaves search mode.
    #[test]
    fn search_mode_returns_query() {
        let mut s = state();
        s.start_search();
        assert!(matches!(&s.mode, Mode::Search { buffer } if buffer == "One"));
        s.type_char(' ');
        assert_eq!(s.commit_search().as_deref(), Some("One"));
        assert_eq!(s.mode, Mode::List);
    }
}
