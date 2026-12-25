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

## 2026-12-21: the Shelf

The problem: a link seen on the phone, wanted on the PC. First idea was a one-way "send to computer"; the Shelf replaced it because it works in every direction and is just a place, with nothing to deliver.

- **Server.** `shelf` table (url, title, text, the device and session that added it); `GET/POST /api/shelf`, `DELETE /api/shelf/{id}`. Only http(s) links; a lone link sent as text becomes the link; 20,000 characters at most; 100 items per person; anything older than 7 days is left out and purged at startup.
- **Live updates by long poll.** `GET /api/shelf?rev=&wait=50` returns at once if the per-user counter differs from `rev`, else waits on a `tokio::sync::watch` until a change or the timeout (204). Counters start at the server's start time in ms, so a counter from before a restart never matches. Ctrl+C ends waiting requests at once.
- **Session cache.** Every request used to look up its session in Postgres, so a poll every 50 s would keep Neon awake around the clock. Sessions are now cached in memory for an hour; sign-out, password change and account deletion drop them immediately. The session lookup now returns the device name too, for "from web on Android".
- **Web.** `lib/shelf.svelte.ts` keeps one long poll per page; Shelf page with a paste box, page-wide Ctrl+V and a loading skeleton; Put on Shelf on the Android share screen and the desktop quick window; Shelf items queue in IndexedDB like notes when the server is asleep. The phone's bottom bar shows Shelf instead of Graph.
- **Desktop corner card.** A third window (`#/card`) watches the Shelf and shows items from other devices it hasn't shown before; on a new install everything already there counts as seen. Tauri's `show()` activates the window and would take the keyboard, and tao clears its "don't focus" flag after creating the window, so the card is shown with Win32 `ShowWindow(SW_SHOWNOACTIVATE)` + `HWND_TOPMOST` and hidden with `SW_HIDE`. Links open through `tauri-plugin-opener`, after checking they're http(s).
- **Extension.** Right-click a link or page: Put on Cairn Shelf.
- **Tested.** Unit tests for the hub, link check and input cleaning; the Neon test covers per-user isolation and "mine"; a script against a local server checked that a waiting device wakes within a second of a put or remove and that sign-out still takes effect at once; screenshots of the page (desktop, phone), the share screen and the card. The card window itself still needs a hands-on try in the installed app.

## 2026-12-21: Home, topics in groups, loaders

- **Home** is the new first page: greeting, the capture box (Save or Put on Shelf), Inbox and Review tiles with what's waiting and one button each, Recent, the Shelf, and "your cairn today". Laid out from a mockup the user approved (granite dark and light). On a phone the Shelf comes before Recent and the tiles shrink to a count and a button.
- **Type.** Headings and counts are DINish Condensed (an open DIN, road-sign lettering; fontsource, 600/700, self-hosted); text stays Overpass. The variable DINish file 404s on the CDN, so the condensed family's static weights are used.
- **Your cairn today.** `activity(user_id, at, what)`: `Db::modify` adds a row when `review::stone(before, after)` says the change sorted a note (out of the inbox) or reviewed one (a due note snoozed, finished or put away). `GET /api/today?tz=` counts since local midnight, with the browser's UTC offset. Rows older than 3 days are purged.
- **Topics and groups.** Decided with the user from a side-by-side mockup: groups of tags, not one category per note, and topics kept apart from hashtags in the text. Topics are the note's `tags` field (chips); `all_tags` still includes `#words` for search. `tag_groups` + `tag_group_members` (a topic in at most one group; renaming a group cascades). `GET /api/topics` returns groups with counts, ungrouped topics with a suggested group (the group of the topics they're most often used with), and hashtags that aren't topics. Rename (merges into an existing topic), delete and "make this hashtag a topic" go through the note model one note at a time, so versions and `all_tags` stay right. Search: `group:<slug>`.
- **Loaders.** Skeleton rows on every list, a note-shaped skeleton while a note opens, spinners in busy buttons and in the search box, the stone-stacking loader for the graph, and a "waking the server" strip: `request()` counts requests in flight and flags any unanswered after 2.5 s (long polls excluded). The left menu ends with a status box: saved, waiting to send, or waking.
- **Small things.** `Ctrl+K` focuses search; theme button in the top bar; the rail's topic tree remembers which groups are closed, and the last topics seen are kept in localStorage so the tree draws before the server answers. The desktop quick window is 60 px taller for the topic row.
- **Tested.** Unit tests for stones, `group:` and name cleaning; the Neon test covers groups, slugs, rename-merge, adopting a hashtag, deleting a topic (the hashtag stays in the text) and the day count. In headless Edge: Home (dark, light, phone), Topics, a note with the picker, and a scripted capture that typed a topic + Enter, clicked a hashtag suggestion and saved; the server stored both topics and the text kept its `#idea`.

