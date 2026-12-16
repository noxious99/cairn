# Cairn

A cairn is a small stack of stones hikers leave to mark a trail: quick to drop, linked into a path, there to find your way back.

Cairn is one place for every note: snippets from websites, ideas and fixes from Claude, "look at this later", long write-ups. Notes are plain Markdown files linked as a graph (no folders), indexed for fast search. The command is `tn`, short for "take note".

See [PLAN.md](PLAN.md) for the design and roadmap, [LOG.md](LOG.md) for progress.

## Install

```sh
cargo install --path crates/cairn-cli
```

This puts `tn` in `~/.cargo/bin`. Notes live in `~/cairn` unless you set `CAIRN_VAULT` (or pass `--vault`).

## Use

```sh
tn add "tokio::select! cancels the losing branch" -t rust,async -u https://docs.rs/tokio
tn add "split the struct borrow" -k fix -p 2      # kind + priority (0-3)
cargo build 2>&1 | tn add - -k fix                 # from stdin
tn add                                             # write it in your editor
tn add "quick thought" -e                          # save, then open in editor

tn find borrow kind:fix #rust                      # best match first
tn find from:docs.rs after:2026-12-01
tn list                                            # newest first
tn inbox                                           # waiting for triage

tn show a1b2c3                                     # by short id (or part of the title)
tn open a1b2c3                                     # edit in $CAIRN_EDITOR or VS Code
tn set a1b2c3 -s active -p 3 -t parser --untag misc
tn done a1b2c3
tn rm a1b2c3                                       # moves to .cairn/trash

tn where                                           # vault path and counts
tn reindex                                         # rebuild the index from the files
```

Add `--json` to any command for machine-readable output. `tn find --help` lists the query syntax.

Inside a git repo, `tn add` records the repo and branch, so `tn find repo:my-project` finds notes made there.

## Vault layout

```
~/cairn/
  notes/<ULID>-<slug>.md      one note per file: YAML frontmatter + Markdown
  .cairn/index.db             search index (safe to delete; rebuilt from the files)
  .cairn/trash/               removed notes
```

You can edit or add files with any editor (VS Code, Obsidian). The next `tn` command picks up the changes. Plain `.md` files without frontmatter get an id added automatically.

## Develop

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

| Crate | What |
|---|---|
| `crates/cairn-core` | Note model, vault, SQLite/FTS5 index, query parser, ranking |
| `crates/cairn-cli` | The `tn` command |
