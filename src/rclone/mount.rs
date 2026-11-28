//! Orphan-safe `rclone mount` lifecycle, persistent mount config, and FUSE unmount helpers.

use crate::rclone::browser::is_remote_path;
use crate::rclone::command::{find_rclone_binary, shell_quote};
use directories::ProjectDirs;
use iced::futures::SinkExt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

/// Persisted configuration for the Mount tab (`~/.config/rclone-ui-rust/mount.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountConfig {
    pub remote_path: String,
    pub mount_point: String,
    #[serde(default)]
    pub auto_mount: bool,
}

impl Default for MountConfig {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let mount_point = PathBuf::from(home)
            .join("My Drive")
            .to_string_lossy()
            .into_owned();
        Self {
            remote_path: "goog:".to_string(),
            mount_point,
            auto_mount: false,
        }
    }
}

/// Events emitted by a running `rclone mount` subprocess to the UI.
#[derive(Debug, Clone)]
pub enum MountEvent {
    Started {
        pid: u32,
        command_preview: String,
    },
    Log(String),
    Stopped {
        exit_code: Option<i32>,
        cancelled: bool,
    },
    FailedToStart(String),
}

/// Builds `rclone mount` arguments using safe `--vfs-cache-mode writes`.
pub fn build_mount_args(remote_path: &str, mount_point: &str) -> Vec<String> {
    vec![
        "mount".to_string(),
        "--vfs-cache-mode".to_string(),
        "writes".to_string(),
        "-v".to_string(),
        "--".to_string(),
        remote_path.to_string(),
        mount_point.to_string(),
    ]
}

/// Returns a shell-quoted preview string for `rclone mount`.
pub fn mount_preview_string(remote_path: &str, mount_point: &str) -> String {
    let mut parts = Vec::with_capacity(8);
    parts.push("rclone".to_string());
    for arg in build_mount_args(remote_path, mount_point) {
        parts.push(shell_quote(&arg));
    }
    parts.join(" ")
}

/// Validates mount parameters and ensures the local mount folder exists and is empty.
pub fn validate_and_prepare_mount_point(
    remote_path: &str,
    mount_point: &str,
) -> Result<(), String> {
    if remote_path.trim().is_empty() {
        return Err("Cloud Remote cannot be empty.".to_string());
    }
    if !is_remote_path(remote_path) {
        return Err("Cloud Remote must be an rclone remote path (e.g. 'goog:').".to_string());
    }
    if mount_point.trim().is_empty() {
        return Err("Mount Folder cannot be empty.".to_string());
    }

    let path = Path::new(mount_point);
    if path.exists() {
        if !path.is_dir() {
            return Err("Mount Folder path exists and is not a directory.".to_string());
        }
        let mut entries = std::fs::read_dir(path)
            .map_err(|e| format!("Cannot read mount folder '{mount_point}': {e}"))?;
        if entries.next().is_some() {
            return Err(format!(
                "Mount folder '{mount_point}' is not empty. Choose an empty folder so existing local files are not hidden."
            ));
        }
    } else {
        std::fs::create_dir_all(path)
            .map_err(|e| format!("Failed to create mount folder '{mount_point}': {e}"))?;
    }
    Ok(())
}

/// Runs `rclone mount` as a tracked subprocess, unmounting cleanly on cancellation.
pub async fn run_mount(
    remote_path: String,
    mount_point: String,
    mut cancel_rx: watch::Receiver<bool>,
    mut sender: iced::futures::channel::mpsc::Sender<MountEvent>,
) {
    if let Err(err) = validate_and_prepare_mount_point(&remote_path, &mount_point) {
        let _ = sender.send(MountEvent::FailedToStart(err)).await;
        return;
    }

    let bin = match find_rclone_binary() {
        Ok(b) => b,
        Err(err) => {
            let _ = sender.send(MountEvent::FailedToStart(err.to_string())).await;
            return;
        }
    };

    let args = build_mount_args(&remote_path, &mount_point);
    let preview = mount_preview_string(&remote_path, &mount_point);

    let mut cmd = Command::new(bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "linux")]
    {
        let parent_pid = unsafe { libc::getpid() };
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() != parent_pid {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "Parent UI process exited before exec",
                    ));
                }
                Ok(())
            });
        }
    }

    if *cancel_rx.borrow() {
        let _ = sender
            .send(MountEvent::Stopped {
                exit_code: None,
                cancelled: true,
            })
            .await;
        return;
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = sender
                .send(MountEvent::FailedToStart(format!(
                    "Failed to start rclone mount: {err}"
                )))
                .await;
            return;
        }
    };

    let pid = child.id().unwrap_or(0);
    let _ = sender
        .send(MountEvent::Started {
            pid,
            command_preview: preview,
        })
        .await;

    let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<String>(256);
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(drain_lines(stderr, line_tx.clone()));
    }
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(drain_lines(stdout, line_tx.clone()));
    }
    drop(line_tx);

    let mut sender_lines = sender.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(line) = line_rx.recv().await {
            if sender_lines.send(MountEvent::Log(line)).await.is_err() {
                break;
            }
        }
    });

    let mut cancelled = false;
    let status = tokio::select! {
        wait_res = child.wait() => wait_res.ok(),
        _ = wait_for_cancel(&mut cancel_rx) => {
            cancelled = true;
            unmount_fuse(&mount_point).await;
            if pid > 0 {
                #[cfg(target_os = "linux")]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGTERM);
                }
            }
            match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
                Ok(res) => res.ok(),
                Err(_) => {
                    let _ = child.kill().await;
                    unmount_fuse_lazy(&mount_point).await;
                    child.wait().await.ok()
                }
            }
        }
    };

    let _ = forwarder.await;
    let exit_code = status.and_then(|s| s.code());
    let _ = sender
        .send(MountEvent::Stopped {
            exit_code,
            cancelled,
        })
        .await;
}

