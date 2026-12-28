use aium_core::{CostSource, PriceTable, UsageEvent, codex_thread_fallback, parse_codex_file};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/codex")
        .join(name)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aium-codex-{}-{}", name, std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn events(name: &str) -> Vec<UsageEvent> {
    parse_codex_file(&fixture(name), 0).unwrap().events
}

#[test]
fn sums_last_token_usage_not_total() {
    let ev = events("r1.jsonl");
    assert_eq!(ev.iter().map(|e| e.output).sum::<u64>(), 150);
    assert_eq!(ev.iter().map(|e| e.input).sum::<u64>(), 200 + 500);
}

#[test]
fn repeated_identical_token_count_counts_once() {
    assert_eq!(events("r1.jsonl").len(), 2);
}

#[test]
fn cached_input_subtracted() {
    let ev = events("r1.jsonl");
    assert_eq!(ev[0].input, 200);
    assert_eq!(ev[0].cache_read, 800);
    assert_eq!(ev[0].reasoning, 40);
}

#[test]
fn model_and_project_from_context() {
    let ev = events("r1.jsonl");
    assert_eq!(ev[0].model, "gpt-5.4");
    assert_eq!(ev[0].project, "/w/codex");
    assert_eq!(ev[0].session, "t1");
}

#[test]
fn token_usage_record_dedupes_on_response_id() {
    let ev = events("r2.jsonl");
    assert_eq!(ev.len(), 2);
    let mut keys: Vec<_> = ev.iter().map(|e| e.dedup_key.as_str()).collect();
    keys.sort();
    assert_eq!(keys, ["resp_1", "resp_2"]);
    assert_eq!(ev.iter().map(|e| e.input).sum::<u64>(), 1000 + 400);
}

#[test]
fn reads_zst_archive() {
    let dir = tmp("zst");
    let path = dir.join("rollout.jsonl.zst");
    let raw = std::fs::read(fixture("r1.jsonl")).unwrap();
    std::fs::write(&path, zstd::encode_all(&raw[..], 3).unwrap()).unwrap();
    let ev = parse_codex_file(&path, 0).unwrap().events;
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[0].input, 200);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_forked_session_keeps_its_own_id() {
    let dir = tmp("fork");
    let path = dir.join("rollout-child.jsonl");
    let child = r#"{"timestamp":"2026-11-10T09:00:00.000Z","type":"session_meta","payload":{"id":"child","forked_from_id":"t1","cwd":"/w/codex"}}"#;
    let parent_meta_then_usage = std::fs::read_to_string(fixture("r1.jsonl")).unwrap();
    std::fs::write(&path, format!("{child}\n{parent_meta_then_usage}")).unwrap();
    let out = parse_codex_file(&path, 0).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(out.events.len(), 2);
    assert!(out.events.iter().all(|e| e.session == "child"));
    let fork = out.fork.unwrap();
    assert_eq!((&*fork.session, &*fork.parent), ("child", "t1"));
}

#[test]
fn a_repeated_count_before_its_record_counts_once() {
    let dir = tmp("repeated");
    let path = dir.join("rollout-repeated.jsonl");
    let count = r#"{"timestamp":"2026-11-11T09:00:02.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":707},"last_token_usage":{"input_tokens":700,"output_tokens":7}}}}"#;
    let empty_count = r#"{"timestamp":"2026-11-11T09:00:02.050Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#;
    let record = r#"{"timestamp":"2026-11-11T09:00:02.100Z","type":"token_usage_record","payload":{"response_id":"resp_9","usage":{"input_tokens":700,"output_tokens":7}}}"#;
    std::fs::write(
        &path,
        format!("{count}\n{count}\n{empty_count}\n{record}\n"),
    )
    .unwrap();
    let ev = parse_codex_file(&path, 0).unwrap().events;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].dedup_key, "resp_9");
}

#[test]
fn a_file_that_starts_to_write_records_keeps_its_older_counts() {
    let dir = tmp("mixed");
    let path = dir.join("rollout-mixed.jsonl");
    let older_part = std::fs::read_to_string(fixture("r1.jsonl")).unwrap();
    let record = r#"{"timestamp":"2026-11-11T09:00:02.000Z","type":"token_usage_record","payload":{"response_id":"resp_9","usage":{"input_tokens":700,"cached_input_tokens":0,"output_tokens":7,"total_tokens":707}}}"#;
    let same_response = r#"{"timestamp":"2026-11-11T09:00:02.100Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":3857},"last_token_usage":{"input_tokens":700,"cached_input_tokens":0,"output_tokens":7,"total_tokens":707}}}}"#;
    std::fs::write(&path, format!("{older_part}{record}\n{same_response}\n")).unwrap();
    let ev = parse_codex_file(&path, 0).unwrap().events;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(
        ev.iter().map(|e| e.output).collect::<Vec<_>>(),
        [100, 50, 7]
    );
}

