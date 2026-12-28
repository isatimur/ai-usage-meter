use aium_core::{Cache, PriceTable, Range};
use std::path::{Path, PathBuf};

fn table(input: f64) -> PriceTable {
    PriceTable::from_json_str(&format!(
        r#"{{"claude-opus-4-5": {{
            "input_cost_per_token": {input},
            "output_cost_per_token": 15e-6,
            "cache_read_input_token_cost": 0.3e-6,
            "cache_creation_input_token_cost": 3.75e-6,
            "cache_creation_input_token_cost_above_1hr": 6e-6
        }}}}"#
    ))
    .unwrap()
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude/a.jsonl")
}

fn month_cost(cache: &Cache) -> f64 {
    let now = "2026-11-10T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond();
    cache.summary_at(Range::Month, now).total.cost_usd
}

#[test]
fn a_changed_price_reprices_events_already_in_the_cache() {
    let home = std::env::temp_dir().join(format!("aium-reprice-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let dir = home.join(".claude/projects/-w-proj");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture(), dir.join("a.jsonl")).unwrap();

    let mut cache = Cache::open(&home.join("cache.db"), "UTC").unwrap();
    cache.refresh(&home, &table(3e-6)).unwrap();
    let before = month_cost(&cache);
    assert!(before > 0.0);

    cache.refresh(&home, &table(6e-6)).unwrap();
    let after = month_cost(&cache);
    assert!(after > before, "cost stayed {before} after a price change");

    cache.refresh(&home, &table(6e-6)).unwrap();
    assert_eq!(month_cost(&cache), after);
}

fn times_saved(db: &Path) -> u32 {
    const CHANGE_COUNTER: std::ops::Range<usize> = 24..28;
    let header = std::fs::read(db).unwrap();
    u32::from_be_bytes(header[CHANGE_COUNTER].try_into().unwrap())
}

#[test]
fn a_changed_price_saves_all_events_together() {
    let home = std::env::temp_dir().join(format!("aium-reprice-many-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let dir = home.join(".claude/projects/-w-proj");
    std::fs::create_dir_all(&dir).unwrap();
    let lines: String = (0..200)
        .map(|i| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-11-10T10:00:00Z","sessionId":"s","cwd":"/p","message":{{"id":"m{i}","model":"claude-opus-4-5","usage":{{"input_tokens":1000,"output_tokens":0}}}}}}"#
            ) + "\n"
        })
        .collect();
    std::fs::write(dir.join("many.jsonl"), lines).unwrap();

    let db = home.join("cache.db");
    let mut cache = Cache::open(&db, "UTC").unwrap();
    cache.refresh(&home, &table(3e-6)).unwrap();
    let saved_before = times_saved(&db);
    cache.refresh(&home, &table(6e-6)).unwrap();
    let saves = times_saved(&db) - saved_before;

    assert!((month_cost(&cache) - 1.2).abs() < 1e-9);
    assert!(
        (1..10).contains(&saves),
        "the price change saved the file {saves} times"
    );
}
