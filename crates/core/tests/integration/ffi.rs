use aium_core::{
    Capture, aium_accounts, aium_add_account, aium_claude_capture, aium_daily_note, aium_free,
    aium_limits, aium_openrouter_key_usage, aium_refresh, aium_remove_account, aium_sessions,
    aium_summary, save_capture,
};
use serde_json::Value;
use std::ffi::{CStr, CString, c_char};
use std::ptr;

unsafe fn take(p: *mut c_char) -> Value {
    unsafe {
        assert!(!p.is_null());
        let v = serde_json::from_str(CStr::from_ptr(p).to_str().unwrap()).unwrap();
        aium_free(p);
        v
    }
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

#[test]
fn refresh_then_summary_roundtrip() {
    let home = std::env::temp_dir().join(format!("aium-ffi-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let proj = home.join(".claude/projects/-w-p");
    std::fs::create_dir_all(&proj).unwrap();
    let now = jiff::Timestamp::now();
    let line = format!(
        r#"{{"type":"assistant","timestamp":"{now}","sessionId":"s","cwd":"/p","message":{{"id":"m1","model":"claude-opus-4-5","usage":{{"input_tokens":11,"output_tokens":22}}}}}}"#
    );
    std::fs::write(proj.join("s.jsonl"), format!("{line}\n")).unwrap();

    unsafe {
        let r = take(aium_refresh(c(home.to_str().unwrap()).as_ptr()));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["events_added"], 1);

        let s = take(aium_summary(c("today").as_ptr()));
        assert_eq!(s["total"]["input"], 11, "{s}");
        assert_eq!(s["total"]["output"], 22);
        assert_eq!(s["by_tool"]["Claude"]["sessions"], 1);

        let list = take(aium_sessions(c("today").as_ptr(), 10));
        assert_eq!(list[0]["tool"], "Claude", "{list}");
        assert_eq!(list[0]["session"], "s");
        assert_eq!(list[0]["active"], true);
        assert_eq!(list[0]["totals"]["output"], 22);

        let note = take(aium_daily_note());
        assert_eq!(note["date"].as_str().unwrap().len(), 10, "{note}");
        assert!(
            note["markdown"]
                .as_str()
                .unwrap()
                .contains("# AI tool usage"),
            "{note}"
        );

        let home_c = c(home.to_str().unwrap());
        let work = home.join(".claude-work");
        let put_work = |id: &str| {
            let dir = work.join("projects/-w-p");
            std::fs::create_dir_all(&dir).unwrap();
            let body = line.replace("\"m1\"", &format!("\"{id}\"")) + "\n";
            std::fs::write(dir.join(format!("{id}.jsonl")), body).unwrap();
        };
        put_work("m2");
        take(aium_add_account(
            home_c.as_ptr(),
            c("Claude").as_ptr(),
            c("Work").as_ptr(),
            c(work.to_str().unwrap()).as_ptr(),
        ));
        let r = take(aium_refresh(home_c.as_ptr()));
        assert_eq!(r["account_problems"], serde_json::json!([]), "{r}");
        let s = take(aium_summary(c("today").as_ptr()));
        assert_eq!(s["by_account"]["Claude · Work"]["output"], 22, "{s}");
        assert_eq!(s["by_account"]["Claude · Default"]["output"], 22, "{s}");

        let file = home.join("Library/Application Support/ai-usage-meter/accounts.json");
        std::fs::write(file, "{ not json").unwrap();
        put_work("m3");
        let r = take(aium_refresh(home_c.as_ptr()));
        let problem = r["account_problems"][0].as_str().unwrap();
        assert!(problem.contains("accounts.json"), "{r}");
        let s = take(aium_summary(c("today").as_ptr()));
        assert_eq!(s["by_account"]["Claude · Work"]["output"], 44, "{s}");
        let r = take(aium_accounts(home_c.as_ptr()));
        assert_eq!(r["accounts"].as_array().unwrap().len(), 2, "{r}");
        assert_eq!(r["file_problems"].as_array().unwrap().len(), 1, "{r}");
    }
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn accounts_can_be_added_listed_and_removed() {
    let home = std::env::temp_dir().join(format!("aium-ffi-acc-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let work = home.join(".claude-work");
    std::fs::create_dir_all(work.join("projects")).unwrap();
    let home = home.canonicalize().unwrap();
    let work = work.canonicalize().unwrap();
    let home_c = c(home.to_str().unwrap());
    let work_c = c(work.to_str().unwrap());
    let claude = c("Claude");
    unsafe {
        let r = take(aium_accounts(home_c.as_ptr()));
        assert_eq!(r["accounts"].as_array().unwrap().len(), 2, "{r}");
        assert_eq!(r["accounts"][0]["is_default"], true);
        assert_eq!(r["accounts"][0]["found"], false);

        let r = take(aium_add_account(
            home_c.as_ptr(),
            claude.as_ptr(),
            c("Work").as_ptr(),
            work_c.as_ptr(),
        ));
        assert_eq!(r["accounts"][1]["name"], "Work", "{r}");
        assert_eq!(r["accounts"][1]["folder"], work.to_str().unwrap());
        assert_eq!(r["accounts"][1]["found"], true);

        let r = take(aium_add_account(
            home_c.as_ptr(),
            c("Gemini").as_ptr(),
            c("Work").as_ptr(),
            work_c.as_ptr(),
        ));
        assert!(r["error"].as_str().unwrap().contains("Gemini"), "{r}");

        let r = take(aium_remove_account(
            home_c.as_ptr(),
            claude.as_ptr(),
            work_c.as_ptr(),
        ));
        assert_eq!(r["accounts"].as_array().unwrap().len(), 2, "{r}");
        let r = take(aium_accounts(ptr::null()));
        assert!(r["error"].as_str().is_some(), "{r}");
    }
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn bad_input_returns_error_json_not_a_crash() {
    unsafe {
        let r = take(aium_refresh(ptr::null()));
        assert!(r["error"].as_str().is_some(), "{r}");
        let r = take(aium_summary(c("decade").as_ptr()));
        assert!(r["error"].as_str().unwrap().contains("range"), "{r}");
        let r = take(aium_summary(ptr::null()));
        assert!(r["error"].as_str().is_some());
        let r = take(aium_openrouter_key_usage(c("").as_ptr()));
        assert!(r["error"].as_str().unwrap().contains("key"), "{r}");
        aium_free(ptr::null_mut());
    }
}

#[test]
fn limits_without_tokens_skip_the_network() {
    unsafe {
        let r = take(aium_limits(ptr::null(), ptr::null(), ptr::null()));
        assert!(r["claude"].is_null() && r["codex"].is_null(), "{r}");
        let r = take(aium_limits(
            c("").as_ptr(),
            c("  ").as_ptr(),
            c("").as_ptr(),
        ));
        assert!(r["claude"].is_null() && r["codex"].is_null(), "{r}");
    }
}

fn capture_home(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("aium-ffi-capture-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    std::fs::create_dir_all(&home).unwrap();
    home
}

fn data_dir(home: &std::path::Path) -> std::path::PathBuf {
    home.join("Library/Application Support/ai-usage-meter")
}

fn payload(now_ms: i64) -> String {
    let five_hour = (now_ms + 3_600_000) / 1000;
    let week = (now_ms + 86_400_000) / 1000;
    format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":42.0,"resets_at":{five_hour}}},"seven_day":{{"used_percentage":10.0,"resets_at":{week}}}}}}}"#
    )
}

#[test]
fn claude_capture_is_null_without_a_file() {
    let home = capture_home("none");
    unsafe {
        let r = take(aium_claude_capture(c(home.to_str().unwrap()).as_ptr()));
        assert!(r.is_null(), "{r}");
        let r = take(aium_claude_capture(ptr::null()));
        assert!(r["error"].is_string(), "{r}");
    }
}

#[test]
fn claude_capture_returns_the_windows_of_a_fresh_capture() {
    let home = capture_home("fresh");
    let now = jiff::Timestamp::now().as_millisecond();
    let capture = Capture::parse(&payload(now), now).unwrap();
    save_capture(&data_dir(&home), &capture).unwrap();
    unsafe {
        let r = take(aium_claude_capture(c(home.to_str().unwrap()).as_ptr()));
        assert_eq!(r["source"], "official", "{r}");
        let windows = r["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 2, "{r}");
        assert_eq!(windows[0]["label"], "5 hours");
        assert_eq!(windows[0]["percent"], 42.0);
    }
}

#[test]
fn claude_capture_is_null_when_stale() {
    let home = capture_home("stale");
    let now = jiff::Timestamp::now().as_millisecond();
    let captured_at = now - 3_600_000;
    let capture = Capture::parse(&payload(captured_at), captured_at).unwrap();
    save_capture(&data_dir(&home), &capture).unwrap();
    unsafe {
        let r = take(aium_claude_capture(c(home.to_str().unwrap()).as_ptr()));
        assert!(r.is_null(), "{r}");
    }
}

#[test]
fn header_declares_every_exported_function() {
    let header = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("include/aium.h"),
    )
    .unwrap();
    for name in [
        "aium_refresh",
        "aium_accounts",
        "aium_add_account",
        "aium_remove_account",
        "aium_summary",
        "aium_sessions",
        "aium_daily_note",
        "aium_limits",
        "aium_claude_capture",
        "aium_openrouter_key_usage",
        "aium_free",
    ] {
        assert!(header.contains(name), "aium.h is missing {name}");
    }
}