## 2026-12-25: study points, notes on the device

Two problems from real use: saving each "study this later" as a whole note was too slow while reading, and every click waited for the server.

- **Study points.** One line, a quote, a source, one subject (an existing topic); not a note, so it stays out of the inbox and the graph. The subject is guessed: the one this page or document had last (by cleaned title, not by site), else the one used in the past two hours, else none. It never asks. "Not yet" brings a point back after 1, 3, 7, 21 days; writing the answer makes a note. `crates/cairn-core/src/points.rs`.
- **The bar.** `Ctrl+Shift+Space` now opens a one-line window; `Tab` opens the old one. No clipboard pre-fill any more. The highlight comes from UI Automation (`apps/desktop/src/front.rs`), asked on its own thread with a 250 ms limit. `Ctrl+C` is only ever sent to a short list of PDF and ebook readers, with the whole clipboard saved and put back.
- **Changes, not requests.** Every edit is a `Change` with an id (`changes.rs`). The device applies it and queues it; the server applies the same code and remembers the id, so a resend after a lost answer does nothing. An edit to the text carries the text it was written over, for a three-way merge (`diffy`).
- **Numbering.** `users.seq` goes up with every write to a note or point, set by database triggers and taken under a lock on the user's row, so numbers become visible in order and "everything after N" can't skip one. Every writing transaction locks that row first, which also rules out deadlocks. `GET /api/sync?since=&rev=&wait=` is a long poll like the Shelf's; waiting never touches the database, so Neon still sleeps.
- **On the device.** `library.rs` holds all notes in memory: the server's copy, waiting changes on top, and our text where there's a clash. It never stores anything itself; it returns what to write, `web/src/lib/db.ts` writes it to IndexedDB in one transaction, and only then is it shown, in every window. Compiled to WebAssembly (700 KB, about 240 KB compressed; the `regex` crate was over half of that, so tags and links are scanned by hand now). One window at a time talks to the server (Web Locks).
- **The old offline queue** had holes: a note queued while it was being sent could be overwritten, an error from the server dropped the item, and all three desktop windows sent the same queue. It's gone; anything left in it is moved over on first start. `tn` and the extension got queues with ids as well.
- **Found while testing.** If another device's change arrived between our edit and the server's answer to it, the core showed their text and then recorded *that* as ours: the edit was lost. The same for a note deleted for good meanwhile. Fixed, with a test that delivers news at that moment. The editor also wasn't available offline until it had been opened once; it's precached now. And servers starting at the same moment (tests do, and a deploy can) tripped over each other redefining the triggers' functions; setting up the tables now takes a lock.
- **Tested.** Core and server tests, the server ones against a local Postgres 17 (not Neon this time), with several writers at once; a script with two headless Chrome devices: offline saves and reloads, merging, a clash, fast typing during saves, study points, signing out. The extension's queue and `tn` against a local server, up and down. The bar, the highlight in real programs, and giving the keyboard back need a hands-on try in the installed app.
