# Cairn

A cairn is a small stack of stones hikers leave to mark a trail. You drop one in seconds, they line up into a path, and they get you back to where you meant to go. Cairn does that for notes.

Save a thought from anywhere — a hotkey on the desktop, the browser, the terminal, your phone's share menu — then find it again by search, tags, links or a graph, and have the notes you meant to look at later actually come back to you. The terminal command is `tn`, short for "take note".

## The problem

Small notes pile up everywhere. A paragraph from a website goes into Google Keep. A fix found while coding goes into a `note.md` in whichever repo was open. An idea from a chat with Claude stays in the chat. A "look into this later" goes wherever was closest.

That causes three things:

- **Notes are scattered.** There's no single place to search, so finding something means remembering where you put it.
- **Context is lost.** A snippet without the page it came from, or a fix without the project it belonged to, is hard to trust or use months later.
- **"Later" never comes.** Nothing brings a saved note back, so most of them are never read again.

Folders don't help much either. A note about a Rust borrow-checker fix belongs to the project, to "Rust", and to "parser" all at once.

## The solution

Cairn is one place for all of it, built around four ideas.

1. **Capture in one step from wherever you are.** A global hotkey on the desktop, a right-click in the browser, `tn add` in the terminal, the share menu on Android. If saving to Cairn is slower than pasting into Keep, it has failed.
2. **Context is saved for you.** The page URL and title, the git repo and branch, the window you were in, and when. You never type it.
3. **Organise later, not now.** Everything lands in an **Inbox**. When you have a minute, keep it, finish it, archive it or delete it. Deleted notes wait in the **Trash** for 30 days, so nothing is lost by accident.
4. **Connections instead of folders.** Notes link with `[[Note title]]`, share `#tags` (Cairn suggests the ones you already use as you type), and are joined by the sites and repos they came from. The graph view shows it all.

And one more: **notes come back.** A new note returns for review after 3 days. Snooze it and it returns after 7, then 21, then 60. Mark it done or archive it and it stops.

## The thinking behind it

- **Speed of capture beats everything else.** Every way in is a single action: a hotkey, a right-click, one command. Sorting is a separate step you do in the Inbox, never while capturing.
- **Kinds and priority, not hierarchy.** Each note has a *kind* — note, snippet, idea, fix, to do — and a priority from 0 to 3. In the app, the kind shows as a coloured trail blaze (the painted marks hikers follow): white for notes, blue for snippets, yellow for ideas, green for fixes, red for to-dos. Priority shows as a small cairn of 0 to 3 stones.
- **One server, many front doors.** The web app, phone, desktop app, browser extension and terminal all talk to the same server. Only the server talks to the database. There's nothing to sync, and every device sees the same notes immediately.
- **Accounts from the start.** Each person signs in with a username and password, and every note belongs to one `user_id`. Several people can share one server without seeing each other's notes.
- **Your notes stay yours.** `tn export` writes every note as a Markdown file with YAML frontmatter, readable in any editor or in Obsidian.
- **Rust where it matters.** The server, the shared note logic (search syntax, ranking, the review schedule, the graph, importers), the terminal client and the desktop app are Rust. The interface is Svelte.

[PLAN.md](PLAN.md) has the full design and what comes next. [LOG.md](LOG.md) records what was built and what was learned along the way.

## How it fits together

```
 tn (terminal)   desktop app   browser extension   web app / Android
        \             |               |                 /
         \            |    HTTPS + session token       /
          +-----------+---------------+---------------+
                              |
                       Cairn server (Rust)
                accounts · notes · search · review
                              |
                      Neon (Postgres database)
```

| Folder | What | Built with |
|---|---|---|
| `crates/cairn-server` | The server: accounts, notes API, search; also serves the web app | Rust, axum, sqlx |
| `crates/cairn-core` | Shared note logic: note format, search syntax, ranking, review schedule, graph, importers | Rust |
| `crates/cairn-cli` | `tn`, the terminal client | Rust, clap |
| `web/` | The app, for browsers, Android and the desktop app | Svelte 5, Vite, CodeMirror |
| `apps/desktop` | Desktop app: tray icon and a quick-capture hotkey | Tauri 2 |
| `extension/` | Browser extension for Chrome and Edge | Manifest V3 |

## Set up the server

