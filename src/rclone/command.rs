//! Pure rclone command builder with transparent shell-quoted preview and safety checks.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

/// Supported rclone transfer modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferMode {
    /// Copies files from source to destination without deleting anything.
    Copy,
    /// Moves files from source to destination, deleting source files after verified transfer.
    Move,
    /// Mirrors source to destination, deleting extra files at destination.
    Sync,
}

impl TransferMode {
    /// Returns the rclone CLI subcommand name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Sync => "sync",
        }
    }

    /// Returns a clear English label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy (Keep Both)",
            Self::Move => "Move (Delete Source)",
            Self::Sync => "Sync (Mirror Source)",
        }
    }

    /// Returns true if the mode can delete files (requires explicit confirmation).
    pub fn is_destructive(self) -> bool {
        matches!(self, Self::Move | Self::Sync)
    }
}

/// Returns a plain-English explanation of what the selected transfer mode does.
pub fn mode_plain_english_hint(mode: TransferMode) -> &'static str {
    match mode {
        TransferMode::Copy => {
            "Copies files from Source to Destination. Existing files are kept safe and nothing is deleted."
        }
        TransferMode::Move => {
            "Transfers files to Destination, then deletes the original files from Source after verification."
        }
        TransferMode::Sync => {
            "Makes Destination match Source exactly. Extra files in Destination that are not in Source will be deleted."
        }
    }
}

/// Returns true when a destructive transfer targets a bare remote root (`goog:` or `goog:/`).
pub fn is_destructive_bare_root(mode: TransferMode, source: &str, destination: &str) -> bool {
    match mode {
        TransferMode::Copy => false,
        TransferMode::Move => is_bare_remote_root(source),
        TransferMode::Sync => is_bare_remote_root(destination),
    }
}

/// Parameters for a single rclone transfer execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRequest {
    pub source: String,
    pub destination: String,
    pub mode: TransferMode,
    pub dry_run: bool,
    pub track_renames: bool,
}

/// Errors produced when locating rclone or validating a transfer request.
#[derive(Debug, Error)]
pub enum CommandBuildError {
    #[error("'rclone' binary was not found in system $PATH.")]
    RcloneNotFound,
    #[error("Source cannot be empty.")]
    EmptySource,
    #[error("Destination cannot be empty.")]
    EmptyDestination,
    #[error("Source and Destination cannot be identical.")]
    SameSourceAndDestination,
}

/// Resolves the `rclone` binary dynamically from `$PATH`.
pub fn find_rclone_binary() -> Result<PathBuf, CommandBuildError> {
    which::which("rclone").map_err(|_| CommandBuildError::RcloneNotFound)
}

impl TransferRequest {
    /// Validates the transfer request fields.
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
        ];
        if self.mode == TransferMode::Sync && self.track_renames {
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
        let mut parts = Vec::with_capacity(9);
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
        // Ignore Windows drive-like single char just in case, though target is Linux.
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
    fn builds_copy_args_without_dry_run() {
        let req = TransferRequest {
            source: "/home/user/My Docs".to_string(),
            destination: "goog:Backup/My Docs".to_string(),
            mode: TransferMode::Copy,
            dry_run: false,
            track_renames: true,
        };
        assert_eq!(
            req.build_args(),
            vec![
                "copy",
                "--use-json-log",
                "--stats",
                "1s",
                "-v",
                "--",
                "/home/user/My Docs",
                "goog:Backup/My Docs",
            ]
        );
        assert_eq!(
            req.preview_string(),
            "rclone copy --use-json-log --stats 1s -v -- '/home/user/My Docs' 'goog:Backup/My Docs'"
        );
    }

    #[test]
    fn builds_sync_args_with_dry_run_and_track_renames() {
        let req = TransferRequest {
            source: "/tmp/src".to_string(),
            destination: "goog:dst".to_string(),
            mode: TransferMode::Sync,
            dry_run: true,
            track_renames: true,
        };
        let args = req.build_args();
        assert!(args.contains(&"--dry-run".to_string()));
        assert!(args.contains(&"--track-renames".to_string()));
        assert!(req.mode.is_destructive());
    }

    #[test]
    fn detects_bare_remote_root() {
        assert!(is_bare_remote_root("goog:"));
        assert!(is_bare_remote_root("goog:/"));
        assert!(!is_bare_remote_root("goog:Backup"));
        assert!(!is_bare_remote_root("/home/user/folder"));
        assert!(is_destructive_bare_root(TransferMode::Sync, "/local", "goog:"));
        assert!(!is_destructive_bare_root(TransferMode::Sync, "goog:", "/local"));
        assert!(is_destructive_bare_root(TransferMode::Move, "goog:", "/local"));
        assert!(!is_destructive_bare_root(TransferMode::Copy, "goog:", "goog:"));
    }

    #[test]
    fn validates_empty_and_identical_paths() {
        let empty = TransferRequest {
            source: "  ".to_string(),
            destination: "goog:test".to_string(),
            mode: TransferMode::Copy,
            dry_run: false,
            track_renames: false,
        };
        assert!(matches!(empty.validate(), Err(CommandBuildError::EmptySource)));

        let same = TransferRequest {
            source: "/tmp/a".to_string(),
            destination: "/tmp/a".to_string(),
            mode: TransferMode::Sync,
            dry_run: false,
            track_renames: false,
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
            mode: TransferMode::Sync,
            dry_run: false,
            track_renames: false,
        };
        assert!(req.validate().is_ok());
        let args = req.build_args();
        let sep_idx = args.iter().position(|a| a == "--").expect("-- separator");
        assert_eq!(args[sep_idx + 1], "/mnt/backup ");
        assert_eq!(args[sep_idx + 2], "--backup");
    }
}
