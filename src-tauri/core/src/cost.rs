//! How much was used and what it cost. The token counts always come from the server, never guessed.
//! A price that is unknown is written as unknown, not zero.

use crate::settings::{Part, Wire};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The usage of one request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    /// Input tokens read in full, from the cache, and written to the cache.
    pub fresh: u64,
    pub cached: u64,
    pub wrote: u64,
    pub wrote_long: u64,
    pub out: u64,
    /// Characters that were spoken aloud, and seconds of audio that were listened to.
    pub chars: u64,
    pub secs: f64,
    /// With a list of names to recognize, which is billed separately.
    pub names: bool,
    /// The cost stated by the server itself, for example OpenRouter.
    pub said: Option<f64>,
    /// The request was stopped before the server gave the numbers, so this is an estimate.
    pub guess: bool,
}

impl Used {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn tokens(&self) -> u64 {
        self.fresh + self.cached + self.wrote + self.wrote_long + self.out
    }

    /// Take the numbers from one chunk of the reply. Later ones are more complete.
    pub fn read(&mut self, wire: Wire, v: &Value) {
        let n = |v: &Value| v.as_u64();
        match wire {
            Wire::Messages => {
                for u in [&v["message"]["usage"], &v["usage"]] {
                    if let Some(x) = n(&u["input_tokens"]) {
                        self.fresh = x;
                    }
                    if let Some(x) = n(&u["cache_read_input_tokens"]) {
                        self.cached = x;
                    }
                    if let Some(all) = n(&u["cache_creation_input_tokens"]) {
                        let long = n(&u["cache_creation"]["ephemeral_1h_input_tokens"]);
                        self.wrote_long = long.unwrap_or(0).min(all);
                        self.wrote = all - self.wrote_long;
                    }
                    if let Some(x) = n(&u["output_tokens"]) {
                        self.out = self.out.max(x);
                    }
                }
            }
            Wire::Responses => {
                for u in [&v["response"]["usage"], &v["usage"]] {
                    let Some(all) = n(&u["input_tokens"]) else {
                        continue;
                    };
                    self.cached = n(&u["input_tokens_details"]["cached_tokens"]).unwrap_or(0);
                    self.fresh = all.saturating_sub(self.cached);
                    self.out = n(&u["output_tokens"]).unwrap_or(0);
                }
            }
            Wire::Ollama => {
                if let Some(x) = n(&v["prompt_eval_count"]) {
                    self.fresh = x;
                }
                if let Some(x) = n(&v["eval_count"]) {
                    self.out = x;
                }
            }
            _ => {
                for u in [&v["usage"], &v["x_groq"]["usage"]] {
                    let Some(all) = n(&u["prompt_tokens"]) else {
                        continue;
                    };
                    self.cached = n(&u["prompt_tokens_details"]["cached_tokens"]).unwrap_or(0);
                    self.fresh = all.saturating_sub(self.cached);
                    self.out = n(&u["completion_tokens"]).unwrap_or(0);
                    if let Some(c) = u["cost"].as_f64() {
                        self.said = Some(c);
                    }
                }
            }
        }
    }
}

/// Prices in dollars per million tokens, per million characters, or per hour of audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Price {
    pub fresh: f64,
    pub cached: f64,
    pub wrote: f64,
    pub wrote_long: f64,
    pub out: f64,
    pub chars: f64,
    pub hour: f64,
    /// Above this many input tokens, all prices are multiplied by this factor. Zero means none.
    pub over: u64,
    pub times: f64,
}

const fn talk(fresh: f64, cached: f64, out: f64) -> Price {
    Price {
        fresh,
        cached,
        // Those that do not charge for cache writes use the normal price.
        wrote: fresh,
        wrote_long: fresh,
        out,
        chars: 0.0,
        hour: 0.0,
        over: 0,
        times: 1.0,
    }
}

/// Claude charges 1.25 times for cache writes, and 2 times for the one-hour cache.
const fn claude(fresh: f64, cached: f64, out: f64) -> Price {
    Price {
        wrote: fresh * 1.25,
        wrote_long: fresh * 2.0,
        ..talk(fresh, cached, out)
    }
}

