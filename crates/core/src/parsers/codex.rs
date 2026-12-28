use super::{Fork, ParseOutput};
use crate::{CostSource, Tool, UsageEvent};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::str::FromStr;

fn u(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn is_relevant(line: &[u8]) -> bool {
    [
        &b"session_meta"[..],
        b"turn_context",
        b"token_count",
        b"token_usage_record",
    ]
    .iter()
    .any(|n| contains(line, n))
}

struct Ctx {
    session: String,
    project: String,
    model: String,
}

fn make_event(ctx: &Ctx, line: &Value, usage: &Value, key: String) -> Option<UsageEvent> {
    let ts_ms = jiff::Timestamp::from_str(line.get("timestamp")?.as_str()?)
        .ok()?
        .as_millisecond();
    let cached = u(usage, "cached_input_tokens");
    Some(UsageEvent {
        tool: Tool::Codex,
        ts_ms,
        model: if ctx.model.is_empty() {
            "unknown".into()
        } else {
            ctx.model.clone()
        },
        project: ctx.project.clone(),
        session: ctx.session.clone(),
        input: u(usage, "input_tokens").saturating_sub(cached),
        output: u(usage, "output_tokens"),
        cache_read: cached,
        cache_write_5m: u(usage, "cache_write_input_tokens"),
        cache_write_1h: 0,
        reasoning: u(usage, "reasoning_output_tokens"),
        cost_usd: None,
        cost_source: CostSource::Unknown,
        dedup_key: key,
    })
}

fn is_token_count(line: &Value) -> bool {
    line.pointer("/payload/type").and_then(Value::as_str) == Some("token_count")
}

fn end_of_token_counts(lines: &[(usize, Value)]) -> usize {
    let Some(first_record) = lines
        .iter()
        .position(|(_, v)| v.get("type").and_then(Value::as_str) == Some("token_usage_record"))
    else {
        return usize::MAX;
    };
    let (record_start, record) = &lines[first_record];
    let total = |line: &Value| line.pointer("/payload/info/total_token_usage").cloned();
    let counts = || {
        lines[..first_record]
            .iter()
            .filter(|(_, v)| total(v).is_some())
    };
    let same_response = counts().next_back().filter(|(_, v)| {
        v.pointer("/payload/info/last_token_usage") == record.pointer("/payload/usage")
    });
    same_response
        .and_then(|(_, last)| counts().find(|(_, v)| total(v) == total(last)))
        .map_or(*record_start, |(start, _)| *start)
}

fn is_usage_line(line: &Value) -> bool {
    match line.get("type").and_then(Value::as_str) {
        Some("session_meta" | "turn_context" | "token_usage_record") => true,
        Some("event_msg") => is_token_count(line),
        _ => false,
    }
}

fn usage_lines(
    mut reader: impl BufRead,
    file_is_finished: bool,
) -> std::io::Result<(Vec<(usize, Value)>, usize)> {
    let mut lines = Vec::new();
    let mut line = Vec::new();
    let mut start = 0;
    loop {
        line.clear();
        let len = reader.read_until(b'\n', &mut line)?;
        let is_complete = line.ends_with(b"\n") || file_is_finished;
        if len == 0 || !is_complete {
            return Ok((lines, start));
        }
        if is_relevant(&line)
            && let Ok(v) = serde_json::from_slice::<Value>(&line)
            && is_usage_line(&v)
        {
            lines.push((start, v));
        }
        start += len;
    }
}

pub fn parse_codex_file(path: &Path, from_offset: u64) -> std::io::Result<ParseOutput> {
    let file = File::open(path)?;
    let is_zst = path.extension().is_some_and(|e| e == "zst");
    let (relevant, from, next_offset) = if is_zst {
        let compressed_len = file.metadata()?.len();
        let (lines, _) = usage_lines(BufReader::new(zstd::Decoder::new(file)?), true)?;
        (lines, 0, compressed_len)
    } else {
        let (lines, complete_len) = usage_lines(BufReader::new(file), false)?;
        let next_offset = if complete_len == 0 {
            from_offset
        } else {
            complete_len as u64
        };
        (lines, from_offset as usize, next_offset)
    };

    let token_counts_end = end_of_token_counts(&relevant);

    let mut has_session_id = false;
    let mut fork = None;
    let mut ctx = Ctx {
        session: path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.trim_end_matches(".zst").trim_end_matches(".jsonl"))
            .unwrap_or_default()
            .to_string(),
        project: String::new(),
        model: String::new(),
    };
    let mut prev_total: Option<Value> = None;
    let mut seen_responses: HashSet<String> = HashSet::new();
    let mut events = Vec::new();

    for (start, v) in &relevant {
        let payload = v.get("payload").unwrap_or(&Value::Null);
        match v.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                if !has_session_id && let Some(id) = payload.get("id").and_then(Value::as_str) {
                    ctx.session = id.to_string();
                    has_session_id = true;
                    fork = payload
                        .get("forked_from_id")
                        .and_then(Value::as_str)
                        .map(|parent| Fork {
                            session: id.to_string(),
                            parent: parent.to_string(),
                        });
                }
                if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
                    ctx.project = cwd.to_string();
                }
            }
            Some("turn_context") => {
                if let Some(m) = payload.get("model").and_then(Value::as_str) {
                    ctx.model = m.to_string();
                }
                if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
                    ctx.project = cwd.to_string();
                }
            }
            Some("event_msg") if *start < token_counts_end && is_token_count(v) => {
                let Some(info) = payload.get("info").filter(|i| !i.is_null()) else {
                    continue;
                };
                let (Some(total), Some(last)) =
                    (info.get("total_token_usage"), info.get("last_token_usage"))
                else {
                    continue;
                };
                if prev_total.as_ref() == Some(total) {
                    continue;
                }
                prev_total = Some(total.clone());
                if *start >= from {
                    let key = format!("{}:{}", ctx.session, u(total, "total_tokens"));
                    events.extend(make_event(&ctx, v, last, key));
                }
            }
            Some("token_usage_record") => {
                let Some(id) = payload.get("response_id").and_then(Value::as_str) else {
                    continue;
                };
                if !seen_responses.insert(id.to_string()) {
                    continue;
                }
                if *start >= from
                    && let Some(usage) = payload.get("usage")
                {
                    events.extend(make_event(&ctx, v, usage, id.to_string()));
                }
            }
            _ => {}
        }
    }
    Ok(ParseOutput {
        events,
        next_offset,
        fork,
    })
}

