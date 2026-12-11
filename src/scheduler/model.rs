//! Scheduled job models, atomic JSON persistence, and next-run calculation.

use crate::rclone::command::{
    default_ignore_items, effective_excludes_for, ConflictResolution, IgnoreItem, TransferMode,
};
use chrono::{DateTime, Local, NaiveTime, TimeDelta, TimeZone, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;
use uuid::Uuid;

/// Frequency type for a scheduled transfer job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScheduleKind {
    Interval { minutes: u64 },
    Daily { hour: u8, minute: u8 },
}

impl ScheduleKind {
    /// Human-readable English summary of the schedule cadence.
    pub fn label(self) -> String {
        match self {
            Self::Interval { minutes } if minutes >= 60 && minutes % 60 == 0 => {
                let hours = minutes / 60;
                if hours == 1 {
                    "Every 1 hour".to_string()
                } else {
                    format!("Every {hours} hours")
                }
            }
            Self::Interval { minutes } => format!("Every {minutes} min"),
            Self::Daily { hour, minute } => format!("Daily at {hour:02}:{minute:02}"),
        }
    }
}

fn default_true() -> bool {
    true
}

/// Persisted scheduled BiSync profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ScheduledJobSerde")]
pub struct ScheduledJob {
    pub id: Uuid,
    pub name: String,
    pub source: String,
    pub destination: String,
    pub mode: TransferMode,
    pub track_renames: bool,
    pub conflict_resolution: ConflictResolution,
    pub ignore_items: Vec<IgnoreItem>,
    pub needs_resync: bool,
    pub schedule: ScheduleKind,
    pub enabled: bool,
    pub last_run: Option<DateTime<Utc>>,
    pub last_status: Option<String>,
    pub next_run: Option<DateTime<Utc>>,
    pub revision: u64,
}

#[derive(Deserialize)]
struct ScheduledJobSerde {
    id: Uuid,
    name: String,
    source: String,
    destination: String,
    mode: TransferMode,
    #[serde(default = "default_true")]
    track_renames: bool,
    #[serde(default)]
    conflict_resolution: Option<ConflictResolution>,
    #[serde(default)]
    resolve_newer_conflict: Option<bool>,
    #[serde(default)]
    ignore_items: Option<Vec<IgnoreItem>>,
    #[serde(default)]
    skip_dev_cache: bool,
    #[serde(default)]
    extra_excludes: String,
    #[serde(default = "default_true")]
    needs_resync: bool,
    schedule: ScheduleKind,
    enabled: bool,
    last_run: Option<DateTime<Utc>>,
    last_status: Option<String>,
    #[serde(default)]
    next_run: Option<DateTime<Utc>>,
    #[serde(default)]
    revision: u64,
}

impl From<ScheduledJobSerde> for ScheduledJob {
    fn from(raw: ScheduledJobSerde) -> Self {
        let conflict_resolution = raw.conflict_resolution.unwrap_or_else(|| {
            if raw.resolve_newer_conflict == Some(false) {
                ConflictResolution::KeepBoth
            } else {
                ConflictResolution::Newer
            }
        });
        let ignore_items = raw.ignore_items.unwrap_or_else(|| {
            effective_excludes_for(raw.skip_dev_cache, &raw.extra_excludes)
                .into_iter()
                .map(|pattern| IgnoreItem {
                    pattern,
                    enabled: true,
                })
                .collect()
        });
        Self {
            id: raw.id,
            name: raw.name,
            source: raw.source,
            destination: raw.destination,
            mode: raw.mode,
            track_renames: raw.track_renames,
            conflict_resolution,
            ignore_items,
            needs_resync: raw.needs_resync,
            schedule: raw.schedule,
            enabled: raw.enabled,
            last_run: raw.last_run,
            last_status: raw.last_status,
            next_run: raw.next_run,
            revision: raw.revision,
        }
    }
}

impl ScheduledJob {
    /// Returns enabled `--exclude` patterns for this schedule.
    pub fn active_excludes(&self) -> Vec<String> {
        self.ignore_items
            .iter()
            .filter(|item| item.enabled)
            .map(|item| item.pattern.clone())
            .collect()
    }