const fn speech(per_thousand: f64) -> Price {
    Price {
        chars: per_thousand * 1000.0,
        ..talk(0.0, 0.0, 0.0)
    }
}

const fn listen(hour: f64) -> Price {
    Price {
        hour,
        ..talk(0.0, 0.0, 0.0)
    }
}

/// Official prices of each provider as of 22 December 2026. Matched from the start of the model
/// name, and the longest one wins.
const PRICES: &[(&str, &str, Price)] = &[
    ("anthropic", "claude-fable-5-2", claude(8.0, 0.2, 40.0)),
    ("anthropic", "claude-fable-5-1", claude(10.0, 0.25, 50.0)),
    ("anthropic", "claude-fable-5", claude(10.0, 1.0, 50.0)),
    ("anthropic", "claude-opus-5-6", claude(4.0, 0.2, 20.0)),
    ("anthropic", "claude-opus-5-5", claude(4.0, 0.2, 20.0)),
    ("anthropic", "claude-opus-5", claude(5.0, 0.5, 25.0)),
    ("anthropic", "claude-opus-4", claude(5.0, 0.5, 25.0)),
    ("anthropic", "claude-sonnet-5-6", claude(2.0, 0.1, 10.0)),
    ("anthropic", "claude-sonnet-5-5", claude(2.0, 0.1, 10.0)),
    ("anthropic", "claude-sonnet-5", claude(2.0, 0.2, 10.0)),
    ("anthropic", "claude-sonnet-4", claude(3.0, 0.3, 15.0)),
    (
        "anthropic",
        "claude-haiku-5-5",
        Price {
            over: 100_000,
            times: 5.0,
            ..claude(0.1, 0.01, 0.5)
        },
    ),
    ("anthropic", "claude-haiku-4-5", claude(1.0, 0.1, 5.0)),
    ("openai", "gpt-6.3-astra", talk(8.0, 0.4, 40.0)),
    ("openai", "gpt-6.2-astra", talk(8.0, 0.4, 40.0)),
    ("openai", "gpt-6-astra", talk(10.0, 1.0, 50.0)),
    ("openai", "gpt-6.2-sol", talk(2.0, 0.1, 10.0)),
    ("openai", "gpt-6.1-sol", talk(2.0, 0.1, 10.0)),
    ("openai", "gpt-6-sol", talk(2.0, 0.2, 10.0)),
    ("openai", "gpt-6.1-terra", talk(1.0, 0.05, 5.0)),
    ("openai", "gpt-6-luna", talk(0.1, 0.01, 0.5)),
    ("openai", "gpt-5.6-sol", talk(5.0, 0.5, 30.0)),
    ("openai", "gpt-5.6-terra", talk(2.0, 0.2, 12.0)),
    ("openai", "gpt-5.6-luna", talk(0.2, 0.02, 1.2)),
    ("openai", "gpt-5.4-mini", talk(0.75, 0.075, 4.5)),
    ("openai", "gpt-5.4", talk(2.5, 0.25, 15.0)),
    ("openai", "gpt-4.1-mini", talk(0.4, 0.1, 1.6)),
    ("openai", "gpt-4.1", talk(2.0, 0.5, 8.0)),
    ("openai", "gpt-4o-mini-transcribe", listen(0.18)),
    ("openai", "gpt-4o-transcribe", listen(0.36)),
    ("openai", "gpt-transcribe", listen(0.27)),
    ("openai", "gpt-live-transcribe", listen(1.02)),
    ("openai", "whisper", listen(0.36)),
    ("openai", "tts-1-hd", speech(0.03)),
    ("openai", "tts-1", speech(0.015)),
    ("groq", "openai/gpt-oss-120b", talk(0.33, 0.17, 0.71)),
    ("cerebras", "gpt-oss-120b", talk(0.35, 0.35, 0.75)),
    ("elevenlabs", "eleven_flash", speech(0.04)),
    ("elevenlabs", "eleven_turbo", speech(0.04)),
    ("elevenlabs", "eleven_v4_turbo", speech(0.04)),
    ("elevenlabs", "eleven_multilingual", speech(0.08)),
    ("elevenlabs", "eleven_v3", speech(0.08)),
    ("elevenlabs", "eleven_v4", speech(0.08)),
    ("elevenlabs", "scribe_v2_realtime", listen(0.22)),
    ("elevenlabs", "scribe_v3_live", listen(0.22)),
    ("elevenlabs", "scribe", listen(0.2)),
    ("deepgram", "nova-3", listen(0.348)),
    ("deepgram", "flux", listen(0.468)),
];

