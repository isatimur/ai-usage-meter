use crate::common::{fixture, ms};
use aium_core::{
    Account, Cache, PriceTable, Range, Summary, Tool, add_account, load_accounts,
    load_usable_accounts, remove_account,
};
use std::path::{Path, PathBuf};

const NOW: &str = "2026-11-10T12:00:00Z";

fn new_home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("aium-acc-{}-{}", name, std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    std::fs::create_dir_all(&home).unwrap();
    home.canonicalize().unwrap()
}

fn put_claude(folder: &Path, file: &str) {
    let project = folder.join("projects/-w-proj");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::copy(fixture("claude", file), project.join(file)).unwrap();
}

fn put_claude_message(folder: &Path, id: &str, output: u64) {
    let project = folder.join("projects/-w-proj");
    std::fs::create_dir_all(&project).unwrap();
    let line = format!(
        r#"{{"type":"assistant","timestamp":"2026-11-10T10:00:00Z","sessionId":"s-{id}","cwd":"/p","message":{{"id":"{id}","model":"claude-opus-4-5","usage":{{"input_tokens":1,"output_tokens":{output}}}}}}}"#
    );
    std::fs::write(project.join(format!("{id}.jsonl")), line + "\n").unwrap();
}

fn put_codex(folder: &Path) {
    let dir = folder.join("sessions/2026/11/10");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        fixture("codex", "r1.jsonl"),
        dir.join("rollout-2026-11-10T09-00-00-t1.jsonl"),
    )
    .unwrap();
}

fn account(home: &Path, tool: Tool, name: &str, folder: &str) -> Account {
    Account::new(home, tool, name, folder).unwrap()
}

fn refreshed(home: &Path, accounts: Vec<Account>) -> Cache {
    let mut cache = Cache::open(&home.join("cache.db"), "UTC").unwrap();
    cache.set_accounts(accounts);
    let stats = cache.refresh(home, &PriceTable::bundled()).unwrap();
    assert!(stats.errors.is_empty(), "{:?}", stats.errors);
    cache
}

fn month(cache: &Cache) -> Summary {
    cache.summary_at(Range::Month, ms(NOW))
}

fn labels(summary: &Summary) -> Vec<&str> {
    summary.by_account.keys().map(String::as_str).collect()
}

#[test]
fn one_account_looks_like_before() {
    let home = new_home("one");
    put_claude(&home.join(".claude"), "a.jsonl");
    put_codex(&home.join(".codex"));
    let summary = month(&refreshed(&home, vec![]));
    assert_eq!(summary.by_tool.len(), 2);
    assert!(summary.by_account.is_empty());
}

#[test]
fn two_claude_folders_are_counted_apart_and_together() {
    let home = new_home("two");
    put_claude_message(&home.join(".claude"), "m1", 10);
    put_claude_message(&home.join(".claude-work"), "m2", 200);
    let work = account(&home, Tool::Claude, "Work", "~/.claude-work");
    let summary = month(&refreshed(&home, vec![work]));
    assert_eq!(labels(&summary), ["Claude · Default", "Claude · Work"]);
    assert_eq!(summary.by_account["Claude · Default"].output, 10);
    assert_eq!(summary.by_account["Claude · Work"].output, 200);
    assert_eq!(summary.total.output, 210);
    assert_eq!(summary.by_tool["Claude"].output, 210);
}

#[test]
fn two_codex_folders_are_counted_apart() {
    let home = new_home("codex");
    put_claude_message(&home.join(".claude"), "m1", 10);
    put_codex(&home.join("codex-work"));
    let work = account(&home, Tool::Codex, "Work", "~/codex-work");
    let summary = month(&refreshed(&home, vec![work]));
    assert_eq!(labels(&summary), ["Claude", "Codex · Work"]);
    assert_eq!(summary.by_account["Codex · Work"].output, 150);
}

#[test]
fn the_codex_thread_fallback_reads_each_folder() {
    let home = new_home("codex-threads");
    let folder = home.join("codex-work");
    std::fs::create_dir_all(&folder).unwrap();
    rusqlite::Connection::open(folder.join("state_5.sqlite"))
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE threads (id TEXT, cwd TEXT, model TEXT, created_at_ms INTEGER, tokens_used INTEGER);
             INSERT INTO threads VALUES ('t9', '/w', 'gpt-5.4', {}, 777);",
            ms(NOW) - 1000
        ))
        .unwrap();
    let work = account(&home, Tool::Codex, "Work", "~/codex-work");
    let summary = month(&refreshed(&home, vec![work]));
    assert_eq!(summary.by_account["Codex · Work"].input, 777);
}

