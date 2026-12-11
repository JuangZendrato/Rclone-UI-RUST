# Rclone UI RUST

A desktop GUI for [rclone](https://rclone.org/) written in Rust with
[Iced](https://iced.rs/). It provides a calm, minimalist dark interface for
browsing remote and local files, running two-way syncs, mounting cloud
drives, and inspecting logs — without leaving the app for the terminal.

## Features

- **File browser** — one tab for both cloud remotes and the local filesystem,
  with clickable breadcrumbs, tree branches, row selection, and aligned
  columns.
- **BiSync transfers** — a compact two-way setup form with a
  Save → Test Run → BiSync pipeline, a 4-line dry-run log preview, a
  confirmation modal, and a cloud remote folder picker. The underlying
  `rclone bisync` command is built and shown transparently (shell-quoted)
  before anything runs.
- **Schedules** — save BiSync configurations as scheduled jobs, persisted as
  JSON and evaluated in-app, with next-run times calculated for you.
- **Mount** — mount ("Cloud Drive") a remote with `rclone mount` using an
  orphan-safe lifecycle and persistent mount configuration, plus FUSE unmount
  helpers.
- **Monitor / logs** — real-time log streaming from rclone's JSON log output,
  filterable by category pills, with a collapsible command preview, log
  export/copy, and persistent session history across restarts.
- **System tray & notifications** — native Linux (KDE Plasma `ksni`) tray
  integration, and desktop notifications for run summaries.

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (stable; the project uses
  edition 2021)
- [rclone](https://rclone.org/install/) available on your `PATH`
- Linux desktop environment (tray support targets KDE Plasma via the D-Bus
  `ksni` backend; on Wayland + KDE the app automatically selects the OpenGL
  wgpu backend to avoid titlebar flicker)

## Build & run

```sh
git clone https://github.com/JuangZendrato/Rclone-UI-RUST.git
cd Rclone-UI-RUST
cargo run --release
```

This builds and launches the `rclone-ui` binary. To only verify the code:

```sh
cargo check
cargo test
```

## Data files

All state is stored outside the repository, following the XDG base
directories (via the `directories` crate):

| File | Location (typical Linux paths) | Purpose |
|---|---|---|
| `history.json` | `~/.local/share/rclone-ui-rust/` | Persistent run log history |
| `schedules.json` | `~/.config/rclone-ui-rust/` | Saved scheduled jobs |
| `mount.json` | `~/.config/rclone-ui-rust/` | Saved mount configuration |

JSON files are written atomically (write-to-temp then rename), and a corrupt
file surfaces an error instead of being silently overwritten.

## Project structure

```
src/
├── main.rs            Entry point (iced::daemon)
├── history.rs         Persistent log history + desktop notifications
├── tray.rs            KDE Plasma system tray (ksni)
├── rclone/
│   ├── browser.rs     Async remote/local browsing
│   ├── command.rs     Pure `rclone bisync` command builder
│   ├── log_parser.rs  Parser for rclone JSON log lines
│   ├── mount.rs       `rclone mount` lifecycle & config
│   └── runner.rs      Orphan-safe subprocess runner with streaming output
├── scheduler/
│   ├── mod.rs         Due-job evaluation
│   └── model.rs       Job models, JSON persistence, next-run logic
└── ui/
    ├── app.rs         Application state, update loop, top bar, tray lifecycle
    ├── browser_view.rs
    ├── dropdown.rs    Floating overlay dropdown widget
    ├── monitor_view.rs
    ├── mount_view.rs
    ├── theme.rs       Minimalist dark theme
    └── transfer_view.rs
```

## Tech stack

- **GUI:** Iced 0.13 (tokio, advanced, svg)
- **Async runtime:** Tokio
- **Serialization:** serde / serde_json
- **Tray:** tray-icon with the `ksni` D-Bus backend
- **Dialogs:** rfd (xdg-portal)
- **Paths:** directories (XDG), UUID, chrono, which, thiserror, notify-rust

## License

MIT — see [LICENSE](LICENSE).
