use aium_core::{
    Capture, CapturedWindow, capture_path, load_capture as load, save_capture as save,
};

const NOW_MS: i64 = 1_800_000_000_000;
const NOW_S: i64 = NOW_MS / 1000;

fn payload(five_hour: &str, seven_day: &str) -> String {
    format!(r#"{{"rate_limits":{{"five_hour":{five_hour},"seven_day":{seven_day}}}}}"#)
}

fn window(percent: &str, resets_at: i64) -> String {
    format!(r#"{{"used_percentage":{percent},"resets_at":{resets_at}}}"#)
}

fn capture_at(captured_at_ms: i64) -> Capture {
    Capture {
        captured_at_ms,
        windows: vec![CapturedWindow {
            label: "5 hours".into(),
            percent: 40.0,
            resets_at_ms: NOW_MS + 3_600_000,
        }],
    }
}

#[test]
fn normal_payload_gives_both_windows() {
    let body = payload(&window("42.5", NOW_S + 7200), &window("10", NOW_S + 86_400));
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert_eq!(capture.captured_at_ms, NOW_MS);
    assert_eq!(capture.windows.len(), 2);
    assert_eq!(capture.windows[0].label, "5 hours");
    assert_eq!(capture.windows[0].percent, 42.5);
    assert_eq!(capture.windows[0].resets_at_ms, (NOW_S + 7200) * 1000);
    assert_eq!(capture.windows[1].label, "Week");
}

#[test]
fn null_and_string_percent_are_rejected() {
    let body = payload(
        &window("null", NOW_S + 7200),
        &format!(r#"{{"used_percentage":"50","resets_at":{}}}"#, NOW_S + 7200),
    );
    assert!(Capture::parse(&body, NOW_MS).unwrap().windows.is_empty());
}

#[test]
fn percent_out_of_range_is_rejected() {
    let body = payload(&window("-1", NOW_S + 7200), &window("101.5", NOW_S + 7200));
    assert!(Capture::parse(&body, NOW_MS).unwrap().windows.is_empty());
}

#[test]
fn percent_just_over_one_hundred_is_clamped() {
    let body = payload(&window("100.5", NOW_S + 7200), &window("50", NOW_S + 7200));
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert_eq!(capture.windows[0].percent, 100.0);
}

#[test]
fn percent_that_carries_the_reset_epoch_is_rejected() {
    let body = payload(&window("50", 50), &window("1800000000", NOW_S + 86_400));
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert!(capture.windows.is_empty());
}

#[test]
fn reset_in_milliseconds_is_rejected() {
    let body = payload(
        &window("50", NOW_MS + 7_200_000),
        &window("50", NOW_S + 86_400),
    );
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert_eq!(capture.windows.len(), 1);
    assert_eq!(capture.windows[0].label, "Week");
}

#[test]
fn reset_more_than_eight_days_ahead_is_rejected() {
    let nine_days = 9 * 86_400;
    let body = payload(
        &window("50", NOW_S + nine_days),
        &window("50", NOW_S + 7 * 86_400),
    );
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert_eq!(capture.windows.len(), 1);
    assert_eq!(capture.windows[0].label, "Week");
}

#[test]
fn window_that_already_reset_is_dropped() {
    let body = payload(&window("50", NOW_S - 1), &window("50", NOW_S + 86_400));
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    assert_eq!(capture.windows.len(), 1);
    assert_eq!(capture.windows[0].label, "Week");
}

#[test]
fn missing_rate_limits_gives_an_empty_capture() {
    let capture = Capture::parse(r#"{"model":{"id":"x"}}"#, NOW_MS).unwrap();
    assert!(capture.windows.is_empty());
    assert_eq!(capture.captured_at_ms, NOW_MS);
}

#[test]
fn garbage_is_not_a_capture() {
    assert!(Capture::parse("not json", NOW_MS).is_none());
    assert!(Capture::parse("[1,2]", NOW_MS).is_none());
}

#[test]
fn nothing_else_from_the_payload_is_kept() {
    let body = format!(
        r#"{{"session_id":"secret-session","cwd":"/private/path","rate_limits":{{"five_hour":{}}}}}"#,
        window("5", NOW_S + 7200)
    );
    let capture = Capture::parse(&body, NOW_MS).unwrap();
    let stored = serde_json::to_string(&capture).unwrap();
    assert!(!stored.contains("secret-session"));
    assert!(!stored.contains("/private/path"));
}

#[test]
fn capture_is_fresh_at_599_seconds_and_stale_at_601() {
    let capture = capture_at(NOW_MS);
    assert!(capture.fresh_limits(NOW_MS + 599_000).is_some());
    assert!(capture.fresh_limits(NOW_MS + 601_000).is_none());
}

#[test]
fn stale_boundary_at_exactly_ten_minutes_is_still_fresh() {
    let capture = capture_at(NOW_MS);
    assert!(!capture.is_stale(NOW_MS + 600_000));
    assert!(capture.is_stale(NOW_MS + 600_001));
}

#[test]
fn capture_from_the_future_is_stale() {
    let capture = capture_at(NOW_MS + 1000);
    assert!(capture.is_stale(NOW_MS));
    assert!(capture.fresh_limits(NOW_MS).is_none());
}

#[test]
fn fresh_limits_keeps_only_the_live_window() {
    let capture = Capture {
        captured_at_ms: NOW_MS,
        windows: vec![
            CapturedWindow {
                label: "5 hours".into(),
                percent: 10.0,
                resets_at_ms: NOW_MS + 1000,
            },
            CapturedWindow {
                label: "Week".into(),
                percent: 20.0,
                resets_at_ms: NOW_MS + 3_600_000,
            },
        ],
    };
    let limits = capture.fresh_limits(NOW_MS + 2000).unwrap();
    assert_eq!(limits.windows.len(), 1);
    assert_eq!(limits.windows[0].label, "Week");
}

#[test]
fn empty_capture_is_never_fresh() {
    let capture = Capture {
        captured_at_ms: NOW_MS,
        windows: vec![],
    };
    assert!(capture.fresh_limits(NOW_MS).is_none());
}

#[test]
fn capture_with_only_expired_windows_is_not_fresh() {
    let capture = capture_at(NOW_MS);
    assert!(capture.fresh_limits(NOW_MS + 3_600_001).is_none());
}

#[test]
fn save_then_load_round_trips() {
    let dir = std::env::temp_dir().join(format!("aium-statusline-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let capture = capture_at(NOW_MS);
    save(&dir, &capture).unwrap();
    assert_eq!(load(&dir), Some(capture));
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["claude-rate-limits.json".to_string()]);
}

#[cfg(unix)]
#[test]
fn saved_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("aium-statusline-mode-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    save(&dir, &capture_at(NOW_MS)).unwrap();
    let mode = std::fs::metadata(capture_path(&dir))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn failed_save_leaves_no_temp_file() {
    let dir = std::env::temp_dir().join(format!("aium-statusline-fail-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(capture_path(&dir)).unwrap();
    assert!(save(&dir, &capture_at(NOW_MS)).is_err());
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["claude-rate-limits.json".to_string()]);
}

#[test]
fn load_of_a_missing_file_is_none() {
    let dir = std::env::temp_dir().join(format!("aium-statusline-none-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    assert!(load(&dir).is_none());
}
