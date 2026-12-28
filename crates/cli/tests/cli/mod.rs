use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture_home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("aium-cli-{}-{}", name, std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let proj = home.join(".claude/projects/-work-proj");
    std::fs::create_dir_all(&proj).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/claude/a.jsonl");
    std::fs::copy(src, proj.join("a.jsonl")).unwrap();
    home
}

fn run(home: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aium"))
        .args(["summary", "--home"])
        .arg(home)
        .args(["--tz", "UTC", "--now", "2026-11-10T12:00:00Z"])
        .args(extra)
        .output()
        .unwrap()
}

#[test]
fn json_summary_matches_fixture_totals() {
    let home = fixture_home("json");
    let out = run(&home, &["--json", "--range", "month"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let t = &v["total"];
    assert_eq!(t["input"], 150);
    assert_eq!(t["output"], 45);
    assert_eq!(t["cache_read"], 1000);
    assert_eq!(t["cache_write"], 300);
    assert_eq!(t["sessions"], 1);
    assert!(t["cost_usd"].as_f64().unwrap() > 0.0);
    assert_eq!(v["cost_incomplete"], false);
}

#[test]
fn table_output_lists_the_tool() {
    let home = fixture_home("table");
    let out = run(&home, &[]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Claude"), "{text}");
    assert!(text.contains("claude-opus-4-5"), "{text}");
}

fn write_accounts(home: &Path, body: &str) {
    let data = home.join(".ai-usage-meter");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("accounts.json"), body).unwrap();
}

#[test]
fn accounts_get_their_own_section_and_json() {
    let home = fixture_home("accounts");
    write_accounts(
        &home,
        r#"{"accounts":[{"tool":"Claude","name":"Work","folder":"~/.claude-work"}]}"#,
    );
    let work = home.join(".claude-work/projects/-work-proj");
    std::fs::create_dir_all(&work).unwrap();
    let line = r#"{"type":"assistant","timestamp":"2026-11-10T10:00:00Z","sessionId":"w","cwd":"/p","message":{"id":"work-1","model":"claude-opus-4-5","usage":{"input_tokens":1,"output_tokens":300}}}"#;
    std::fs::write(work.join("w.jsonl"), format!("{line}\n")).unwrap();
    let out = run(&home, &["--range", "month"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("By account:"), "{text}");
    assert!(text.contains("Claude · Default"), "{text}");
    assert!(text.contains("Claude · Work"), "{text}");

    let out = run(&home, &["--json", "--range", "month"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["by_account"]["Claude · Default"]["output"], 45);
    assert_eq!(v["by_account"]["Claude · Work"]["output"], 300);
    assert_eq!(v["total"]["output"], 345);
}

#[test]
fn a_relative_home_still_finds_the_accounts() {
    let home = fixture_home("relative-home");
    write_accounts(
        &home,
        r#"{"accounts":[{"tool":"Claude","name":"Me","folder":"~/.claude"}]}"#,
    );
    let out = Command::new(env!("CARGO_BIN_EXE_aium"))
        .current_dir(home.parent().unwrap())
        .args(["summary", "--home"])
        .arg(home.file_name().unwrap())
        .args(["--tz", "UTC", "--now", "2026-11-10T12:00:00Z"])
        .args(["--json", "--range", "month"])
        .output()
        .unwrap();
    assert!(out.stderr.is_empty(), "{:?}", out);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["total"]["output"], 45);
}

#[test]
fn one_account_prints_no_account_section() {
    let home = fixture_home("one-account");
    let out = run(&home, &["--range", "month"]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("By account"));
}

#[test]
fn a_broken_accounts_file_is_reported_and_usage_still_works() {
    let home = fixture_home("broken-accounts");
    write_accounts(&home, "{ not json");
    let out = run(&home, &["--range", "month"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("claude-opus-4-5"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("accounts.json"));
}

#[test]
fn unknown_range_fails() {
    let home = fixture_home("badrange");
    let out = run(&home, &["--range", "decade"]);
    assert!(!out.status.success());
}

#[test]
fn oneline_is_a_single_status_line() {
    let home = fixture_home("oneline");
    let out = run(&home, &["--oneline", "--range", "month"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.starts_with("month $"), "{text}");
    assert!(text.contains("· claude $"), "{text}");
}

const MINUTE_MS: i64 = 60_000;

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn empty_home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("aium-cli-{}-{}", name, std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    std::fs::create_dir_all(&home).unwrap();
    home
}

fn save_windows(home: &Path, age_ms: i64, windows: &[(f64, i64)]) {
    let now = now_ms();
    let labels = ["5 hours", "Week"];
    let windows = windows
        .iter()
        .zip(labels)
        .map(
            |((percent, resets_in_ms), label)| aium_core::CapturedWindow {
                label: label.into(),
                percent: *percent,
                resets_at_ms: now + resets_in_ms,
            },
        )
        .collect();
    let capture = aium_core::Capture {
        captured_at_ms: now - age_ms,
        windows,
    };
    aium_core::save_capture(&home.join(".ai-usage-meter"), &capture).unwrap();
}

fn save_capture(home: &Path, age_ms: i64, percents: &[f64], resets_in_ms: i64) {
    let windows: Vec<_> = percents.iter().map(|p| (*p, resets_in_ms)).collect();
    save_windows(home, age_ms, &windows);
}

fn limits(home: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_aium"))
        .arg("limits")
        .arg("--home")
        .arg(home)
        .args(extra)
        .output()
        .unwrap()
}

#[test]
fn limits_exit_0_when_all_windows_are_under_warn() {
    let home = empty_home("limits-ok");
    save_capture(&home, 0, &[10.0, 20.0], 3_600_000);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("5 hours"), "{text}");
    assert!(text.contains("Week"), "{text}");
}

#[test]
fn limits_exit_10_at_the_warn_percent() {
    let home = empty_home("limits-warn");
    save_capture(&home, 0, &[10.0, 90.0], 3_600_000);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(10));
    assert!(!out.stdout.is_empty());
}

#[test]
fn limits_warn_flag_moves_the_threshold() {
    let home = empty_home("limits-warn-flag");
    save_capture(&home, 0, &[10.0, 50.0], 3_600_000);
    assert_eq!(limits(&home, &["--warn", "50"]).status.code(), Some(10));
    assert_eq!(limits(&home, &["--warn", "51"]).status.code(), Some(0));
}

#[test]
fn limits_exit_11_when_a_window_is_full() {
    let home = empty_home("limits-full");
    save_capture(&home, 0, &[100.0, 20.0], 3_600_000);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(11));
    assert!(!out.stdout.is_empty());
}

#[test]
fn limits_exit_20_when_the_capture_is_stale() {
    let home = empty_home("limits-stale");
    save_capture(&home, 11 * MINUTE_MS, &[10.0, 20.0], 3_600_000);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(20));
    assert!(!out.stdout.is_empty());
}

#[test]
fn limits_exit_20_when_all_windows_expired() {
    let home = empty_home("limits-expired");
    save_capture(&home, 0, &[10.0, 20.0], -MINUTE_MS);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(20));
}

#[test]
fn limits_exit_30_without_a_capture() {
    let home = empty_home("limits-none");
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(30));
    assert!(!out.stdout.is_empty());
}

