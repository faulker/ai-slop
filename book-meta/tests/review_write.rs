//! Tests for writing accepted review items: metadata, backup and the saved remaining queue.

use book_meta::extract::extract;
use book_meta::model::BookMeta;
use book_meta::review_queue::{ReviewCandidate, ReviewItem, ReviewQueue};
use book_meta::tui::state::{write_accepted, ReviewState};
use book_meta::writer::WriteOptions;
use std::path::Path;

/// Builds an item whose single candidate is the Hound of the Baskervilles.
fn hound_item(path: &Path) -> ReviewItem {
    let meta = BookMeta {
        title: Some("The Hound of the Baskervilles".into()),
        authors: vec!["Arthur Conan Doyle".into()],
        series: Some("Sherlock Holmes".into()),
        series_index: Some(5.0),
        ..Default::default()
    };
    ReviewItem {
        path: path.to_path_buf(),
        current: extract(path).unwrap().meta,
        candidates: vec![ReviewCandidate { meta, confidence: 0.8, reasons: vec![] }],
    }
}

/// Accepted items are written with a backup and leave the queue; skipped ones remain.
#[test]
fn accepted_written_skipped_kept() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let junk = dir.path().join("junk.epub");
    let bare = dir.path().join("bare.epub");
    std::fs::copy(fixtures.join("junk.epub"), &junk).unwrap();
    std::fs::copy(fixtures.join("bare.epub"), &bare).unwrap();
    let queue_path = dir.path().join("q.json");

    let queue = ReviewQueue::new(vec![hound_item(&junk), hound_item(&bare)]);
    let mut state = ReviewState::new(queue, queue_path.clone());
    state.accept();
    state.skip();

    let backups = dir.path().join("bak");
    let opts = WriteOptions { backup_dir: Some(backups.clone()), ..Default::default() };
    let done = write_accepted(&state, &opts).unwrap();
    assert_eq!(done.len(), 1);

    let m = extract(&junk).unwrap().meta;
    assert_eq!(m.title.as_deref(), Some("The Hound of the Baskervilles"));
    assert_eq!(m.series.as_deref(), Some("Sherlock Holmes"));
    assert_eq!(m.series_index, Some(5.0));
    assert!(backups.join("junk.epub").exists());

    let left = ReviewQueue::load(&queue_path).unwrap();
    assert_eq!(left.items.len(), 1);
    assert_eq!(left.items[0].path, bare);
}

/// A dry run writes nothing and does not save the queue.
#[test]
fn dry_run_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let junk = dir.path().join("junk.epub");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/junk.epub"), &junk).unwrap();
    let before = std::fs::read(&junk).unwrap();
    let queue_path = dir.path().join("q.json");
    let mut state = ReviewState::new(ReviewQueue::new(vec![hound_item(&junk)]), queue_path.clone());
    state.accept();
    write_accepted(&state, &WriteOptions { dry_run: true, ..Default::default() }).unwrap();
    assert_eq!(std::fs::read(&junk).unwrap(), before);
    assert!(!queue_path.exists());
}
