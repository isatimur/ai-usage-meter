mod accounts;
mod aggregate;
mod budget;
mod cache;
mod event;
mod ffi;
mod limits;
mod openrouter;
mod pace;
mod parsers;
mod pricing;
mod privacy;
mod privacy_fix;
mod report;
mod status;
mod statusline;
mod update;

pub use accounts::{
    Account, UsableAccounts, add as add_account, load as load_accounts,
    load_usable as load_usable_accounts, remove as remove_account, with_default_accounts,
};
pub use aggregate::{Range, SessionInfo, Summary, Totals, attach_cache_savings};
pub use budget::{BudgetForecast, BudgetStatus, forecast as forecast_budget};
pub use cache::{Cache, RefreshStats};
pub use event::{CostSource, Tool, UsageEvent};
pub use ffi::{
    aium_accounts, aium_add_account, aium_claude_capture, aium_daily_note, aium_free, aium_limits,
    aium_openrouter_key_usage, aium_refresh, aium_remove_account, aium_sessions, aium_summary,
    aium_update_for,
};
pub use limits::{
    CLAUDE_BASE, CODEX_BASE, LimitWindow, LimitsError, ToolLimits, fetch_claude_with,
    fetch_codex_with, parse_claude as parse_claude_limits, parse_codex as parse_codex_limits,
    with_pace,
};
pub use openrouter::{
    ActivityRow, Credits, DEFAULT_BASE as OPENROUTER_BASE, KeyUsage, OpenRouterError,
    fetch_activity, fetch_activity_with, fetch_credits, fetch_credits_with, fetch_key_usage,
    fetch_key_usage_with,
};
pub use pace::{Pace, PaceStatus, compute as compute_pace, window_ms_for_label};
pub use parsers::{
    ParseOutput, codex_thread_fallback, dedupe, discover_claude_files, discover_codex_files,
    parse_claude_file, parse_codex_file, read_opencode,
};
pub use pricing::PriceTable;
pub use privacy::{Finding, State as PrivacyState, check as check_privacy};
pub use privacy_fix::{Change, apply as apply_privacy_fix, plan as plan_privacy_fix};
pub use status::{
    CLAUDE_STATUS, Level as StatusLevel, OPENAI_STATUS, ProviderStatus, StatusError,
    fetch_with as fetch_status_with, parse as parse_status,
};
pub use statusline::{
    Capture, CapturedWindow, capture_path, load as load_capture, save as save_capture,
};
pub use update::{
    GITHUB_API, Update, UpdateError, fetch_latest_with as fetch_latest_version_with,
    parse_latest as parse_latest_version, update_for,
};
