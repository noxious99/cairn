//! Runs against the real database in `DATABASE_URL` (from the repo's `.env`).
//! Creates two throwaway users (`t-<random>`) and deletes them afterwards, so it
//! is safe to run against your real Neon database. Skipped when no URL is set.

use cairn_core::{NotePatch, Order, Query, Status};
use cairn_server::api::{NoteInput, ShelfInput};
use cairn_server::auth;
use cairn_server::db::Db;
use cairn_server::error::ApiError;

fn database_url() -> Option<String> {
    cairn_server::database_url_from(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.env"
    )))
}

fn throwaway_name() -> String {
    format!("t-{}", ulid::Ulid::generate()).to_lowercase()
}

#[tokio::test]
async fn notes_are_per_user_and_searchable() {
    let Some(url) = database_url() else {
        eprintln!("skipping: DATABASE_URL not set");
        return;
    };
    let db = Db::connect(&url).await.expect("connect to Neon");
    let hash = auth::hash_password("a good password".into()).await.unwrap();
    let alice = db.create_user(&throwaway_name(), &hash).await.unwrap();
    let bob = db.create_user(&throwaway_name(), &hash).await.unwrap();

    let result = run(&db, &alice.id, &bob.id).await;

    db.delete_user(&alice.id).await.unwrap();
    db.delete_user(&bob.id).await.unwrap();
    result.unwrap();
}

