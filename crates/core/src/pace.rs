use serde::{Deserialize, Serialize};

const HOUR_MS: i64 = 3_600_000;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PaceStatus {
    Ok,
    RunsOut,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Pace {
    pub status: PaceStatus,
    pub expected_percent: f64,
    pub runs_out_at_ms: Option<i64>,
}

pub fn window_ms_for_label(label: &str) -> Option<i64> {
    if label.starts_with("5 hours") {
        Some(5 * HOUR_MS)
    } else if label.starts_with("Week") {
        Some(7 * 24 * HOUR_MS)
    } else {
        None
    }
}

pub fn compute(percent: f64, resets_at_ms: i64, window_ms: i64, now_ms: i64) -> Option<Pace> {
    let remaining = resets_at_ms - now_ms;
    if window_ms <= 0 || remaining <= 0 || remaining > window_ms {
        return None;
    }
    let elapsed = window_ms - remaining;
    let expected = elapsed as f64 / window_ms as f64 * 100.0;
    if percent >= 100.0 {
        return Some(Pace {
            status: PaceStatus::RunsOut,
            expected_percent: expected,
            runs_out_at_ms: Some(now_ms),
        });
    }
    if percent <= 0.0 || elapsed * 20 < window_ms {
        return Some(Pace {
            status: PaceStatus::Ok,
            expected_percent: expected,
            runs_out_at_ms: None,
        });
    }
    let to_full = (100.0 - percent) / percent * elapsed as f64;
    if to_full < remaining as f64 {
        return Some(Pace {
            status: PaceStatus::RunsOut,
            expected_percent: expected,
            runs_out_at_ms: Some(now_ms + to_full as i64),
        });
    }
    Some(Pace {
        status: PaceStatus::Ok,
        expected_percent: expected,
        runs_out_at_ms: None,
    })
}