#[test]
fn limits_json_has_the_documented_shape() {
    let home = empty_home("limits-json");
    save_capture(&home, 0, &[10.0, 20.0], 3_600_000);
    let out = limits(&home, &["--json"]);
    assert_eq!(out.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["source"], "official");
    assert!(v["captured_at_ms"].is_i64());
    assert_eq!(v["stale"], false);
    let windows = v["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0]["label"], "5 hours");
    assert_eq!(windows[0]["percent"], 10.0);
    assert!(windows[0]["resets_at_ms"].is_i64());
    assert!(windows[0]["pace"].is_null() || windows[0]["pace"].is_object());
    assert_eq!(windows[1]["label"], "Week");
    assert_eq!(windows[1]["percent"], 20.0);
}

#[test]
fn limits_percent_just_under_warn_exits_0() {
    let home = empty_home("limits-89");
    save_capture(&home, 0, &[89.9], 3_600_000);
    assert_eq!(limits(&home, &[]).status.code(), Some(0));
}

#[test]
fn limits_percent_just_under_full_exits_10() {
    let home = empty_home("limits-99");
    save_capture(&home, 0, &[99.9], 3_600_000);
    assert_eq!(limits(&home, &[]).status.code(), Some(10));
}

#[test]
fn limits_warn_100_with_a_full_window_exits_11() {
    let home = empty_home("limits-warn-100");
    save_capture(&home, 0, &[100.0], 3_600_000);
    assert_eq!(limits(&home, &["--warn", "100"]).status.code(), Some(11));
}

#[test]
fn limits_bad_warn_values_exit_2() {
    let home = empty_home("limits-bad-warn");
    save_capture(&home, 0, &[10.0], 3_600_000);
    for value in ["abc", "NaN", "inf", "-1", "101"] {
        let out = limits(&home, &["--warn", value]);
        assert_eq!(out.status.code(), Some(2), "--warn {value}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(&format!("bad --warn '{value}'")), "{err}");
    }
    assert_eq!(limits(&home, &["--warn"]).status.code(), Some(2));
}

#[test]
fn limits_lists_only_live_windows_and_exits_by_them() {
    let home = empty_home("limits-mixed");
    save_windows(&home, 0, &[(95.0, -MINUTE_MS), (20.0, 3_600_000)]);
    let out = limits(&home, &[]);
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Week"), "{text}");
    assert!(!text.contains("5 hours"), "{text}");
    let json = limits(&home, &["--json"]);
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(v["windows"].as_array().unwrap().len(), 1);
}

#[test]
fn limits_stale_capture_prints_the_note_and_json_flag() {
    let home = empty_home("limits-stale-note");
    save_capture(&home, 11 * MINUTE_MS, &[10.0, 20.0], 3_600_000);
    let text = String::from_utf8_lossy(&limits(&home, &[]).stdout).into_owned();
    assert!(
        text.contains("Captured more than 10 minutes ago. Use Claude Code to refresh it."),
        "{text}"
    );
    assert!(text.contains("5 hours"), "{text}");
    let json = limits(&home, &["--json"]);
    assert_eq!(json.status.code(), Some(20));
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(v["stale"], true);
    assert_eq!(v["windows"].as_array().unwrap().len(), 2);
}

#[test]
fn limits_never_reads_the_real_home_when_home_flag_is_given() {
    let home = empty_home("limits-isolation");
    let env_home = empty_home("limits-isolation-env");
    let out = Command::new(env!("CARGO_BIN_EXE_aium"))
        .arg("limits")
        .arg("--home")
        .arg(&home)
        .env("HOME", &env_home)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(30));
    assert_eq!(std::fs::read_dir(&env_home).unwrap().count(), 0);
}

#[test]
fn limits_usage_error_exits_2() {
    let home = empty_home("limits-usage");
    let out = limits(&home, &["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
}

fn statusline(home: &Path, stdin: &str) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_aium"))
        .arg("statusline")
        .arg("--home")
        .arg(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

fn rate_limits_body(five_hour: f64, seven_day: f64) -> String {
    let reset = now_ms() / 1000 + 7200;
    format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{five_hour},"resets_at":{reset}}},"seven_day":{{"used_percentage":{seven_day},"resets_at":{reset}}}}}}}"#
    )
}

