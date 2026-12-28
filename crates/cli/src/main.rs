use aium_core::{Cache, Capture, LimitWindow, PaceStatus, PriceTable, Range, Totals};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

const STATUSLINE_STDIN_LIMIT: u64 = 1024 * 1024;
const DEFAULT_WARN_PERCENT: f64 = 90.0;
const EXIT_WARN: u8 = 10;
const EXIT_FULL: u8 = 11;
const EXIT_STALE: u8 = 20;
const EXIT_NO_CAPTURE: u8 = 30;

struct Args {
    range: Range,
    range_name: String,
    json: bool,
    oneline: bool,
    home: Option<PathBuf>,
    tz: Option<String>,
    now_ms: Option<i64>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    if it.next().as_deref() != Some("summary") {
        return Err("usage: aium privacy [--json] [--home PATH]\n       aium statusline [--home PATH]\n       aium limits [--json] [--warn PERCENT] [--home PATH]\n       aium summary [--range today|week|month] [--json|--oneline] [--home PATH] [--tz IANA] [--now ISO8601]".into());
    }
    let mut args = Args {
        range: Range::Today,
        range_name: "today".into(),
        json: false,
        oneline: false,
        home: None,
        tz: None,
        now_ms: None,
    };
    while let Some(flag) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match flag.as_str() {
            "--json" => args.json = true,
            "--oneline" => args.oneline = true,
            "--range" => {
                let v = value("--range")?;
                args.range =
                    Range::parse(&v).ok_or(format!("unknown range '{v}' (today, week, month)"))?;
                args.range_name = v;
            }
            "--home" => args.home = Some(PathBuf::from(value("--home")?)),
            "--tz" => args.tz = Some(value("--tz")?),
            "--now" => {
                let v = value("--now")?;
                let ts: jiff::Timestamp = v.parse().map_err(|e| format!("bad --now: {e}"))?;
                args.now_ms = Some(ts.as_millisecond());
            }
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    Ok(args)
}

fn line(name: &str, t: &Totals) -> String {
    format!(
        "  {:<28} in {:>10}  out {:>9}  cache-r {:>11}  cache-w {:>9}  ${:>9.4}{}  sessions {}",
        name,
        t.input,
        t.output,
        t.cache_read,
        t.cache_write,
        t.cost_usd,
        if t.cost_incomplete { "+" } else { " " },
        t.sessions
    )
}

fn oneline(range: &str, s: &aium_core::Summary) -> String {
    let money = |t: &Totals| {
        format!(
            "${:.2}{}",
            t.cost_usd,
            if t.cost_incomplete { "+" } else { "" }
        )
    };
    let mut tools: Vec<_> = s.by_tool.iter().collect();
    tools.sort_by(|a, b| b.1.cost_usd.total_cmp(&a.1.cost_usd).then(a.0.cmp(b.0)));
    let mut out = format!("{range} {}", money(&s.total));
    for (name, t) in tools {
        out.push_str(&format!(" · {} {}", name.to_lowercase(), money(t)));
    }
    out
}

fn section(title: &str, rows: &BTreeMap<String, Totals>, limit: usize) {
    println!("{title}:");
    let mut sorted: Vec<_> = rows.iter().collect();
    sorted.sort_by(|a, b| b.1.cost_usd.total_cmp(&a.1.cost_usd).then(a.0.cmp(b.0)));
    for (name, t) in sorted.iter().take(limit) {
        println!("{}", line(name, t));
    }
    if sorted.len() > limit {
        println!(
            "  ... and {} more (use --json for all)",
            sorted.len() - limit
        );
    }
}

fn run_disable(home: &std::path::Path, yes: bool) -> Result<(), Box<dyn std::error::Error>> {
    let changes = aium_core::plan_privacy_fix(home).map_err(|p| p.join("\n"))?;
    if changes.is_empty() {
        println!(
            "Nothing to change: the switches I can set are already off, or the tools are not installed."
        );
        return Ok(());
    }
    for c in &changes {
        println!("{}\n  {}", c.summary, c.file.display());
        for l in &c.diff {
            println!("    {l}");
        }
        println!();
    }
    if !yes {
        println!(
            "Dry run: nothing was written. Run again with --yes to apply. Each file gets a backup first."
        );
        return Ok(());
    }
    let stamp = jiff::ZonedDateTime::now()
        .strftime("%Y%m%d-%H%M%S")
        .to_string();
    let backups = aium_core::apply_privacy_fix(&changes, &stamp)?;
    for b in &backups {
        println!("Backup: {}", b.display());
    }
    println!("Done. Restart the tools for the change to take effect.");
    Ok(())
}

fn run_privacy() -> Result<(), Box<dyn std::error::Error>> {
    use aium_core::{PrivacyState, check_privacy};
    let mut json = false;
    let mut disable = false;
    let mut yes = false;
    let mut home = None;
    let mut it = std::env::args().skip(2);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--json" => json = true,
            "--disable" => disable = true,
            "--yes" => yes = true,
            "--home" => home = Some(PathBuf::from(it.next().ok_or("--home needs a value")?)),
            other => return Err(format!("unknown flag '{other}'").into()),
        }
    }
    let home = match home {
        Some(h) => h,
        None => PathBuf::from(std::env::var("HOME")?),
    };
    if disable {
        return run_disable(&home, yes);
    }
    let findings = check_privacy(&home, |k| std::env::var(k).ok());
    if json {
        println!("{}", serde_json::to_string_pretty(&findings)?);
        return Ok(());
    }
    println!(
        "Telemetry and feedback switches on this Mac (local config only, nothing was sent or captured):\n"
    );
    let mut tool = "";
    for f in &findings {
        if f.tool != tool {
            println!("{}", f.tool);
            tool = f.tool;
        }
        let status = match (f.state, f.default_on) {
            (PrivacyState::Off, _) => "OFF (you turned it off)",
            (PrivacyState::On, _) => "ON  (you turned it on)",
            (PrivacyState::Default, true) => "ON  (default, not switched off)",
            (PrivacyState::Default, false) => "off (default, not configured)",
        };
        println!("  {status:<32} {}  ({})", f.controls, f.setting);
        if f.state == PrivacyState::Default && f.default_on {
            println!("  {:<32} to turn off: {}", "", f.how_to_turn_off);
        }
    }
    println!(
        "\nThis shows the switches a tool ships. It does not show what a tool sends. Only a traffic capture can."
    );
    Ok(())
}

