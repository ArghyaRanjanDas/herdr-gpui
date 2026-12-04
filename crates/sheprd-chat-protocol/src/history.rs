//! Bounded, read-only navigation through an observed agent's native log.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// An opaque boundary in one generation of a verified source file.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryCursor {
    pub epoch: Uuid,
    pub offset: u64,
}

/// A page replaces the current transcript; only `Latest` resumes live updates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "direction")]
pub enum HistoryRequest {
    Older { cursor: HistoryCursor },
    Newer { cursor: HistoryCursor },
    Latest,
}

/// Present only when this server supports native-log history navigation.
/// Cursors can advance over empty pages containing unsupported/oversized records.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub older: Option<HistoryCursor>,
    pub newer: Option<HistoryCursor>,
    pub is_live: bool,
}
