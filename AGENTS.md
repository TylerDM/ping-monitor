# AGENTS.md

Guidance for AI coding agents working in this repository. This is the
cross-tool convention (Claude Code, and others), so there is deliberately no
separate CLAUDE.md to keep in sync.

## What this is

A Windows tray app, written in Rust with WinUI 3 through `windows-reactor`,
whose icon shows the current ping to a configurable host. Reactor owns the
tray icon, its menu and the window; the Win32 APIs it doesn't cover (ICMP,
WinHTTP, DirectWrite, the registry) go through the `windows` crate.

| File              | What it holds                                                    |
| ----------------- | ---------------------------------------------------------------- |
| `src/main.rs`     | entry point: single-instance check, startup, runs the app        |
| `src/app.rs`      | the Reactor `Application`: app state, tray icon and menu, updates, the wake window |
| `src/window.rs`   | the window the tray icon opens: Stats and Settings tabs          |
| `src/chart.rs`    | the Stats tab's latency / packet-loss chart (shapes on a `Canvas`) |
| `src/history.rs`  | 12 hours of timestamped results, summaries, chart downsampling |
| `src/ping.rs`     | ICMP echo (`IcmpSendEcho`) and the background ping thread        |
| `src/icon.rs`     | renders the ping as text into an `.ico`; taskbar theme detection |
| `src/fonts.rs`    | finds installed fonts by family through DirectWrite              |
| `src/config.rs`   | the per-user JSON config in `%APPDATA%\PingMonitor\config.json`  |
| `src/update.rs`   | daily GitHub release check, MSI download and install             |
| `src/http.rs`     | minimal HTTPS GET over WinHTTP                                   |
| `src/startup.rs`  | the start-at-sign-in switch (`Run` + `StartupApproved\Run`, or the package's startup task) |
| `src/package.rs`  | whether this copy runs from the Store's MSIX package             |
| `installer/`      | the per-user WiX MSI; `scripts/build-msi.ps1` builds it          |
| `installer/msix/` | the Store package's manifest and identity; `scripts/build-msix.ps1` builds it |
| `app.manifest`    | embedded by `build.rs`: common controls v6, per-monitor DPI      |
| `assets/app.ico`  | app icon, compiled in via `app.rc`; `scripts/make-icon.ps1` draws it |

## Rules

- **`windows-reactor` is a preview.** Its API changes between 0.x releases.
  `windows`, `windows-reactor` and `windows-window` release together: bump
  them together, by hand (Dependabot ignores their minor versions). The
  library's samples in the windows-rs repo (`crates/samples/reactor`, the
  gallery especially) are the best API reference.
- **The app runs on the Windows App Runtime** (framework-dependent, 2.6.4 or
  later). If it is missing, the app shows Microsoft's download prompt.
- **App state lives in `PingMonitor`** (`src/app.rs`), on the UI thread, and
  changes only in `update`. The window gets a snapshot as its input and sends
  changes back as app messages.
- **No modal loops after startup.** A message box inside `update` pumps
  messages and re-enters Reactor while its state is borrowed. Show results in
  the window instead (the Updates card, an `InfoBar`). Message boxes are fine
  in `main` before the app runs.
- **Background threads never touch UI state.** The ping and update threads
  send results over a channel and post `WM_APP_PING` / `WM_APP_UPDATE` to the
  hidden wake window, which turns them into app messages.
- **The tray image is a file.** Reactor loads tray icons from `.ico` paths and
  reloads only when the path changes, so `TrayImage` alternates between two
  files in `%TEMP%\PingMonitor`. Tooltips must stay under 128 UTF-16 units:
  Reactor panics otherwise.
- **Follow the Fluent design guidance.** Mica backdrop; the type ramp (Title
  28 semibold, Body Strong 14 semibold, Body 14, Caption 12); cards with
  `CardBackground`/`CardStroke`, 4px corners and 16px padding; spacing on the
  4px grid; sentence case; one accent button per area.
- **Windows is the only target.** On Linux, check with
  `cargo clippy --target x86_64-pc-windows-msvc`. It never links, so no Windows
  SDK is needed.
- **Never change the MSI's `UpgradeCode`** in `installer/PingMonitor.wxs`. It
  is how a new version finds and replaces the installed one.
- **Releases come from tags.** `scripts/release.ps1 X.Y.Z` bumps `Cargo.toml`,
  tags and pushes; the release workflow refuses a tag that doesn't match. The
  asset must stay named `PingMonitor.msi`: the updater looks for that name.
  The same run builds the MSIX and, when the `STORE_PUBLISH` variable is
  `true`, submits it to the Store with `msstore` (secrets
  `PARTNER_CENTER_*`; Store ID in `installer/msix/store.json`). The MSIX is
  unsigned, so it is never a release asset.
- **One exe, two installs.** The MSI and the Store's MSIX package ship the
  same exe; `package::is_packaged()` tells them apart at run time. Packaged,
  the Store owns updates (no update check, menu item or prompt) and starting
  at sign-in is the manifest's startup task, whose `TaskId` must match
  `TASK_ID` in `src/startup.rs`. Test packaged changes with
  `scripts/build-msix.ps1 -Register` (Developer Mode).
- **The app is called Ping Tray Monitor** (it was Ping Monitor until 1.0.0;
  the Store had that name taken). Only shown text uses the new name. Keep the
  `PingMonitor` / `ping-monitor` identifiers that installed copies depend on:
  the exe and crate name, `%APPDATA%\PingMonitor` and `%TEMP%\PingMonitor`,
  the `Run` value and `Software\PingMonitor` key, the single-instance mutex,
  the `PingMonitor.msi` asset name, the repository URL, and the startup task
  and package `Application` ids.
- **Line endings are LF everywhere** except `.bat`/`.cmd`. See
  `.gitattributes`.

## Before finishing a change

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build
```