async fn drain_lines<R>(reader: R, tx: tokio::sync::mpsc::Sender<String>)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf_reader = BufReader::new(reader);
    let mut raw = Vec::new();
    while let Ok(n) = buf_reader.read_until(b'\n', &mut raw).await {
        if n == 0 {
            break;
        }
        while matches!(raw.last(), Some(b'\n' | b'\r')) {
            raw.pop();
        }
        let line = String::from_utf8_lossy(&raw).into_owned();
        if !line.trim().is_empty() && tx.send(line).await.is_err() {
            break;
        }
        raw.clear();
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    while !*cancel_rx.borrow() {
        if cancel_rx.changed().await.is_err() {
            break;
        }
    }
}

async fn unmount_fuse(mount_point: &str) {
    if let Ok(bin) = which::which("fusermount3").or_else(|_| which::which("fusermount")) {
        let _ = Command::new(bin)
            .args(["-u", mount_point])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

async fn unmount_fuse_lazy(mount_point: &str) {
    if let Ok(bin) = which::which("fusermount3").or_else(|_| which::which("fusermount")) {
        let _ = Command::new(bin)
            .args(["-uz", mount_point])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

/// Opens the mounted folder in the desktop file manager (Dolphin on KDE Plasma).
pub fn open_in_file_manager(mount_point: &str) -> Result<(), String> {
    let opener = which::which("xdg-open")
        .or_else(|_| which::which("dolphin"))
        .map_err(|_| "Neither 'xdg-open' nor 'dolphin' was found in $PATH.".to_string())?;
    std::process::Command::new(opener)
        .arg(mount_point)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open folder: {e}"))
}

fn mount_config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "rclone-ui-rust")
        .map(|dirs| dirs.config_dir().join("mount.json"))
}

fn save_lock() -> &'static tokio::sync::Mutex<u64> {
    static MOUNT_SAVE_LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    MOUNT_SAVE_LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

/// Loads saved mount configuration from `~/.config/rclone-ui-rust/mount.json`.
pub fn load_mount_config_sync() -> MountConfig {
    let Some(path) = mount_config_path() else {
        return MountConfig::default();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return MountConfig::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Atomically persists `MountConfig` to disk in monotonic `seq` order.
pub async fn save_mount_config(seq: u64, cfg: MountConfig) -> Result<(), String> {
    let mut last_seq = save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }

    let path = mount_config_path()
        .ok_or_else(|| "Unable to determine XDG config directory.".to_string())?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&cfg)
        .map_err(|e| format!("Failed to serialize mount config: {e}"))?;
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|e| format!("Failed to write temporary mount config: {e}"))?;
    tokio::fs::rename(&tmp_path, &path)
        .await
        .map_err(|e| format!("Failed to save mount.json: {e}"))?;
    *last_seq = seq;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_mount_args_with_vfs_writes() {
        let args = build_mount_args("goog:", "/home/juangz/My Drive");
        assert_eq!(
            args,
            vec![
                "mount",
                "--vfs-cache-mode",
                "writes",
                "-v",
                "--",
                "goog:",
                "/home/juangz/My Drive",
            ]
        );
        assert_eq!(
            mount_preview_string("goog:", "/home/juangz/My Drive"),
            "rclone mount --vfs-cache-mode writes -v -- goog: '/home/juangz/My Drive'"
        );
    }

    #[test]
    fn rejects_non_remote_or_empty_mount_inputs() {
        assert!(validate_and_prepare_mount_point("", "/tmp/x").is_err());
        assert!(validate_and_prepare_mount_point("/local/path", "/tmp/x").is_err());
        assert!(validate_and_prepare_mount_point("goog:", "").is_err());
    }
}