/// The extra Scribe charge when app names are given.
pub const KEYTERMS_HOUR: f64 = 0.05;

/// Prices of other models from OpenRouter's public list, so even newly released models have a
/// price.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct List(pub BTreeMap<String, Price>);

impl List {
    pub fn parse(v: &Value) -> Self {
        let mut all = BTreeMap::new();
        for m in v["data"].as_array().into_iter().flatten() {
            let Some(id) = m["id"].as_str().filter(|i| !i.contains([':', '~'])) else {
                continue;
            };
            let p = &m["pricing"];
            let read = |k: &str| -> Option<f64> {
                let n = p[k].as_str()?.parse::<f64>().ok()? * 1e6;
                (n >= 0.0).then_some(n)
            };
            let (Some(fresh), Some(out)) = (read("prompt"), read("completion")) else {
                continue;
            };
            let over = &p["overrides"][0];
            let dear = over["prompt"].as_str().and_then(|s| s.parse::<f64>().ok());
            all.insert(
                id.to_string(),
                Price {
                    fresh,
                    out,
                    cached: read("input_cache_read").unwrap_or(fresh),
                    wrote: read("input_cache_write").unwrap_or(fresh),
                    wrote_long: read("input_cache_write_1h").unwrap_or(fresh),
                    chars: 0.0,
                    hour: 0.0,
                    over: over["min_prompt_tokens"].as_u64().unwrap_or(0),
                    times: dear.map_or(1.0, |d| if fresh > 0.0 { d * 1e6 / fresh } else { 1.0 }),
                },
            );
        }
        Self(all)
    }

    fn find(&self, provider: &str, model: &str) -> Option<Price> {
        let maker = match maker(provider) {
            "openrouter" => return self.0.get(model).copied(),
            "anthropic" => "anthropic",
            "openai" => "openai",
            "gemini" => "google",
            _ => return None,
        };
        // Claude writes versions with a dash, that list uses a dot.
        let same = |s: &str| s.replace(['.', '_'], "-").to_lowercase();
        let want = same(model.trim_start_matches("models/"));
        let mut best: Option<(&String, &Price)> = None;
        for (id, p) in &self.0 {
            let Some(name) = id.strip_prefix(maker).and_then(|n| n.strip_prefix('/')) else {
                continue;
            };
            let name = same(name);
            let fits = want == name || want.strip_prefix(&name).is_some_and(|r| r.starts_with('-'));
            if fits && best.is_none_or(|(b, _)| id.len() > b.len()) {
                best = Some((id, p));
            }
        }
        best.map(|b| *b.1)
    }
}

/// Someone signed in to these apps with an API key pays the maker's normal price.
fn maker(provider: &str) -> &str {
    match provider {
        "claude-code" => "anthropic",
        "codex" => "openai",
        p => p,
    }
}

/// Runs on the user's own Mac, so it is free.
pub fn is_local(provider: &str) -> bool {
    ["system", "ollama", "lmstudio", "whisper", "piper"].contains(&provider)
}

pub fn price(provider: &str, model: &str, list: &List) -> Option<Price> {
    if is_local(provider) {
        return Some(Price::default());
    }
    let own = PRICES
        .iter()
        .filter(|(p, m, _)| *p == maker(provider) && model.starts_with(m));
    let own = own.max_by_key(|(_, m, _)| m.len());
    // The continuously updated list wins if the exact name is in it.
    list.find(provider, model).or(own.map(|p| p.2))
}

