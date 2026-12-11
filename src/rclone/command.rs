//! Pure rclone `bisync` command builder with transparent shell-quoted preview and safety checks.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

/// Supported rclone synchronization mode (`BiSync` two-way sync).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferMode {
    /// Two-way synchronization between Folder 1 and Folder 2.
    #[serde(other)]
    BiSync,
}

impl TransferMode {
    /// Returns the rclone CLI subcommand name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BiSync => "bisync",
        }
    }
}

/// Returns true when a BiSync transfer targets a top-level bare remote root (`gdrive:` or `gdrive:/`) on either side.
pub fn is_destructive_bare_root(_mode: TransferMode, source: &str, destination: &str) -> bool {
    is_bare_remote_root(source) || is_bare_remote_root(destination)
}

/// Conflict winner policy for two-way `rclone bisync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConflictResolution {
    #[default]
    Newer,
    Path1,
    Path2,
    /// Legacy opt-out (`resolve_newer_conflict: false`): keep both versions via `--conflict-resolve none`.
    KeepBoth,
}

impl ConflictResolution {
    /// Returns the `--conflict-resolve` value expected by `rclone bisync`.
    pub fn as_rclone_value(self) -> &'static str {
        match self {
            Self::Newer => "newer",
            Self::Path1 => "path1",
            Self::Path2 => "path2",
            Self::KeepBoth => "none",
        }
    }
}

/// Common developer and cache directories skipped when `skip_dev_cache` is enabled.
pub const DEV_CACHE_EXCLUDES: &[&str] = &[
    ".git/**",
    "node_modules/**",
    "target/**",
    ".venv/**",
    "__pycache__/**",
];

/// Single toggleable exclude pattern in the BiSync Ignore List.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IgnoreItem {
    pub pattern: String,
    pub enabled: bool,
}

/// Returns the default Ignore List items (all enabled by default).
pub fn default_ignore_items() -> Vec<IgnoreItem> {
    DEV_CACHE_EXCLUDES
        .iter()
        .map(|p| IgnoreItem {
            pattern: (*p).to_string(),
            enabled: true,
        })
        .collect()
}

/// Parameters for a single `rclone bisync` execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRequest {
    pub source: String,
    pub destination: String,
    pub mode: TransferMode,
    pub dry_run: bool,
    pub track_renames: bool,
    pub resync: bool,
    pub conflict_resolution: ConflictResolution,
    pub excludes: Vec<String>,
}

/// Computes normalized `--exclude` patterns from `skip_dev_cache` and comma-separated
/// `extra_excludes`, splitting only on commas outside `{...}` brace groups.
pub fn effective_excludes_for(skip_dev_cache: bool, extra_excludes: &str) -> Vec<String> {
    let mut patterns = Vec::new();
    if skip_dev_cache {
        patterns.extend(DEV_CACHE_EXCLUDES.iter().map(|s| (*s).to_string()));
    }
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in extra_excludes.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let piece = extra_excludes[start..idx].trim();
                if !piece.is_empty() {
                    patterns.push(piece.to_string());
                }
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    let tail = extra_excludes[start..].trim();
    if !tail.is_empty() {
        patterns.push(tail.to_string());
    }
    patterns
}

/// Errors produced when locating rclone or validating a BiSync request.
#[derive(Debug, Error)]
pub enum CommandBuildError {
    #[error("Rclone is not installed or could not be found on this system.")]
    RcloneNotFound,
    #[error("Please select Folder 1.")]
    EmptySource,
    #[error("Please select Folder 2.")]
    EmptyDestination,
    #[error("Folder 1 and Folder 2 must be different folders.")]
    SameSourceAndDestination,
}

/// Resolves the `rclone` binary dynamically from `$PATH`.
pub fn find_rclone_binary() -> Result<PathBuf, CommandBuildError> {
    which::which("rclone").map_err(|_| CommandBuildError::RcloneNotFound)
}

impl TransferRequest {
    /// Validates the BiSync request fields.
    pub fn validate(&self) -> Result<(), CommandBuildError> {
        if self.source.trim().is_empty() {
            return Err(CommandBuildError::EmptySource);
        }
        if self.destination.trim().is_empty() {
            return Err(CommandBuildError::EmptyDestination);
        }
        if self.source == self.destination {
            return Err(CommandBuildError::SameSourceAndDestination);
        }
        Ok(())
    }

    /// Builds raw, unquoted arguments for `tokio::process::Command`.
    pub fn build_args(&self) -> Vec<String> {
        let mut args = vec![
            self.mode.as_str().to_string(),
            "--use-json-log".to_string(),
            "--stats".to_string(),
            "1s".to_string(),
            "-v".to_string(),
            "--resilient".to_string(),
            "--recover".to_string(),
        ];
        let conflict_val = self.conflict_resolution.as_rclone_value();
        if self.resync {
            args.push("--resync".to_string());
            if self.conflict_resolution != ConflictResolution::KeepBoth {
                args.push("--resync-mode".to_string());
                args.push(conflict_val.to_string());
            }
        }
        args.push("--conflict-resolve".to_string());
        args.push(conflict_val.to_string());
        if self.conflict_resolution != ConflictResolution::KeepBoth {
            args.push("--conflict-loser".to_string());
            args.push("delete".to_string());
        }
        for pattern in &self.excludes {
            args.push("--exclude".to_string());
            args.push(pattern.clone());
        }
        if self.track_renames {
            args.push("--track-renames".to_string());
        }
        if self.dry_run {
            args.push("--dry-run".to_string());
        }
        args.push("--".to_string());
        args.push(self.source.clone());
        args.push(self.destination.clone());
        args
    }

