---
name: rust-rclone-ui
description: Panduan arsitektur & coding 100% Pure Rust untuk Rclone UI RUST di CachyOS Linux (KDE Plasma Wayland) menggunakan iced 0.13+, tokio, serde, tray-icon (ksni), dan rfd (xdg-portal).
---

# Rust & Rclone UI Development Skill (`rclone-ui`)

## 1. Pragmatic Rust & Code Quality Rules
- **No `.unwrap()` in production code**: Gunakan `?` dengan `thiserror` (untuk domain error Rclone/IO) dan `anyhow` (untuk level aplikasi), atau `.expect("alasan jelas")` hanya jika invariant 100% dijamin.
- **No `.clone()` abuse**: Jangan memakai `.clone()` hanya untuk membungkam *borrow checker*; gunakan referensi (`&str`, `&[T]`) atau `Arc` bila memang perlu berbagi ownership.
- **Make invalid states unrepresentable**: Gunakan `enum` dan `struct` yang tegas (mis. `TransferMode::{Copy, Move, Sync}`, `ScheduleKind::{Interval, Daily}`, `BrowserLoadState::{Idle, Loading, Loaded, Error}`).
- **Wajib Verifikasi**: Setiap selesai mengubah modul, jalankan:
  ```bash
  cargo check && cargo clippy -- -D warnings && cargo test
  ```

## 2. 100% Pure Rust GUI Stack (`iced` 0.13+ & KDE Plasma Wayland)
- **Dilarang**: Tauri, WebView, GTK3/GTK4, Qt, atau C/C++ UI bindings.
- **GUI Framework**: `iced = { version = "0.13", features = ["tokio", "wayland", "advanced"] }` dengan pola **`iced::daemon`** (bukan `application` biasa) agar aplikasi tetap hidup di system tray saat jendela ditutup (`window::close(id)` → nol beban GPU, buka kembali dengan `window::open(...)`).
- **Larangan Blocking UI**: Jangan pernah memanggil `std::process::Command`, `std::fs` berat, atau blocking dialog di dalam `update()` / `view()`. Gunakan `iced::Task::perform`, `iced::Task::run` (via `iced::stream::channel`), dan `iced::Subscription`.
- **Native KDE Dialog**: Gunakan `rfd` dengan `default-features = false, features = ["xdg-portal", "tokio"]` dan `rfd::AsyncFileDialog` agar memanggil KDE KDialog/Portal tanpa GTK.
- **System Tray**: Gunakan `tray-icon` dengan `default-features = false, features = ["ksni"]` (StatusNotifierItem D-Bus native KDE Plasma).

## 3. Rclone Subprocess & Transparency Rules
- **Deteksi Binary**: Cari `rclone` lewat `$PATH` menggunakan `which::which("rclone")` — jangan pernah hardcode `/usr/bin/rclone`.
- **JSON Log & Stats (`stderr`)**: `rclone --use-json-log --stats 1s -v` menulis JSON ke **`stderr`** (bukan `stdout`). Baca `stderr` dan `stdout` secara konkuren dengan `tokio::io::BufReader::lines()`, dan selalu set `stdin(Stdio::null())`.
- **Anti-Orphan Subprocess**: Wajib set `.kill_on_drop(true)` dan Linux `PR_SET_PDEATHSIG` (`SIGTERM`). Saat user klik **Stop** atau **Quit**, kirim `SIGTERM` terlebih dahulu, tunggu maksimal 3 detik untuk *flush* log/cleanup, baru `SIGKILL` jika belum berhenti.
- **No Misleading Buttons**: Selalu tampilkan Command Preview (shell-quoted), pisahkan **Test (Dry-Run)** dari **Jalankan Sekarang**, beri badge `[DRY-RUN]` di semua indikator saat simulasi, dan tampilkan konfirmasi eksplisit untuk `Sync`/`Move` (terutama jika tujuan adalah bare remote root seperti `gdrive:`).
