//! Asynchronous remote and local filesystem browser for rclone.

use crate::rclone::command::find_rclone_binary;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use thiserror::Error;
use tokio::process::Command;

const BROWSER_TIMEOUT: Duration = Duration::from_secs(20);

/// One entry returned by `rclone lsjson` or local `read_dir`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct LsEntry {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub mod_time: String,
    #[serde(default)]
    pub is_dir: bool,
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("{0}")]
    RcloneMissing(String),
    #[error("Request to rclone timed out (> 20s). Check your connection or remote authentication.")]
    Timeout,
    #[error("Failed to run rclone: {0}")]
    Io(#[from] std::io::Error),
    #[error("rclone error: {0}")]
    RcloneFailed(String),
    #[error("Failed to parse rclone lsjson output: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Returns true if `path` looks like an rclone remote path (e.g. `goog:` or `goog:folder`).
pub fn is_remote_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.starts_with('/') || trimmed.starts_with("./") || trimmed.starts_with("../") {
        return false;
    }
    if let Some((prefix, _)) = trimmed.split_once(':') {
        !prefix.is_empty() && !prefix.contains('/')
    } else {
        false
    }
}

/// Joins a parent path and a child directory name cleanly for both remote and local paths,
/// preserving leading/trailing whitespace in directory names.
pub fn join_path(base: &str, child: &str) -> String {
    let clean_child = child.trim_matches('/');
    if is_remote_path(base) {
        if base.ends_with(':') || base.ends_with('/') {
            format!("{base}{clean_child}")
        } else {
            format!("{base}/{clean_child}")
        }
    } else {
        Path::new(base)
            .join(clean_child)
            .to_string_lossy()
            .into_owned()
    }
}

/// Computes the parent path when navigating up one level.
pub fn parent_path(path: &str) -> Option<String> {
    if is_remote_path(path) {
        let (remote, rest) = path.split_once(':')?;
        let clean_rest = rest.trim_end_matches('/');
        if clean_rest.is_empty() {
            return None;
        }
        if let Some((parent, _)) = clean_rest.rsplit_once('/') {
            if parent.is_empty() {
                Some(format!("{remote}:/"))
            } else {
                Some(format!("{remote}:{parent}"))
            }
        } else {
            Some(format!("{remote}:"))
        }
    } else {
        Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

fn configure_parent_death_signal(cmd: &mut Command) {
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
    #[cfg(not(target_os = "linux"))]
    let _ = cmd;
}

/// Lists configured rclone remotes (`rclone listremotes`).
pub async fn list_remotes() -> Result<Vec<String>, BrowserError> {
    let bin = find_rclone_binary().map_err(|e| BrowserError::RcloneMissing(e.to_string()))?;
    let mut cmd = Command::new(bin);
    cmd.arg("listremotes")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_parent_death_signal(&mut cmd);

    let output = tokio::time::timeout(BROWSER_TIMEOUT, cmd.output())
        .await
        .map_err(|_| BrowserError::Timeout)??;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BrowserError::RcloneFailed(err));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let remotes = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.trim_end_matches(':').to_string())
        .collect();
    Ok(remotes)
}

/// Lists entries in a remote (`rclone lsjson --no-mimetype`) or local directory.
pub async fn list_path(path: String) -> Result<Vec<LsEntry>, BrowserError> {
    if is_remote_path(&path) {
        list_remote_path(&path).await
    } else {
        list_local_path(PathBuf::from(&path)).await
    }
}

async fn list_remote_path(path: &str) -> Result<Vec<LsEntry>, BrowserError> {
    let bin = find_rclone_binary().map_err(|e| BrowserError::RcloneMissing(e.to_string()))?;
    let mut cmd = Command::new(bin);
    cmd.args(["lsjson", "--no-mimetype", "--", path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_parent_death_signal(&mut cmd);

    let output = tokio::time::timeout(BROWSER_TIMEOUT, cmd.output())
        .await
        .map_err(|_| BrowserError::Timeout)??;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BrowserError::RcloneFailed(err));
    }

    let mut entries: Vec<LsEntry> = serde_json::from_slice(&output.stdout)?;
    sort_entries(&mut entries);
    Ok(entries)
}