#[test]
fn the_same_message_in_two_folders_counts_once_for_the_first_account() {
    let home = new_home("same");
    put_claude_message(&home.join(".claude"), "m1", 10);
    put_claude_message(&home.join(".claude-work"), "m1", 25);
    let work = account(&home, Tool::Claude, "Work", "~/.claude-work");
    let summary = month(&refreshed(&home, vec![work]));
    assert_eq!(summary.total.output, 25);
    assert_eq!(labels(&summary), ["Claude · Default"]);
}

#[test]
fn the_default_folder_can_have_a_name() {
    let home = new_home("named");
    put_claude_message(&home.join(".claude"), "m1", 10);
    put_claude_message(&home.join(".claude-work"), "m2", 200);
    let accounts = vec![
        account(&home, Tool::Claude, "Personal", "~/.claude/"),
        account(&home, Tool::Claude, "Work", "~/.claude-work"),
    ];
    let summary = month(&refreshed(&home, accounts));
    assert_eq!(labels(&summary), ["Claude · Personal", "Claude · Work"]);
    assert_eq!(summary.total.output, 210);
}

#[test]
fn a_new_name_moves_the_old_usage_with_it() {
    let home = new_home("rename");
    put_claude_message(&home.join(".claude-work"), "m2", 200);
    refreshed(
        &home,
        vec![account(&home, Tool::Claude, "Work", "~/.claude-work")],
    );
    let renamed = account(&home, Tool::Claude, "Client", "~/.claude-work");
    let summary = month(&refreshed(&home, vec![renamed]));
    assert_eq!(labels(&summary), ["Claude · Client"]);
    assert_eq!(summary.by_account["Claude · Client"].output, 200);
}

#[test]
fn usage_of_a_removed_account_never_joins_another_account() {
    let home = new_home("removed");
    put_claude_message(&home.join("a/Work"), "m1", 200);
    put_claude_message(&home.join("b"), "m2", 5);
    refreshed(&home, vec![account(&home, Tool::Claude, "Old", "~/a/Work")]);
    let work = account(&home, Tool::Claude, "Work", "~/b");
    let summary = month(&refreshed(&home, vec![work]));
    let removed = format!("Claude · {}", home.join("a/Work").display());
    assert_eq!(labels(&summary), [removed.as_str(), "Claude · Work"]);
    assert_eq!(summary.by_account[&removed].output, 200);
    assert_eq!(summary.by_account["Claude · Work"].output, 5);
}

#[test]
fn a_name_for_the_only_account_adds_no_section() {
    let home = new_home("only-named");
    put_claude_message(&home.join(".claude"), "m1", 10);
    let personal = account(&home, Tool::Claude, "Personal", "~/.claude");
    let summary = month(&refreshed(&home, vec![personal]));
    assert_eq!(summary.total.output, 10);
    assert!(summary.by_account.is_empty());
}

#[test]
fn account_rows_add_up_and_mark_a_missing_price() {
    let home = new_home("sums");
    put_claude(&home.join(".claude"), "a.jsonl");
    put_claude_message(&home.join(".claude-work"), "m2", 200);
    let unpriced = home.join(".claude-work/projects/-w-proj/m2.jsonl");
    let body = std::fs::read_to_string(&unpriced).unwrap();
    std::fs::write(&unpriced, body.replace("claude-opus-4-5", "no-such-model")).unwrap();
    let work = account(&home, Tool::Claude, "Work", "~/.claude-work");
    let summary = month(&refreshed(&home, vec![work]));
    let (default, work) = (
        &summary.by_account["Claude · Default"],
        &summary.by_account["Claude · Work"],
    );
    assert!(default.cost_usd > 0.0 && !default.cost_incomplete);
    assert!(work.cost_incomplete);
    assert_eq!(default.cost_usd + work.cost_usd, summary.total.cost_usd);
    assert_eq!(default.cache_read, summary.total.cache_read);
    assert_eq!(default.cache_write, summary.total.cache_write);
    assert_eq!((default.sessions, work.sessions), (1, 1));
}

