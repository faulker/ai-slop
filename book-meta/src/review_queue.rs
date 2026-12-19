//! Review queue: the JSON file `scan` writes for books it could not confidently identify,
//! and that the review TUI loads.

use crate::model::BookMeta;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Default queue file name.
pub const QUEUE_FILE: &str = "book-meta-review.json";

/// Current queue format version.
pub const QUEUE_VERSION: u32 = 1;

/// One proposed match for a book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewCandidate {
    /// Proposed metadata (Hardcover fields, with local values kept where Hardcover lacks them).
    pub meta: BookMeta,
    /// Match confidence, 0-1.
    pub confidence: f32,
    /// Why it scored the way it did.
    pub reasons: Vec<String>,
}

/// A book awaiting a human decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewItem {
    /// Book file the metadata applies to.
    pub path: PathBuf,
    /// Metadata currently extracted from the file.
    pub current: BookMeta,
    /// Ranked candidates, best first (at most 5; may be empty).
    pub candidates: Vec<ReviewCandidate>,
}

/// The whole queue file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewQueue {
    /// Format version, currently 1.
    pub version: u32,
    /// Books awaiting review.
    pub items: Vec<ReviewItem>,
}

impl ReviewQueue {
    /// Creates a queue holding `items`.
    pub fn new(items: Vec<ReviewItem>) -> Self {
        Self { version: QUEUE_VERSION, items }
    }

    /// Writes the queue as pretty JSON to `path`.
    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json).with_context(|| format!("writing {}", path.display()))
    }

    /// Loads a queue from `path`, rejecting unknown versions.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let q: Self = serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        if q.version != QUEUE_VERSION {
            anyhow::bail!("unsupported review queue version {} in {}", q.version, path.display());
        }
        Ok(q)
    }
}