/// Cost in dollars. `None` if the price is unknown.
pub fn cost(u: &Used, price: Option<Price>) -> Option<f64> {
    if u.said.is_some() {
        return u.said;
    }
    let p = price?;
    let input = u.fresh + u.cached + u.wrote + u.wrote_long;
    let times = if p.over > 0 && input > p.over {
        p.times
    } else {
        1.0
    };
    let each = [
        (u.fresh, p.fresh),
        (u.cached, p.cached),
        (u.wrote, p.wrote),
        (u.wrote_long, p.wrote_long),
        (u.out, p.out),
        (u.chars, p.chars),
    ];
    let tokens: f64 = each.iter().map(|(n, p)| *n as f64 * p / 1e6).sum();
    let hour = p.hour + if u.names { KEYTERMS_HOUR } else { 0.0 };
    Some(tokens * times + u.secs / 3600.0 * hour)
}

/// How much was saved because part was read from the cache.
fn saved(u: &Used, price: Option<Price>) -> f64 {
    let Some(p) = price else { return 0.0 };
    let cheaper = u.cached as f64 * (p.fresh - p.cached);
    let dearer =
        u.wrote as f64 * (p.wrote - p.fresh) + u.wrote_long as f64 * (p.wrote_long - p.fresh);
    (cheaper - dearer) / 1e6
}

/// One request. It contains only numbers, never speech or screen contents.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    /// Milliseconds since 1970.
    pub at: u64,
    pub part: Part,
    pub provider: String,
    pub model: String,
    #[serde(flatten)]
    pub used: Used,
    pub cost: Option<f64>,
    #[serde(default)]
    pub saved: f64,
    /// Its duration, in milliseconds.
    #[serde(default)]
    pub took: u64,
    #[serde(default)]
    pub failed: bool,
    /// The task number in the history.
    #[serde(default)]
    pub task: Option<u64>,
}