fn capture_file(home: &Path) -> PathBuf {
    home.join(".ai-usage-meter/claude-rate-limits.json")
}

#[test]
fn statusline_saves_the_capture_and_prints_the_limits_line() {
    let home = fixture_home("statusline");
    let out = statusline(&home, &rate_limits_body(93.2, 41.0));
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(text, "5h 93% · week 41%\n");
    let saved = aium_core::load_capture(&home.join(".ai-usage-meter")).unwrap();
    assert_eq!(saved.windows.len(), 2);
    assert_eq!(saved.windows[0].percent, 93.2);
    assert_eq!(limits(&home, &[]).status.code(), Some(10));
}

#[test]
fn statusline_exits_0_on_garbage_stdin() {
    let home = fixture_home("statusline-garbage");
    let out = statusline(&home, "this is not json");
    assert_eq!(out.status.code(), Some(0));
    assert!(!capture_file(&home).exists());
}

#[test]
fn statusline_exits_0_on_empty_stdin() {
    let home = empty_home("statusline-empty");
    let out = statusline(&home, "");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(!capture_file(&home).exists());
}

#[test]
fn statusline_ignores_a_body_over_one_mebibyte() {
    let home = empty_home("statusline-big");
    let padding = " ".repeat(1024 * 1024 + 16);
    let body = format!("{padding}{}", rate_limits_body(50.0, 50.0));
    let out = statusline(&home, &body);
    assert_eq!(out.status.code(), Some(0));
    assert!(!capture_file(&home).exists());
}

#[test]
fn statusline_exits_0_when_the_data_dir_is_unwritable() {
    let home = empty_home("statusline-unwritable");
    std::fs::write(home.join(".ai-usage-meter"), "a file").unwrap();
    let out = statusline(&home, &rate_limits_body(50.0, 50.0));
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn statusline_unknown_flag_exits_2() {
    use std::process::Stdio;
    let home = empty_home("statusline-flag");
    let out = Command::new(env!("CARGO_BIN_EXE_aium"))
        .args(["statusline", "--bogus", "--home"])
        .arg(&home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn statusline_payload_without_rate_limits_keeps_the_good_capture() {
    let home = empty_home("statusline-keep");
    statusline(&home, &rate_limits_body(95.0, 20.0));
    let out = statusline(&home, r#"{"model":{"id":"x"}}"#);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    let saved = aium_core::load_capture(&home.join(".ai-usage-meter")).unwrap();
    assert_eq!(saved.windows.len(), 2);
    assert_eq!(limits(&home, &[]).status.code(), Some(10));
}
