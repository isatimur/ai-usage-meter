use aium_core::{CostSource, PriceTable, Tool, UsageEvent};

const TABLE: &str = r#"{
  "claude-x": {
    "input_cost_per_token": 3e-6,
    "output_cost_per_token": 15e-6,
    "cache_read_input_token_cost": 0.3e-6,
    "cache_creation_input_token_cost": 3.75e-6,
    "cache_creation_input_token_cost_above_1hr": 6e-6
  },
  "no-cache-model": {
    "input_cost_per_token": 1e-6,
    "output_cost_per_token": 2e-6
  }
}"#;

fn ev(model: &str) -> UsageEvent {
    UsageEvent {
        tool: Tool::Claude,
        ts_ms: 0,
        model: model.into(),
        project: String::new(),
        session: String::new(),
        input: 0,
        output: 0,
        cache_read: 0,
        cache_write_5m: 0,
        cache_write_1h: 0,
        reasoning: 0,
        cost_usd: None,
        cost_source: CostSource::Unknown,
        dedup_key: String::new(),
    }
}

fn close(a: Option<f64>, b: f64) {
    let a = a.expect("cost should be known");
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn prices_known_model() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut e = ev("claude-x");
    e.input = 1_000_000;
    t.price(&mut e);
    close(e.cost_usd, 3.0);
    assert_eq!(e.cost_source, CostSource::Computed);

    let mut e = ev("claude-x");
    e.output = 1_000_000;
    e.cache_read = 1_000_000;
    e.cache_write_5m = 1_000_000;
    e.cache_write_1h = 1_000_000;
    t.price(&mut e);
    close(e.cost_usd, 15.0 + 0.3 + 3.75 + 6.0);
}

#[test]
fn unknown_model_stays_unknown() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut e = ev("mystery-model");
    e.input = 1000;
    t.price(&mut e);
    assert_eq!(e.cost_usd, None);
    assert_eq!(e.cost_source, CostSource::Unknown);
}

#[test]
fn stored_cost_is_not_overwritten() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut e = ev("claude-x");
    e.input = 1_000_000;
    e.cost_usd = Some(9.99);
    e.cost_source = CostSource::Stored;
    t.price(&mut e);
    assert_eq!(e.cost_usd, Some(9.99));
    assert_eq!(e.cost_source, CostSource::Stored);
}

#[test]
fn provider_prefix_is_stripped() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut e = ev("anthropic/claude-x");
    e.input = 1_000_000;
    t.price(&mut e);
    close(e.cost_usd, 3.0);
}

#[test]
fn missing_component_price_is_unknown() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut e = ev("no-cache-model");
    e.input = 1000;
    e.cache_read = 1000;
    t.price(&mut e);
    assert_eq!(e.cost_usd, None);
    assert_eq!(e.cost_source, CostSource::Unknown);
}

