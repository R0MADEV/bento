# Bento

**Bento** is an open-source developer cockpit built with Tauri. A modular desktop workspace where you can open and arrange developer panels — Git worktrees, terminals and AI agents, code review, databases, containers, an HTTP client, scripts, and more — side by side, with a persistent layout that survives restarts.

Every task gets its own Git worktree **and its own running environment**: its Docker stack, devcontainer or local servers, on its own ports, next to main's and never touching it.

Runs natively on **macOS, Linux, and Windows**.

---

![Bento home](assets/screenshots/home.png)

<details>
<summary>More screenshots</summary>

![Tasks](assets/screenshots/tareas.png)
![Tech Review](assets/screenshots/tec-review.png)
![Database](assets/screenshots/database.png)
![Agent](assets/screenshots/agent.png)

</details>

---

## Panels

| Panel | What it does |
|-------|-------------|
| **Tasks** | One Git worktree per task — branch, changes, commit, PR, rebase, merge, backups. Each task runs its own environment (see [Worktree environments](#worktree-environments)): start its stack, open its pages, follow its containers' logs. Jira integration, multi-repo, devcontainer recipes. |
| **Terminal** | The terminals and AI agents hub: real shells (xterm.js + PTY) in a collapsible sidebar, with each agent's status, the ones asking for you flagged, and agents resumed when you reopen. Profiles, themes, search, per-column zoom. Terminals live in the background daemon, so they survive app restarts. |
| **Tech Review** | AI code review of a branch or PR with one or several agents (Claude Code, Codex, OpenCode) side by side. Diff split/tree view, inline comments, CI checks, the PR's description and discussion, and comment / approve / request changes on GitHub. Each reviewed branch can get its own worktree and environment to try it running. |
| **HTTP** | REST client that knows your worktrees: pick a project, an environment (main or any worktree of Tasks or Tech Review) and a service, and requests go there. Finds each service's OpenAPI / Swagger spec on its own (or imports it by URL); collections are kept per project at paths relative to the environment, so one collection serves main and every worktree. |
| **DB** | Database explorer. Finds MySQL, MariaDB, PostgreSQL, MongoDB and Redis servers running in Docker or on this machine. Browse databases, tables, collections and keys, edit rows, run queries. |
| **Docker** | Container manager grouped by project. Start/stop individual containers or entire project groups. Live logs and a terminal per container. |
| **Jira** | Jira board inside Bento. Multiple accounts, board view, issue search, comments, status changes, create issues. |
| **Rules** | The rules (instructions) your agents get: global ones and each project's, chosen per project for its tasks and its reviews, and written into every open task. |
| **Scripts** | Script runner. Scan folders for shell scripts, run them in an embedded terminal. Filter by folder. |
| **Notes** | Markdown notes as `.md` files. Categories, tags, preview, Ask-AI from sidebar. |
| **Web** | Embedded browser (native WebView) with tabs, bookmarks and history. Also opens a task's or a reviewed branch's pages beside its detail, each worktree with its own browser data. |
| **TV** | IPTV player with HLS.js. M3U channel list (iptv-org), favourites, YouTube/Twitch embeds. |
| **Vault** | Password vault, encrypted with a master password (Argon2 + AES-256-GCM). |
| **Phone Remote** | Use Bento from your phone over Wi-Fi or Tailscale: terminals, tasks, reviews, Docker, Jira and notes. Toggle a token-gated HTTP server and scan the QR code. A native Android/iOS app lives in [`mobile/`](mobile/README.md). |

Across every panel: a command palette (`Cmd/Ctrl+K`), a floating AI assistant, `Cmd/Ctrl +/-/0` zoom per column, and the interface in English or Spanish (`bento lang es|en` switches the desktop and the CLI).

---

## Worktree environments

A worktree is only useful if you can run it. Bento gives each task (and each branch reviewed in Tech Review) its own environment, built the same way for any project on macOS, Linux and Windows — with or without Docker, with or without a proxy such as Traefik:

- **Docker Compose** — the worktree's stack gets its own compose project, network and host ports, so it runs next to main's.
- **Devcontainers** — the worktree's devcontainer is prepared and started from its own copy; nothing is installed for it.
- **Local servers** — what the worktree's terminals serve without Docker is found by the ports they listen on.

What makes it work without editing the project:

- **Its own names** — environment variables that point at main's addresses (`localhost:3000`, a Traefik host…) are rewritten to the worktree's own ports, so its services talk to each other and not to main.
- **Its own proxy** — a stack that ships its own Traefik gets Bento's routes for the worktree; services that publish no port are reached through a small gateway Bento runs beside the stack.
- **Its submodules and local files** — submodules are filled from main's checkout, and ignored config files (`.env`…) and dependencies are copied into each new worktree.
- **Its pages** — the 🌐 button opens each service (https when it only speaks TLS) in Bento's browser.

And the rules that keep it safe:

- **Main is never touched** — nothing is planned, started or changed for the main checkout, and no project file is edited to build a worktree's environment.
- **Deleting a task removes only what Bento made** — the worktree, its stack, its volumes and its images. The branch stays as it is.

---

## Agent Integration

Bento detects running AI agent sessions (Claude Code, Codex, OpenCode) and shows their status in the sidebar. When you reopen a workspace, agents that were running are automatically resumed — no copy-pasting session IDs.

Session detection and resume:
- **Claude Code** — the session ID is read from the running process; `--resume <id>` is verified against `~/.claude/projects/` before use
- **Codex** — the session ID is read from the rollout the process has open; stale thread-writer lock cleaned up automatically so `codex resume` never fails
- **OpenCode** — SQLite session DB at `~/.local/share/opencode/opencode.db`, matched by cwd + creation time

No API key required on Bento's side. Each agent manages its own credentials.

---

## Background Daemon

Terminals and the phone remote server live in **bento-daemon**, an out-of-process background service. The GUI and the CLI both connect to it over localhost TCP, and it is also what answers the phone: review, tasks, Docker, Jira and notes.

The logic lives in the Rust crates under `daemon/` (`bento-review`, `bento-docker`, `bento-core`…), shared by the desktop, the CLI and the phone; each interface only paints what the core decides, so a task, a review or an HTTP request works the same in all of them.

```
┌─────────────────────────────────────────┐
│             bento-daemon                │
│  PTY manager · Phone HTTP/WS server     │
│  IPC: TCP 127.0.0.1:7877               │
└──────────┬──────────────────┬───────────┘
           │                  │           │
      bento (CLI)        Bento.app     📱 Phone
```

Benefits:
- **Terminals survive restarts** — reopen Bento and your shells are still there
- **Phone remote without the app** — `bento daemon start` is enough
- **CLI access** — list, open and attach to terminals from any shell

### The three clients

Terminals do not live in the desktop app or in the CLI: they live in the daemon.
Each client is a window onto the same thing, so a terminal opened in one shows
up in the others — same id, same title, same scrollback.

```bash
bento daemon start           # 1. the daemon — everything else talks to it
bento                        # 2. the CLI, no arguments: the terminal panel (TUI)
npm run tauri:dev            # 3. the desktop app
```

The phone has no command of its own: turn its server on from the desktop's
Phone Remote panel, which is what asks the daemon to start it.

The desktop app starts the daemon itself when none is answering, reuses the one
already running otherwise, and leaves it running when you quit — the CLI and
the phone keep their terminals. It only replaces a daemon whose binary was
rebuilt since it started (`bento daemon status` shows that as `stale`). The CLI does
not: run `bento daemon start` first, or `bento daemon install` once and let
launchd/systemd keep it up — that is also what brings it back if it dies.

After rebuilding the daemon, `bento daemon restart`: otherwise the old binary
keeps serving. Restarting it kills every terminal it holds — the shells are its
child processes.

Inside the TUI, `Tab` switches between terminals and tech review, and every
pane's footer lists its keys.

### CLI

```bash
bento                        # open the terminal panel (TUI)

bento daemon status          # show daemon status
bento daemon start           # start the daemon in the background
bento daemon restart         # stop and start it again (after rebuilding)
bento daemon install         # register as a login service (launchd / systemd)
bento daemon uninstall       # remove the login service

bento terminals              # list open terminals
bento open [--cwd <dir>]     # open a new terminal
bento attach <id>            # attach stdin/stdout to a terminal

bento docker                 # list containers
bento docker logs <name> -f  # follow a container's log live
bento docker up [--cwd <dir>]       # start a worktree's stack, as ▶ on the desktop
bento docker isolate [--cwd <dir>]  # give a worktree's compose its own network and ports

bento tasks                  # tasks (worktrees) with their state
bento tasks new <name>       # a task in its own worktree
bento rules [--cwd <dir>]    # global and project rules, and which ones tasks and reviews use
bento agent sessions         # agent sessions you can resume here

bento review branches        # recent branches of this repo
bento review files [--base <ref>]        # files changed vs base
bento review file <path> [--base <ref>]  # one file's diff
bento review run [--agents claude,codex] # a full AI review
```

`bento --help` lists the rest: the rest of tasks (commit, rebase, sync, push, backups…), devcontainers and recipes, notes, rules, agent resume, PR review and `bento lang es|en`.

`bento daemon install` writes a launchd plist on macOS or a systemd user service on Linux so the daemon starts at login — independent of the Bento app.

### Running from a dev checkout

The binaries are not on your `PATH` until you install them. From the repo:

```bash
cargo build --release --manifest-path daemon/Cargo.toml
./daemon/target/release/bento                # the CLI
./daemon/target/release/bento daemon start   # the daemon

# or put it on your PATH:
ln -s "$PWD/daemon/target/release/bento" /usr/local/bin/bento
```

---

## Phone Remote

The Phone Remote panel lets you control any open terminal from your phone browser — no app install required.

**Local network (Wi-Fi)**
1. Open the Phone Remote panel in Bento
2. Toggle **Start the WiFi server** — the server binds to your LAN IP
3. Scan the QR code with your phone (must be on the same Wi-Fi)

**Remote access via Tailscale**

Works on macOS, Linux and Windows. Install Tailscale on your desktop:

| Platform | Command |
|----------|---------|
| macOS | `brew install --cask tailscale` |
| Linux | `curl -fsSL https://tailscale.com/install.sh \| sh` |
| Windows | Download from [tailscale.com/download](https://tailscale.com/download) |

1. Sign in to Tailscale on your desktop
2. Install [Tailscale](https://tailscale.com/download) on your phone and sign in to the same account
3. In Bento, toggle **Use Tailscale (away from home)** — the server binds to your `100.x.x.x` Tailscale IP
4. Scan the QR code from anywhere with an internet connection

> The two modes are mutually exclusive at the TCP bind level. LAN mode only accepts connections from your local network; Tailscale mode only accepts connections through the Tailscale VPN.

---

## Getting Started

### Prerequisites

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) 20+
- On Linux: `libwebkit2gtk-4.1`, `libgtk-3`, `libayatana-appindicator3` (see [Tauri Linux deps](https://tauri.app/start/prerequisites/#linux))

### Install dependencies

```bash
git clone https://github.com/R0MADEV/bento
cd bento
npm install
```

### Run in development

```bash
npm run tauri:dev
```

### Build for distribution

```bash
npm run tauri:build
```

Produces a native binary (`.dmg` on macOS, `.AppImage`/`.deb` on Linux, `.msi`/`.exe` on Windows). The `bento-daemon` and `bento` CLI binaries are built from the `daemon/` workspace alongside.

---

## Development

```bash
npm run dev          # frontend only (Vite, no Tauri shell)
npm run typecheck    # TypeScript — zero errors required
npm run lint         # ESLint
npm test             # Vitest (unit tests, no browser)
npm run ci:local     # full local CI: lint + typecheck + test + size + i18n + bindings + build
npm run check:size   # no implementation file over 400 lines
npm run i18n:check   # every user-facing string translated (en / es)
```

Generated Rust → TypeScript bindings live in `src/generated/bindings/`. Regenerate after changing Tauri DTOs:

```bash
npm run bindings:generate
npm run bindings:check   # CI fails if bindings are stale
```

Daemon workspace tests:

```bash
cd daemon && cargo test
```

---

## Tech Stack

| Layer | Technology | Why |
|-------|-----------|-----|
| App framework | **Tauri 2** | Native binaries 5–15 MB; system WebView; Rust backend |
| Backend | **Rust** | PTY, native filesystem, DB drivers, Docker IPC |
| Daemon | **Rust + Tokio** | Out-of-process PTY manager; IPC over TCP localhost |
| CLI | **Rust** | `bento` binary — thin client for the daemon |
| Frontend | **TypeScript + Vite** | Type safety, fast HMR, first-class Tauri support |
| Layout | **dockview-core** | Tile panels + tabs, drag-and-drop, serialisable layout |
| Terminal | **xterm.js** + **portable-pty** | Real shell emulator; PTY spawned in the daemon |
| Phone remote | **Axum** + **xterm.js** | Token-gated HTTP + WebSocket bridge to daemon terminals |
| Streaming | **hls.js** | Adaptive HLS for the TV panel |
| Tests | **Vitest** + **cargo test** | Frontend unit tests; Rust unit tests in the daemon workspace |
| HTTP client | **reqwest** (in the core) | Requests, OpenAPI discovery and parsing shared by every client |
| Persistence | JSON in `~/.config/bento/` and `~/.bento/` | No database; human-readable; versionable |
| License | **MIT** | Maximum permissiveness |

---

## Project Structure

```
bento/
├── src/                          # Frontend (TypeScript)
│   ├── main.ts                   # Composition root — registers panels, mounts app
│   ├── app/                      # createSessionManager, createWorkspaceView, home
│   ├── core/                     # Pure, tested UI-side logic (terminal, workspace, review…)
│   ├── panels/                   # One folder per panel (tasks/, agents/, review/, http/, remote/…)
│   ├── ui/                       # Shared UI: collapsibleSidebar, icons, commandPalette, aiChat…
│   ├── adapters/ · ports/        # Repository implementations and interfaces
│   ├── i18n/                     # en.json / es.json
│   └── styles.css
├── src-tauri/                    # Tauri backend (Rust)
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs               # App setup
│       ├── commands.rs           # Every Tauri command the interface can call
│       ├── pty/                  # Thin daemon client (spawn, kill, IPC relay)
│       ├── agent/                # Agent sessions, chat and history
│       ├── app/                  # Window, menu, settings, workspace persistence
│       ├── git/ · review/        # Git operations and AI review runs
│       ├── docker/ · db/         # Containers and database explorer
│       ├── vault/                # Encrypted vault
│       └── jira.rs · notes.rs · http.rs · scripts.rs
├── daemon/                       # Background daemon workspace (Rust)
│   ├── bento-core/               # Shared PTY manager and rules (no Tauri dependency)
│   ├── bento-daemon/             # TCP IPC server + phone HTTP/WS server
│   ├── bento-cli/                # `bento` CLI binary and its TUI
│   ├── bento-review/             # Git, tasks, AI code review, HTTP environments / OpenAPI / requests
│   ├── bento-docker/ · bento-db/ # Containers, worktree environments, database servers
│   ├── bento-jira/ · bento-notes/
│   ├── bento-sessions/           # Claude / Codex / OpenCode session detection and resume
│   └── bento-syntax/             # Syntax highlighting
├── mobile/                       # Android / iOS app (Kotlin Multiplatform)
├── docs/                         # Design notes (remote exposure, devcontainer recipes, agent chat…)
├── tests/                        # Vitest — unit tests for src/core, src/ui and the panels
└── scripts/                      # Dev scripts (bindings, i18n audit, file size)
```

---

## Contributing

Pull requests are welcome. Before opening one:

1. Run `npm run ci:local` — it must pass with zero errors.
2. Run `cd daemon && cargo test` — must pass.
3. Put the logic in the Rust core (`daemon/`) and keep the interfaces painting it; no file over 400 lines.
4. Follow the commit convention: `feat: added …` / `fix: corrected …`
5. Branch names: `feat/short-description` or `fix/short-description`

About to touch the bundling code? [`docs/pendiente.md`](docs/pendiente.md)
records what was open, how each point was closed and — just as usefully — what
was looked at and deliberately left alone, so nobody relitigates it.

---

## License

MIT — free to use, modify and distribute.
