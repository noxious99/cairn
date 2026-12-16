# Cairn — plan

One place for every note: a snippet from a website, an idea or fix Claude gave you, a "look at this later", a long write-up. Capture in under 3 seconds from wherever you are, organise as a graph rather than folders, find it again by meaning, and reach it from any device. Rust everywhere it matters.

**Cairn**: a cairn is a small stack of stones hikers leave to mark a trail. You drop one quickly, they link into a path, and they help you find your way back, which is capture, graph and resurfacing. Command: `cairn`. Vault: `~/cairn`.

---

## 1. What is actually broken today

| Symptom | Root cause | What fixes it |
|---|---|---|
| Notes split between Google Keep and `note.md` in random repos | Capture goes to whatever is nearest | Make *this* app the nearest thing in every context (hotkey, terminal, browser, Claude, phone) |
| Can't find a note later | No shared index, no context saved with the note | Every note records *where it came from* (URL, repo, Claude session) + full-text and semantic search |
| "Look into later" never happens | Nothing brings notes back | An inbox, priority, and a resurfacing queue |
| Folder structure doesn't fit | A note belongs to several topics at once | Graph: notes are nodes; links, tags, sources and repos are edges |

## 2. What it borrows from existing tools

| From | Take | Leave |
|---|---|---|
| **Obsidian** | Plain Markdown files you own, `[[wikilinks]]`, backlinks, graph view | Folder tree as primary structure; capture is slow (must open the app) |
| **Memos** | Capture-first timeline, self-hosted server, works from a phone browser | Weak for long notes |
| **Drafts / Raycast notes** | Text first, decide where it goes later | Platform-locked |
| **Readwise** | Resurfacing old highlights on a schedule | Separate paid service |
| **Logseq / Anytype** | Typed notes (fix, idea, snippet) and properties | Heavy block model, complex sync |
| **Trilium** | Single self-hosted server that every device talks to | Proprietary DB format |

The combination none of them offers: **system-wide capture + Claude/terminal capture + graph + resurfacing, on files you own, from one Rust core.**

## 3. Principles

1. **Capture is never more than one keystroke away.** If capture takes longer than switching to Keep, the app has failed.
2. **Files are the truth, the database is a cache.** Notes are `.md` files with YAML frontmatter. The SQLite index can be deleted and rebuilt at any time. The hub keeps a copy in a database for the phone, and it can always be rebuilt from your desktop vault. Your notes outlive the app.
3. **Context is captured automatically.** URL and page title, git repo and branch, "from Claude", time. You never type it.
4. **Organise later, not now.** Everything lands in the Inbox. Triage (link, tag, rank) is a separate, fast step.
5. **One core, many front doors.** All logic lives in one Rust library; CLI, server, MCP, and desktop are thin shells around it.

## 4. The note model (node structure, no folders)

```
vault/
  notes/
    01JF3K8Q2V-borrow-checker-fix-in-parser.md
    01JF3KA77M-tauri-global-shortcut.md
  assets/            # pasted images, attachments
  .cairn/index.db       # derived; safe to delete
```

Flat directory. Filename = ULID + slug (stable id, readable name). Structure comes only from links.

```markdown
---
id: 01JF3K8Q2V
title: Borrow checker fix in parser
kind: fix                # snippet | idea | fix | todo | note
status: inbox            # inbox | active | done | archived
priority: 2              # 0–3
tags: [rust, lifetimes]
source:
  type: claude           # web | claude | terminal | manual | phone
  repo: F:/some-project
  branch: main
  url: null
created: 2026-12-17T01:52:00Z
resurface: 2026-12-24
---
Problem: `cannot borrow *self as mutable more than once`...

Fix: split the struct into two borrows... see [[Rust lifetimes cheat sheet]].
```

**Edges in the graph** (all derived automatically except the first):

| Edge | Source |
|---|---|
| note → note | `[[wikilink]]` in the body (you write these) |
| note → tag | `tags:` / `#tag` |
| note → source | domain of `source.url` (e.g. `docs.rs`), or the repo |
| note → kind | fix / idea / snippet |
| note ~ note | "related" suggestions from semantic similarity (shown, not stored, until you accept) |

So "all fixes from the `take-the-note` repo" or "every snippet from docs.rs tagged async" are graph queries, not folder hunts.

## 5. Capture: the front doors (ordered by value for you)

