# Cairn — plan

One place for every note: a snippet from a website, an idea or fix Claude gave you, a "look at this later", a long write-up. Capture in a few seconds from wherever you are, organise as a graph rather than folders, find it again, and reach it from any device. Rust everywhere it matters.

**Cairn**: a cairn is a small stack of stones hikers leave to mark a trail. You drop one quickly, they link into a path, and they help you find your way back, which is capture, graph and resurfacing. Command: `tn` (take note).

---

## 1. What is actually broken today

| Symptom | Root cause | What fixes it |
|---|---|---|
| Notes split between Google Keep and `note.md` in random repos | Capture goes to whatever is nearest | Make *this* app the nearest thing in every context (hotkey, terminal, browser, phone) |
| Can't find a note later | No shared index, no context saved with the note | Every note records *where it came from* (URL, page title, repo) + full-text search |
| "Look into later" never happens | Nothing brings notes back | An inbox, priority, and a resurfacing queue |
| Folder structure doesn't fit | A note belongs to several topics at once | Graph: notes are nodes; links, tags, sites and repos are edges |

## 2. What it borrows from existing tools

| From | Take | Leave |
|---|---|---|
| **Obsidian** | Markdown, `[[wikilinks]]`, backlinks, graph view | Folder tree as primary structure; capture is slow |
| **Memos** | Capture-first, self-hosted server, works from a phone browser | Weak for long notes |
| **Drafts / Raycast notes** | Text first, decide where it goes later | Platform-locked |
| **Readwise** | Resurfacing old notes on a schedule | Separate paid service |
| **Logseq / Anytype** | Typed notes (fix, idea, snippet) and properties | Heavy block model, complex sync |
| **Trilium** | One server every device talks to | Proprietary format |

## 3. Decisions

| Question | Decision | Why |
|---|---|---|
| Where notes live | **Neon Postgres**, behind the Cairn server, with a working copy on each device (IndexedDB; since 2026-12-25) | The server decides, so there's one source of truth; the copy makes everything instant and usable offline |
| Sync | Devices send changes (each with its own id) and ask for everything after a number; the same Rust code applies them on the device and the server | Sending twice is harmless; no clock is trusted; far less than a CRDT, because the server puts changes in order |
| Same text changed twice | Three-way merge; if the same part changed, keep both and ask | Nothing typed is ever dropped |
| Who can use it | **Accounts**: username + password, one `user_id` per person, every note scoped to it | Several people can share one server; notes stay private |
| Sign-in flow | Type a username → "welcome back" (password) or "create a new account with this name" | What you asked for; no separate sign-up page |
| Hosting | **Render** web service from the Dockerfile (free plan to start) | Auto-deploy on push |
| UI | **Svelte 5** PWA, also bundled in the desktop app | One UI everywhere |
| Phone | **Android**: install the PWA from Chrome; it joins the share menu | No app store needed |
| Owning your notes | `tn export <dir>` writes every note as a Markdown file with YAML frontmatter | Notes outlive the app |

## 4. Architecture

```
  tn (CLI)      desktop app (Tauri)     browser extension     Android / browser (PWA)
     │          tray + Ctrl+Shift+Space        │                     │
     │                 │                       │                     │
     └──── HTTPS, Authorization: Bearer <session token> ─────────────┘
                              │
                     cairn-server (axum)  ── serves the web UI too
                     accounts · notes API · search · graph · review
                              │
                         Neon Postgres
             users · sessions · notes (user_id, tsvector search)
```

| Crate / folder | What |
|---|---|
| `crates/cairn-core` | Note model (Markdown + YAML frontmatter), query syntax, ranking, review schedule, graph builder, Keep/stray-file importers |
| `crates/cairn-server` | Accounts (Argon2 passwords, hashed session tokens, login rate limit), notes API, Postgres layer, embedded web UI; binary `cairn-hub` |
| `crates/cairn-web` | `cairn-core`'s library (all notes in memory, search, waiting changes) as WebAssembly for the app |
| `crates/cairn-cli` | `tn`: login, add and point (offline queue), study, find, list, inbox, show, open, set, done, rm, review, snooze, import, export, tags, status |
| `apps/desktop` | Tauri 2: the UI in a window, tray icon, global hotkey quick capture (clipboard + active window title) |
| `web/` | Svelte UI: sign-in, inbox, search, note editor (CodeMirror), review, graph, tags, settings; study points; keeps your notes on the device and syncs in the background; PWA with share target |
| `extension/` | Chrome/Edge: save selection, link or page (right-click or Alt+Shift+S), study selection later (Alt+Shift+D) |