Everything needs a running Cairn server, and the server needs a Postgres database. A free [Neon](https://neon.tech) project works.

### On your computer

You need Rust and Node 20 or newer.

1. Copy `.env.example` to `.env` and put your Neon connection string in it:
   ```
   DATABASE_URL=postgresql://USER:PASSWORD@ep-xxxx.region.aws.neon.tech/neondb?sslmode=require
   ```
2. Build the web app and start the server:
   ```sh
   cd web && npm install && npm run build && cd ..
   HOST=127.0.0.1 cargo run -p cairn-server --bin cairn-hub
   ```
3. Open http://127.0.0.1:8080.

The server creates its tables the first time it starts. A pooled Neon address (one with `-pooler` in it) is switched to the direct one automatically.

### Online, on Render

1. Push this repository to GitHub.
2. In Render, choose **New → Blueprint** and pick the repository. Render reads `render.yaml` and builds the `Dockerfile` on its own machines; you don't need Docker yourself.
3. In the new service's **Environment** tab, set `DATABASE_URL` to your Neon connection string.
4. Open the service's URL.

On Render's free plan the server sleeps after 15 minutes without use and takes about a minute to wake up. Saving still feels instant, because the app and `tn` keep the note on your device and send it once the server answers. Searching waits for the server to wake. Render's paid Starter plan stays awake.

When everyone who should have an account has one, set `CAIRN_SIGNUP=closed` to stop new sign-ups.

## Use it

### Signing in

Everywhere — web, phone, desktop, extension and `tn login` — signing in works the same way. Type a username. If the account exists, you're asked for its password. If it doesn't, you're offered to create it with that name and a password of at least 8 characters. Each device stays signed in until you sign out.

### Web app and Android

Open your server's address in a browser.

- **Inbox** has a box at the top for new notes; `Ctrl+Enter` saves. Type `#` and Cairn suggests the tags you already use, most used first: `↑`/`↓` to choose, `Enter` or `Tab` to add. Below the box is everything not yet sorted.
- **Every list** (Inbox, All notes, search results) sorts notes in place: pointing at a note shows icons to rename it, keep it, mark it done, archive it, send it back to the inbox or move it to the trash, and its coloured blaze changes its type. Each change has **Undo**.
- **Search** is the box at the top; press `/` to jump to it. With nothing typed, the search page lists the filters.
- **Clicking a note** opens it in a panel beside the list (on a phone, full screen). The expand icon opens it as a full page, and the arrow at the top left of that page goes back. Click the text to edit it in a Markdown editor that saves as you type and suggests tags after `#`; `Esc` stops editing. Status, priority (click the stones), tags and when it comes back for review sit with it, and below it are the notes that link to it and the notes it links to; a link to a note that doesn't exist yet creates it.
- **Keyboard**: press `?` for every shortcut. In lists, `↑`/`↓` move through notes and `Enter` opens one; `k` keep, `d` done, `a` archive, `i` back to inbox, `x` trash, `t` type, `r` rename. `g` then `i`, `r`, `a`, `g` or `t` goes to Inbox, Review, All notes, Graph or Tags. Buttons show their key when you point at them.
- **Review** shows notes due today one at a time. Keys: `d` done, `s` snooze, `k` keep, `a` archive, `x` trash, `o` open, `n` skip.
- **Trash** holds deleted notes. **Restore** puts one back; **Delete forever** removes it for good; **Empty trash** removes them all (each asks first). Anything left in the trash is deleted automatically after 30 days. Deleting a note anywhere else shows **Undo** for a few seconds.
- **Graph** is a map of your notes: markers in each type's colour, joined by links, and by the tags, sites and repos they share. Point at a note to light up what it's connected to; click it to open it beside the map; click a tag, site or repo to search for it. Zoom with the buttons or the mouse wheel.
- **Settings**: change password, sign out, light or dark theme, delete account.

**On Android**, open the address in Chrome and choose **Add to home screen**. Cairn then works like an app, and shows up when you **Share** from other apps: share a link or some text, and it opens filled in, ready to save. Notes you save without a connection wait on the phone and are sent when it's back online.

### Desktop app

Install it from `Cairn_<version>_x64-setup.exe` (see [Build the desktop installer](#build-the-desktop-installer)). The first time, Windows may warn about an unknown publisher, because the installer isn't signed: choose **More info → Run anyway**.

- Sign in with your server's address and your username.
- Press **`Ctrl+Shift+Space` anywhere** to open a small capture window. It's filled in with whatever is on your clipboard, already selected, so you can save it with `Ctrl+Enter` or just start typing to replace it. Typing `#` suggests your tags. The title of the window you were in is saved with the note. `Esc` closes it.
- The main window is the full app, the same as on the web: inbox, search, notes, review, graph, trash and settings.
- Closing the main window keeps Cairn running in the tray, so the hotkey keeps working. Click the tray icon to open it again; quit from the tray menu.
- The desktop app carries the version of the app it was built with. When the web app gets new features, build and install a new installer to get them on the desktop.

### Browser extension

In Chrome or Edge, open `chrome://extensions` (or `edge://extensions`), turn on **Developer mode**, choose **Load unpacked**, and pick the `extension` folder. Then click the Cairn button in the toolbar to sign in.

- Select text, right-click, **Save selection to Cairn**. The page's address and title are saved with it.
- Or press **`Alt+Shift+S`** to save the selection — or the page, if nothing is selected — without opening anything. The Cairn button shows ✓ when it's saved, or ! with the reason if it couldn't be.
- Right-click a link for **Save link to Cairn**, or anywhere on a page for **Save page to Cairn**.
- Click the Cairn button to add a few words before saving, or to choose the kind.

### Terminal (`tn`)

```sh
cargo install --path crates/cairn-cli
tn login                                    # server address, then username
```

```sh
tn add "tokio::select! cancels the losing branch" -t rust,async -u https://docs.rs/tokio
tn add "split the struct borrow" -k fix -p 2   # kind and priority
cargo build 2>&1 | tn add - -k fix            # save command output
tn add                                        # write a longer note in your editor

tn find borrow kind:fix #rust                 # best match first
tn list                                       # newest first
tn inbox                                      # waiting to be sorted
tn review                                     # notes due today, one at a time

tn show a1b2c3                                # by the 6-character id shown in lists
tn open a1b2c3                                # edit the whole note in your editor
tn set a1b2c3 -s active -p 3 -t parser        # status, priority, tags
tn done a1b2c3
tn snooze a1b2c3 7
tn rm a1b2c3                                  # to the trash (kept 30 days)
tn trash                                      # what's in the trash
tn trash restore a1b2c3                       # put it back (id or part of the title)
tn trash delete a1b2c3                        # delete it for good
tn trash empty                                # delete everything in the trash (asks first)

tn import keep ~/Downloads/Takeout            # Google Keep export; add --apply to import
tn import scan F:\                            # stray note.md / todo.md files in your repos
tn export ~/cairn-backup                      # every note as a Markdown file
tn status                                     # server, account and counts
```

Inside a git repository, `tn add` records the repo and branch, so `tn find repo:my-project` finds notes made there. If the server can't be reached, `tn add` keeps the note and sends it the next time you run `tn`. Your editor is `$CAIRN_EDITOR`, `$EDITOR`, or VS Code if it's installed.

### Search syntax

The same in the app and in `tn find`:

| Type | Finds |
|---|---|
| `borrow checker` | notes with both words; `borr` also finds "borrow" |
| `"exact phrase"` | the words in that order |
| `-word` | leaves out notes with it |
| `#rust` or `tag:rust` | tagged rust (tags can also be written as `#tag` in the text) |
| `kind:fix` | note, snippet, idea, fix or todo |
| `is:inbox` | inbox, active, done, archived, or `is:due` for review |
| `from:docs.rs` | saved from that site; also `from:phone`, `from:terminal`, `from:web` |
| `repo:my-api` | saved inside that git repository |
| `p:2` | priority 2 or higher |
| `after:2026-11-01` | saved on or after that date; also `before:` |

Archived notes are left out unless you ask for them with `is:archived`.

## Build the desktop installer

```sh
cd web && npm run build
cd ../apps/desktop && npx @tauri-apps/cli build
```

The installer is written to `target/release/bundle/nsis/`. The desktop app includes the web app as it was when you built it, so build `web/` first whenever it changes.

## Develop

```sh
cargo test --workspace                 # also runs a test against DATABASE_URL, if it's set
cargo clippy --workspace --all-targets
cd web && npm run dev                  # the app on :5173, using the server on :8080
cd web && npm run check                # type-check the app
cargo run -p cairn-desktop             # desktop app, development build
```

The database test creates two throwaway users (named `t-…`) and deletes them afterwards, so it's safe to run against your real database.

## License

Apache 2.0; see [LICENSE](LICENSE).