| # | Where you are | How you capture | What gets saved automatically |
|---|---|---|---|
| 1 | **Anywhere on desktop** | Global hotkey `Ctrl+Shift+Space` → small floating box, pre-filled with the clipboard. `Enter` saves, `Esc` cancels. | Active window title (on Windows this gives the browser tab title), time |
| 2 | **Browser** | Select text → `Alt+S` or right-click "Save to cairn" (tiny WebExtension) | Selection, URL, page title, `kind: snippet` |
| 3 | **Terminal** | `cairn add "text"` (also how ideas and fixes from Claude get saved for now: copy, then `cairn add`), `cairn add -t rust,async`, `cargo build 2>&1 \| cairn add -` | cwd, git repo/branch |
| 4 | **Phone (Android)** | Share from any app → "cairn" (installed PWA registered as a Web Share Target), or a home-screen "quick note" shortcut that opens straight to the capture box | `source.type: phone`, URL + title if shared from Chrome |

Later: **Claude Code** directly. Say "save this fix to notes" and Claude calls a `cairn` MCP tool (see *Later* in §10).

Everything lands in **Inbox** with `status: inbox`.

## 6. Find and rank

**Search** (one box everywhere, also `cairn find`):
- Full-text via SQLite FTS5 (BM25) — handles big notes fine.
- Filters: `kind:fix tag:rust repo:take-the-note from:docs.rs status:inbox before:2026-11`.
- Semantic search (later milestone): local embeddings with `fastembed` (BGE-small, ~23 MB, CPU) stored with `sqlite-vec`. "that thing about rust lifetimes in closures" finds the note even without those words. Results merged with BM25 (hybrid ranking).

**Ranking** — two kinds:
- *Your rank*: `priority 0–3` (one keypress in triage).
- *Computed score* used to order results and the home screen:
  `score = text_relevance × (1 + 0.5·priority) × recency_decay × (1 + log(1 + opens)) × (1 + 0.1·backlinks)`
  Start with this, tune by feel.

**Resurfacing** (the "look into later" problem):
- `todo` and `inbox` notes get a `resurface` date (default +3 days, then +7, +21, like spaced repetition).
- Home screen / `cairn review` shows today's 5–10 due notes: done / snooze / archive / link.
- Stale inbox items (>30 days untouched) are flagged for archive.

## 7. Architecture

```
                         ┌──────────────── cairn-core (Rust lib) ────────────────┐
                         │ vault (md files) · frontmatter parse · link graph   │
                         │ SQLite index + FTS5 · search/rank · file watcher    │
                         │ Store trait (FsStore · PgStore) · sync · embeds    │
                         └───────▲──────────▲──────────▲──────────▲────────────┘
                                 │          │          │          │
                              cairn-cli     cairn-mcp    cairn-server   desktop (Tauri 2)
                              (clap)     (later:   (axum: REST  global hotkey, popup,
                                          rmcp,     + serves     editor, graph view
                                          Claude     web UI/PWA)
                                          Code     on Render
                                                       ▲
                                                       │ HTTPS + bearer token
                                   Android PWA ────────┤
                                   browser extension ──┘
```

**One frontend** (`web/`) is used twice: served by `cairn-server` as the PWA for phone/other machines, and bundled into the Tauri desktop app. Editor: CodeMirror 6 (handles large documents). Graph: `sigma.js` or `cytoscape.js`.

### Multi-device: hub on Render

```
 desktop (Tauri + CLI + MCP)                 Render web service              Neon (Postgres)
 vault/*.md  + local index.db  ◄── sync ──►  cairn-server (Docker)   ◄──────►   notes, links, tags,
                                             serves Svelte PWA                tsvector + pgvector
                                                   ▲
                       Android PWA ────────────────┘  (offline queue in IndexedDB)
```

- **Hub = `cairn-server` on Render**, built from a Dockerfile in the repo and redeployed automatically on push. It serves both the REST API and the built Svelte app, so it is one service and one URL, with no CORS to deal with.
- **Hub storage = Neon (serverless Postgres), not Render's disk.** Render's free tier has no persistent disk: anything written to the filesystem is lost on restart or redeploy. Keeping the data in Neon means the same code runs on free *and* paid Render. Upgrading only changes the instance type, with no migration.
- **Why Neon fits:** Postgres has the two search features the hub needs built in:
  - **Full-text:** a generated `tsvector` column + GIN index, queried with `websearch_to_tsquery` (supports `"exact phrase"`, `-exclude`, `or`) and ranked with `ts_rank`.
  - **Semantic:** the `pgvector` extension stores the embeddings the desktop computes, so the phone gets "search by meaning" and "related notes" without the hub running a model.
  - Free plan: 1 GB storage per project and 100 compute-hours/month. The database sleeps after 5 min idle and wakes in well under a second, much faster than Render's own wake-up. Text notes are tiny, so 1 GB holds hundreds of thousands of them.
