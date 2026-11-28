//! Persistent run summary, session log storage, and native KDE Plasma notifications.

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const MAX_PERSISTED_LOGS: usize = 1_000;

/// A single timestamped entry in the log ring buffer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
    pub dry_run: bool,
}

/// Summary of the most recently completed transfer/dry-run shown inline on Transfer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunSummary {
    pub dry_run: bool,
    pub success: bool,
    pub cancelled: bool,
    pub headline: String,
    pub schedule_name: Option<String>,
    pub highlights: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedHistory {
    #[serde(default)]
    last_summary: Option<RunSummary>,
    #[serde(default)]
    logs: Vec<LogEntry>,
}

fn history_file_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "rclone-ui-rust")
        .map(|dirs| dirs.data_local_dir().join("history.json"))
}

fn save_lock() -> &'static tokio::sync::Mutex<u64> {
    static HISTORY_SAVE_LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    HISTORY_SAVE_LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

/// Loads persisted logs and last run summary from `~/.local/share/rclone-ui-rust/history.json`.
pub fn load_history_sync() -> (VecDeque<LogEntry>, Option<RunSummary>) {
    let Some(path) = history_file_path() else {
        return (VecDeque::new(), None);
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return (VecDeque::new(), None);
    };
    let parsed: PersistedHistory = serde_json::from_slice(&bytes).unwrap_or_default();
    let logs: VecDeque<LogEntry> = parsed
        .logs
        .into_iter()
        .rev()
        .take(MAX_PERSISTED_LOGS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (logs, parsed.last_summary)
}

/// Atomically persists the latest logs (up to `MAX_PERSISTED_LOGS`) and optional `RunSummary`.
pub async fn save_history(
    seq: u64,
    logs: Vec<LogEntry>,
    last_summary: Option<RunSummary>,
) -> Result<(), String> {
    let mut last_seq = save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }

    let path = history_file_path()
        .ok_or_else(|| "Unable to determine local data directory.".to_string())?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create data directory: {e}"))?;
    }

    let trimmed_logs = if logs.len() > MAX_PERSISTED_LOGS {
        logs[logs.len() - MAX_PERSISTED_LOGS..].to_vec()
    } else {
        logs
    };

    let payload = PersistedHistory {
        last_summary,
        logs: trimmed_logs,
    };
    let tmp_path = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("Failed to serialize history: {e}"))?;
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|e| format!("Failed to write temporary history file: {e}"))?;
    tokio::fs::rename(&tmp_path, &path)
        .await
        .map_err(|e| format!("Failed to save history.json: {e}"))?;
    *last_seq = seq;
    Ok(())
}

/// Dispatches a native KDE Plasma desktop notification without blocking the UI thread.
pub fn send_desktop_notification(title: String, body: String) {
    tokio::task::spawn_blocking(move || {
        let _ = notify_rust::Notification::new()
            .appname("Rclone UI RUST")
            .summary(&title)
            .body(&body)
            .icon("rclone-ui-rust")
            .show();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_persisted_history_json() {
        let history = PersistedHistory {
            last_summary: Some(RunSummary {
                dry_run: false,
                success: true,
                cancelled: false,
                headline: "Transfer completed successfully".into(),
                schedule_name: Some("Daily Backup".into()),
                highlights: vec!["doc.pdf: Copied (new)".into()],
            }),
            logs: vec![LogEntry {
                timestamp: "12:00:00".into(),
                level: "info".into(),
                message: "Transfer completed successfully".into(),
                dry_run: false,
            }],
        };
        let json = serde_json::to_string(&history).expect("serialize");
        let parsed: PersistedHistory = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.logs.len(), 1);
        assert_eq!(
            parsed.last_summary.as_ref().map(|s| s.headline.as_str()),
            Some("Transfer completed successfully")
        );
    }
}