#[test]
fn override_file_wins() {
    let path = std::env::temp_dir().join(format!("aium-override-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"claude-x": {"input_cost_per_token": 1e-5, "output_cost_per_token": 1e-5}}"#,
    )
    .unwrap();
    let t = PriceTable::from_json_str(TABLE)
        .unwrap()
        .with_overrides(&path)
        .unwrap();
    std::fs::remove_file(&path).ok();
    let mut e = ev("claude-x");
    e.input = 1_000_000;
    t.price(&mut e);
    close(e.cost_usd, 10.0);
}

const TIERED: &str = r#"{
  "short-long": {
    "input_cost_per_token": 0.1e-6,
    "output_cost_per_token": 0.5e-6,
    "cache_read_input_token_cost": 0.01e-6,
    "cache_creation_input_token_cost": 0.125e-6,
    "cache_creation_input_token_cost_above_1hr": 0.2e-6,
    "input_cost_per_token_above_100k_tokens": 0.5e-6,
    "output_cost_per_token_above_100k_tokens": 2.5e-6,
    "cache_read_input_token_cost_above_100k_tokens": 0.05e-6,
    "cache_creation_input_token_cost_above_100k_tokens": 0.625e-6,
    "cache_creation_input_token_cost_above_1hr_above_100k_tokens": 1e-6,
    "input_cost_per_token_above_100k_tokens_priority": 99.0,
    "output_cost_per_token_above_100k_tokens_batches": 99.0
  },
  "partial-tier": {
    "input_cost_per_token": 5e-6,
    "output_cost_per_token": 30e-6,
    "cache_read_input_token_cost": 0.5e-6,
    "cache_creation_input_token_cost": 6.25e-6,
    "input_cost_per_token_above_272k_tokens": 10e-6,
    "output_cost_per_token_above_272k_tokens": 45e-6,
    "cache_read_input_token_cost_above_272k_tokens": 1e-6
  },
  "two-tiers": {
    "input_cost_per_token": 1e-6,
    "output_cost_per_token": 1e-6,
    "input_cost_per_token_above_32k_tokens": 2e-6,
    "input_cost_per_token_above_128k_tokens": 3e-6,
    "output_cost_per_token_above_128k_tokens": 4e-6
  }
}"#;

fn priced(table: &PriceTable, mut e: UsageEvent) -> f64 {
    table.price(&mut e);
    assert_eq!(e.cost_source, CostSource::Computed);
    e.cost_usd.expect("cost should be known")
}

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn prompt_at_or_below_threshold_pays_base_rates() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    for input in [1_000, 99_999, 100_000] {
        let mut e = ev("short-long");
        e.input = input;
        e.output = 1_000;
        approx(priced(&t, e), input as f64 * 0.1e-6 + 1_000.0 * 0.5e-6);
    }
}

#[test]
fn prompt_over_threshold_pays_long_rates_on_every_token() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("short-long");
    e.input = 100_001;
    e.output = 1_000;
    approx(priced(&t, e), 100_001.0 * 0.5e-6 + 1_000.0 * 2.5e-6);
}

#[test]
fn cache_reads_and_writes_count_toward_the_threshold() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("short-long");
    e.input = 1;
    e.cache_read = 60_000;
    e.cache_write_5m = 30_000;
    e.cache_write_1h = 10_000;
    e.output = 10;
    let long = 0.5e-6 + 60_000.0 * 0.05e-6 + 30_000.0 * 0.625e-6 + 10_000.0 * 1e-6 + 10.0 * 2.5e-6;
    approx(priced(&t, e.clone()), long);

    e.input = 0;
    let short = 60_000.0 * 0.01e-6 + 30_000.0 * 0.125e-6 + 10_000.0 * 0.2e-6 + 10.0 * 0.5e-6;
    approx(priced(&t, e), short);
}

#[test]
fn other_service_tier_keys_are_ignored() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("short-long");
    e.input = 200_000;
    e.output = 1;
    approx(priced(&t, e), 200_000.0 * 0.5e-6 + 2.5e-6);
}

#[test]
fn rate_missing_from_tier_falls_back_to_base_rate() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("partial-tier");
    e.input = 2_000;
    e.cache_read = 270_000;
    e.cache_write_5m = 1_000;
    e.output = 100;
    approx(
        priced(&t, e),
        2_000.0 * 10e-6 + 270_000.0 * 1e-6 + 1_000.0 * 6.25e-6 + 100.0 * 45e-6,
    );
}

#[test]
fn highest_crossed_tier_wins_per_component() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("two-tiers");
    e.input = 50_000;
    e.output = 10;
    approx(priced(&t, e.clone()), 50_000.0 * 2e-6 + 10.0 * 1e-6);

    e.input = 128_001;
    approx(priced(&t, e), 128_001.0 * 3e-6 + 10.0 * 4e-6);
}