- **Desktop keeps a full local copy** (Markdown files + local SQLite), so it works offline and stays fast. It syncs with the hub: each note carries `(id, hash, base_hash, updated)`. Changed on one side → copy it across. Changed on both → keep both and link them as a conflict for you to resolve. Captures are always *new* notes, so they never conflict. This is the Joplin/Obsidian-Sync model, which is enough for one person.
- **In `cairn-core` this is a `Store` trait** with two implementations: `FsStore` (files + SQLite, desktop) and `PgStore` (Neon, hub). Sync is "diff two stores", which makes good Rust trait practice. The cost of Neon over a SQLite-based host is two SQL dialects (SQLite locally, Postgres on the hub); the trait keeps them apart, with `rusqlite` locally and `sqlx` on the hub.
- **Images and attachments** don't go in Postgres. Notes reference them; the hub stores them in object storage (Cloudflare R2's free tier) when that becomes needed. Text-only notes come first.
- **Auth:** a single bearer token (env var on Render), stored once in the PWA, the desktop app and the browser extension. HTTPS comes from Render.
- **Later, only if conflicts become a real pain:** move note bodies to a CRDT (`loro`, Rust, 1.x stable) so edits merge automatically.

#### Render free vs paid

| | Free | Starter (~$7/mo) |
|---|---|---|
| Spin-down | After 15 min idle; first request takes ~1 min | Always on |
| Capture from phone | Feels instant: saved to the PWA's offline queue, sent once the hub wakes | Instant |
| Search from phone after idle | ~1 min wait on the first query | Instant |
| Desktop | Unaffected (works locally, syncs in the background) | Unaffected |
| Storage | Neon free plan (1 GB, sleeps after 5 min, wakes in under a second) | Same |