async fn run(db: &Db, alice: &str, bob: &str) -> Result<(), ApiError> {
    // Sessions
    let token = auth::new_token()?;
    db.create_session(alice, &auth::token_hash(&token), Some("test"))
        .await?;
    let (me, device) = db.session_user(&auth::token_hash(&token)).await?.unwrap();
    assert_eq!(me.id, alice);
    assert_eq!(device.as_deref(), Some("test"));
    assert!(db.session_user("nope").await?.is_none());

    // Shelf: shared by the user's devices, marked "mine" on the one that added it
    let link = db
        .shelve(
            alice,
            ShelfInput {
                url: Some("https://docs.rs/tokio".into()),
                title: Some("tokio".into()),
                text: None,
            },
            "phone",
            Some("web on Android"),
        )
        .await?;
    assert!(link.mine);
    let on_pc = db.shelf(alice, "desktop").await?;
    assert_eq!(on_pc.len(), 1);
    assert!(!on_pc[0].mine);
    assert_eq!(on_pc[0].from.as_deref(), Some("web on Android"));
    assert!(db.shelf(bob, "desktop").await?.is_empty());
    assert!(!db.unshelve(bob, &link.id).await?);
    assert!(db.unshelve(alice, &link.id).await?);
    assert!(db.shelf(alice, "phone").await?.is_empty());

    // Notes, search, links
    let hub = db
        .create(
            alice,
            NoteInput {
                body: "Rust lifetimes explained".into(),
                tags: vec!["rust".into()],
                ..NoteInput::default()
            },
        )
        .await?;
    let fix = db
        .create(
            alice,
            NoteInput {
                body: "Borrow checker fix, see [[Rust lifetimes explained]] #parser".into(),
                priority: Some(2),
                url: Some("https://docs.rs/tokio".into()),
                ..NoteInput::default()
            },
        )
        .await?;
    let hits = db
        .search(alice, Query::parse("borr").unwrap(), Order::Score, 10)
        .await?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, fix.id);
    assert!(hits[0].snippet.is_some());
    assert_eq!(
        db.search(
            alice,
            Query::parse("#parser from:docs.rs kind:snippet").unwrap(),
            Order::Score,
            10
        )
        .await?
        .len(),
        1
    );
    assert_eq!(db.get(alice, &hub.id).await?.backlinks[0].id, fix.id);
    assert_eq!(
        db.get(alice, &fix.id).await?.links[0].id.as_deref(),
        Some(hub.id.as_str())
    );
    assert_eq!(db.resolve(alice, &fix.short_id).await?, fix.id);

    // Another user sees none of it.
    assert!(
        db.search(bob, Query::default(), Order::Recent, 10)
            .await?
            .is_empty()
    );
    assert!(matches!(
        db.get(bob, &fix.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        db.trash(bob, &fix.id).await,
        Err(ApiError::NotFound(_))
    ));

    // Edits bump the version; editing an old version is refused.
    let done = db
        .update(
            alice,
            &fix.id,
            NotePatch {
                status: Some(Status::Done),
                ..NotePatch::default()
            },
            Some(fix.version),
        )
        .await?;
    assert_eq!(done.version, fix.version + 1);
    let stale = db
        .update(alice, &fix.id, NotePatch::default(), Some(fix.version))
        .await;
    assert!(matches!(stale, Err(ApiError::Conflict(_))));

    // Review, tags, graph, stats
    let snoozed = db.snooze(alice, &hub.id, Some(5)).await?;
    assert!(snoozed.meta.resurface.is_some());
    assert!(db.tags(alice).await?.iter().any(|t| t.tag == "rust"));
    assert!(
        db.graph(alice)
            .await?
            .edges
            .iter()
            .any(|e| e.kind == "link")
    );
    assert_eq!(db.stats(alice).await?.notes, 2);

    // Trash, restore, delete for good, empty
    db.trash(alice, &hub.id).await?;
    let stats = db.stats(alice).await?;
    assert_eq!((stats.notes, stats.trash), (1, 1));
    let trashed = db.trashed(alice).await?;
    assert_eq!(trashed[0].id, hub.id);
    assert!(trashed[0].deleted_at.is_some());
    assert!(db.trashed(bob).await?.is_empty());
    assert!(matches!(
        db.purge(bob, &hub.id).await,
        Err(ApiError::NotFound(_))
    ));
    db.restore(alice, &hub.id).await?;
    assert_eq!(db.stats(alice).await?.notes, 2);
    assert!(
        matches!(db.purge(alice, &hub.id).await, Err(ApiError::NotFound(_))),
        "only trashed notes can be purged"
    );
    let extra = db
        .create(
            alice,
            NoteInput {
                body: "short-lived".into(),
                ..NoteInput::default()
            },
        )
        .await?;
    db.trash(alice, &extra.id).await?;
    db.purge(alice, &extra.id).await?;
    assert!(db.trashed(alice).await?.is_empty());
    let extra = db
        .create(
            alice,
            NoteInput {
                body: "also short-lived".into(),
                ..NoteInput::default()
            },
        )
        .await?;
    db.trash(alice, &extra.id).await?;
    assert_eq!(db.empty_trash(alice).await?, 1);
    assert_eq!(db.stats(alice).await?.trash, 0);

    // Topics: chips only; hashtags in the text stay out until adopted
    let parser = db
        .create(
            alice,
            NoteInput {
                body: "split the borrow #idea".into(),
                tags: vec!["rust".into(), "cairn".into()],
                ..NoteInput::default()
            },
        )
        .await?;
    db.create_group(alice, "Languages").await?;
    db.create_group(alice, "Side projects").await?;
    assert!(db.create_group(alice, "side  PROJECTS").await.is_err());
    db.place_topic(alice, "rust", Some("Languages")).await?;
    db.place_topic(alice, "cairn", Some("Side projects"))
        .await?;
    let topics = db.topics(alice).await?;
    let names: Vec<&str> = topics.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Languages", "Side projects"]);
    assert_eq!(topics.groups[0].tags[0].tag, "rust");
    assert!(topics.hashtags.iter().any(|h| h.tag == "idea"));
    assert!(!topics.ungrouped.iter().any(|u| u.tag == "idea"));
    let in_group = db
        .search(
            alice,
            Query::parse("group:side-projects").unwrap(),
            Order::Recent,
            10,
        )
        .await?;
    assert_eq!(in_group.len(), 1);
    assert_eq!(in_group[0].id, parser.id);
    assert!(db.topics(bob).await?.groups.is_empty());

    // Rename merges and keeps the group; adopting a hashtag makes it a topic
    db.rename_topic(alice, "cairn", "rust").await?;
    let note = db.get(alice, &parser.id).await?;
    assert_eq!(note.meta.tags, ["rust"]);
    assert_eq!(db.adopt_hashtag(alice, "idea").await?.notes, 1);
    let topics = db.topics(alice).await?;
    let idea = topics.ungrouped.iter().find(|u| u.tag == "idea").unwrap();
    assert_eq!(idea.suggest.as_deref(), Some("Languages"));
    db.delete_topic(alice, "idea").await?;
    assert_eq!(
        db.get(alice, &parser.id).await?.body,
        "split the borrow #idea"
    );
    db.rename_group(alice, "Languages", "Code").await?;
    assert_eq!(db.topics(alice).await?.groups[0].name, "Code");
    db.delete_group(alice, "Side projects").await?;

    // Today's cairn: sorting adds a stone
    let before = db.today(alice, 360).await?.sorted;
    db.update(
        alice,
        &parser.id,
        NotePatch {
            status: Some(Status::Active),
            ..NotePatch::default()
        },
        None,
    )
    .await?;
    assert_eq!(db.today(alice, 360).await?.sorted, before + 1);
    assert_eq!(db.today(bob, 360).await?.sorted, 0);

    // Import never duplicates
    let batch = vec![NoteInput {
        body: "from keep".into(),
        imported: Some("keep:a.json".into()),
        ..NoteInput::default()
    }];
    assert_eq!(db.import(alice, batch.clone()).await?.imported, 1);
    let again = db.import(alice, batch).await?;
    assert_eq!((again.imported, again.skipped), (0, 1));
    assert_eq!(db.export(alice).await?.len(), 4);
    Ok(())
}