fn locations(
    home_override: &Option<PathBuf>,
) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    Ok(match home_override {
        Some(h) => {
            let home = std::path::absolute(h)?;
            let data_dir = home.join(".ai-usage-meter");
            (home, data_dir)
        }
        None => {
            let real_home = PathBuf::from(std::env::var("HOME")?);
            let data_dir = real_home.join("Library/Application Support/ai-usage-meter");
            (real_home, data_dir)
        }
    })
}

fn home_flag(first_flag_index: usize) -> Result<Option<PathBuf>, String> {
    let mut it = std::env::args().skip(first_flag_index);
    let mut home = None;
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--home" => home = Some(PathBuf::from(it.next().ok_or("--home needs a value")?)),
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    Ok(home)
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn short_label(label: &str) -> &str {
    match label {
        "5 hours" => "5h",
        "Week" => "week",
        other => other,
    }
}

fn limits_line(capture: &Capture, now: i64) -> String {
    capture
        .live_windows(now)
        .iter()
        .map(|w| format!("{} {:.0}%", short_label(&w.label), w.percent))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn run_statusline() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let home_override = home_flag(2)?;
    let mut body = String::new();
    let _ = std::io::stdin()
        .take(STATUSLINE_STDIN_LIMIT)
        .read_to_string(&mut body);
    let now = now_ms();
    let Some(capture) = Capture::parse(&body, now).filter(|c| !c.windows.is_empty()) else {
        return Ok(ExitCode::SUCCESS);
    };
    if let Ok((_, data_dir)) = locations(&home_override) {
        let _ = aium_core::save_capture(&data_dir, &capture);
    }
    println!("{}", limits_line(&capture, now));
    Ok(ExitCode::SUCCESS)
}

struct LimitsArgs {
    json: bool,
    warn_percent: f64,
    home: Option<PathBuf>,
}

fn parse_limits_args() -> Result<LimitsArgs, String> {
    let mut args = LimitsArgs {
        json: false,
        warn_percent: DEFAULT_WARN_PERCENT,
        home: None,
    };
    let mut it = std::env::args().skip(2);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--json" => args.json = true,
            "--warn" => {
                let v = it.next().ok_or("--warn needs a value")?;
                args.warn_percent = v
                    .parse::<f64>()
                    .ok()
                    .filter(|p| p.is_finite() && (0.0..=100.0).contains(p))
                    .ok_or_else(|| format!("bad --warn '{v}'"))?;
            }
            "--home" => args.home = Some(PathBuf::from(it.next().ok_or("--home needs a value")?)),
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    Ok(args)
}

fn resets_in(resets_at_ms: i64, now: i64) -> String {
    let minutes = (resets_at_ms.saturating_sub(now) / 60_000).max(0);
    format!("{}h {:02}m", minutes / 60, minutes % 60)
}

fn pace_text(window: &LimitWindow) -> String {
    match &window.pace {
        Some(p) if p.status == PaceStatus::RunsOut => "runs out before reset".into(),
        Some(_) => "on pace".into(),
        None => "-".into(),
    }
}

fn exit_code_for(capture: &Capture, now: i64, warn_percent: f64) -> u8 {
    let Some(limits) = capture.fresh_limits(now) else {
        return EXIT_STALE;
    };
    let highest = limits.windows.iter().map(|w| w.percent).fold(0.0, f64::max);
    if highest >= 100.0 {
        EXIT_FULL
    } else if highest >= warn_percent {
        EXIT_WARN
    } else {
        0
    }
}

fn run_limits() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let args = parse_limits_args()?;
    let (_, data_dir) = locations(&args.home)?;
    let Some(capture) = aium_core::load_capture(&data_dir) else {
        println!("No Claude Code limits captured yet. Set up the status line: see the README.");
        return Ok(ExitCode::from(EXIT_NO_CAPTURE));
    };
    let now = now_ms();
    let limits = capture.live_limits(now);
    if args.json {
        let windows: Vec<_> = limits
            .windows
            .iter()
            .map(|w| {
                serde_json::json!({
                    "label": w.label,
                    "percent": w.percent,
                    "resets_at_ms": w.resets_at_ms,
                    "pace": w.pace,
                })
            })
            .collect();
        let body = serde_json::json!({
            "schema_version": 1,
            "source": "official",
            "captured_at_ms": capture.captured_at_ms,
            "stale": capture.is_stale(now),
            "windows": windows,
        });
        println!("{}", serde_json::to_string_pretty(&body)?);
    } else {
        for w in &limits.windows {
            println!(
                "{:<10} {:>5.1}%  resets in {}  {}",
                w.label,
                w.percent,
                resets_in(w.resets_at_ms.unwrap_or(now), now),
                pace_text(w)
            );
        }
        if capture.is_stale(now) {
            println!("Captured more than 10 minutes ago. Use Claude Code to refresh it.");
        }
    }
    Ok(ExitCode::from(exit_code_for(
        &capture,
        now,
        args.warn_percent,
    )))
}

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("privacy") => return run_privacy().map(|()| ExitCode::SUCCESS),
        Some("statusline") => return run_statusline(),
        Some("limits") => return run_limits(),
        _ => {}
    }
    let args = parse_args()?;
    let (home, data_dir) = locations(&args.home)?;
    let system_tz = jiff::tz::TimeZone::system()
        .iana_name()
        .unwrap_or("UTC")
        .to_string();

    let mut prices = PriceTable::bundled();
    let overrides = data_dir.join("prices.json");
    if overrides.exists() {
        prices = prices.with_overrides(&overrides)?;
    }

    let cache_path = data_dir.join("cache.db");
    let mut cache = match &args.tz {
        Some(tz) => Cache::open(&cache_path, tz)?,
        None => Cache::open_pinned(&cache_path, &system_tz)?,
    };
    let usable = aium_core::load_usable_accounts(&data_dir, &home);
    let account_problems = usable.problems(&home);
    cache.use_accounts(usable);
    let stats = cache.refresh(&home, &prices)?;
    for e in account_problems.iter().chain(&stats.errors) {
        eprintln!("aium: skipped: {e}");
    }
    let mut summary = match args.now_ms {
        Some(now) => cache.summary_at(args.range, now),
        None => cache.summary(args.range),
    };
    aium_core::attach_cache_savings(&mut summary, &prices);

    if args.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
        return Ok(ExitCode::SUCCESS);
    }
    if args.oneline {
        println!("{}", oneline(&args.range_name, &summary));
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "Range: {}{}",
        args.range_name,
        if summary.cost_incomplete {
            "  (cost incomplete: some models have no price)"
        } else {
            ""
        }
    );
    println!("{}", line("TOTAL", &summary.total));
    if summary.cache_saved_usd >= 0.01 {
        let bound = if summary.cache_saved_incomplete {
            "at least "
        } else {
            "about "
        };
        println!("Cache saved you {bound}${:.2}", summary.cache_saved_usd);
    }
    section("By tool", &summary.by_tool, 10);
    if !summary.by_account.is_empty() {
        section("By account", &summary.by_account, 10);
    }
    section("By model", &summary.by_model, 10);
    section("By project", &summary.by_project, 10);
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("aium: {e}");
            ExitCode::from(2)
        }
    }
}
