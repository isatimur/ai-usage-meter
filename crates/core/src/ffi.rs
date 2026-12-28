use crate::Tool;
use crate::accounts::{
    Account, add as add_account, load_usable, remove as remove_account, with_default_accounts,
};
use crate::aggregate::{Range, attach_cache_savings};
use crate::cache::Cache;
use crate::openrouter::{DEFAULT_BASE, fetch_key_usage};
use crate::pricing::PriceTable;
use serde_json::json;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ACCOUNTS_FILE: Mutex<()> = Mutex::new(());
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static PRICES: Mutex<Option<PriceTable>> = Mutex::new(None);

fn to_c(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new(r#"{"error":"output contained a NUL byte"}"#).unwrap())
        .into_raw()
}

fn run(f: impl FnOnce() -> Result<String, String>) -> *mut c_char {
    let out = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(json)) => json,
        Ok(Err(msg)) => json!({ "error": msg }).to_string(),
        Err(_) => json!({ "error": "internal error" }).to_string(),
    };
    to_c(out)
}

unsafe fn arg(p: *const c_char, what: &str) -> Result<String, String> {
    if p.is_null() {
        return Err(format!("{what} is null"));
    }
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map(str::to_string)
        .map_err(|_| format!("{what} is not valid UTF-8"))
}

fn lock() -> std::sync::MutexGuard<'static, Option<Cache>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_refresh(home: *const c_char) -> *mut c_char {
    let home = unsafe { arg(home, "home") };
    run(move || {
        let home = PathBuf::from(home?);
        let data_dir = home.join("Library/Application Support/ai-usage-meter");
        let mut prices = PriceTable::bundled();
        let overrides = data_dir.join("prices.json");
        if overrides.exists() {
            prices = prices
                .with_overrides(&overrides)
                .map_err(|e| e.to_string())?;
        }
        *PRICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(prices.clone());
        let mut guard = lock();
        if guard.is_none() {
            let tz = jiff::tz::TimeZone::system()
                .iana_name()
                .unwrap_or("UTC")
                .to_string();
            *guard = Some(
                Cache::open_pinned(&data_dir.join("cache.db"), &tz).map_err(|e| e.to_string())?,
            );
        }
        let cache = guard.as_mut().expect("cache was just opened");
        let usable = load_usable(&data_dir, &home);
        let account_problems = usable.problems(&home);
        cache.use_accounts(usable);
        let stats = cache.refresh(&home, &prices).map_err(|e| e.to_string())?;
        Ok(json!({
            "account_problems": account_problems,
            "ok": true,
            "bytes_read": stats.bytes_read,
            "events_added": stats.events_added,
            "errors": stats.errors,
        })
        .to_string())
    })
}

fn account_tool(name: &str) -> Result<Tool, String> {
    Tool::parse(name).ok_or_else(|| format!("unknown tool '{name}'"))
}

fn accounts_json(data_dir: &Path, home: &Path) -> Result<String, String> {
    let usable = load_usable(data_dir, home);
    let listed = usable.accounts.unwrap_or_default();
    let rows: Vec<_> = with_default_accounts(home, &listed)
        .iter()
        .map(|a| {
            json!({
                "tool": a.tool().as_str(),
                "name": a.name(),
                "folder": a.folder(),
                "is_default": a.is_default(),
                "found": a.has_logs(),
                "problem": a.problem(),
            })
        })
        .collect();
    Ok(json!({ "accounts": rows, "file_problems": usable.file_problems }).to_string())
}