### How things fit together

- **Accounts.** `users(id, username, password_hash)`; `sessions(token_hash, user_id, device, last_used)`; `notes(id, user_id, …)`. Every query filters by `user_id`. Deleting an account deletes its notes.
- **Search.** A generated `tsvector` column (title weighted over tags over body) with a GIN index; words match by prefix; filters (`kind:`, `is:`, `#tag`, `from:`, `repo:`, `p:`, `before:`/`after:`) become SQL conditions; results are re-ranked by priority, recency, opens and backlinks.
- **Edits.** Each note has a `version`; an edit based on an old version is refused (409), so two devices can't silently overwrite each other.
- **Trash.** Deleting sets `deleted_at`; undo restores; trashed notes are purged after 30 days.
- **Free-plan sleep.** Render's free plan sleeps after 15 minutes idle and takes about a minute to wake. Captures never wait for it: the web app and the CLI keep unsent notes on the device and send them when the server answers.
- **Neon connection.** The server uses Neon's direct endpoint; a pooled (`-pooler`) URL is switched automatically, because the pooler mixes up concurrent queries' prepared statements.

## 5. Capture: the front doors

| Where you are | How | Saved automatically |
|---|---|---|
| Anywhere on the desktop, to study later | `Ctrl+Shift+Space`, a line, `Enter` | What was highlighted, title of the window you were in, a guessed subject |
| Anywhere on the desktop, a whole note | `Ctrl+Shift+Space`, `Tab` | The same |
| Browser | Select → right-click "Save selection to Cairn", or `Alt+Shift+S`; or the toolbar popup | URL, page title, `kind: snippet` |
| Terminal | `tn add "…"`, `cargo build 2>&1 \| tn add -`, `tn add` (opens your editor) | git repo and branch |
| Phone (Android) | Share from any app → Cairn | `source: phone`, URL and title |
| Claude Code | For now: copy, then `tn add` | — |

Everything lands in **Inbox**.

## 6. Find, rank, resurface

- **Search** everywhere with the same syntax (`tn find --help`, or the search page with nothing typed).
- **Rank**: your priority 0–3 (shown as a cairn of stones) × text relevance × recency (90-day half-life, floor 0.3) × opens × backlinks.
- **Review**: a new inbox note comes back after 3 days; each snooze pushes it to 7, 21, then 60 days; done or archived notes stop coming back. Inbox notes untouched for 30 days are flagged.

## 7. Build order

- **M0 — Core + CLI.** ✅ 2026-12-17
- **M1 — Import** (`tn import keep`, `tn import scan`). ✅ 2026-12-17
- **M2 — Server on Neon with accounts, web UI, Android PWA, browser extension.** ✅ 2026-12-17
- **M3 — Desktop app** (tray, global hotkey quick capture). ✅ 2026-12-17
- **M4 — Ranking and review** (`tn review`, review page, snooze schedule). ✅ 2026-12-17
- **Deploy** — Dockerfile + `render.yaml`. ✅ 2026-12-17; first deploy is yours (needs your Render account).

### Later

- **Search by meaning**: embeddings computed when a note is saved, stored with `pgvector` on Neon; "related notes" on each note; suggested links and tags.
- **Claude Code connection**: `cairn-mcp` (`rmcp`, stdio) with `save_note`, `search_notes`, `get_note`, `link_notes`, so "save this fix to notes" works mid-session and records the repo, branch and `source: claude`; plus a `/note` slash command.
- Images and attachments (object storage such as Cloudflare R2); Keep imports currently skip them.
- Native Android app (Tauri mobile) if the PWA falls short; Firefox build of the extension.
- Admin tools for a shared server (list users, close sign-ups from the UI).