#[test]
fn tier_change_changes_fingerprint() {
    let a = PriceTable::from_json_str(TIERED).unwrap();
    let b = PriceTable::from_json_str(&TIERED.replace(
        "\"input_cost_per_token_above_100k_tokens\": 0.5e-6",
        "\"input_cost_per_token_above_100k_tokens\": 0.6e-6",
    ))
    .unwrap();
    assert_ne!(a.fingerprint(), b.fingerprint());
}

fn per_token(t: &PriceTable, model: &str, prompt: u64) -> f64 {
    let mut e = ev(model);
    e.input = prompt;
    t.price(&mut e);
    e.cost_usd
        .unwrap_or_else(|| panic!("{model} should be priced"))
        / prompt as f64
}

#[test]
fn bundled_long_context_models_cost_more_per_token_over_the_threshold() {
    let t = PriceTable::bundled();
    for (model, threshold) in [
        ("claude-haiku-5-5", 100_000),
        ("gpt-5.5", 272_000),
        ("gpt-5.4", 272_000),
    ] {
        let under = per_token(&t, model, threshold - 1_000);
        let over = per_token(&t, model, threshold + 1_000);
        assert!(over > under, "{model}: {over} <= {under}");
    }
}

#[test]
fn bundled_claude_1m_models_scale_linearly() {
    let t = PriceTable::bundled();
    for model in ["claude-sonnet-4-6", "claude-opus-4-6", "claude-sonnet-5"] {
        let small = per_token(&t, model, 100_000);
        let large = per_token(&t, model, 900_000);
        assert!((small - large).abs() < 1e-15, "{model}: {small} != {large}");
    }
}

#[test]
fn price_flat_ignores_long_prompt_tiers() {
    let t = PriceTable::from_json_str(TIERED).unwrap();
    let mut e = ev("partial-tier");
    e.input = 5_000_000;

    let mut flat = e.clone();
    t.price_flat(&mut flat);
    approx(flat.cost_usd.unwrap(), 5_000_000.0 * 5e-6);
    assert_eq!(flat.cost_source, CostSource::Computed);

    t.price(&mut e);
    approx(e.cost_usd.unwrap(), 5_000_000.0 * 10e-6);
}