#[cfg(unix)]
#[test]
fn each_account_keeps_its_usage_when_the_default_link_moves() {
    use std::os::unix::fs::symlink;
    let home = new_home("moved-link");
    let link = home.join(".claude");
    put_claude_message(&home.join("a"), "m1", 1000);
    put_claude_message(&home.join("b"), "m2", 7);
    let both = || {
        vec![
            account(&home, Tool::Claude, "A", "~/a"),
            account(&home, Tool::Claude, "B", "~/b"),
        ]
    };
    symlink(home.join("a"), &link).unwrap();
    let before = month(&refreshed(&home, both()));
    assert_eq!(labels(&before), ["Claude · A", "Claude · B"]);

    std::fs::remove_file(&link).unwrap();
    symlink(home.join("b"), &link).unwrap();
    put_claude_message(&home.join("b"), "m3", 3);
    let after = month(&refreshed(&home, both()));
    assert_eq!(labels(&after), ["Claude · A", "Claude · B"]);
    assert_eq!(after.by_account["Claude · A"].output, 1000);
    assert_eq!(after.by_account["Claude · B"].output, 10);
}

#[cfg(unix)]
#[test]
fn usage_counted_before_the_link_moved_stays_with_the_default_account() {
    use std::os::unix::fs::symlink;
    let home = new_home("moved-unlisted");
    let link = home.join(".claude");
    put_claude_message(&home.join("personal"), "m1", 50);
    put_claude_message(&home.join("work"), "m2", 7);
    symlink(home.join("personal"), &link).unwrap();
    let work = || vec![account(&home, Tool::Claude, "Work", "~/work")];
    refreshed(&home, work());

    std::fs::remove_file(&link).unwrap();
    symlink(home.join("work"), &link).unwrap();
    let after = month(&refreshed(&home, work()));
    assert_eq!(after.by_account["Claude · Default"].output, 50);
    assert_eq!(after.by_account["Claude · Work"].output, 7);
}

#[cfg(unix)]
#[test]
fn an_account_added_again_through_a_link_is_one_line() {
    let home = new_home("again-link");
    put_claude_message(&home.join("w"), "m1", 200);
    refreshed(&home, vec![account(&home, Tool::Claude, "Work", "~/w")]);
    std::os::unix::fs::symlink(home.join("w"), home.join("w-link")).unwrap();
    let again = account(&home, Tool::Claude, "Work", "~/w-link");
    let summary = month(&refreshed(&home, vec![again]));
    assert_eq!(labels(&summary), ["Claude · Work"]);
}

const OLD_SCHEMA: &str = "CREATE TABLE events (
        tool TEXT NOT NULL, dedup_key TEXT NOT NULL, ts_ms INTEGER NOT NULL, day TEXT NOT NULL,
        model TEXT NOT NULL, project TEXT NOT NULL, session TEXT NOT NULL,
        input INTEGER NOT NULL, output INTEGER NOT NULL, cache_read INTEGER NOT NULL,
        cache_write_5m INTEGER NOT NULL, cache_write_1h INTEGER NOT NULL, reasoning INTEGER NOT NULL,
        cost_usd REAL, cost_source TEXT NOT NULL,
        PRIMARY KEY (tool, dedup_key));
     CREATE INDEX events_day ON events (day);
     CREATE TABLE files (path TEXT PRIMARY KEY, offset INTEGER NOT NULL, size INTEGER NOT NULL);
     CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
     INSERT INTO meta VALUES ('tz', 'UTC');
     INSERT INTO events VALUES ('Claude', 'gone', 1, '2026-11-09', 'm', '/p', 's', 5, 70, 0, 0, 0, 0, 1.25, 'Stored');";

fn put_old_cache(path: &Path) {
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(OLD_SCHEMA)
        .unwrap();
}

#[test]
fn many_programs_can_upgrade_one_cache_at_the_same_time() {
    let home = new_home("race");
    for round in 0..20 {
        let path = home.join(format!("cache-{round}.db"));
        put_old_cache(&path);
        let start = std::sync::Barrier::new(6);
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    start.wait();
                    let cache = Cache::open(&path, "UTC").unwrap();
                    assert_eq!(month(&cache).total.output, 70);
                });
            }
        });
    }
}

#[cfg(unix)]
#[test]
fn a_cache_that_cannot_be_upgraded_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let home = new_home("read-only");
    let path = home.join("cache.db");
    put_old_cache(&path);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let error = Cache::open(&path, "UTC").err().expect("cannot upgrade");
    assert!(error.to_string().contains("readonly"), "{error}");
}

