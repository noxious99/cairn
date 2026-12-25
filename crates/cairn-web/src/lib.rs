//! [`cairn_core::library::Library`] for the browser.
//!
//! JSON text goes in and comes out; the page keeps the data in IndexedDB (see
//! `web/src/lib/store.ts`). Build it with `npm run core` in `web/`, which puts the
//! result in `web/src/core/`.

#![cfg(target_arch = "wasm32")]

use cairn_core::changes::Change;
use cairn_core::library::{Keep, Library, Stored, Writes};
use cairn_core::sync::PushReply;
use cairn_core::{Order, Query, points};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

type Out = Result<String, JsError>;

fn read<T: DeserializeOwned>(json: &str) -> Result<T, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&e.to_string()))
}

fn write<T: Serialize>(value: &T) -> Out {
    serde_json::to_string(value).map_err(|e| JsError::new(&e.to_string()))
}

fn writes(w: cairn_core::Result<Writes>) -> Out {
    write(&w.map_err(|e| JsError::new(&e.to_string()))?)
}

fn query(q: &str) -> Result<Query, JsError> {
    Query::parse(q).map_err(|e| JsError::new(&e.to_string()))
}

/// Fold a change into the one before it. `None` if it doesn't carry on from it.
#[wasm_bindgen]
pub fn join(first: &str, next: &str) -> Result<Option<String>, JsError> {
    let mut first: Change = read(first)?;
    let next: Change = read(next)?;
    Ok(if first.join(&next) {
        Some(write(&first)?)
    } else {
        None
    })
}

/// A window title without the browser's name and unread counts.
#[wasm_bindgen]
pub fn clean_source(title: &str) -> String {
    points::clean_source(title)
}

#[wasm_bindgen]
pub struct Core {
    lib: Library,
}

#[wasm_bindgen]
impl Core {
    #[wasm_bindgen(constructor)]
    pub fn new(stored: &str) -> Result<Core, JsError> {
        Ok(Core {
            lib: Library::load(read::<Stored>(stored)?),
        })
    }

    pub fn seq(&self) -> f64 {
        self.lib.seq() as f64
    }

    /// Show writes that have been stored.
    pub fn absorb(&mut self, w: &str) -> Result<(), JsError> {
        self.lib.absorb(read(w)?);
        Ok(())
    }

    /// What to store after the server's answer.
    pub fn received(&self, reply: &str) -> Out {
        let reply: PushReply = read(reply)?;
        write(&self.lib.received(&reply.results, reply.delta))
    }

    // Each of these answers with the writes to store.

    pub fn add_note(&self, input: &str) -> Out {
        writes(self.lib.add_note(read(input)?))
    }
    pub fn edit_note(&self, id: &str, patch: &str, base: Option<String>) -> Out {
        writes(self.lib.edit_note(id, read(patch)?, base))
    }
    pub fn settle(&self, id: &str, keep: &str) -> Out {
        let keep: Keep = read(&format!("\"{keep}\""))?;
        writes(self.lib.settle(id, keep))
    }
    pub fn snooze(&self, id: &str, days: Option<i32>) -> Out {
        writes(self.lib.snooze(id, days.map(i64::from)))
    }
    pub fn opened(&self, id: &str) -> Out {
        write(&self.lib.opened(id))
    }
    pub fn trash(&self, id: &str) -> Out {
        write(&self.lib.trash(id))
    }
    pub fn restore(&self, id: &str) -> Out {
        write(&self.lib.restore(id))
    }
    pub fn purge(&self, id: &str) -> Out {
        write(&self.lib.purge(id))
    }
    pub fn empty_trash(&self) -> Out {
        write(&self.lib.empty_trash())
    }
    /// Any other change, e.g. something for the Shelf.
    pub fn change(&self, op: &str) -> Out {
        write(&Writes {
            changes: vec![Change::new(read(op)?)],
            ..Writes::default()
        })
    }
    pub fn add_point(&self, new: &str) -> Out {
        writes(self.lib.add_point(read(new)?))
    }
    pub fn put_back(&self, point: &str) -> Out {
        write(&self.lib.put_back(read(point)?))
    }
    pub fn edit_point(&self, id: &str, edit: &str) -> Out {
        write(&self.lib.edit_point(id, read(edit)?))
    }
    pub fn remove_point(&self, id: &str) -> Out {
        write(&self.lib.remove_point(id))
    }
    pub fn not_yet(&self, id: &str) -> Out {
        writes(self.lib.not_yet(id))
    }
    pub fn answer(&self, id: &str, text: &str) -> Out {
        writes(self.lib.answer(id, text))
    }
    pub fn refile(&self, id: &str, subject: &str, everywhere: bool) -> Out {
        writes(self.lib.refile(id, subject, everywhere))
    }

    // And these with what to show.

    pub fn search(&self, q: &str, recent: bool, limit: usize) -> Out {
        let order = if recent { Order::Recent } else { Order::Score };
        write(&self.lib.search(&query(q)?, order, limit))
    }
    /// The note, or `null`.
    pub fn get(&self, id: &str) -> Out {
        write(&self.lib.get(id))
    }
    pub fn due(&self, limit: usize) -> Out {
        write(&self.lib.due(limit))
    }
    pub fn trashed(&self) -> Out {
        write(&self.lib.trashed())
    }
    pub fn stats(&self) -> Out {
        write(&self.lib.stats())
    }
    pub fn clashing(&self) -> Out {
        write(&self.lib.clashing())
    }
    pub fn tags(&self) -> Out {
        write(&self.lib.tags())
    }
    pub fn topics(&self) -> Out {
        write(&self.lib.topics())
    }
    pub fn graph(&self) -> Out {
        write(&self.lib.graph())
    }
    pub fn points(&self) -> Out {
        write(&self.lib.points())
    }
    pub fn find_points(&self, q: &str, limit: usize) -> Out {
        write(&self.lib.find_points(&query(q)?, limit))
    }
    pub fn guess_subject(&self, source: Option<String>, url: Option<String>) -> Option<String> {
        self.lib.guess_subject(source.as_deref(), url.as_deref())
    }
    pub fn companion_count(&self, id: &str) -> usize {
        self.lib.companion_count(id)
    }
}
