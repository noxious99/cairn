# Cairn

**Save a thought in seconds from anywhere, find it again, and have it come back when you need it.**

Cairn is a self-hosted note app for the browser, Windows, Android and the terminal. It's for people who study, write code or read a lot and collect small notes all day: a paragraph from a website, a fix, an idea, a question to look into later.

A *cairn* is a small stack of stones hikers leave to mark a trail. You drop a stone in a moment, and later the stones lead you back.

**Contents:** [How it helps](#how-it-helps) · [What it does better](#what-it-does-better) · [Set up](#set-up) · [Everyday use](#everyday-use) · [Shortcuts](#shortcuts) · [Terminal commands](#terminal-commands) · [Search](#search) · [For developers](#for-developers)

## How it helps

| The problem | What Cairn does |
|---|---|
| Notes end up in five different places | One hotkey, right-click, command or share menu puts them all in one place |
| You find a snippet months later and don't know where it's from | The page, window, or git repo and branch is saved with it |
| Sorting notes interrupts what you were doing | Everything lands in an **Inbox**; you sort it when you have a minute |
| "I'll look at this later" never happens | Notes return for **Review** after 3 days, then 7, 21 and 60 if you snooze them |
| Studying leaves you with a pile of things you didn't understand | **Study points** collect them in one line each, by subject, and bring them back until you've got them |
| A note belongs in more than one folder | Topics, `[[links]]` and a graph connect notes, so there are no folders to choose between |
| You need a link from your phone on your computer | Put it on the **Shelf** and it appears on your other devices |

## What it does better

Many apps do one of these well. Cairn's aim is to do them together:

- **Capture without leaving what you're reading.** Press the hotkey, type a line, press `Enter`, and you're back where you were. Highlighted text is quoted for you.
- **It works out where things go.** A study point gets its subject from the book or page it's from. You only step in when the guess is wrong.
- **Notes come back by themselves.** Review and study schedules are built in, not an add-on.
- **Instant, and works offline.** Your notes are kept on your device, so opening, searching and saving don't wait for a server. Changes sync in the background.
- **Careful with your words.** Edit the same note on two devices and Cairn merges them. If both changed the same paragraph, it keeps both and asks you.
- **Yours.** You run the server and own the database, and one command exports every note as a Markdown file.

**Something else may suit you better** if you need images and attachments (Cairn stores text only), several people editing one document together, or an app with nothing to host.

## Set up

Cairn needs two things: a Postgres database, and the Cairn server. Free plans are enough for both. After that, add it to as many devices as you like.

### 1. Create a database

Make a free project at [Neon](https://neon.tech) and copy its connection string. Any Postgres database works.

### 2. Start the server

**Online (recommended), so every device can reach it.** With [Render](https://render.com):

1. Fork this repository, or push it to your own GitHub account.
2. In Render, choose **New → Blueprint** and pick the repository.
3. In the service's **Environment** tab, set `DATABASE_URL` to your connection string.
4. Open the service's address and create your account.

Any other host that runs Docker works too: build the `Dockerfile` and set `DATABASE_URL`.

**On your own computer**, to try it out. You need [Rust](https://rustup.rs) and [Node](https://nodejs.org) 20 or newer.

1. Copy `.env.example` to `.env` and put your connection string in it.
2. Build the app:
   ```sh
   cd web
   npm install
   npm run build
   cd ..
   ```
3. Start the server. `HOST` keeps it to this computer; leave it out to let other devices on your network connect.

   PowerShell:
   ```powershell
   $env:HOST = "127.0.0.1"
   cargo run -p cairn-server --bin cairn-hub
   ```
   Bash:
   ```sh
   HOST=127.0.0.1 cargo run -p cairn-server --bin cairn-hub
   ```
4. Open http://127.0.0.1:8080 and create your account.

Set these as environment variables. `DATABASE_URL` can also go in `.env`.

| Server setting | What it does |
|---|---|
| `DATABASE_URL` | The Postgres connection string (required) |
| `CAIRN_SIGNUP=closed` | Stops new accounts, once everyone has one |
| `PORT` | The port to use (8080 if not set) |
| `HOST` | The address to listen on (every network address if not set) |

### 3. Add your devices

Sign in the same way everywhere: your server's address, a username and a password. A username that doesn't exist yet offers to create an account.

| Device | How |
|---|---|
| **Browser** | Open your server's address |
| **Android** | Open the address in Chrome, then **Add to home screen**. Cairn also joins the share menu. |
| **Windows** | Build the installer (below) and run it. It isn't signed, so Windows may ask: **More info → Run anyway**. |
| **Chrome, Edge** | On the extensions page, turn on **Developer mode**, choose **Load unpacked** and pick the `extension` folder |
| **Terminal** | `cargo install --path crates/cairn-cli`, then `tn login` |

To build the Windows installer (needs Rust and Node):

```sh
cd web
npm install
npm run build
cd ../apps/desktop
npx @tauri-apps/cli build
```

It's written to `target/release/bundle/nsis/`.

## Everyday use

1. **Save.** Use whichever way is nearest: `Ctrl+Shift+Space` on Windows, a right-click in the browser, **Share** on Android, `tn add` in the terminal.
2. **Sort** the Inbox when you have a minute. Keep, finish, archive or delete each note with one key.
3. **Review** what's back today, and **study** the points you wanted to look at again.
4. **Find** anything with `Ctrl+K`, or follow links, topics and the graph.

| Page | What it's for |
|---|---|
| **Home** | Write a note, see what's waiting, and watch today's cairn grow as you sort and review |
| **Inbox** | New notes, not sorted yet |
| **Review** | Notes that are back today, one at a time |
| **Study** | Study points by subject. Mark each **Got it** or **Not yet**, or write the answer, which becomes a note. |
| **Shelf** | Links and text on their way between your devices. Items leave after 7 days. |
| **All notes** | Everything, newest first |
| **Graph** | A map of your notes and what connects them |
| **Topics** | Your topics, sorted into groups such as Projects or Languages |
| **Trash** | Deleted notes, kept for 30 days |

Every note has a type (note, snippet, idea, fix or to do) and a priority from 0 to 3, shown as a small stack of stones.

Signing out removes your notes from that device. They stay on the server.

## Shortcuts

### Anywhere in Windows (desktop app)

| Press | To |
|---|---|
| `Ctrl+Shift+Space` | Open the one-line bar and save something to study later |
| `Enter` | Save it and go back to what you were doing |
| `#` | Choose another subject, for example `#physics` |
| `Tab` | Open the full note window with what you've typed |
| `Esc` | Cancel |

Highlight text before you open the bar and it's quoted; `Enter` alone then saves it. Some programs don't share their highlighted text. For those, copy it and press `Ctrl+V` in the bar.

### In the browser (extension)

| Press | To |
|---|---|
| `Alt+Shift+S` | Save the selected text, or the page if nothing is selected |
| `Alt+Shift+D` | Save the selected text, or the page, to study later |

Right-click a selection, link or page for the same, and to put a link or page on the Shelf.

### In the app

| Press | To |
|---|---|
| `Ctrl+K` or `/` | Search |
| `n` | Write a new note |
| `Ctrl+Enter` | Save the note you're writing |
| `Ctrl+Shift+Enter` | Put it on the Shelf instead (on Home and in the desktop note window) |
| `Ctrl+V` | On Home or the Shelf page, put the clipboard on the Shelf |
| `?` | Show every shortcut |

Go to a page with `g`, then a letter:

| Press | Page | Press | Page |
|---|---|---|---|
| `g` `h` | Home | `g` `s` | Shelf |
| `g` `i` | Inbox | `g` `a` | All notes |
| `g` `r` | Review | `g` `g` | Graph |
| `g` `u` | Study | `g` `t` | Topics |

### In a list of notes

| Press | To | Press | To |
|---|---|---|---|
| `↑` `↓` | Move through the list | `i` | Send back to the Inbox |
| `Enter` | Open beside the list | `x` | Move to the trash |
| `Shift+Enter` | Open as a full page | `t` | Change the type (then `1` to `5`) |
| `k` | Keep | `r` | Rename |
| `d` | Mark as done | | |
| `a` | Archive | | |

### In an open note

| Press | To |
|---|---|
| `e` | Edit (it saves as you type) |
| `Esc` | Stop editing, then close |
| `f` | Open as a full page |

### While reviewing and studying

| Review | | Study | |
|---|---|---|---|
| `d` | Done | `g` | Got it |
| `s` | Snooze | `n` | Not yet: back tomorrow, then after 3, 7 and 21 days |
| `k` | Keep | `w` | Write the answer |
| `a` | Archive | `s` | Skip |
| `x` | Move to the trash | | |
| `o` | Open | | |
| `n` | Skip | | |

## Terminal commands

`tn` is short for "take note". Notes are named by the 6-character id shown in lists.

| Command | What it does |
|---|---|
| `tn add "split the struct borrow" -k fix -t rust` | Save a note with a type and topics |
| `tn add` | Write a longer note in your editor |
| `cargo build 2>&1 \| tn add -` | Save a command's output |
| `tn point "why is Pin needed?" -s rust` | Save a study point under a subject |
| `tn point "phonons" -f "Kittel ch. 5"` | Save one from a book, which remembers its subject |
| `tn study` | Go through your study points (`tn study rust` for one subject, `--list` to list them) |
| `tn find borrow kind:fix` | Search, best match first |
| `tn list` | Show recent notes |
| `tn inbox` | Show what's waiting to be sorted |
| `tn review` | Go through the notes that are back today |
| `tn show a1b2c3` | Print a note |
| `tn open a1b2c3` | Edit a note in your editor |
| `tn set a1b2c3 -s active -p 3 -t parser` | Change status, priority or topics |
| `tn done a1b2c3` | Mark a note as done |
| `tn snooze a1b2c3 7` | Bring a note back in 7 days |
| `tn rm a1b2c3` | Move a note to the trash |
| `tn trash` | Show the trash (`tn trash restore a1b2c3` puts a note back) |
| `tn tags` | List your tags |
| `tn import keep <folder>` | Bring in a Google Keep export (add `--apply` to do it) |
| `tn import scan <folder>` | Bring in stray `note.md` and `todo.md` files (add `--apply` to do it) |
| `tn export <folder>` | Save every note as a Markdown file |
| `tn status` | Show the server, your account and counts |

`tn <command> --help` shows every option, and `--json` prints results for scripts. Inside a git repository, `tn add` records the repo and branch.

## Search

The same in the app and in `tn find`. Combine as many as you like.

| Type | Finds |
|---|---|
| `borrow checker` | Notes with both words; `borr` also finds "borrow" |
| `"exact phrase"` | The words in that order |
| `-word` | Leaves out notes with it |
| `#rust` | With the topic rust, or `#rust` in the text |
| `group:languages` | With any topic in that group |
| `kind:fix` | One type: note, snippet, idea, fix or todo |
| `is:inbox` | By status: inbox, active, done, archived, or due for review |
| `from:docs.rs` | Saved from that site; also `from:phone`, `from:terminal`, `from:web` |
| `repo:my-api` | Saved inside that git repository |
| `p:2` | Priority 2 or higher |
| `after:2026-11-01` | Saved on or after that date; also `before:` |

Archived notes only show up with `is:archived`.

## For developers

```
 terminal     desktop app     browser extension     web app / Android
     \             |                  |                    /
      +------------+--------+---------+-------------------+
                            |  HTTPS
                     Cairn server (Rust)
                            |
                        Postgres
```

| Folder | What | Built with |
|---|---|---|
| `crates/cairn-core` | The shared logic: notes, search, ranking, schedules, merging, importers | Rust |
| `crates/cairn-server` | Accounts, the API and sync; also serves the web app | axum, sqlx |
| `crates/cairn-web` | `cairn-core` for the browser | WebAssembly |
| `crates/cairn-cli` | `tn` | clap |
| `web/` | The app, for browsers, Android and the desktop | Svelte 5, CodeMirror |
| `apps/desktop` | The Windows app | Tauri 2 |
| `extension/` | The browser extension | Manifest V3 |

| Command | What it does |
|---|---|
| `cargo test --workspace` | Run the tests. With `DATABASE_URL` set, the database tests run too, using temporary accounts they delete afterwards. |
| `cargo clippy --workspace --all-targets` | Lint the Rust code |
| `cargo run -p cairn-desktop` | Run the desktop app (build `web/` first) |
| `npm run dev` (in `web/`) | Run the app on port 5173 against a server on port 8080 |
| `npm run check` (in `web/`) | Type-check the app |
| `npm run core` (in `web/`) | Rebuild `web/src/core` after changing `cairn-core` or `cairn-web` |

`npm run core` needs two extra tools, installed once:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131
```

[PLAN.md](PLAN.md) explains the design, and [LOG.md](LOG.md) records how it was built.

## License

Apache 2.0; see [LICENSE](LICENSE).
