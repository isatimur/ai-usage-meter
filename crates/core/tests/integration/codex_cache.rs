use crate::common::{fixture, ms};
use aium_core::{Cache, PriceTable, Range, RefreshStats, Totals};
use std::io::Write;
use std::path::{Path, PathBuf};

const NOW: &str = "2026-11-10T12:00:00Z";

const TABLE: &str = r#"{
  "gpt-5.4": {
    "input_cost_per_token": 1e-6,
    "output_cost_per_token": 10e-6,
    "cache_read_input_token_cost": 0.1e-6
  }
}"#;

const R1_COST: f64 = 700.0 * 1e-6 + 150.0 * 10e-6 + 2300.0 * 0.1e-6;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let home = std::env::temp_dir().join(format!("aium-cdx-{}-{}", name, std::process::id()));
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(home.join(".codex/sessions/2026/11/10")).unwrap();
        std::fs::create_dir_all(home.join(".codex/archived_sessions")).unwrap();
        Home(home)
    }

    fn session(&self, hour: u32, id: &str) -> PathBuf {
        self.0.join(format!(
            ".codex/sessions/2026/11/10/rollout-2026-11-10T{hour:02}-00-00-{id}.jsonl"
        ))
    }

    fn put_r1(&self) -> PathBuf {
        let path = self.session(9, "t1");
        std::fs::copy(fixture("codex", "r1.jsonl"), &path).unwrap();
        path
    }

    fn put_thread(&self, id: &str, tokens: u64) {
        let db = rusqlite::Connection::open(self.0.join(".codex/state_5.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS threads (id TEXT PRIMARY KEY, cwd TEXT, model TEXT, \
             created_at_ms INTEGER, tokens_used INTEGER);",
        )
        .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO threads VALUES (?1, '/w', 'gpt-5.4', ?2, ?3)",
            rusqlite::params![id, ms(NOW) - 1000, tokens as i64],
        )
        .unwrap();
    }

    fn refresh(&self) -> RefreshStats {
        Cache::open(&self.0.join("cache.db"), "UTC")
            .unwrap()
            .refresh(&self.0, &PriceTable::from_json_str(TABLE).unwrap())
            .unwrap()
    }

    fn codex(&self) -> Totals {
        let cache = Cache::open(&self.0.join("cache.db"), "UTC").unwrap();
        cache.summary_at(Range::Month, ms(NOW)).by_tool["Codex"].clone()
    }

    fn change_cache(&self, sql: &str) {
        rusqlite::Connection::open(self.0.join("cache.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn rows(&self) -> Vec<(String, String)> {
        let db = rusqlite::Connection::open(self.0.join("cache.db")).unwrap();
        let mut stmt = db
            .prepare("SELECT dedup_key, session FROM events ORDER BY dedup_key")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

fn compress(plain: &Path) -> PathBuf {
    let raw = std::fs::read(plain).unwrap();
    let packed = plain.with_extension("jsonl.zst");
    std::fs::write(&packed, zstd::encode_all(&raw[..], 3).unwrap()).unwrap();
    std::fs::remove_file(plain).unwrap();
    packed
}

fn meta(id: &str, parent: Option<&str>) -> String {
    let fork = parent.map_or(String::new(), |p| format!(r#","forked_from_id":"{p}""#));
    format!(
        r#"{{"timestamp":"2026-11-10T09:00:00.000Z","type":"session_meta","payload":{{"id":"{id}","cwd":"/w"{fork}}}}}"#
    )
}

fn count(total: u64, last: u64) -> String {
    format!(
        r#"{{"timestamp":"2026-11-10T09:00:02.000Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":{total}}},"last_token_usage":{{"input_tokens":{last},"output_tokens":0,"total_tokens":{last}}}}}}}}}"#
    )
}

fn record(id: &str, input: u64) -> String {
    format!(
        r#"{{"timestamp":"2026-11-10T09:00:02.000Z","type":"token_usage_record","payload":{{"response_id":"{id}","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#
    )
}

fn write_lines(path: &Path, lines: &[String]) {
    std::fs::write(path, lines.join("\n") + "\n").unwrap();
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(key, session)| (key.to_string(), session.to_string()))
        .collect()
}

#[test]
fn a_compressed_session_replaces_its_rough_count() {
    let home = Home::new("zst");
    home.put_thread("t1", 1_000_000);
    home.refresh();
    assert!((home.codex().cost_usd - 1.0).abs() < 1e-9);

    compress(&home.put_r1());
    home.refresh();
    let codex = home.codex();
    assert_eq!(
        (codex.input, codex.cache_read, codex.output),
        (700, 2300, 150)
    );
    assert!((codex.cost_usd - R1_COST).abs() < 1e-9);
}

#[test]
fn compressing_a_session_does_not_count_it_twice() {
    let home = Home::new("compress");
    let plain = home.put_r1();
    home.refresh();
    let before = home.codex();
    compress(&plain);
    assert!(home.refresh().bytes_read > 0);
    assert_eq!(home.codex(), before);
}

#[test]
fn an_uncompressed_archived_session_is_read() {
    let home = Home::new("archived");
    let plain = home.put_r1();
    let archived = home.0.join(".codex/archived_sessions");
    std::fs::rename(&plain, archived.join(plain.file_name().unwrap())).unwrap();
    home.refresh();
    assert_eq!(home.codex().output, 150);
}

#[test]
fn a_rough_count_grows_with_its_thread() {
    let home = Home::new("grow");
    home.put_thread("t9", 1_000);
    home.refresh();
    home.put_thread("t9", 3_000);
    home.refresh();
    let grown = home.codex();
    assert_eq!(grown.input, 3_000);
    assert!((grown.cost_usd - 0.003).abs() < 1e-9);
    assert_eq!(home.refresh().events_added, 0);

    home.put_thread("t9", 2_000);
    home.refresh();
    assert_eq!(home.codex().input, 3_000);
}

#[test]
fn an_older_cache_reads_its_codex_files_again_once() {
    let home = Home::new("reread");
    let plain = home.put_r1();
    let packed = home.session(10, "t2");
    write_lines(&packed, &[meta("t2", None), record("resp_1", 10)]);
    compress(&packed);
    home.refresh();
    let right = (home.codex(), home.rows());

    home.change_cache(
        "UPDATE events SET session = 'parent';
         DELETE FROM events WHERE output = 100;
         INSERT INTO events SELECT tool, 'thread:t1', ts_ms, day, model, project, 't1', 50000, 0, 0, 0, 0, 0, \
             0.05, cost_source, account FROM events LIMIT 1;
         UPDATE meta SET value = '1' WHERE key = 'codex_reader';",
    );
    home.refresh();
    assert_eq!((home.codex(), home.rows()), right);
    assert_eq!(home.refresh().bytes_read, 0);
    assert!(plain.exists());
}

#[test]
fn reading_again_keeps_the_history_of_deleted_files() {
    let home = Home::new("history");
    let plain = home.put_r1();
    home.refresh();
    let before = home.codex();
    std::fs::remove_file(plain).unwrap();
    home.change_cache("DELETE FROM meta WHERE key = 'codex_reader'");
    home.refresh();
    assert_eq!(home.codex(), before);
}

#[test]
fn a_half_written_line_is_counted_once_it_is_complete() {
    let home = Home::new("half");
    let path = home.session(9, "t1");
    let line = record("resp_1", 100);
    let (first_half, second_half) = line.split_at(60);
    std::fs::write(&path, format!("{}\n{first_half}", meta("t1", None))).unwrap();
    home.refresh();
    assert!(home.rows().is_empty());

    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(file, "{second_half}").unwrap();
    home.refresh();
    assert_eq!(home.codex().input, 100);
}

#[test]
fn a_cut_compressed_file_keeps_the_rough_count_until_it_is_whole() {
    let home = Home::new("cut");
    home.put_thread("t1", 5_000);
    let packed = compress(&home.put_r1());
    let whole = std::fs::read(&packed).unwrap();
    std::fs::write(&packed, &whole[..whole.len() / 2]).unwrap();
    assert_eq!(home.refresh().errors.len(), 1);
    assert_eq!(home.codex().input, 5_000);

    std::fs::write(&packed, &whole).unwrap();
    assert!(home.refresh().errors.is_empty());
    assert_eq!(home.codex().input, 700);
}

#[test]
fn a_compressed_file_can_end_without_a_newline() {
    let home = Home::new("no-newline");
    let path = home.session(9, "t1");
    std::fs::write(
        &path,
        format!("{}\n{}", meta("t1", None), record("resp_1", 100)),
    )
    .unwrap();
    compress(&path);
    home.refresh();
    assert_eq!(home.codex().input, 100);
}

fn put_parent_child_and_grandchild(home: &Home) {
    write_lines(
        &home.session(9, "parent"),
        &[meta("parent", None), count(100, 100), count(300, 200)],
    );
    write_lines(
        &home.session(10, "child"),
        &[
            meta("child", Some("parent")),
            count(100, 100),
            count(300, 200),
            count(340, 40),
        ],
    );
    write_lines(
        &home.session(11, "grandchild"),
        &[
            meta("grandchild", Some("child")),
            count(100, 100),
            count(300, 200),
            count(340, 40),
        ],
    );
    for id in ["parent", "child", "grandchild"] {
        home.put_thread(id, 340);
    }
}

const EACH_RESPONSE_ONCE: &[(&str, &str)] = &[
    ("child:340", "child"),
    ("parent:100", "parent"),
    ("parent:300", "parent"),
];

#[test]
fn history_copied_into_a_fork_counts_once() {
    let home = Home::new("copied");
    put_parent_child_and_grandchild(&home);
    home.refresh();
    assert_eq!(home.rows(), pairs(EACH_RESPONSE_ONCE));
    assert_eq!(home.codex().input, 340);
}

#[test]
fn a_fork_is_read_after_a_parent_in_another_folder() {
    let home = Home::new("archived-fork");
    put_parent_child_and_grandchild(&home);
    let child = home.session(10, "child");
    let archived = home.0.join(".codex/archived_sessions");
    std::fs::rename(&child, archived.join(child.file_name().unwrap())).unwrap();
    home.refresh();
    assert_eq!(home.rows(), pairs(EACH_RESPONSE_ONCE));
}

#[test]
fn reading_again_removes_copied_history_that_was_stored() {
    let home = Home::new("stored-copy");
    put_parent_child_and_grandchild(&home);
    home.refresh();
    home.change_cache(
        "INSERT INTO events SELECT tool, 'child:100', ts_ms, day, model, project, 'child', input, output, \
             cache_read, cache_write_5m, cache_write_1h, reasoning, cost_usd, cost_source, account \
             FROM events WHERE dedup_key = 'parent:100';
         DELETE FROM meta WHERE key = 'codex_reader';",
    );
    home.refresh();
    assert_eq!(home.rows(), pairs(EACH_RESPONSE_ONCE));
}

#[test]
fn a_fork_with_the_same_total_but_other_usage_keeps_it() {
    let home = Home::new("same-total");
    write_lines(
        &home.session(9, "parent"),
        &[meta("parent", None), count(300, 300)],
    );
    write_lines(
        &home.session(10, "child"),
        &[meta("child", Some("parent")), count(300, 120)],
    );
    home.refresh();
    assert_eq!(home.codex().input, 420);
}

#[test]
fn a_session_that_names_itself_as_its_parent_keeps_its_usage() {
    let home = Home::new("own-parent");
    let path = home.session(9, "t1");
    write_lines(&path, &[meta("t1", Some("t1")), count(300, 300)]);
    home.refresh();
    compress(&path);
    home.refresh();
    assert_eq!(home.rows(), pairs(&[("t1:300", "t1")]));
}

#[test]
fn records_repeated_in_a_fork_stay_with_the_parent() {
    let home = Home::new("records");
    write_lines(
        &home.session(9, "parent"),
        &[meta("parent", None), record("resp_1", 100)],
    );
    write_lines(
        &home.session(10, "child"),
        &[
            meta("child", Some("parent")),
            record("resp_1", 100),
            record("resp_2", 20),
        ],
    );
    home.put_thread("parent", 100);
    home.put_thread("child", 120);
    home.refresh();
    assert_eq!(
        home.rows(),
        pairs(&[("resp_1", "parent"), ("resp_2", "child")])
    );
}