    /// Returns a human-readable, shell-quoted command preview string.
    pub fn preview_string(&self) -> String {
        let mut parts = Vec::with_capacity(18);
        parts.push("rclone".to_string());
        for arg in self.build_args() {
            parts.push(shell_quote(&arg));
        }
        parts.join(" ")
    }
}

/// Returns true when a remote path points to a bare remote root (e.g. `gdrive:` or `goog:/`).
pub fn is_bare_remote_root(path: &str) -> bool {
    let trimmed = path.trim();
    if let Some((remote, rest)) = trimmed.split_once(':') {
        !remote.is_empty()
            && !remote.contains('/')
            && (rest.is_empty() || rest == "/")
    } else {
        false
    }
}

/// Shell-quotes an argument for display in the command preview box.
pub fn shell_quote(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    let safe = arg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '='));
    if safe {
        arg.to_string()
    } else {
        let escaped = arg.replace('\'', "'\\''");
        format!("'{escaped}'")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_bisync_args_with_conflict_resolution_and_resync() {
        let req = TransferRequest {
            source: "/home/user/My Docs".to_string(),
            destination: "gdrive:Backup/My Docs".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: true,
            conflict_resolution: ConflictResolution::Newer,
            excludes: Vec::new(),
        };
        assert_eq!(
            req.build_args(),
            vec![
                "bisync",
                "--use-json-log",
                "--stats",
                "1s",
                "-v",
                "--resilient",
                "--recover",
                "--resync",
                "--resync-mode",
                "newer",
                "--conflict-resolve",
                "newer",
                "--conflict-loser",
                "delete",
                "--",
                "/home/user/My Docs",
                "gdrive:Backup/My Docs",
            ]
        );
    }

    #[test]
    fn builds_bisync_routine_args_with_excludes_and_path_winner() {
        let req = TransferRequest {
            source: "/tmp/src".to_string(),
            destination: "gdrive:dst".to_string(),
            mode: TransferMode::BiSync,
            dry_run: true,
            track_renames: true,
            resync: false,
            conflict_resolution: ConflictResolution::Path1,
            excludes: effective_excludes_for(true, " *.tmp , dist/** , "),
        };
        let args = req.build_args();
        assert!(!args.contains(&"--resync".to_string()));
        assert!(args.windows(2).any(|w| w == ["--conflict-resolve", "path1"]));
        assert!(args.windows(2).any(|w| w == ["--exclude", ".git/**"]));
        assert!(args.windows(2).any(|w| w == ["--exclude", "node_modules/**"]));
        assert!(args.windows(2).any(|w| w == ["--exclude", "*.tmp"]));
        assert!(args.windows(2).any(|w| w == ["--exclude", "dist/**"]));
        assert!(args.contains(&"--dry-run".to_string()));
        assert!(args.contains(&"--track-renames".to_string()));
    }

    #[test]
    fn detects_bare_remote_root_on_either_side() {
        assert!(is_bare_remote_root("goog:"));
        assert!(is_bare_remote_root("goog:/"));
        assert!(!is_bare_remote_root("goog:Backup"));
        assert!(!is_bare_remote_root("/home/user/folder"));
        assert!(is_destructive_bare_root(TransferMode::BiSync, "/local", "goog:"));
        assert!(is_destructive_bare_root(TransferMode::BiSync, "goog:", "/local"));
        assert!(!is_destructive_bare_root(
            TransferMode::BiSync,
            "/local",
            "goog:Backup"
        ));
    }

    #[test]
    fn validates_empty_and_identical_paths() {
        let empty = TransferRequest {
            source: "  ".to_string(),
            destination: "goog:test".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: true,
            conflict_resolution: ConflictResolution::Newer,
            excludes: Vec::new(),
        };
        assert!(matches!(empty.validate(), Err(CommandBuildError::EmptySource)));

        let same = TransferRequest {
            source: "/tmp/a".to_string(),
            destination: "/tmp/a".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: true,
            conflict_resolution: ConflictResolution::Path2,
            excludes: Vec::new(),
        };
        assert!(matches!(
            same.validate(),
            Err(CommandBuildError::SameSourceAndDestination)
        ));
    }

    #[test]
    fn preserves_trailing_whitespace_in_paths() {
        let req = TransferRequest {
            source: "/mnt/backup ".to_string(),
            destination: "--backup".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: false,
            conflict_resolution: ConflictResolution::Newer,
            excludes: Vec::new(),
        };
        assert!(req.validate().is_ok());
        let args = req.build_args();
        let sep_idx = args.iter().position(|a| a == "--").expect("-- separator");
        assert_eq!(args[sep_idx + 1], "/mnt/backup ");
        assert_eq!(args[sep_idx + 2], "--backup");
    }

    #[test]
    fn preserves_brace_expansions_in_extra_excludes_and_supports_keep_both() {
        let excludes = effective_excludes_for(false, "*.{jpg,png}, {dist,build}/**, *.tmp");
        assert_eq!(excludes, vec!["*.{jpg,png}", "{dist,build}/**", "*.tmp"]);
        let req = TransferRequest {
            source: "/tmp/a".to_string(),
            destination: "goog:a".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: false,
            conflict_resolution: ConflictResolution::KeepBoth,
            excludes,
        };
        let args = req.build_args();
        assert!(args.windows(2).any(|w| w == ["--conflict-resolve", "none"]));
        assert!(!args.contains(&"--conflict-loser".to_string()));
        assert!(args.windows(2).any(|w| w == ["--exclude", "*.{jpg,png}"]));
    }
}
