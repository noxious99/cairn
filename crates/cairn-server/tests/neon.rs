//! Runs against the real database in `DATABASE_URL` (from the repo's `.env`).
//! Creates two throwaway users (`t-<random>`) and deletes them afterwards, so it
//! is safe to run against your real Neon database. Skipped when no URL is set.

use cairn_core::{NotePatch, Order, Query, Status};
use cairn_server::api::NoteInput;
use cairn_server::auth;
use cairn_server::db::Db;
use cairn_server::error::ApiError;

fn database_url() -> Option<String> {
    let _ = dotenvy::from_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env"));
    std::env::var("DATABASE_URL").ok().filter(|u| !u.is_empty())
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
    let me = db.session_user(&auth::token_hash(&token)).await?.unwrap();
    assert_eq!(me.id, alice);
    assert!(db.session_user("nope").await?.is_none());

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

    // Trash and restore
    db.trash(alice, &hub.id).await?;
    assert_eq!(db.stats(alice).await?.notes, 1);
    db.restore(alice, &hub.id).await?;
    assert_eq!(db.stats(alice).await?.notes, 2);

    // Import never duplicates
    let batch = vec![NoteInput {
        body: "from keep".into(),
        imported: Some("keep:a.json".into()),
        ..NoteInput::default()
    }];
    assert_eq!(db.import(alice, batch.clone()).await?.imported, 1);
    let again = db.import(alice, batch).await?;
    assert_eq!((again.imported, again.skipped), (0, 1));
    assert_eq!(db.export(alice).await?.len(), 3);
    Ok(())
}