impl Record {
    pub fn new(at: u64, part: Part, provider: &str, model: &str, used: Used, list: &List) -> Self {
        let p = price(provider, model, list);
        Self {
            at,
            part,
            provider: provider.into(),
            model: model.into(),
            cost: cost(&used, p),
            saved: saved(&used, p),
            used,
            took: 0,
            failed: false,
            task: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sum {
    pub cost: f64,
    pub saved: f64,
    pub requests: u64,
    pub failed: u64,
    /// Requests whose price is unknown, and those whose numbers are only estimates.
    pub unpriced: u64,
    pub guessed: u64,
    pub fresh: u64,
    pub cached: u64,
    pub wrote: u64,
    pub out: u64,
    pub chars: u64,
    pub secs: f64,
    pub took: u64,
}

impl Sum {
    fn add(&mut self, r: &Record) {
        self.cost += r.cost.unwrap_or(0.0);
        self.saved += r.saved;
        self.requests += 1;
        self.failed += u64::from(r.failed);
        self.unpriced += u64::from(r.cost.is_none() && !r.used.is_empty());
        self.guessed += u64::from(r.used.guess);
        self.fresh += r.used.fresh;
        self.cached += r.used.cached;
        self.wrote += r.used.wrote + r.used.wrote_long;
        self.out += r.used.out;
        self.chars += r.used.chars;
        self.secs += r.used.secs;
        self.took += r.took;
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Day {
    /// The day number since 1970 in the user's time zone, and the hour if only a single day was
    /// requested.
    pub slot: i64,
    pub brain: f64,
    pub ear: f64,
    pub voice: f64,
    pub requests: u64,
    pub tokens: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub part: Part,
    pub provider: String,
    pub model: String,
    #[serde(flatten)]
    pub sum: Sum,
}

#[derive(Clone, Debug, Serialize)]
pub struct Task {
    pub id: u64,
    #[serde(flatten)]
    pub sum: Sum,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub total: Sum,
    /// The exact same period before, for comparison.
    pub before: Sum,
    pub days: Vec<Day>,
    pub models: Vec<Row>,
    pub tasks: Vec<Task>,
    /// The most recent ones, to be viewed one by one.
    pub latest: Vec<Record>,
}

/// A summary of the last `days` days. If only one day, it is split by hour. `shift`: the user's
/// time difference from UTC, in minutes.
pub fn report(all: &[Record], now: u64, days: i64, shift: i64) -> Report {
    let slot = |at: u64| {
        let minutes = at as i64 / 60_000 + shift;
        match days {
            1 => minutes.div_euclid(60),
            _ => minutes.div_euclid(1440),
        }
    };
    let day = |at: u64| (at as i64 / 60_000 + shift).div_euclid(1440);
    let first = day(now) - days + 1;
    let mut out = Report::default();
    let count = if days == 1 { 24 } else { days };
    let start = if days == 1 { day(now) * 24 } else { first };
    out.days = (0..count)
        .map(|i| Day {
            slot: start + i,
            ..Day::default()
        })
        .collect();
    let mut models: BTreeMap<(String, String, u8), Row> = BTreeMap::new();
    let mut tasks: BTreeMap<u64, Sum> = BTreeMap::new();
    for r in all {
        let d = day(r.at);
        if d < first {
            if d >= first - days {
                out.before.add(r);
            }
            continue;
        }
        out.total.add(r);
        if let Some(x) = usize::try_from(slot(r.at) - start)
            .ok()
            .and_then(|i| out.days.get_mut(i))
        {
            let cost = r.cost.unwrap_or(0.0);
            match r.part {
                Part::Brain => x.brain += cost,
                Part::Ear => x.ear += cost,
                Part::Voice => x.voice += cost,
            }
            x.requests += 1;
            x.tokens += r.used.tokens();
        }
        let key = (r.provider.clone(), r.model.clone(), r.part as u8);
        let row = models.entry(key).or_insert_with(|| Row {
            part: r.part,
            provider: r.provider.clone(),
            model: r.model.clone(),
            sum: Sum::default(),
        });
        row.sum.add(r);
        if let Some(id) = r.task {
            tasks.entry(id).or_default().add(r);
        }
    }
    out.models = models.into_values().collect();
    out.models.sort_by(|a, b| {
        let by = b.sum.cost.total_cmp(&a.sum.cost);
        by.then(b.sum.requests.cmp(&a.sum.requests))
    });
    out.tasks = tasks
        .into_iter()
        .map(|(id, sum)| Task { id, sum })
        .collect();
    out.tasks.sort_by(|a, b| b.sum.cost.total_cmp(&a.sum.cost));
    out.tasks.truncate(12);
    out.latest = all.iter().rev().take(60).cloned().collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn near(a: Option<f64>, b: f64) {
        assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} is not {b}");
    }

    #[test]
    fn every_provider_tells_its_usage_differently() {
        let mut u = Used::default();
        u.read(Wire::Messages, &json!({"type": "message_start", "message": {"usage": {
            "input_tokens": 100, "cache_read_input_tokens": 9000, "cache_creation_input_tokens": 500, "output_tokens": 1}}}));
        u.read(
            Wire::Messages,
            &json!({"type": "message_delta", "usage": {"output_tokens": 250}}),
        );
        assert_eq!(
            (u.fresh, u.cached, u.wrote, u.out, u.tokens()),
            (100, 9000, 500, 250, 9850)
        );
        // (100*4 + 9000*0.2 + 500*5 + 250*20) / 1e6
        near(
            cost(&u, price("anthropic", "claude-opus-5-6", &List::default())),
            0.0097,
        );

        let mut u = Used::default();
        u.read(Wire::Responses, &json!({"type": "response.completed", "response": {"usage": {
            "input_tokens": 1000, "input_tokens_details": {"cached_tokens": 800}, "output_tokens": 50}}}));
        assert_eq!((u.fresh, u.cached, u.out), (200, 800, 50));

        let mut u = Used::default();
        u.read(Wire::Chat, &json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "cost": 0.0123}}));
        near(cost(&u, None), 0.0123);
        let mut u = Used::default();
        u.read(
            Wire::Ollama,
            &json!({"done": true, "prompt_eval_count": 7, "eval_count": 3}),
        );
        near(cost(&u, price("ollama", "apa saja", &List::default())), 0.0);
    }

    #[test]
    fn unknown_prices_are_never_called_free() {
        let u = Used {
            fresh: 1000,
            ..Used::default()
        };
        assert_eq!(
            cost(&u, price("custom", "model-ku", &List::default())),
            None
        );
        let r = Record::new(0, Part::Brain, "custom", "model-ku", u, &List::default());
        let rep = report(&[r], 1000, 7, 420);
        assert_eq!((rep.total.unpriced, rep.total.cost), (1, 0.0));
    }

    #[test]
    fn speech_and_listening_are_priced_too() {
        let none = List::default();
        let said = Used {
            chars: 500,
            ..Used::default()
        };
        near(
            cost(&said, price("elevenlabs", "eleven_v4_turbo", &none)),
            0.02,
        );
        near(cost(&said, price("elevenlabs", "eleven_v4", &none)), 0.04);
        let heard = Used {
            secs: 1800.0,
            ..Used::default()
        };
        near(
            cost(&heard, price("elevenlabs", "scribe_v3_live", &none)),
            0.11,
        );
        // Long prompts on Haiku are five times more expensive.
        let long = Used {
            fresh: 200_000,
            ..Used::default()
        };
        near(
            cost(&long, price("anthropic", "claude-haiku-5-5", &none)),
            0.1,
        );
    }

    #[test]
    fn the_public_list_covers_models_that_are_not_out_yet() {
        let l = List::parse(&json!({"data": [
            {"id": "anthropic/claude-opus-7", "pricing": {"prompt": "0.000003", "completion": "0.000015", "input_cache_read": "0.0000001"}},
            {"id": "anthropic/claude-opus-7:batch", "pricing": {"prompt": "0.000001", "completion": "0.000001"}},
            {"id": "google/gemini-3.8-flash", "pricing": {"prompt": "0.000000825", "completion": "0.000004125"}},
            {"id": "openrouter/auto", "pricing": {"prompt": "-1", "completion": "-1"}},
        ]}));
        assert_eq!(l.0.len(), 2);
        let p = price("anthropic", "claude-opus-7-20270101", &l).unwrap();
        assert!((p.fresh - 3.0).abs() < 1e-9 && (p.cached - 0.1).abs() < 1e-9);
        assert!(price("gemini", "models/gemini-3.8-flash", &l).is_some());
        assert!(price("gemini", "gemini-9", &l).is_none());
        // The built-in ones remain even if the list has never been downloaded.
        assert!(price("anthropic", "claude-sonnet-5-6", &l).is_some());
    }

    #[test]
    fn a_report_follows_the_users_own_days() {
        const HOUR: u64 = 3_600_000;
        let one = |at: u64, part, cost: f64| Record {
            cost: Some(cost),
            task: Some(9),
            ..Record::new(
                at,
                part,
                "anthropic",
                "claude-opus-5-6",
                Used::default(),
                &List::default(),
            )
        };
        // 18:00 UTC is already tomorrow in Jakarta.
        let base = 20_000 * 24 * HOUR;
        let all = [
            one(base - 9 * 24 * HOUR, Part::Brain, 5.0),
            one(base + 10 * HOUR, Part::Brain, 1.0),
            one(base + 18 * HOUR, Part::Voice, 0.25),
            one(base + 19 * HOUR, Part::Ear, 0.5),
        ];
        let r = report(&all, base + 20 * HOUR, 7, 420);
        assert_eq!(r.days.len(), 7);
        assert_eq!(
            (r.days[5].brain, r.days[6].voice, r.days[6].ear),
            (1.0, 0.25, 0.5)
        );
        assert_eq!(
            (r.total.cost, r.total.requests, r.before.cost),
            (1.75, 3, 5.0)
        );
        assert_eq!(
            (r.tasks.len(), r.tasks[0].sum.requests, r.models.len()),
            (1, 3, 3)
        );
        let r = report(&all, base + 20 * HOUR, 1, 420);
        assert_eq!(
            (r.days.len(), r.days[1].voice, r.days[2].ear),
            (24, 0.25, 0.5)
        );
    }
}
