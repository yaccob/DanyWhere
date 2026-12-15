//! STUB
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::collected_context::ContextPiece;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectedPiece {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    pub taken_at_ms: i64,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}
impl std::fmt::Debug for CollectedPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stub")
    }
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NewPiece {
    pub text: String,
    pub app_name: Option<String>,
    pub app_id: Option<String>,
    pub window_title: Option<String>,
}
impl std::fmt::Debug for NewPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stub")
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub pieces: usize,
    pub chars: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceSummary {
    pub id: String,
    pub app_name: Option<String>,
    pub chars: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    Piece { piece: PieceSummary, left: Tally },
    Blank { left: Tally },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removed {
    Pieces {
        removed: Vec<PieceSummary>,
        left: Tally,
    },
    Nothing {
        left: Tally,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionError {
    NotWritten(String),
    Blocked(String),
}
impl std::fmt::Display for CollectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stub")
    }
}
impl std::error::Error for CollectionError {}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    Fresh,
    Read { pieces: usize },
    Partly { kept: usize, dropped: usize },
    SetAside { place: String, reason: String },
    Blocked { reason: String },
}
pub trait CollectionFile: Send + Sync {
    fn read(&self) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, bytes: &[u8]) -> Result<(), String>;
    fn remove(&self) -> Result<(), String>;
    fn set_aside(&self) -> Result<String, String>;
}
pub struct ContextCollection {
    _file: Box<dyn CollectionFile>,
}
impl ContextCollection {
    pub fn load(file: Box<dyn CollectionFile>) -> (Self, Opened) {
        (Self { _file: file }, Opened::Fresh)
    }
    pub fn add(&self, _new: NewPiece, _taken_at_ms: i64) -> Result<Added, CollectionError> {
        Err(CollectionError::NotWritten("stub".into()))
    }
    pub fn remove_newest(&self) -> Result<Removed, CollectionError> {
        Err(CollectionError::NotWritten("stub".into()))
    }
    pub fn remove(&self, _id: &str) -> Result<Removed, CollectionError> {
        Err(CollectionError::NotWritten("stub".into()))
    }
    pub fn remove_all(&self) -> Result<Removed, CollectionError> {
        Err(CollectionError::NotWritten("stub".into()))
    }
    pub fn pieces(&self) -> Vec<CollectedPiece> {
        Vec::new()
    }
    pub fn context_pieces(&self) -> Vec<ContextPiece> {
        Vec::new()
    }
    pub fn tally(&self) -> Tally {
        Tally::default()
    }
}

#[cfg(test)]
mod tests;