**Start on free.** Most use is desktop, and phone capture is hidden behind the offline queue. If waiting for the hub to wake up for phone search gets annoying, switch to Starter in the Render dashboard; no code changes. (A free cron ping to keep the hub awake would use up the 750 free hours/month, so the plan doesn't rely on that.)

## 8. Tech choices

| Area | Choice | Why |
|---|---|---|
| Workspace | Cargo workspace, `crates/` + `apps/` | One core, many binaries |
| Markdown | `pulldown-cmark` + `serde_yaml` for frontmatter | Fast, standard |
| Local index | `rusqlite` (bundled SQLite) + FTS5 | One file, also holds graph + metadata; synchronous, so no async needed until the server |
| IDs | `ulid` | Sortable by time, unique across devices |
| File watching | `notify` | Edits made in VS Code / Obsidian are picked up |
| CLI | `clap` (derive) | |
| Server | `axum` + `tokio`, bearer token auth | |
| MCP (later) | `rmcp` (official Rust MCP SDK), stdio transport | Claude Code integration |
| Desktop | **Tauri 2** + `tauri-plugin-global-shortcut` | Rust backend, small binary, mobile later |
| Frontend | **Svelte 5 + TypeScript + Vite**, built as static files (`adapter-static` if using SvelteKit) | Same build is served by the hub and bundled into Tauri |
| PWA | `vite-plugin-pwa` (service worker, manifest with `share_target`), IndexedDB offline queue | Android share sheet + offline capture |
| Hub hosting | **Render** web service from a `Dockerfile` (multi-stage: `cargo build --release` + `npm run build` → slim image) | Auto-deploy on push |
| Hub storage | **Neon Postgres** via `sqlx` (Postgres feature), `tsvector` full-text, `pgvector` (+ `pgvector` crate) for embeddings, migrations with `sqlx migrate` | Survives Render restarts; free tier; search built in |
| Embeddings | `fastembed` + `sqlite-vec` | Local, no API key, no data leaves the machine |
| Errors / logs | `thiserror` in core, `anyhow` in binaries, `tracing` | |

## 9. Repo layout

```
take-the-note/
  Cargo.toml            # workspace
  crates/
    cairn-core/            # model, vault, index, search, rank, graph
    cairn-cli/             # `cairn` binary
    cairn-server/          # axum API + static web UI (the Render hub)
    cairn-mcp/             # (later) MCP server for Claude Code
  apps/
    desktop/            # Tauri 2 (src-tauri depends on cairn-core)
  web/                  # shared UI (PWA + desktop)
  extension/            # browser WebExtension
  Dockerfile            # hub image for Render
  render.yaml           # Render blueprint (service + env vars)
  PLAN.md               # this file
  LOG.md                # running dev log
```

## 10. Build order

Each step ends with something you use *that day*, so the app replaces Keep early instead of at the end.

**M0 — Core + CLI (a weekend). ✅ Done 2026-12-17.** `cairn-core`: write/read notes, frontmatter, rebuild index, FTS5 search. `cairn-cli`: `add`, `list`, `find`, `open` (opens in `$EDITOR`/VS Code), `inbox`, `reindex`. Auto-detect git repo for `source`.
*Rust you learn:* structs/enums, `serde`, `Result` + `?`, modules, workspaces, `rusqlite`, unit tests with `tempfile`.

**M1 — Import what you already have.** `cairn import keep <takeout-dir>` (Google Keep Takeout JSON: text, labels → tags, pinned → priority, archived → status) and `cairn import scan F:\` (finds stray `note.md`/`notes.md`/`TODO.md` across repos, imports with the repo as source). Both dry-run by default and show what they'd import.
*Rust:* iterators, `serde_json`, `walkdir`, `std::process` exit codes.

**M2 — Hub on Render, Android, browser.**
- `cairn-core`: extract the `Store` trait; add `PgStore` (Neon) with `sqlx` migrations: `notes` table, generated `tsvector` column + GIN index, `links`, `tags`; enable `pgvector`.
- `cairn-server`: REST (create/search/get/update/graph/sync), bearer-token middleware, search via `websearch_to_tsquery` + `ts_rank`, serves `web/dist`.
- `web/` (Svelte): inbox, search, note view/editor, backlinks. PWA manifest with `share_target`, service worker, IndexedDB offline queue.
- `Dockerfile` + `render.yaml`; Render free web service, Neon free project, `CAIRN_TOKEN` / `DATABASE_URL` env vars. Run `cargo sqlx prepare` so the Docker build compiles checked queries without a live DB.
- `cairn sync` on desktop (manual command first; automatic in M3).
- Browser extension posts to the hub (or to the local desktop app when it's running).
- Install the PWA on Android and check that sharing from Chrome / YouTube / Twitter lands in the Inbox.

*Rust:* `tokio`, `axum` extractors and state, `Arc` and shared state, traits with `async fn`, middleware, Docker builds for Rust.

**M3 — Desktop app.** Tauri 2 shell around `web/`; global hotkey quick-capture window (clipboard + active window title); system tray; background sync with the hub every few minutes and on change; `notify` watcher so external edits re-index; graph view (global + local around a note).
*Rust:* Tauri commands and managed state, threads/channels, Windows APIs via the `windows` crate (foreground window title).

**M4 — Ranking and resurfacing.** Priority hotkeys in triage, computed score, `resurface` scheduling, `cairn review` + home "due today" list, stale-inbox detection.

**M5 — Semantic layer.** Embeddings on save, computed **on the desktop** (a free Render instance has too little RAM to run the model comfortably), hybrid search, "related notes" panel, suggested links and tags. The vectors sync to the hub into a `pgvector` column, so phone search can mix keyword (`tsvector`) and meaning (vector distance) without the hub running a model.

**Later, if wanted:** Claude Code connection: `cairn-mcp` (`rmcp`, stdio) with tools `save_note`, `search_notes`, `get_note`, `link_notes`, registered in Claude Code so "save this fix to notes" works mid-session and records the repo, branch and `source.type: claude`, plus a `/note` slash command; Tauri Android app (native share target, home-screen widget), CRDT, LLM auto-titling/tagging for raw captures, publishing a note as a public page.

## 11. Decisions

| Question | Decision |
|---|---|
| Phone | **Android**: installed PWA with Web Share Target; native Tauri Android app only if the PWA falls short |
| Hub | **Render** web service (free to start, Starter if cold starts annoy you) + **Neon** Postgres for storage |
| UI | **Svelte** + TypeScript; Rust stays in core, server, CLI, MCP and the Tauri backend |
