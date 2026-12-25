use crate::{CostSource, UsageEvent};
use std::collections::HashMap;
use std::path::Path;

const BUNDLED: &str = include_str!("../data/litellm_prices.json");

const INPUT: &str = "input_cost_per_token";
const OUTPUT: &str = "output_cost_per_token";
const CACHE_READ: &str = "cache_read_input_token_cost";
const CACHE_WRITE_5M: &str = "cache_creation_input_token_cost";
const CACHE_WRITE_1H: &str = "cache_creation_input_token_cost_above_1hr";

#[derive(Clone, Debug, Default)]
struct Rates {
    input: Option<f64>,
    output: Option<f64>,
    cache_read: Option<f64>,
    cache_write_5m: Option<f64>,
    cache_write_1h: Option<f64>,
}

impl Rates {
    fn slot(&mut self, key: &str) -> Option<&mut Option<f64>> {
        match key {
            INPUT => Some(&mut self.input),
            OUTPUT => Some(&mut self.output),
            CACHE_READ => Some(&mut self.cache_read),
            CACHE_WRITE_5M => Some(&mut self.cache_write_5m),
            CACHE_WRITE_1H => Some(&mut self.cache_write_1h),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Tier {
    above: u64,
    rates: Rates,
}

#[derive(Clone, Debug, Default)]
struct Prices {
    base: Rates,
    tiers: Vec<Tier>,
}

#[derive(Clone, Debug, Default)]
pub struct PriceTable {
    models: HashMap<String, Prices>,
}

fn tier_key(key: &str) -> Option<(&str, u64)> {
    let (base, size) = key.strip_suffix("_tokens")?.rsplit_once("_above_")?;
    let tokens = match size.strip_suffix('k') {
        Some(k) => k.parse::<u64>().ok()?.checked_mul(1000)?,
        None => size.parse().ok()?,
    };
    Some((base, tokens))
}

fn prices_of(v: &serde_json::Value) -> Prices {
    let mut prices = Prices::default();
    let Some(obj) = v.as_object() else {
        return prices;
    };
    for (key, value) in obj {
        let Some(rate) = value.as_f64() else {
            continue;
        };
        if let Some(slot) = prices.base.slot(key) {
            *slot = Some(rate);
            continue;
        }
        let Some((base, above)) = tier_key(key) else {
            continue;
        };
        let mut rates = Rates::default();
        let Some(slot) = rates.slot(base) else {
            continue;
        };
        *slot = Some(rate);
        match prices.tiers.iter_mut().find(|t| t.above == above) {
            Some(tier) => {
                if let Some(slot) = tier.rates.slot(base) {
                    *slot = Some(rate);
                }
            }
            None => prices.tiers.push(Tier { above, rates }),
        }
    }
    prices.tiers.sort_by_key(|t| t.above);
    prices
}

fn parse(json: &str) -> Result<HashMap<String, Prices>, serde_json::Error> {
    let root: serde_json::Value = serde_json::from_str(json)?;
    let mut models = HashMap::new();
    if let Some(obj) = root.as_object() {
        for (name, v) in obj {
            models.insert(name.clone(), prices_of(v));
        }
    }
    Ok(models)
}

impl Prices {
    fn rate(&self, prompt: u64, pick: fn(&Rates) -> Option<f64>) -> Option<f64> {
        self.tiers
            .iter()
            .rev()
            .filter(|t| prompt > t.above)
            .find_map(|t| pick(&t.rates))
            .or_else(|| pick(&self.base))
    }
}

impl PriceTable {
    pub fn from_json_str(json: &str) -> Result<PriceTable, serde_json::Error> {
        Ok(PriceTable {
            models: parse(json)?,
        })
    }

    pub fn bundled() -> PriceTable {
        Self::from_json_str(BUNDLED).expect("bundled price table is valid JSON")
    }

    pub fn with_overrides(mut self, path: &Path) -> Result<PriceTable, Box<dyn std::error::Error>> {
        let text = std::fs::read_to_string(path)?;
        self.models.extend(parse(&text)?);
        Ok(self)
    }

    pub fn fingerprint(&self) -> String {
        let mut names: Vec<&String> = self.models.keys().collect();
        names.sort();
        let mut h: u64 = 0xcbf29ce484222325;
        for name in names {
            for b in format!("{name}={:?};", self.models[name]).bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
        }
        format!("{h:016x}")
    }

    fn lookup(&self, model: &str) -> Option<&Prices> {
        self.models
            .get(model)
            .or_else(|| model.rsplit('/').next().and_then(|m| self.models.get(m)))
    }

    pub fn cache_saving(&self, model: &str, cache_read: u64) -> Option<f64> {
        if cache_read == 0 {
            return Some(0.0);
        }
        let prices = self.lookup(model)?;
        let input = prices.rate(0, |r| r.input)?;
        let cached = prices.rate(0, |r| r.cache_read)?;
        Some(cache_read as f64 * (input - cached).max(0.0))
    }

    pub fn price(&self, ev: &mut UsageEvent) {
        self.price_with(ev, true);
    }

    pub fn price_flat(&self, ev: &mut UsageEvent) {
        self.price_with(ev, false);
    }

    fn price_with(&self, ev: &mut UsageEvent, long_prompts: bool) {
        if ev.cost_source != CostSource::Unknown || ev.cost_usd.is_some() {
            return;
        }
        let Some(p) = self.lookup(&ev.model) else {
            return;
        };
        let prompt = if long_prompts {
            ev.input
                .saturating_add(ev.cache_read)
                .saturating_add(ev.cache_write_5m)
                .saturating_add(ev.cache_write_1h)
        } else {
            0
        };
        let parts = [
            (ev.input, p.rate(prompt, |r| r.input)),
            (ev.output, p.rate(prompt, |r| r.output)),
            (ev.cache_read, p.rate(prompt, |r| r.cache_read)),
            (ev.cache_write_5m, p.rate(prompt, |r| r.cache_write_5m)),
            (ev.cache_write_1h, p.rate(prompt, |r| r.cache_write_1h)),
        ];
        let mut total = 0.0;
        for (tokens, price) in parts {
            if tokens == 0 {
                continue;
            }
            match price {
                Some(rate) => total += tokens as f64 * rate,
                None => return,
            }
        }
        ev.cost_usd = Some(total);
        ev.cost_source = CostSource::Computed;
    }
}
