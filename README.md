# Cairn

A cairn is a small stack of stones hikers leave to mark a trail: quick to drop, linked into a path, there to find your way back.

Cairn is one place for every note: snippets from websites, ideas and fixes from Claude, "look at this later", long write-ups. Capture from a global hotkey, the terminal, the browser or your phone's share menu; find notes by search, tags, links and a graph; and let the ones you meant to look at come back for review. Notes live in Postgres (Neon) behind one server, with an account per person. The command is `tn`, short for "take note".

See [PLAN.md](PLAN.md) for the design and [LOG.md](LOG.md) for progress.

## What's here

| Folder | What | Built with |
|---|---|---|
| `crates/cairn-server` | The server: accounts, notes API, search, serves the web UI (binary `cairn-hub`) | Rust, axum, sqlx, Postgres |
| `crates/cairn-cli` | `tn`, the terminal client | Rust, clap, reqwest |
| `crates/cairn-core` | Note model, query syntax, ranking, review schedule, graph, importers | Rust |
| `web/` | The app: web, installable on Android, and inside the desktop app | Svelte 5, Vite, CodeMirror |
| `apps/desktop` | Desktop app with tray icon and `Ctrl+Shift+Space` quick capture | Tauri 2 |
| `extension/` | Chrome/Edge extension: save selection, link or page | Manifest V3 |

## Run it on your computer

You need Rust, Node 20+, and a Postgres database. A free [Neon](https://neon.tech) project is enough.

1. Put the connection string in `.env` (git-ignored); see `.env.example`:
   ```
   DATABASE_URL=postgresql://USER:PASSWORD@ep-xxxx.region.aws.neon.tech/neondb?sslmode=require
   ```
2. Build the web UI and start the server:
   ```sh
   cd web && npm install && npm run build && cd ..
   HOST=127.0.0.1 cargo run -p cairn-server --bin cairn-hub
   ```
3. Open http://127.0.0.1:8080, type a username, and create your account.

The server creates its tables on first start.

## Put it online (Render)

1. Push this repo to GitHub.
2. On Render: **New → Blueprint**, pick the repo. It reads `render.yaml` and builds the `Dockerfile`.
3. In the new service's **Environment** tab, set `DATABASE_URL` to your Neon connection string.
4. Open the service URL and create your account.

On the free plan the server sleeps after 15 minutes idle and takes about a minute to wake. Saving still feels instant: the app and `tn` keep the note on your device and send it when the server answers. Searching waits for it to wake. The Starter plan stays awake.

Once everyone who should have an account has one, set `CAIRN_SIGNUP=closed`.

## Use it

**Web and phone.** Open your server's URL. On Android, choose **Add to home screen** in Chrome; Cairn then appears in the share menu of other apps.

**Terminal**
```sh
cargo install --path crates/cairn-cli
tn login                                   # server URL, then username: continue or create
tn add "tokio::select! cancels the losing branch" -t rust,async -u https://docs.rs/tokio
cargo build 2>&1 | tn add - -k fix         # from stdin; records the git repo and branch
tn add                                     # write it in your editor
tn find borrow kind:fix #rust              # best match first; `tn find --help` for the syntax
tn inbox                                   # waiting to be sorted
tn review                                  # notes due today: done, snooze, keep, archive
tn open a1b2c3                             # edit as Markdown in your editor
tn set a1b2c3 -s active -p 3 -t parser
tn import keep ~/Downloads/Takeout         # Google Keep (dry run; add --apply)
tn import scan F:\                         # stray note.md / todo.md files in your repos
tn export ~/cairn-backup                   # every note as a Markdown file
tn status
```

**Desktop app**
```sh
cargo run -p cairn-desktop                 # development build (also opens a console window)
cd web && npm run build && cd ../apps/desktop && npx @tauri-apps/cli build   # installer, in target/release/bundle/nsis
```
Sign in with your server's URL. Press `Ctrl+Shift+Space` anywhere to save a note; closing the window keeps Cairn in the tray.

**Browser extension.** In Chrome or Edge, open `chrome://extensions`, turn on Developer mode, choose **Load unpacked**, and pick the `extension` folder. Click the Cairn button to sign in. Then select text and right-click **Save selection to Cairn**, or press `Alt+Shift+S`.

## Develop

```sh
cargo test --workspace                     # includes a test against DATABASE_URL, if set
cargo clippy --workspace --all-targets
cd web && npm run dev                      # UI on :5173, talking to cairn-hub on :8080
cd web && npm run check
```

The database test creates two throwaway users (`t-…`) and deletes them, so it is safe to run against your real database.
