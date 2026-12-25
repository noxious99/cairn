//! Cairn core: the note model and the logic every part of Cairn shares —
//! query syntax, ranking, the review schedule, study points, the graph, the
//! importers, and how devices and the server stay the same (`changes`, `sync`,
//! `library`). It does no storage itself: the server keeps notes in Postgres, and
//! each device keeps its own copy (see `cairn-web`).

pub mod changes;
pub mod context;
pub mod error;
pub mod graph;
pub mod import;
pub mod library;
pub mod links;
pub mod model;
pub mod note;
pub mod points;
pub mod query;
pub mod rank;
pub mod review;
pub mod sync;

pub use error::{Error, Result};
pub use graph::Graph;
pub use model::{Hit, Link, NoteRef, Order, Stats, TagCount};
pub use note::{Kind, NewNote, Note, NotePatch, Source, SourceType, Status};
pub use query::Query;