    /// Creates a new enabled scheduled job after validating its next-run calculation.
    pub fn try_new(
        name: String,
        source: String,
        destination: String,
        mode: TransferMode,
        schedule: ScheduleKind,
        now: DateTime<Utc>,
    ) -> Result<Self, String> {
        let next_run = Some(try_compute_next_run(schedule, now)?);
        Ok(Self {
            id: Uuid::new_v4(),
            name,
            source,
            destination,
            mode,
            track_renames: true,
            conflict_resolution: ConflictResolution::Newer,
            ignore_items: default_ignore_items(),
            needs_resync: true,
            schedule,
            enabled: true,
            last_run: None,
            last_status: None,
            next_run,
            revision: 0,
        })
    }

    /// Creates a new enabled scheduled job and computes its initial `next_run`.
    #[cfg(test)]
    pub fn new(
        name: String,
        source: String,
        destination: String,
        mode: TransferMode,
        schedule: ScheduleKind,
        now: DateTime<Utc>,
    ) -> Self {
        Self::try_new(name, source, destination, mode, schedule, now)
            .expect("valid test schedule")
    }

    /// Returns true if the job is enabled and due at `now`.
    pub fn is_due(&self, now: DateTime<Utc>) -> bool {
        if !self.enabled {
            return false;
        }
        match self.next_run {
            Some(target) => now >= target,
            None => true,
        }
    }

    /// Advances `next_run` after validating the job's cadence.
    pub fn try_advance_next_run(&mut self, now: DateTime<Utc>) -> Result<(), String> {
        let next = try_compute_next_run(self.schedule, now)?;
        self.next_run = Some(next);
        Ok(())
    }

    /// Advances `next_run` after execution or after skipping a missed daily window.
    pub fn advance_next_run(&mut self, now: DateTime<Utc>) {
        if let Ok(next) = try_compute_next_run(self.schedule, now) {
            self.next_run = Some(next);
        }
    }

    /// Bumps the schedule revision whenever the user edits its timing/configuration.
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Validates and computes the next future run timestamp from `now`.
///
/// For `Daily`, if today's target time has already passed (including after system sleep),
/// it schedules tomorrow's occurrence rather than firing unexpectedly on wake.
pub fn try_compute_next_run(kind: ScheduleKind, now: DateTime<Utc>) -> Result<DateTime<Utc>, String> {
    match kind {
        ScheduleKind::Interval { minutes } => {
            if minutes == 0 {
                return Err("Interval must be at least 1 minute.".to_string());
            }
            let mins = i64::try_from(minutes)
                .map_err(|_| "Interval minutes value is too large.".to_string())?;
            let delta = TimeDelta::try_minutes(mins)
                .ok_or_else(|| "Interval minutes exceeds maximum supported duration.".to_string())?;
            now.checked_add_signed(delta)
                .ok_or_else(|| "Next scheduled run time exceeds valid date range.".to_string())
        }
        ScheduleKind::Daily { hour, minute } => {
            if hour > 23 || minute > 59 {
                return Err("Hour must be 0–23 and minute must be 0–59.".to_string());
            }
            let local_now = now.with_timezone(&Local);
            let target_time = NaiveTime::from_hms_opt(u32::from(hour), u32::from(minute), 0)
                .ok_or_else(|| "Invalid daily schedule time.".to_string())?;

            for day_offset in 0..=7 {
                let Some(date) = local_now.date_naive().checked_add_days(chrono::Days::new(day_offset)) else {
                    break;
                };
                let naive = date.and_time(target_time);
                if let Some(local_dt) = Local.from_local_datetime(&naive).earliest() {
                    if local_dt > local_now {
                        return Ok(local_dt.with_timezone(&Utc));
                    }
                }
            }
            Err("Could not determine the next daily run time.".to_string())
        }
    }
}

/// Computes the next future run timestamp from `now` for valid schedules.
#[cfg(test)]
pub fn compute_next_run(kind: ScheduleKind, now: DateTime<Utc>) -> DateTime<Utc> {
    try_compute_next_run(kind, now).expect("valid schedule")
}

/// Returns the XDG config path for `schedules.json`.
pub fn schedules_file_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "rclone-ui-rust")
        .map(|dirs| dirs.config_dir().join("schedules.json"))
}