#[test]
fn a_cache_from_an_older_version_keeps_every_row() {
    let home = new_home("old-cache");
    put_old_cache(&home.join("cache.db"));
    put_claude_message(&home.join(".claude-work"), "m2", 200);
    let work = account(&home, Tool::Claude, "Work", "~/.claude-work");
    let summary = month(&refreshed(&home, vec![work.clone()]));
    assert_eq!(summary.by_account["Claude · Default"].output, 70);
    assert_eq!(summary.by_account["Claude · Default"].cost_usd, 1.25);
    assert_eq!(summary.by_account["Claude · Work"].output, 200);

    let reopened = month(&refreshed(&home, vec![work]));
    assert_eq!(reopened, summary);
}

#[test]
fn an_older_version_can_still_write_to_the_cache() {
    let home = new_home("downgrade");
    drop(refreshed(&home, vec![]));
    let conn = rusqlite::Connection::open(home.join("cache.db")).unwrap();
    conn.execute(
        "INSERT INTO events (tool, dedup_key, ts_ms, day, model, project, session, input, output, \
         cache_read, cache_write_5m, cache_write_1h, reasoning, cost_usd, cost_source) \
         VALUES ('Claude', 'k', 1, '2026-11-09', 'm', '/p', 's', 1, 2, 0, 0, 0, 0, 0.5, 'Stored')",
        [],
    )
    .unwrap();
    drop(conn);
    assert_eq!(month(&refreshed(&home, vec![])).total.output, 2);
}

#[test]
fn bad_accounts_are_refused_with_a_reason() {
    let home = new_home("bad");
    let refused =
        |tool, name: &str, folder: &str| Account::new(&home, tool, name, folder).unwrap_err();
    assert!(refused(Tool::OpenCode, "Work", "/x").contains("Claude and Codex"));
    assert!(refused(Tool::Claude, "  ", "/x").contains("name"));
    assert!(refused(Tool::Claude, &"n".repeat(41), "/x").contains("40"));
    assert!(refused(Tool::Claude, "a\nb", "/x").contains("name"));
    assert!(refused(Tool::Claude, "Work", "").contains("folder"));
    assert!(refused(Tool::Claude, "Work", "relative/path").contains("full path"));
    assert!(refused(Tool::Claude, "default", "/x").contains("default folder"));
    assert!(refused(Tool::Claude, "/w", "/x").contains("slash"));
}

#[test]
fn an_extra_slash_after_the_tilde_stays_in_the_home_folder() {
    let home = new_home("tilde");
    let work = account(&home, Tool::Claude, "Work", "~//w");
    assert_eq!(work.folder(), home.join("w"));
}

#[test]
fn a_bad_entry_does_not_stop_the_good_ones() {
    let home = new_home("bad-entry");
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(home.join("w")).unwrap();
    std::fs::write(
        data.join("accounts.json"),
        r#"{"accounts":[
            {"tool":"claude","name":"Work","folder":"~/w"},
            {"tool":"Gemini","name":"G","folder":"~/g"},
            {"tool":"Codex","name":"Work","folder":"relative"},
            {"tool":"Claude","name":"work","folder":"~/other"},
            {"tool":"Claude","name":"Twin","folder":"~/w/"},
            {"tool":"Claude"}]}"#,
    )
    .unwrap();
    let usable = load_usable_accounts(&data, &home);
    let accounts = usable.accounts.unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].folder(), home.join("w"));
    let expected = [
        "Gemini",
        "full path",
        "taken",
        "same folder",
        "missing field",
    ];
    let problems = usable.file_problems;
    assert_eq!(problems.len(), expected.len(), "{problems:?}");
    for (problem, reason) in problems.iter().zip(expected) {
        assert!(problem.contains(reason), "{problem}");
        assert!(problem.contains("accounts.json"), "{problem}");
    }
    assert!(add_account(&data, &home, account(&home, Tool::Claude, "X", "~/x")).is_err());
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_a_problem() {
    use std::os::unix::fs::PermissionsExt;
    let home = new_home("unreadable");
    let missing = account(&home, Tool::Claude, "Gone", "~/gone");
    assert!(missing.problem().unwrap().contains("Gone"));

    std::fs::create_dir_all(home.join("w/projects")).unwrap();
    let work = account(&home, Tool::Claude, "Work", "~/w");
    assert_eq!(work.problem(), None);
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(home.join("w/projects"), mode(0o000)).unwrap();
    assert!(work.problem().unwrap().contains("projects"));
    std::fs::set_permissions(home.join("w/projects"), mode(0o755)).unwrap();

    let default = account(&home, Tool::Claude, "Me", "~/.claude");
    assert_eq!(default.problem(), None);
    std::fs::create_dir_all(home.join(".claude/projects")).unwrap();
    std::fs::set_permissions(home.join(".claude/projects"), mode(0o000)).unwrap();
    let problems = load_usable_accounts(&home.join("data"), &home).problems(&home);
    std::fs::set_permissions(home.join(".claude/projects"), mode(0o755)).unwrap();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains(".claude/projects"));
}

