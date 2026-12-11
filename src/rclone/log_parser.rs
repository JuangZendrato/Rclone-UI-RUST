//! Parser for `rclone --use-json-log --stats 1s -v` stderr JSON lines.

use serde::Deserialize;

/// A single active file transfer inside `rclone` stats.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveFileTransfer {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub percentage: u64,
    #[serde(default)]
    pub speed: f64,
    #[serde(default)]
    pub speed_avg: f64,
    #[serde(default)]
    pub eta: Option<f64>,
}

/// Nested `stats` object emitted by `rclone --use-json-log`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RcloneStats {
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub speed: f64,
    #[serde(default)]
    pub eta: Option<f64>,
    #[serde(default)]
    pub transfers: u64,
    #[serde(default)]
    pub total_transfers: u64,
    #[serde(default)]
    pub checks: u64,
    #[serde(default)]
    pub total_checks: u64,
    #[serde(default)]
    pub deletes: u64,
    #[serde(default)]
    pub errors: u64,
    #[serde(default)]
    pub fatal_error: bool,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub transferring: Vec<ActiveFileTransfer>,
    #[serde(default)]
    pub checking: Vec<String>,
}

/// Top-level JSON log envelope emitted by `rclone --use-json-log`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RcloneJsonEnvelope {
    #[serde(default)]
    level: String,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    object: Option<String>,
    #[serde(default)]
    stats: Option<RcloneStats>,
}

/// Structured event produced from a single rclone output line.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedLine {
    Stats(RcloneStats),
    Log {
        time: String,
        level: String,
        msg: String,
        object: Option<String>,
    },
    Raw(String),
}

/// Strips ANSI CSI escape sequences (e.g. `\x1b[31m`, `\x1b[0m`) as well as orphaned SGR
/// codes (e.g. `[31m`, `[93m`, `[0m`) from rclone log lines without touching `[INFO]` or `[Test Run]`.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next_ch in chars.by_ref() {
                if ('@'..='~').contains(&next_ch) {
                    break;
                }
            }
        } else if ch == '[' {
            let mut lookahead = chars.clone();
            let mut sgr_len = 0usize;
            let mut has_digit = false;
            let mut valid_sgr = false;
            for next_ch in lookahead.by_ref() {
                sgr_len += next_ch.len_utf8();
                if next_ch.is_ascii_digit() {
                    has_digit = true;
                } else if next_ch == ';' {
                    continue;
                } else if next_ch == 'm' && has_digit {
                    valid_sgr = true;
                    break;
                } else {
                    break;
                }
            }
            if valid_sgr {
                for _ in 0..sgr_len {
                    chars.next();
                }
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses one line of rclone stderr/stdout output into a [`ParsedLine`].
pub fn parse_rclone_line(line: &str) -> ParsedLine {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return ParsedLine::Raw(String::new());
    }
    if let Ok(env) = serde_json::from_str::<RcloneJsonEnvelope>(trimmed) {
        if let Some(stats) = env.stats {
            return ParsedLine::Stats(stats);
        }
        return ParsedLine::Log {
            time: env.time,
            level: env.level,
            msg: strip_ansi_codes(&env.msg),
            object: env.object,
        };
    }
    ParsedLine::Raw(strip_ansi_codes(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stats_envelope() {
        let sample = r#"{"level":"info","msg":"Transferred: 512 B / 1 KiB, 50%, 100 B/s, ETA 5s","source":"accounting/stats.go:520","stats":{"bytes":512,"checks":1,"deletedDirs":0,"deletes":0,"elapsedTime":1.2,"errors":0,"eta":5.0,"fatalError":false,"renames":0,"retryError":false,"speed":100.5,"totalBytes":1024,"totalChecks":2,"totalTransfers":2,"transferTime":1.0,"transfers":1,"transferring":[{"bytes":512,"eta":5.0,"name":"doc.pdf","percentage":50,"size":1024,"speed":100.5,"speedAvg":98.0}],"checking":["other.txt"]},"time":"2026-11-28T10:00:01+07:00"}"#;

        match parse_rclone_line(sample) {
            ParsedLine::Stats(s) => {
                assert_eq!(s.bytes, 512);
                assert_eq!(s.total_bytes, 1024);
                assert_eq!(s.transfers, 1);
                assert_eq!(s.total_transfers, 2);
                assert_eq!(s.eta, Some(5.0));
                assert_eq!(s.transferring.len(), 1);
                assert_eq!(s.transferring[0].name, "doc.pdf");
                assert_eq!(s.transferring[0].percentage, 50);
                assert_eq!(s.checking, vec!["other.txt"]);
            }
            other => panic!("expected Stats, got {other:?}"),
        }
    }

    #[test]
    fn parses_log_line_with_object() {
        let sample = r#"{"level":"info","msg":"Copied (new)","object":"folder/a.txt","source":"operations/operations.go:1","time":"2026-11-28T10:00:02+07:00"}"#;

        match parse_rclone_line(sample) {
            ParsedLine::Log {
                level,
                msg,
                object,
                ..
            } => {
                assert_eq!(level, "info");
                assert_eq!(msg, "Copied (new)");
                assert_eq!(object.as_deref(), Some("folder/a.txt"));
            }
            other => panic!("expected Log, got {other:?}"),
        }
    }

    #[test]
    fn falls_back_to_raw_for_non_json() {
        let sample = "2026/11/28 NOTICE: unexpected plain warning";
        assert_eq!(
            parse_rclone_line(sample),
            ParsedLine::Raw(sample.to_string())
        );
    }

    #[test]
    fn accepts_unknown_negative_size_sentinel_in_stats() {
        let sample = r#"{"level":"info","msg":"Transferred: 512 B / -, 0%, 100 B/s, ETA -","stats":{"bytes":512,"speed":100.0,"totalBytes":0,"transfers":0,"totalTransfers":1,"transferring":[{"bytes":512,"name":"stream.bin","percentage":0,"size":-1,"speed":100.0}]},"time":"2026-11-28T10:00:01+07:00"}"#;
        match parse_rclone_line(sample) {
            ParsedLine::Stats(s) => {
                assert_eq!(s.transferring.len(), 1);
                assert_eq!(s.transferring[0].size, -1);
                assert_eq!(s.transferring[0].name, "stream.bin");
            }
            other => panic!("expected Stats, got {other:?}"),
        }
    }

    #[test]
    fn strips_ansi_escape_sequences_from_logs() {
        let json = r#"{"level":"notice","msg":"Failed to bisync: \u001b[31mprior lock file found: \u001b[93m/tmp/test.lck\u001b[0m","time":"2026-12-03T16:38:01+07:00"}"#;
        match parse_rclone_line(json) {
            ParsedLine::Log { msg, .. } => {
                assert_eq!(msg, "Failed to bisync: prior lock file found: /tmp/test.lck");
            }
            other => panic!("expected Log, got {other:?}"),
        }

        let orphaned = "[INFO] Failed: [31mprior lock file found [1;33m/tmp/a.lck [0m [Test Run]";
        assert_eq!(
            strip_ansi_codes(orphaned),
            "[INFO] Failed: prior lock file found /tmp/a.lck  [Test Run]"
        );
    }
}
