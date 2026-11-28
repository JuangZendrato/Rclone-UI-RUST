//! Scheduled job models, atomic JSON persistence, and next-run calculation.

use crate::rclone::command::TransferMode;
use chrono::{DateTime, Duration, Local, NaiveTime, TimeDelta, TimeZone, Utc};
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
    /// Human-readable Indonesian summary of the schedule cadence.
    pub fn label(self) -> String {
        match self {
            Self::Interval { minutes } => format!("Setiap {minutes} menit"),
            Self::Daily { hour, minute } => format!("Harian pukul {hour:02}:{minute:02}"),
        }
    }
}

/// Persisted scheduled transfer task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledJob {
    pub id: Uuid,
    pub name: String,
    pub source: String,
    pub destination: String,
    pub mode: TransferMode,
    pub schedule: ScheduleKind,
    pub enabled: bool,
    pub last_run: Option<DateTime<Utc>>,
    pub last_status: Option<String>,
    #[serde(default)]
    pub next_run: Option<DateTime<Utc>>,
    #[serde(default)]
    pub revision: u64,
}

impl ScheduledJob {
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
                return Err("Interval minimal 1 menit.".to_string());
            }
            let mins = i64::try_from(minutes)
                .map_err(|_| "Interval menit terlalu besar.".to_string())?;
            let delta = TimeDelta::try_minutes(mins)
                .ok_or_else(|| "Interval menit melebihi batas maksimum.".to_string())?;
            now.checked_add_signed(delta)
                .ok_or_else(|| "Waktu jadwal berikutnya melampaui batas tanggal.".to_string())
        }
        ScheduleKind::Daily { hour, minute } => {
            let local_now = now.with_timezone(&Local);
            let h = u32::from(hour.min(23));
            let m = u32::from(minute.min(59));
            let target_time = NaiveTime::from_hms_opt(h, m, 0).unwrap_or(NaiveTime::MIN);
            let today_naive = local_now.date_naive().and_time(target_time);
            let today_local = Local
                .from_local_datetime(&today_naive)
                .earliest()
                .unwrap_or(local_now);

            if today_local > local_now {
                Ok(today_local.with_timezone(&Utc))
            } else {
                let tomorrow_naive = (local_now.date_naive() + Duration::days(1)).and_time(target_time);
                Ok(Local
                    .from_local_datetime(&tomorrow_naive)
                    .earliest()
                    .map(|dt| dt.with_timezone(&Utc))
                    .unwrap_or_else(|| now + Duration::hours(24)))
            }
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
        return Err("Tidak dapat menentukan direktori konfigurasi XDG.".to_string());
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("Gagal membaca {}: {err}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map_err(|err| format!("Format {} rusak/tidak valid: {err}", path.display()))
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
        .ok_or_else(|| "Tidak dapat menentukan direktori konfigurasi XDG.".to_string())?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Gagal membuat folder konfigurasi: {e}"))?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&jobs)
        .map_err(|e| format!("Gagal serialisasi jadwal: {e}"))?;
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|e| format!("Gagal menulis file jadwal sementara: {e}"))?;
    tokio::fs::rename(&tmp_path, &path)
        .await
        .map_err(|e| format!("Gagal menyimpan schedules.json: {e}"))?;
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
            TransferMode::Copy,
            ScheduleKind::Interval { minutes: 30 },
            now,
        );
        let json = serde_json::to_string(&job).expect("serialize job");
        let parsed: ScheduledJob = serde_json::from_str(&json).expect("deserialize job");
        assert_eq!(parsed.name, "Backup Harian");
        assert_eq!(parsed.mode, TransferMode::Copy);
        assert!(parsed.next_run.is_some());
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
}