fn write_list(data: &Path, body: &str) {
    std::fs::create_dir_all(data).unwrap();
    std::fs::write(data.join("accounts.json"), body).unwrap();
}

fn refreshed_from_file(home: &Path, data: &Path) -> Summary {
    let mut cache = Cache::open(&home.join("cache.db"), "UTC").unwrap();
    cache.use_accounts(load_usable_accounts(data, home));
    cache.refresh(home, &PriceTable::bundled()).unwrap();
    month(&cache)
}

const WORK_LIST: &str = r#"{"accounts":[{"tool":"Claude","name":"Work","folder":"~/work"}]}"#;

#[cfg(unix)]
#[test]
fn a_linked_default_folder_waits_until_the_list_is_repaired() {
    let bad_lists = ["{ not json", r#"{"accounts":[{"tool":"Claude"}]}"#];
    for (i, bad_list) in bad_lists.iter().enumerate() {
        let home = new_home(&format!("wait-{i}"));
        let data = home.join("data");
        put_claude_message(&home.join("work"), "m1", 100);
        std::os::unix::fs::symlink(home.join("work"), home.join(".claude")).unwrap();
        write_list(&data, WORK_LIST);
        refreshed_from_file(&home, &data);

        put_claude_message(&home.join("work"), "m2", 50);
        write_list(&data, bad_list);
        assert_eq!(refreshed_from_file(&home, &data).total.output, 100);

        write_list(&data, WORK_LIST);
        let repaired = refreshed_from_file(&home, &data);
        assert_eq!(labels(&repaired), ["Claude · Work"]);
        assert_eq!(repaired.by_account["Claude · Work"].output, 150);
    }
}

#[test]
fn a_real_default_folder_is_read_when_the_list_is_broken() {
    let home = new_home("broken-real");
    let data = home.join("data");
    put_claude_message(&home.join(".claude"), "m1", 100);
    write_list(&data, "{ not json");
    assert_eq!(refreshed_from_file(&home, &data).total.output, 100);
}

#[cfg(unix)]
#[test]
fn a_linked_default_folder_is_read_when_no_account_is_listed() {
    let home = new_home("dotfiles");
    put_claude_message(&home.join("dotfiles/claude"), "m1", 100);
    std::os::unix::fs::symlink(home.join("dotfiles/claude"), home.join(".claude")).unwrap();
    let summary = refreshed_from_file(&home, &home.join("data"));
    assert_eq!(summary.total.output, 100);
    assert!(summary.by_account.is_empty());
}

#[cfg(unix)]
#[test]
fn an_account_folder_that_moves_behind_a_link_keeps_its_usage() {
    let home = new_home("stow");
    let data = home.join("data");
    let folder = home.join("work");
    put_claude_message(&folder, "m1", 500);
    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/work")).unwrap();
    refreshed_from_file(&home, &data);

    std::fs::rename(&folder, home.join("dotfiles-work")).unwrap();
    std::os::unix::fs::symlink(home.join("dotfiles-work"), &folder).unwrap();
    put_claude_message(&folder, "m2", 3);
    let summary = refreshed_from_file(&home, &data);
    assert_eq!(labels(&summary), ["Claude · Work"]);
    assert_eq!(summary.by_account["Claude · Work"].output, 503);
}

#[cfg(unix)]
#[test]
fn saving_through_a_linked_list_keeps_the_link() {
    let home = new_home("linked-list");
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let target = home.join("dotfiles.json");
    std::fs::write(&target, WORK_LIST).unwrap();
    std::os::unix::fs::symlink(&target, data.join("accounts.json")).unwrap();
    add_account(&data, &home, account(&home, Tool::Claude, "New", "~/n")).unwrap();
    assert!(data.join("accounts.json").is_symlink());
    assert!(std::fs::read_to_string(&target).unwrap().contains("New"));
}

#[test]
fn every_kind_of_codex_log_counts_as_found() {
    let home = new_home("codex-found");
    let codex = |folder: &str| account(&home, Tool::Codex, "Work", folder);
    assert!(!codex("~/none").has_logs());
    std::fs::create_dir_all(home.join("a/sessions")).unwrap();
    std::fs::create_dir_all(home.join("b/archived_sessions")).unwrap();
    std::fs::create_dir_all(home.join("c")).unwrap();
    std::fs::write(home.join("c/state_5.sqlite"), "").unwrap();
    for folder in ["~/a", "~/b", "~/c"] {
        assert!(codex(folder).has_logs(), "{folder}");
        assert_eq!(codex(folder).problem(), None);
    }
}

#[cfg(unix)]
#[test]
fn a_failed_save_leaves_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let home = new_home("failed-save");
    let data = home.join("data");
    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w")).unwrap();
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(&data, mode(0o555)).unwrap();
    let result = add_account(&data, &home, account(&home, Tool::Claude, "New", "~/n"));
    std::fs::set_permissions(&data, mode(0o755)).unwrap();
    assert!(result.unwrap_err().contains("Cannot save"));
    assert_eq!(load_accounts(&data, &home).unwrap().len(), 1);
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
}