async fn list_local_path(path: PathBuf) -> Result<Vec<LsEntry>, BrowserError> {
    let mut dir = tokio::fs::read_dir(&path).await?;
    let mut entries = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().await.ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let size = meta
            .as_ref()
            .and_then(|m| i64::try_from(m.len()).ok())
            .unwrap_or(0);
        entries.push(LsEntry {
            path: entry.path().to_string_lossy().into_owned(),
            name,
            size,
            mod_time: String::new(),
            is_dir,
        });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// Filters directory entries according to `show_hidden` (hides dotfiles when false).
pub fn filter_entries(entries: &[LsEntry], show_hidden: bool) -> Vec<&LsEntry> {
    entries
        .iter()
        .filter(|e| show_hidden || !e.name.starts_with('.'))
        .collect()
}

/// Splits a remote (`goog:Docs/Notes`, `sftp:/etc`) or local (`/home/user/Docs`) path into
/// `(label, full_path)` breadcrumb segments, preserving significant whitespace and absolute remote roots.
pub fn breadcrumb_segments(path: &str) -> Vec<(String, String)> {
    if path.trim().is_empty() {
        return Vec::new();
    }
    if let Some((remote, rest)) = path.split_once(':') {
        if !remote.is_empty() && !remote.contains('/') {
            let root = if rest.starts_with('/') {
                format!("{remote}:/")
            } else {
                format!("{remote}:")
            };
            let mut out = vec![(root.clone(), root.clone())];
            let mut acc = root;
            for part in rest.split('/').filter(|p| !p.is_empty()) {
                acc = join_path(&acc, part);
                out.push((part.to_string(), acc.clone()));
            }
            return out;
        }
    }
    if path.starts_with('/') {
        let mut out = vec![("/".to_string(), "/".to_string())];
        let mut acc = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            acc = format!("{acc}/{part}");
            out.push((part.to_string(), acc.clone()));
        }
        return out;
    }
    vec![(path.to_string(), path.to_string())]
}

fn sort_entries(entries: &mut [LsEntry]) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_remote_and_local_paths() {
        assert_eq!(join_path("goog:", "Backup"), "goog:Backup");
        assert_eq!(join_path("goog:Backup", "2026"), "goog:Backup/2026");
        assert_eq!(join_path("/home/user", "Docs"), "/home/user/Docs");
        assert_eq!(join_path("/tmp", "Backup "), "/tmp/Backup ");
        assert_eq!(join_path("goog:Dir ", "Sub "), "goog:Dir /Sub ");
    }

    #[test]
    fn navigates_parent_paths() {
        assert_eq!(parent_path("goog:Backup/2026").as_deref(), Some("goog:Backup"));
        assert_eq!(parent_path("goog:Backup").as_deref(), Some("goog:"));
        assert_eq!(parent_path("sftp:/etc").as_deref(), Some("sftp:/"));
        assert_eq!(parent_path("sftp:/"), None);
        assert_eq!(parent_path("goog:"), None);
    }

    #[test]
    fn parses_lsjson_entries() {
        let json = r#"[
            {"Path":"sub","Name":"sub","Size":-1,"ModTime":"2026-11-28T00:00:00Z","IsDir":true},
            {"Path":"file.txt","Name":"file.txt","Size":42,"ModTime":"2026-11-28T00:00:00Z","IsDir":false}
        ]"#;
        let entries: Vec<LsEntry> = serde_json::from_str(json).expect("valid lsjson");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].size, 42);
    }

    #[test]
    fn filters_hidden_entries() {
        let entries = vec![
            LsEntry {
                path: ".config".into(),
                name: ".config".into(),
                size: 0,
                mod_time: String::new(),
                is_dir: true,
            },
            LsEntry {
                path: "Documents".into(),
                name: "Documents".into(),
                size: 0,
                mod_time: String::new(),
                is_dir: true,
            },
        ];
        assert_eq!(filter_entries(&entries, false).len(), 1);
        assert_eq!(filter_entries(&entries, true).len(), 2);
    }

    #[test]
    fn breadcrumb_segments_splits_remote_and_local_paths() {
        assert_eq!(
            breadcrumb_segments("goog:Documents/Notes Obsidian"),
            vec![
                ("goog:".to_string(), "goog:".to_string()),
                ("Documents".to_string(), "goog:Documents".to_string()),
                (
                    "Notes Obsidian".to_string(),
                    "goog:Documents/Notes Obsidian".to_string()
                ),
            ]
        );
        assert_eq!(
            breadcrumb_segments("/home/juangz/Projects"),
            vec![
                ("/".to_string(), "/".to_string()),
                ("home".to_string(), "/home".to_string()),
                ("juangz".to_string(), "/home/juangz".to_string()),
                ("Projects".to_string(), "/home/juangz/Projects".to_string()),
            ]
        );
        assert_eq!(
            breadcrumb_segments("/tmp/Backup "),
            vec![
                ("/".to_string(), "/".to_string()),
                ("tmp".to_string(), "/tmp".to_string()),
                ("Backup ".to_string(), "/tmp/Backup ".to_string()),
            ]
        );
        assert_eq!(
            breadcrumb_segments("sftp:/etc/nginx"),
            vec![
                ("sftp:/".to_string(), "sftp:/".to_string()),
                ("etc".to_string(), "sftp:/etc".to_string()),
                ("nginx".to_string(), "sftp:/etc/nginx".to_string()),
            ]
        );
    }
}