#[test]
fn offset_parse_emits_only_new_lines_but_keeps_context() {
    let dir = tmp("offset");
    let path = dir.join("r.jsonl");
    std::fs::copy(fixture("r1.jsonl"), &path).unwrap();
    let first = parse_codex_file(&path, 0).unwrap();
    assert_eq!(first.events.len(), 2);

    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(f, r#"{{"timestamp":"2026-11-10T09:00:09.000Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":3300,"cached_input_tokens":2300,"cache_write_input_tokens":0,"output_tokens":160,"reasoning_output_tokens":50,"total_tokens":3460}},"last_token_usage":{{"input_tokens":300,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":10,"reasoning_output_tokens":0,"total_tokens":310}}}}}}}}"#).unwrap();
    let second = parse_codex_file(&path, first.next_offset).unwrap();
    assert_eq!(second.events.len(), 1);
    assert_eq!(second.events[0].model, "gpt-5.4");
    assert_eq!(second.events[0].input, 300);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fallback_only_for_missing_rollouts() {
    let dir = tmp("db");
    let db = dir.join("state_5.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE threads (id TEXT, cwd TEXT, model TEXT, created_at_ms INTEGER, tokens_used INTEGER);
         INSERT INTO threads VALUES ('t1', '/a', 'gpt-5.4', 1700000000000, 111);
         INSERT INTO threads VALUES ('t2', '/b', 'gpt-5.5', 1700000001000, 5000);
         INSERT INTO threads VALUES ('t3', '/c', 'gpt-5.5', 1700000002000, 0);",
    )
    .unwrap();
    drop(conn);
    let known: HashSet<String> = ["t1".to_string()].into();
    let ev = codex_thread_fallback(&db, &known).unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].session, "t2");
    assert_eq!(ev[0].input, 5000);
    assert_eq!(ev[0].cost_source, CostSource::Unknown);
    assert_eq!(ev[0].project, "/b");
    std::fs::remove_dir_all(&dir).ok();
}

fn gpt_cost(input: u64, cached: u64) -> f64 {
    let line = format!(
        r#"{{"timestamp":"2026-11-10T09:00:05.000Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"cache_write_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0,"total_tokens":{input}}},"last_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"cache_write_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0,"total_tokens":{input}}}}}}}}}"#
    );
    let ctx = r#"{"timestamp":"2026-11-10T09:00:01.000Z","type":"turn_context","payload":{"model":"gpt-5.5","cwd":"/w/codex","effort":"high"}}"#;
    let dir = tmp(&format!("tier-{input}-{cached}"));
    let path = dir.join("rollout-tier.jsonl");
    std::fs::write(&path, format!("{ctx}\n{line}\n")).unwrap();
    let mut ev = parse_codex_file(&path, 0).unwrap().events;
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(ev.len(), 1);
    PriceTable::bundled().price(&mut ev[0]);
    ev[0].cost_usd.expect("gpt-5.5 should be priced")
}

#[test]
fn codex_prompt_over_272k_counting_cached_pays_long_rates() {
    let cost = gpt_cost(300_000, 100_000);
    let want = 200_000.0 * 10e-6 + 100_000.0 * 1e-6;
    assert!((cost - want).abs() < 1e-9, "{cost} != {want}");
}

#[test]
fn codex_prompt_under_272k_pays_base_rates() {
    let cost = gpt_cost(200_000, 50_000);
    let want = 150_000.0 * 5e-6 + 50_000.0 * 0.5e-6;
    assert!((cost - want).abs() < 1e-9, "{cost} != {want}");
}

#[test]
fn rollouts_without_a_session_id_do_not_share_dedup_keys() {
    let line = r#"{"timestamp":"2026-11-10T09:00:05.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":100,"reasoning_output_tokens":0,"total_tokens":1100},"last_token_usage":{"input_tokens":1000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":100,"reasoning_output_tokens":0,"total_tokens":1100}}}}"#;
    let dir = tmp("noid");
    let (a, b) = (dir.join("rollout-a.jsonl"), dir.join("rollout-b.jsonl"));
    std::fs::write(&a, format!("{line}\n")).unwrap();
    std::fs::write(&b, format!("{line}\n")).unwrap();
    let ea = parse_codex_file(&a, 0).unwrap().events;
    let eb = parse_codex_file(&b, 0).unwrap().events;
    assert_eq!((ea.len(), eb.len()), (1, 1));
    assert_ne!(ea[0].dedup_key, eb[0].dedup_key);
    assert_ne!(ea[0].session, eb[0].session);
    std::fs::remove_dir_all(&dir).ok();
}
