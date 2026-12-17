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

## 2026-12-17: Neon, accounts, the apps

Storage moved to **Neon only**, behind one server, with **accounts**. The local vault, SQLite index and sync plan are gone; `tn export` writes Markdown files when you want a copy.

- **Server** (`cairn-server`, axum + sqlx 0.9): `users`, `sessions`, `notes(user_id, …)`. Argon2id passwords; session tokens are 32 random bytes, stored as BLAKE3 hashes; 10 failed sign-ins per 15 minutes per username, then 429. Every note query filters by `user_id`. Notes carry a `version`; stale edits get 409. Trash via `deleted_at`, purged after 30 days.
- **Search on Postgres**: generated `tsvector` (title A, tags B, body C) + GIN. `array_to_string` isn't immutable, so a small immutable wrapper feeds the generated column. Query terms become `to_tsquery` with `:*` prefixes; only letters and digits pass through.
- **Neon gotchas**: (1) the pooled endpoint (`-pooler`, PgBouncer transaction mode) breaks concurrent queries ("bind message supplies 1 parameters, but prepared statement requires 3"); the server now rewrites a pooled URL to the direct endpoint. (2) sqlx ignores `channel_binding=require` (warning only). (3) `dotenvy` rejects a value with a trailing space; replaced with a tolerant reader that also accepts `DATABASE_URI`.
- **sqlx 0.9** refuses `format!`-built SQL unless wrapped in `AssertSqlSafe`; only fixed column lists are spliced in.
- `sqlx`'s optional SQLite driver links its own `libsqlite3-sys`, which clashed with `rusqlite` 0.44 even though unused (Cargo resolves `links` across optional deps). Moot now that rusqlite is gone.
- **CLI** is a client: `tn login` (username → continue or create), offline queue for `tn add` (15 s timeout, then queued and sent next run), `tn open` edits the full Markdown and patches with the version.
- **Web UI** (Svelte 5): sign-in, inbox triage, search with filters, note page (CodeMirror editor, backlinks, unwritten links create notes), review (keys d/s/k/a/o/n), graph (force-graph), tags, settings. Design: granite/slate palette, trail-blaze kind markers, priority as a cairn of 0–3 stones, Overpass type. PWA with Android share target; captures queue in IndexedDB when the server is unreachable. Editor and graph load on demand (main bundle 191 KB).
- **Extension** (MV3): context menu, Alt+Shift+S, popup sign-in. Verified from a `chrome-extension://` origin: check 200, login 200, save 201. Headless Chrome won't render unpacked extension pages, so the popup UI itself was not screenshot-tested.
- **Desktop** (Tauri 2): bundles the same UI; tray; Ctrl+Shift+Space opens a quick window pre-filled with the clipboard (selected) and the foreground window's title (Win32 `GetWindowTextW`). Launch-tested; the hotkey still needs a hands-on try.
- **Tested**: 19 core + 8 server unit tests, an integration test against Neon (two throwaway users, isolation, search, links, versions, trash, import), CLI end to end against a local server, UI screenshots (desktop/mobile, light/dark).

Next: deploy to Render; then search by meaning (pgvector) and the Claude Code connection (MCP).

## 2026-12-17: tag suggestions, trash

- **Tag suggestions.** Typing `#` in the capture box (inbox, new note, desktop quick capture) shows matching tags under the text, most used first; ↑/↓, Enter/Tab, Esc. The note editor uses CodeMirror's autocomplete with the same list. Tags come from `GET /api/tags`, cached for a minute and dropped whenever notes change. CodeMirror's own tooltip style (`.cm-tooltip.cm-tooltip-autocomplete > ul`) beats a plainer selector, so the theme has to match its specificity to change the font.
- **Trash.** Delete buttons on inbox rows, the note page and review (`x`), each with Undo. A Trash page lists deleted notes with Restore and Delete forever, plus Empty trash; both permanent actions confirm inline rather than with `confirm()`, which isn't reliable inside the desktop app's webview. New endpoints: `GET /api/trash`, `DELETE /api/trash/{id}` (only notes already in the trash), `DELETE /api/trash`. `Stats` gained `trash`. CLI: `tn trash`, `tn trash restore|delete <id>`, `tn trash empty [--yes]`. The Neon test covers listing, isolation between users, and both kinds of permanent delete.

## 2026-12-18: side panel, sorting from lists, autosave fix, graph

- **Autosave lost text.** Three causes, all in the web app: (1) a save's reply replaced the editor's text with the text as it was when the save was sent, deleting anything typed while it was in flight; (2) saves overlapped and all carried the same version, so the second got a 409 and its edit was dropped; (3) leaving a note within 800 ms of typing cancelled the save. `lib/autosave.svelte.ts` now sends one request at a time with the version from the previous reply, never writes replies into the editor (which only takes outside text through `reset()`), saves on leave, hide and close (`keepalive`), and offers Keep mine / Load theirs on a real conflict. Reproduced with Chrome at 1.5 s latency: the old code ended with an empty body on the server; the new one keeps every character.
- **CodeMirror Esc.** The autocomplete binding swallows `Esc` while a completion lookup is *pending* (after any typing), so the first `Esc` did nothing visible. It's now bound to close the list only when it's showing.
- **Side panel.** Clicking a note opens it beside the list (`?note=<id>` on the current page; Back closes it). The same component is the full page, with a back arrow. Changes made from a list row to the note open in the panel go through the panel's saver, so they don't conflict.
- **Lists sort in place**: icons for rename, keep, done, archive, back to inbox and trash; the blaze opens a type menu. Undo restores the previous status rather than always the inbox.
- **Shortcuts** live in `lib/shortcuts.ts`, which feeds the handlers, the tooltips (`lib/tip.ts`) and the `?` sheet. `g` chords for navigation. App-level `n` no longer fires on the Review page, where `n` means skip.
- **Graph** redrawn as a map: circles in kind colours, tags/sites/repos as labelled waypoints, labels with a halo and placed best-connected first so they don't pile up, hover dims everything but the note and its neighbours, a collision force plus weak centring so loose notes don't drift. It refits when the panel opens unless you've zoomed. Chrome now applies `align-self` to fixed-position boxes: the overlay panel had kept `align-self: start` and shrank to its content.

