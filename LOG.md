# Log

## 2026-12-17: M0, core + CLI

Built `cairn-core` and `cairn-cli`. 21 unit tests passing, clippy clean.

- **Notes** are `notes/<ULID>-<slug>.md` with YAML frontmatter (`serde_yaml_ng`; `serde_yaml` is unmaintained). Frontmatter fields written by other tools (e.g. Obsidian's `aliases`) are kept through `#[serde(flatten)] extra`.
- **Short ids** are the *last* 6 chars of the ULID. The first 10 chars encode time, so notes made close together share a prefix; the tail is random.
- **Index**: `rusqlite` with bundled SQLite. FTS5 works out of the box (porter + unicode61 tokenizer). Chose `rusqlite` over `sqlx` for the local side because it's synchronous; `sqlx` comes in with the Postgres hub (M2).
- **Change detection**: each command compares file size + mtime with the index and re-reads only changed files, so edits in VS Code/Obsidian show up without a watcher. Files without frontmatter are adopted (id added); copies of a note get a new id.
- **Ranking**: `-bm25` (weights: title 10, tags 5, body 1) × priority × recency (90-day half-life, floor 0.3) × opens × backlinks. Untuned.
- **Query syntax**: words (prefix match), `"phrases"`, `-exclude`, `kind:`, `is:`, `#tag`/`tag:`, `repo:`, `from:` (source type or domain), `p:`, `before:`/`after:`. Every user term is quoted before it reaches FTS5, so punctuation can't cause syntax errors.
- `ulid` 3.0 renamed `Ulid::new()` to `Ulid::generate()`.

Next (M1): `tn import keep` and `tn import scan`. The Claude Code connection (`cairn-mcp`) moved to Later; notes from Claude get saved manually with `tn add` for now.

## 2026-12-17: renamed to Cairn

`tn` became `tn`: crates `cairn-core` / `cairn-cli`, binary `tn`, env vars `CAIRN_VAULT` / `CAIRN_EDITOR`, default vault `~/cairn`, index folder `.cairn/`. The repo folder is still `take-the-note`.

Command renamed back to `tn` ("take note"); the project, crates, vault and env vars stay Cairn.