fn collect_rollouts(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            collect_rollouts(&path, out);
        } else if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with("rollout-") && (n.ends_with(".jsonl") || n.ends_with(".jsonl.zst"))
        }) {
            out.push(path);
        }
    }
}

pub struct CodexSource;

impl super::FileSource for CodexSource {
    fn tool(&self) -> crate::Tool {
        crate::Tool::Codex
    }

    fn discover(&self, folder: &Path) -> Vec<std::path::PathBuf> {
        discover_codex_files(folder)
    }

    fn parse(&self, path: &Path, from_offset: u64) -> std::io::Result<ParseOutput> {
        parse_codex_file(path, from_offset)
    }
}

pub fn discover_codex_files(folder: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    collect_rollouts(&folder.join("sessions"), &mut files);
    collect_rollouts(&folder.join("archived_sessions"), &mut files);
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    files
}

pub fn codex_thread_fallback(
    db: &Path,
    known_sessions: &HashSet<String>,
) -> rusqlite::Result<Vec<UsageEvent>> {
    let conn = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = conn.prepare(
        "SELECT id, cwd, model, created_at_ms, tokens_used FROM threads WHERE tokens_used > 0",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, cwd, model, created, tokens) = row?;
        if known_sessions.contains(&id) {
            continue;
        }
        out.push(UsageEvent {
            tool: Tool::Codex,
            ts_ms: created.unwrap_or(0),
            model: model.unwrap_or_else(|| "unknown".into()),
            project: cwd.unwrap_or_default(),
            session: id.clone(),
            input: tokens.max(0) as u64,
            output: 0,
            cache_read: 0,
            cache_write_5m: 0,
            cache_write_1h: 0,
            reasoning: 0,
            cost_usd: None,
            cost_source: CostSource::Unknown,
            dedup_key: format!("thread:{id}"),
        });
    }
    Ok(out)
}
