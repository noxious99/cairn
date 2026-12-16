//! Cairn core: the note model and the logic every part of Cairn shares —
//! query syntax, ranking, the review schedule, the graph and the importers.
//! Storage lives in `cairn-server` (Postgres/Neon).

pub mod context;
pub mod error;
pub mod graph;
pub mod import;
pub mod links;
pub mod model;
pub mod note;
pub mod query;
pub mod rank;
pub mod review;

pub use error::{Error, Result};
pub use graph::Graph;
pub use model::{Hit, Link, NoteRef, Order, Stats, TagCount};
pub use note::{Kind, NewNote, Note, NotePatch, Source, SourceType, Status};
pub use query::Query;