/// Loads scheduled jobs from disk.
///
/// Only `ErrorKind::NotFound` is treated as an empty initial state; read and JSON
/// parse errors are surfaced so callers never overwrite a corrupted `schedules.json`.
pub fn load_schedules_sync() -> Result<Vec<ScheduledJob>, String> {
    let Some(path) = schedules_file_path() else {
        return Err("Unable to determine XDG config directory.".to_string());
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("Failed to read {}: {err}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map_err(|err| format!("Invalid JSON in {}: {err}", path.display()))
}

fn save_lock() -> &'static tokio::sync::Mutex<u64> {
    static SAVE_LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    SAVE_LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

/// Atomically writes scheduled jobs to `schedules.json` in monotonic `seq` order.
pub async fn save_schedules(seq: u64, jobs: Vec<ScheduledJob>) -> Result<(), String> {
    let mut last_seq = save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }

    let path = schedules_file_path()
        .ok_or_else(|| "Unable to determine XDG config directory.".to_string())?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&jobs)
        .map_err(|e| format!("Failed to serialize schedules: {e}"))?;
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|e| format!("Failed to write temporary schedule file: {e}"))?;
    tokio::fs::rename(&tmp_path, &path)
        .await
        .map_err(|e| format!("Failed to save schedules.json: {e}"))?;
    *last_seq = seq;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_schedule_computes_future_next_run() {
        let now = Utc::now();
        let next = compute_next_run(ScheduleKind::Interval { minutes: 15 }, now);
        assert_eq!((next - now).num_minutes(), 15);
    }

    #[test]
    fn daily_schedule_always_in_future() {
        let now = Utc::now();
        let next = compute_next_run(
            ScheduleKind::Daily {
                hour: 23,
                minute: 59,
            },
            now,
        );
        assert!(next > now);
    }

    #[test]
    fn serializes_and_deserializes_jobs() {
        let now = Utc::now();
        let job = ScheduledJob::new(
            "Backup Harian".to_string(),
            "/home/user/Docs".to_string(),
            "goog:Docs".to_string(),
            TransferMode::BiSync,
            ScheduleKind::Interval { minutes: 30 },
            now,
        );
        let json = serde_json::to_string(&job).expect("serialize job");
        let parsed: ScheduledJob = serde_json::from_str(&json).expect("deserialize job");
        assert_eq!(parsed.name, "Backup Harian");
        assert_eq!(parsed.mode, TransferMode::BiSync);
        assert!(parsed.needs_resync);
        assert_eq!(parsed.conflict_resolution, ConflictResolution::Newer);
        assert!(parsed.track_renames);
        assert_eq!(parsed.active_excludes().len(), 5);
        assert!(parsed.next_run.is_some());
    }

    #[test]
    fn deserializes_legacy_schedule_without_new_filter_or_conflict_fields() {
        let legacy_json = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Legacy",
            "source": "/home/user/Docs",
            "destination": "goog:Docs",
            "mode": "BiSync",
            "resolve_newer_conflict": true,
            "schedule": { "Interval": { "minutes": 60 } },
            "enabled": true,
            "last_run": null,
            "last_status": null
        }"#;
        let parsed: ScheduledJob = serde_json::from_str(legacy_json).expect("legacy json");
        assert_eq!(parsed.conflict_resolution, ConflictResolution::Newer);
        assert!(parsed.active_excludes().is_empty());

        let legacy_false_json = legacy_json.replace("\"resolve_newer_conflict\": true", "\"resolve_newer_conflict\": false");
        let parsed_false: ScheduledJob =
            serde_json::from_str(&legacy_false_json).expect("legacy false json");
        assert_eq!(parsed_false.conflict_resolution, ConflictResolution::KeepBoth);
    }

    #[test]
    fn rejects_overflow_and_zero_intervals() {
        let now = Utc::now();
        assert!(try_compute_next_run(ScheduleKind::Interval { minutes: 0 }, now).is_err());
        assert!(
            try_compute_next_run(ScheduleKind::Interval { minutes: i64::MAX as u64 }, now)
                .is_err()
        );
    }

    #[test]
    fn formats_interval_labels_cleanly() {
        assert_eq!(ScheduleKind::Interval { minutes: 15 }.label(), "Every 15 min");
        assert_eq!(ScheduleKind::Interval { minutes: 60 }.label(), "Every 1 hour");
        assert_eq!(ScheduleKind::Interval { minutes: 240 }.label(), "Every 4 hours");
    }
}