#[test]
fn override_without_tier_keys_drops_the_tier() {
    let dir = std::env::temp_dir().join(format!("aium-override-tier-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("override.json");
    std::fs::write(
        &path,
        r#"{"short-long": {"input_cost_per_token": 0.2e-6, "output_cost_per_token": 1e-6}}"#,
    )
    .unwrap();
    let t = PriceTable::from_json_str(TIERED)
        .unwrap()
        .with_overrides(&path)
        .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let mut e = ev("short-long");
    e.input = 200_000;
    approx(priced(&t, e), 200_000.0 * 0.2e-6);
}

#[derive(Debug, PartialEq)]
struct PerMillion {
    input: f64,
    cache_read: f64,
    write_5m: f64,
    output: f64,
}

fn per_million(t: &PriceTable, model: &str, prompt: u64) -> PerMillion {
    let cost = |set: &dyn Fn(&mut UsageEvent)| {
        let mut e = ev(model);
        set(&mut e);
        t.price(&mut e);
        let usd = e
            .cost_usd
            .unwrap_or_else(|| panic!("{model} should be priced"));
        usd / prompt as f64 * 1e6
    };
    let rounded = |usd: f64| (usd * 1e6).round() / 1e6;
    let input = cost(&|e| e.input = prompt);
    let input_and_output = cost(&|e| {
        e.input = prompt;
        e.output = prompt;
    });
    PerMillion {
        input: rounded(input),
        cache_read: rounded(cost(&|e| e.cache_read = prompt)),
        write_5m: rounded(cost(&|e| e.cache_write_5m = prompt)),
        output: rounded(input_and_output - input),
    }
}

#[test]
fn bundled_table_has_the_published_prices_of_current_models() {
    let t = PriceTable::bundled();
    for (model, prompt, input, cache_read, write_5m, output) in [
        ("claude-opus-5-6", 1_000, 4.0, 0.2, 5.0, 20.0),
        ("claude-sonnet-5-6", 1_000, 2.0, 0.1, 2.5, 10.0),
        ("claude-haiku-5-5", 1_000, 0.1, 0.01, 0.125, 0.5),
        ("claude-haiku-5-5", 101_000, 0.5, 0.05, 0.625, 2.5),
        ("gpt-6.3-astra", 1_000, 8.0, 0.4, 10.0, 40.0),
        ("gpt-6.3-astra", 273_000, 16.0, 0.8, 20.0, 60.0),
        ("gpt-6.2-astra", 1_000, 8.0, 0.4, 10.0, 40.0),
        ("gpt-6.2-astra", 273_000, 16.0, 0.8, 20.0, 60.0),
        ("gpt-6.2-sol", 1_000, 2.0, 0.1, 2.5, 10.0),
        ("gpt-6.2-sol", 273_000, 4.0, 0.2, 5.0, 15.0),
        ("gpt-5.6-sol", 1_000, 5.0, 0.5, 6.25, 30.0),
        ("gpt-5.6-sol", 273_000, 10.0, 1.0, 12.5, 45.0),
    ] {
        let published = PerMillion {
            input,
            cache_read,
            write_5m,
            output,
        };
        assert_eq!(
            per_million(&t, model, prompt),
            published,
            "{model} with a prompt of {prompt} tokens"
        );
    }
}

#[test]
fn bundled_table_has_the_published_one_hour_cache_write_prices() {
    let t = PriceTable::bundled();
    for (model, written, usd) in [
        ("claude-opus-5-6", 1_000_000, 8.0),
        ("claude-sonnet-5-6", 1_000_000, 4.0),
        ("claude-haiku-5-5", 100_000, 0.02),
        ("claude-haiku-5-5", 1_000_000, 1.0),
    ] {
        let mut e = ev(model);
        e.cache_write_1h = written;
        approx(priced(&t, e), usd);
    }
}

#[test]
fn bundled_table_prices_a_real_model() {
    let t = PriceTable::bundled();
    let mut e = ev("claude-opus-4-5");
    e.input = 1_000_000;
    t.price(&mut e);
    assert!(e.cost_usd.unwrap() > 0.0);
}

#[test]
fn cache_saving_is_the_gap_between_input_and_cache_read_rates() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    close(t.cache_saving("claude-x", 1_000_000), 2.7);
}

#[test]
fn cache_saving_is_zero_without_cache_reads_even_for_unknown_models() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    close(t.cache_saving("mystery", 0), 0.0);
}

#[test]
fn cache_saving_is_unknown_for_missing_model_or_cache_rate() {
    let t = PriceTable::from_json_str(TABLE).unwrap();
    assert_eq!(t.cache_saving("mystery", 10), None);
    assert_eq!(t.cache_saving("no-cache-model", 10), None);
}

#[test]
fn summary_attaches_cache_savings_and_flags_unpriced_models() {
    use aium_core::{Summary, Totals, attach_cache_savings};
    let t = PriceTable::from_json_str(TABLE).unwrap();
    let mut s = Summary::default();
    s.by_model.insert(
        "claude-x".into(),
        Totals {
            cache_read: 2_000_000,
            ..Totals::default()
        },
    );
    attach_cache_savings(&mut s, &t);
    assert!((s.cache_saved_usd - 5.4).abs() < 1e-9);
    assert!(!s.cache_saved_incomplete);
    s.by_model.insert(
        "mystery".into(),
        Totals {
            cache_read: 5,
            ..Totals::default()
        },
    );
    attach_cache_savings(&mut s, &t);
    assert!(s.cache_saved_incomplete);
    assert!((s.cache_saved_usd - 5.4).abs() < 1e-9);
}
