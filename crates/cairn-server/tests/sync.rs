//! Devices staying the same as the database, through the real one in `DATABASE_URL`.
//! Like `neon.rs`: throwaway users, deleted afterwards; skipped when no URL is set.

use std::sync::Arc;

use cairn_core::changes::{Change, Op, ShelfAdd};
use cairn_core::library::{Library, Writes};
use cairn_core::points::NewPoint;
use cairn_core::sync::{Outcome, PushReply};
use cairn_core::{NotePatch, Order, Query};
use cairn_server::api::NoteInput;
use cairn_server::auth;
use cairn_server::db::Db;

async fn connect() -> Option<Db> {
    let env = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env");
    let Some(url) = cairn_server::database_url_from(std::path::Path::new(env)) else {
        eprintln!("skipping: DATABASE_URL not set");
        return None;
    };
    Some(Db::connect(&url).await.expect("connect"))
}

async fn person(db: &Db) -> String {
    let name = format!("t-{}", ulid::Ulid::generate()).to_lowercase();
    let hash = auth::hash_password("a good password".into()).await.unwrap();
    db.create_user(&name, &hash).await.unwrap().id
}

/// A device: its library, and what it hasn't sent.
#[derive(Default)]
struct Device {
    lib: Library,
    outbox: Vec<Change>,
    synced: bool,
}

impl Device {
    fn act(&mut self, w: Writes) {
        self.outbox.extend(w.changes.clone());
        self.lib.absorb(w);
    }

    async fn sync(&mut self, db: &Db, user: &str) {
        let results = db
            .apply_changes(user, &self.outbox, "session", Some("test"))
            .await
            .unwrap();
        let since = self.synced.then(|| self.lib.seq());
        let delta = Some(db.changes_since(user, since).await.unwrap());
        // Through JSON, as over the network
        let reply = serde_json::to_string(&PushReply { results, delta }).unwrap();
        let reply: PushReply = serde_json::from_str(&reply).unwrap();
        let w = self.lib.received(&reply.results, reply.delta);
        self.outbox.retain(|c| !w.done.contains(&c.id));
        self.outbox.extend(w.changes.clone());
        self.lib.absorb(w);
        self.synced = true;
    }

    fn titles(&self) -> Vec<String> {
        let mut t: Vec<String> = self
            .lib
            .search(&Query::default(), Order::Recent, 500)
            .into_iter()
            .map(|h| h.title)
            .collect();
        t.sort();
        t
    }
}

fn input(body: &str) -> NoteInput {
    NoteInput {
        body: body.into(),
        ..NoteInput::default()
    }
}

fn body(text: &str) -> NotePatch {
    NotePatch {
        body: Some(text.into()),
        ..NotePatch::default()
    }
}

#[tokio::test]
async fn devices_and_database_agree() {
    let Some(db) = connect().await else { return };
    let user = person(&db).await;
    let (mut pc, mut phone) = (Device::default(), Device::default());

    // Made offline on two devices
    let w = pc.lib.add_note(input("from the pc #rust")).unwrap();
    pc.act(w);
    let new = NewPoint {
        text: "why is entropy never negative? #physics".into(),
        source: Some("thermo.pdf - SumatraPDF".into()),
        ..NewPoint::default()
    };
    let w = phone.lib.add_point(new).unwrap();
    phone.act(w);
    pc.sync(&db, &user).await;
    phone.sync(&db, &user).await;
    pc.sync(&db, &user).await;
    assert_eq!(phone.titles(), ["from the pc #rust"]);
    assert_eq!(pc.lib.points()[0].point.subject.as_deref(), Some("physics"));
    assert_eq!(db.stats(&user).await.unwrap().study, 1);

    // The same request twice (its answer got lost) counts once, open counts too
    let id = pc.lib.search(&Query::default(), Order::Recent, 1)[0]
        .id
        .clone();
    let opened = pc.lib.opened(&id).changes;
    for _ in 0..2 {
        db.apply_changes(&user, &opened, "s", None).await.unwrap();
    }
    pc.sync(&db, &user).await;
    assert_eq!(
        pc.lib.search(&Query::default(), Order::Recent, 1)[0].opens,
        1
    );

    // An old client (tn, the extension) writes; devices hear about it
    let mut old = input("from the terminal");
    old.id = Some(cairn_core::note::new_id());
    db.create(&user, old.clone()).await.unwrap();
    db.create(&user, old).await.unwrap();
    phone.sync(&db, &user).await;
    assert_eq!(phone.titles(), ["from the pc #rust", "from the terminal"]);

    // Both write the same line
    pc.sync(&db, &user).await;
    let w = pc.lib.edit_note(&id, body("pc words"), None).unwrap();
    pc.act(w);
    let w = phone.lib.edit_note(&id, body("phone words"), None).unwrap();
    phone.act(w);
    pc.sync(&db, &user).await;
    phone.sync(&db, &user).await;
    let n = phone.lib.get(&id).unwrap();
    assert_eq!(
        (n.dto.body.as_str(), n.theirs.as_deref()),
        ("phone words", Some("pc words"))
    );
    assert_eq!(db.get(&user, &id).await.unwrap().body, "pc words");

    // Studying counts as a stone; renaming a topic moves its points
    let point = phone.lib.points()[0].point.id.clone();
    let before = db.today(&user, 0).await.unwrap().reviewed;
    let w = phone.lib.not_yet(&point).unwrap();
    phone.act(w);
    phone.sync(&db, &user).await;
    assert_eq!(db.today(&user, 0).await.unwrap().reviewed, before + 1);
    db.rename_topic(&user, "physics", "thermodynamics")
        .await
        .unwrap();
    pc.sync(&db, &user).await;
    let p = pc.lib.points().remove(0);
    assert_eq!(p.point.subject.as_deref(), Some("thermodynamics"));
    assert!(!p.ready);

    // Deleted for good on one, gone on the other
    let w = pc.lib.remove_point(&point);
    pc.act(w);
    let w = pc.lib.trash(&id);
    pc.act(w);
    let w = pc.lib.purge(&id);
    pc.act(w);
    pc.sync(&db, &user).await;
    phone.sync(&db, &user).await;
    assert!(phone.lib.points().is_empty());
    assert_eq!(phone.titles(), ["from the terminal"]);

    // A device from another database starts over
    let delta = db.changes_since(&user, Some(1_000_000)).await.unwrap();
    assert!(delta.full);

    // With notes, points and everything else in it
    db.delete_user(&user).await.unwrap();
}

