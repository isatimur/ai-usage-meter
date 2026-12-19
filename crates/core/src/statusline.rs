use crate::limits::{LimitWindow, ToolLimits, with_pace};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

const CAPTURE_FILE: &str = "claude-rate-limits.json";
const FRESH_FOR_MS: i64 = 600_000;
const MAX_ROUNDING_PERCENT: f64 = 101.0;
const MAX_RESET_AHEAD_MS: i64 = 8 * 24 * 3_600_000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct CapturedWindow {
    pub label: String,
    pub percent: f64,
    pub resets_at_ms: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Capture {
    pub captured_at_ms: i64,
    pub windows: Vec<CapturedWindow>,
}

fn parse_window(value: &Value, label: &str, now_ms: i64) -> Option<CapturedWindow> {
    let percent = value["used_percentage"].as_f64()?;
    let resets_at_seconds = value["resets_at"].as_f64()?;
    if !percent.is_finite() || !resets_at_seconds.is_finite() {
        return None;
    }
    if !(0.0..=MAX_ROUNDING_PERCENT).contains(&percent) {
        return None;
    }
    let percent = percent.min(100.0);
    let resets_at_ms = (resets_at_seconds * 1000.0) as i64;
    if resets_at_ms <= now_ms || resets_at_ms > now_ms.saturating_add(MAX_RESET_AHEAD_MS) {
        return None;
    }
    Some(CapturedWindow {
        label: label.into(),
        percent,
        resets_at_ms,
    })
}

impl Capture {
    pub fn parse(body: &str, now_ms: i64) -> Option<Capture> {
        let value: Value = serde_json::from_str(body).ok()?;
        if !value.is_object() {
            return None;
        }
        let windows = [("five_hour", "5 hours"), ("seven_day", "Week")]
            .into_iter()
            .filter_map(|(key, label)| parse_window(&value["rate_limits"][key], label, now_ms))
            .collect();
        Some(Capture {
            captured_at_ms: now_ms,
            windows,
        })
    }

    pub fn live_windows(&self, now_ms: i64) -> Vec<&CapturedWindow> {
        self.windows
            .iter()
            .filter(|w| w.resets_at_ms > now_ms)
            .collect()
    }

    pub fn live_limits(&self, now_ms: i64) -> ToolLimits {
        let windows = self
            .live_windows(now_ms)
            .into_iter()
            .map(|w| LimitWindow {
                label: w.label.clone(),
                percent: w.percent,
                resets_at_ms: Some(w.resets_at_ms),
                pace: None,
            })
            .collect();
        with_pace(ToolLimits {
            plan: None,
            windows,
        })
    }

    pub fn is_stale(&self, now_ms: i64) -> bool {
        let age = now_ms.saturating_sub(self.captured_at_ms);
        !(0..=FRESH_FOR_MS).contains(&age)
    }

    pub fn fresh_limits(&self, now_ms: i64) -> Option<ToolLimits> {
        if self.is_stale(now_ms) {
            return None;
        }
        let live = self.live_limits(now_ms);
        if live.windows.is_empty() {
            return None;
        }
        Some(live)
    }
}

pub fn capture_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CAPTURE_FILE)
}

fn write_temp(temp_path: &Path, capture: &Capture) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(temp_path)?;
    file.write_all(&serde_json::to_vec(capture)?)?;
    file.sync_all()
}

pub fn save(data_dir: &Path, capture: &Capture) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = capture_path(data_dir);
    let temp_path = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let result = write_temp(&temp_path, capture).and_then(|()| std::fs::rename(&temp_path, &path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result
}

pub fn load(data_dir: &Path) -> Option<Capture> {
    let body = std::fs::read_to_string(capture_path(data_dir)).ok()?;
    serde_json::from_str(&body).ok()
}