fn with_accounts_file(
    home: Result<String, String>,
    change: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> *mut c_char {
    run(move || {
        let home = PathBuf::from(home?);
        let data_dir = home.join("Library/Application Support/ai-usage-meter");
        let _guard = ACCOUNTS_FILE.lock().unwrap_or_else(|e| e.into_inner());
        change(&data_dir, &home)?;
        accounts_json(&data_dir, &home)
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_accounts(home: *const c_char) -> *mut c_char {
    with_accounts_file(unsafe { arg(home, "home") }, |_, _| Ok(()))
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_add_account(
    home: *const c_char,
    tool: *const c_char,
    name: *const c_char,
    folder: *const c_char,
) -> *mut c_char {
    let (tool, name, folder) =
        unsafe { (arg(tool, "tool"), arg(name, "name"), arg(folder, "folder")) };
    with_accounts_file(unsafe { arg(home, "home") }, move |data_dir, home| {
        let account = Account::new(home, account_tool(&tool?)?, &name?, &folder?)?;
        add_account(data_dir, home, account)
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_remove_account(
    home: *const c_char,
    tool: *const c_char,
    folder: *const c_char,
) -> *mut c_char {
    let (tool, folder) = unsafe { (arg(tool, "tool"), arg(folder, "folder")) };
    with_accounts_file(unsafe { arg(home, "home") }, move |data_dir, home| {
        remove_account(data_dir, home, account_tool(&tool?)?, Path::new(&folder?))
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_summary(range: *const c_char) -> *mut c_char {
    let range = unsafe { arg(range, "range") };
    run(move || {
        let range = range?;
        let parsed = Range::parse(&range)
            .ok_or_else(|| format!("unknown range '{range}' (today, week, month)"))?;
        let guard = lock();
        let cache = guard.as_ref().ok_or("call aium_refresh first")?;
        let mut summary = cache.summary(parsed);
        if let Some(prices) = PRICES.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            attach_cache_savings(&mut summary, prices);
        }
        serde_json::to_string(&summary).map_err(|e| e.to_string())
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_sessions(range: *const c_char, limit: u32) -> *mut c_char {
    let range = unsafe { arg(range, "range") };
    run(move || {
        let range = range?;
        let parsed = Range::parse(&range)
            .ok_or_else(|| format!("unknown range '{range}' (today, week, month)"))?;
        let guard = lock();
        let cache = guard.as_ref().ok_or("call aium_refresh first")?;
        serde_json::to_string(&cache.sessions(parsed, limit as usize)).map_err(|e| e.to_string())
    })
}

fn limits_json(
    tool: crate::Tool,
    r: Result<crate::limits::ToolLimits, crate::limits::LimitsError>,
) -> serde_json::Value {
    use crate::limits::LimitsError;
    let (name, fix) = match tool {
        crate::Tool::Claude => (
            "Claude",
            "Open Claude Code once so it refreshes its login, then click Refresh. If that fails, sign in again there.",
        ),
        crate::Tool::Codex => (
            "Codex",
            "Open Codex once so it refreshes its login, or run `codex login`, then click Refresh.",
        ),
        crate::Tool::OpenCode | crate::Tool::OpenRouter => (
            "This tool",
            "Open it once so it refreshes its login, then click Refresh.",
        ),
    };
    match r {
        Ok(l) => serde_json::to_value(l).unwrap_or(serde_json::Value::Null),
        Err(LimitsError::Unauthorized) => {
            json!({ "kind": "expired", "error": format!("{name} login expired. {fix}") })
        }
        Err(e @ LimitsError::Forbidden) => json!({ "kind": "forbidden", "error": e.to_string() }),
        Err(e) => json!({ "kind": "other", "error": e.to_string() }),
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_limits(
    claude_token: *const c_char,
    codex_token: *const c_char,
    codex_account: *const c_char,
) -> *mut c_char {
    let opt = |p: *const c_char| -> Option<String> {
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }
            .to_str()
            .ok()?
            .trim()
            .to_string();
        (!s.is_empty()).then_some(s)
    };
    let (claude, codex, account) = (opt(claude_token), opt(codex_token), opt(codex_account));
    run(move || {
        let (c, x) = std::thread::scope(|s| {
            let c = s.spawn(|| {
                claude.as_deref().map(|t| {
                    limits_json(
                        crate::Tool::Claude,
                        crate::limits::fetch_claude_with(crate::limits::CLAUDE_BASE, t),
                    )
                })
            });
            let x = s.spawn(|| {
                codex.as_deref().map(|t| {
                    limits_json(
                        crate::Tool::Codex,
                        crate::limits::fetch_codex_with(
                            crate::limits::CODEX_BASE,
                            t,
                            account.as_deref().unwrap_or(""),
                        ),
                    )
                })
            });
            (c.join().ok().flatten(), x.join().ok().flatten())
        });
        Ok(json!({ "claude": c, "codex": x }).to_string())
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_claude_capture(home: *const c_char) -> *mut c_char {
    let home = unsafe { arg(home, "home") };
    run(move || {
        let data_dir = PathBuf::from(home?).join("Library/Application Support/ai-usage-meter");
        let now = jiff::Timestamp::now().as_millisecond();
        let fresh = crate::load_capture(&data_dir).and_then(|c| c.fresh_limits(now));
        let value = match fresh {
            Some(limits) => {
                let mut v = serde_json::to_value(limits).map_err(|e| e.to_string())?;
                v["source"] = json!("official");
                v
            }
            None => serde_json::Value::Null,
        };
        Ok(value.to_string())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_daily_note() -> *mut c_char {
    run(|| {
        let guard = lock();
        let cache = guard.as_ref().ok_or("call aium_refresh first")?;
        let now = jiff::Timestamp::now().as_millisecond();
        Ok(json!({
            "date": cache.local_date_at(now),
            "markdown": cache.daily_note_at(now),
        })
        .to_string())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_budget(spent: f64, budget: f64) -> *mut c_char {
    run(|| {
        let now = jiff::ZonedDateTime::now();
        let f =
            crate::budget::forecast(spent, budget, now.day() as u32, now.days_in_month() as u32);
        Ok(json!({ "forecast": f }).to_string())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_status() -> *mut c_char {
    run(|| {
        let one = |base: &str| match crate::status::fetch_with(base) {
            Ok(s) => serde_json::to_value(s).unwrap_or(serde_json::Value::Null),
            Err(e) => json!({ "error": e.to_string() }),
        };
        let (c, o) = std::thread::scope(|s| {
            let c = s.spawn(|| one(crate::status::CLAUDE_STATUS));
            let o = s.spawn(|| one(crate::status::OPENAI_STATUS));
            (c.join(), o.join())
        });
        let pick = |r: std::thread::Result<serde_json::Value>| {
            r.unwrap_or_else(|_| json!({ "error": "status check failed" }))
        };
        Ok(json!({ "claude": pick(c), "openai": pick(o) }).to_string())
    })
}

fn latest_version_json(version: &str) -> String {
    json!({ "version": version }).to_string()
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_latest_version() -> *mut c_char {
    run(|| {
        crate::update::fetch_latest_with(crate::update::GITHUB_API)
            .map(|version| latest_version_json(&version))
            .map_err(|e| e.to_string())
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_update_for(
    current: *const c_char,
    latest: *const c_char,
) -> *mut c_char {
    let current = unsafe { arg(current, "current") };
    let latest = unsafe { arg(latest, "latest") };
    run(move || {
        let update = crate::update::update_for(&current?, &latest?);
        Ok(json!({ "update": update }).to_string())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_privacy() -> *mut c_char {
    run(|| {
        let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
        let findings =
            crate::privacy::check(std::path::Path::new(&home), |k| std::env::var(k).ok());
        Ok(json!({ "findings": findings }).to_string())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn aium_privacy_disable(apply: i32) -> *mut c_char {
    run(|| {
        let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
        let home = std::path::Path::new(&home);
        let changes = crate::privacy_fix::plan(home).map_err(|p| p.join("\n"))?;
        let backups = if apply != 0 && !changes.is_empty() {
            let stamp = jiff::ZonedDateTime::now()
                .strftime("%Y%m%d-%H%M%S")
                .to_string();
            crate::privacy_fix::apply(&changes, &stamp)?
        } else {
            Vec::new()
        };
        Ok(json!({ "changes": changes, "backups": backups }).to_string())
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_openrouter_key_usage(key: *const c_char) -> *mut c_char {
    let key = unsafe { arg(key, "key") };
    run(move || {
        let key = key?;
        if key.trim().is_empty() {
            return Err("key is empty".into());
        }
        let usage = fetch_key_usage(DEFAULT_BASE, &key).map_err(|e| e.to_string())?;
        serde_json::to_string(&usage).map_err(|e| e.to_string())
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn aium_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::{latest_version_json, limits_json};
    use crate::Tool;
    use crate::limits::LimitsError;

    #[test]
    fn the_latest_version_has_the_shape_the_app_decodes() {
        assert_eq!(latest_version_json("0.1.12"), r#"{"version":"0.1.12"}"#);
    }

    #[test]
    fn only_a_401_is_an_expired_login() {
        let v = limits_json(Tool::Claude, Err(LimitsError::Unauthorized));
        assert_eq!(v["kind"], "expired");
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .starts_with("Claude login expired")
        );
        let v = limits_json(Tool::Codex, Err(LimitsError::Unauthorized));
        let msg = v["error"].as_str().unwrap();
        assert!(msg.starts_with("Codex login expired") && msg.contains("codex login"));
        assert!(!msg.contains("Claude"));
    }

    #[test]
    fn a_403_and_other_errors_do_not_say_expired() {
        let v = limits_json(Tool::Claude, Err(LimitsError::Forbidden));
        assert_eq!(v["kind"], "forbidden");
        assert!(!v["error"].as_str().unwrap().contains("expired"));
        let v = limits_json(Tool::Claude, Err(LimitsError::Http(500)));
        assert_eq!(v["kind"], "other");
    }
}