#[test]
fn added_accounts_are_saved_and_loaded() {
    let home = new_home("save");
    let data = home.join("data");
    assert!(load_accounts(&data, &home).unwrap().is_empty());
    add_account(
        &data,
        &home,
        account(&home, Tool::Claude, " Work ", "~/.claude-work"),
    )
    .unwrap();
    add_account(
        &data,
        &home,
        account(&home, Tool::Codex, "Work", "~/.codex-work"),
    )
    .unwrap();
    let loaded = load_accounts(&data, &home).unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].name(), "Work");
    assert_eq!(loaded[0].folder(), home.join(".claude-work"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(data.join("accounts.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn the_same_folder_again_only_changes_the_name() {
    let home = new_home("again");
    let data = home.join("data");
    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w")).unwrap();
    add_account(&data, &home, account(&home, Tool::Claude, "Client", "~/w/")).unwrap();
    let loaded = load_accounts(&data, &home).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name(), "Client");
}

#[cfg(unix)]
#[test]
fn a_link_to_a_known_folder_is_the_same_account() {
    let home = new_home("link");
    let data = home.join("data");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join("w")).unwrap();
    std::os::unix::fs::symlink(home.join(".claude"), home.join("main-link")).unwrap();
    std::os::unix::fs::symlink(home.join("w"), home.join("w-link")).unwrap();
    assert!(account(&home, Tool::Claude, "Personal", "~/main-link").is_default());

    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w")).unwrap();
    add_account(
        &data,
        &home,
        account(&home, Tool::Claude, "Client", "~/w-link"),
    )
    .unwrap();
    let loaded = load_accounts(&data, &home).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name(), "Client");
    assert_eq!(loaded[0].folder(), home.join("w"));
}

#[test]
fn two_accounts_of_a_tool_cannot_share_a_name() {
    let home = new_home("taken");
    let data = home.join("data");
    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w1")).unwrap();
    let error =
        add_account(&data, &home, account(&home, Tool::Claude, "work", "~/w2")).unwrap_err();
    assert!(error.contains("taken"), "{error}");
    assert_eq!(load_accounts(&data, &home).unwrap().len(), 1);
}

#[test]
fn a_removed_account_is_gone_and_the_rest_stay() {
    let home = new_home("remove");
    let data = home.join("data");
    add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w")).unwrap();
    add_account(&data, &home, account(&home, Tool::Codex, "Work", "~/w")).unwrap();
    remove_account(&data, &home, Tool::Claude, &home.join("w")).unwrap();
    let loaded = load_accounts(&data, &home).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].tool(), Tool::Codex);
}

#[test]
fn a_broken_file_is_reported_and_never_overwritten() {
    let home = new_home("broken");
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let file = data.join("accounts.json");
    std::fs::write(&file, "{ not json").unwrap();
    assert!(
        load_accounts(&data, &home)
            .unwrap_err()
            .contains("accounts.json")
    );
    assert!(add_account(&data, &home, account(&home, Tool::Claude, "Work", "~/w")).is_err());
    assert!(remove_account(&data, &home, Tool::Claude, &home.join("w")).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
}