#[tokio::test]
async fn one_bad_change_does_not_hold_up_the_rest() {
    let Some(db) = connect().await else { return };
    let user = person(&db).await;
    let lib = Library::default();
    let mut nul = lib.add_note(input("x")).unwrap().changes.remove(0);
    if let Op::NoteAdd { note } = &mut nul.op {
        note.body = "a\0b".into(); // Postgres can't store this
    }
    let shelf = Change::new(Op::ShelfAdd {
        item: ShelfAdd {
            id: cairn_core::note::new_id(),
            url: Some("javascript:alert(1)".into()),
            ..ShelfAdd::default()
        },
    });
    let good = lib.add_note(input("fine")).unwrap().changes.remove(0);
    let link = Change::new(Op::ShelfAdd {
        item: ShelfAdd {
            id: cairn_core::note::new_id(),
            text: Some("https://docs.rs/tokio".into()),
            ..ShelfAdd::default()
        },
    });
    let all = [nul, shelf, good, link];
    for _ in 0..2 {
        let results = db.apply_changes(&user, &all, "s", None).await.unwrap();
        let outcomes: Vec<Outcome> = results.iter().map(|r| r.outcome).collect();
        use Outcome::{Done, Refused};
        assert_eq!(outcomes, [Refused, Refused, Done, Done]);
        assert!(results[0].message.is_some());
    }
    assert_eq!(db.stats(&user).await.unwrap().notes, 1);
    assert_eq!(db.shelf(&user, "s").await.unwrap().len(), 1);
    db.delete_user(&user).await.unwrap();
}

/// Many writers at once, by every route, while a device keeps asking what's new.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_skipped_while_others_write() {
    let Some(db) = connect().await else { return };
    let db = Arc::new(db);
    let user = person(&db).await;
    let shared = db.create(&user, input("shared")).await.unwrap().id;
    let mut writers = tokio::task::JoinSet::new();
    for w in 0..4 {
        let (db, user, shared) = (db.clone(), user.clone(), shared.clone());
        writers.spawn(async move {
            let lib = Library::default();
            for i in 0..8 {
                let text = format!("note {w}-{i}");
                if w % 2 == 0 {
                    let n = db.create(&user, input(&text)).await.unwrap();
                    db.trash(&user, &n.id).await.unwrap();
                    db.restore(&user, &n.id).await.unwrap();
                } else {
                    let mut c = lib.add_note(input(&text)).unwrap().changes;
                    c.extend(lib.opened(&shared).changes);
                    db.apply_changes(&user, &c, "s", None).await.unwrap();
                }
                db.record_open(&user, &shared).await.unwrap();
            }
        });
    }
    let mut device = Device::default();
    loop {
        device.sync(&db, &user).await;
        match writers.try_join_next() {
            Some(done) => done.unwrap(),
            None if writers.is_empty() => break,
            None => {}
        }
    }
    device.sync(&db, &user).await;
    assert_eq!(device.titles().len(), 33);
    let shared = device
        .lib
        .search(&Query::parse("shared").unwrap(), Order::Recent, 1);
    assert_eq!(shared[0].opens, 32 + 16);
    db.delete_user(&user).await.unwrap();
}

/// `tn` and the extension send a point on its own and get its subject back.
#[tokio::test]
async fn a_point_sent_alone_gets_a_subject() {
    let Some(db) = connect().await else { return };
    let user = person(&db).await;
    let send = |text: &str, source: &str, id: Option<String>| {
        let new = NewPoint {
            id,
            text: text.into(),
            source: Some(source.into()),
            ..NewPoint::default()
        };
        db.add_point(&user, new, "session", None)
    };
    let first = send("what is a lifetime? #rust", "The Book", None)
        .await
        .unwrap();
    assert_eq!(first.point.subject.as_deref(), Some("rust"));
    send("orbitals #chemistry", "Atkins", None).await.unwrap();

    // The page it's from decides, before what was used last
    let id = cairn_core::note::new_id();
    for _ in 0..2 {
        // Sent twice, saved once
        let p = send("borrowing?", "The Book", Some(id.clone()))
            .await
            .unwrap();
        assert_eq!(p.point.subject.as_deref(), Some("rust"));
        assert_eq!(p.point.id, id);
    }
    assert_eq!(db.points(&user).await.unwrap().len(), 3);
    assert!(send("  ", "The Book", None).await.is_err());
    db.delete_user(&user).await.unwrap();
}
