//! Which source is fastest. Every stream search reports, per source, how it went (a working stream after how many
//! ms, "doesn't have it", or an error); those samples rank the sources for the next search, so the one that has lately
//! been quickest with a good copy is asked first and wins close calls. A title also remembers the streams that worked
//! for it: the next play of it probes those first and starts at once when they still answer. `ani --prewarm` fills
//! that memory for the top and newest movies and series ahead of time.
//!
//! Files (cache dir): `sources.tsv` (`name ok miss fail ms height last`), `best.tsv` (`key time source json`).

use crate::config::{cfg, var, var_or};
use crate::util::{self, write_atomic};
use serde_json::{json, Value};
use std::sync::Mutex;

/// one source's record
#[derive(Clone, Debug, Default)]
pub struct Stat {
    pub name: String,
    pub ok: u32,
    pub miss: u32,
    pub fail: u32,
    /// time to a working stream, moving average (ms)
    pub ms: f64,
    /// the best height it played lately (0 = unknown)
    pub height: u32,
    pub last: u64,
}

/// how one search went for one source
pub enum Outcome {
    /// a stream that works, after this many ms, of this height (0 = unknown)
    Ok(u64, u32),
    /// it doesn't have the title
    Miss,
    /// an error, a block, or no answer
    Fail,
    /// still asking when another stream won after this many ms: says only that it is at least that slow
    Slower(u64),
}

static LOCK: Mutex<()> = Mutex::new(());

fn stats_file() -> std::path::PathBuf {
    cfg().hist_dir.join("sources.tsv")
}

pub fn stats() -> Vec<Stat> {
    util::lines(&stats_file())
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let n = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            (!f.first()?.is_empty()).then(|| Stat { name: f[0].into(), ok: n(1) as u32, miss: n(2) as u32, fail: n(3) as u32, ms: n(4), height: n(5) as u32, last: n(6) as u64 })
        })
        .collect()
}

fn save(all: &[Stat]) {
    let t: String = all.iter().map(|s| format!("{}\t{}\t{}\t{}\t{:.0}\t{}\t{}\n", s.name, s.ok, s.miss, s.fail, s.ms, s.height, s.last)).collect();
    write_atomic(&stats_file(), &t);
}

/// counts older than this many samples fade (halved), so a source that broke or got fixed moves within days
const WINDOW: u32 = 40;
/// weight of a new time sample in the moving average
const ALPHA: f64 = 0.3;

/// records the outcomes of one search (source name → outcome)
pub fn record(samples: &[(String, Outcome)]) {
    if samples.is_empty() || var("ANI_CLI_NO_STATS").is_some() {
        return;
    }
    let _g = LOCK.lock();
    let mut all = stats();
    for (name, o) in samples {
        let i = match all.iter().position(|s| &s.name == name) {
            Some(i) => i,
            None => {
                all.push(Stat { name: name.clone(), ..Default::default() });
                all.len() - 1
            }
        };
        let s = &mut all[i];
        match o {
            Outcome::Ok(ms, h) => {
                s.ok += 1;
                s.ms = if s.ok == 1 || s.ms == 0.0 { *ms as f64 } else { s.ms * (1.0 - ALPHA) + *ms as f64 * ALPHA };
                if *h > 0 {
                    s.height = *h;
                }
            }
            Outcome::Miss => s.miss += 1,
            Outcome::Fail => s.fail += 1,
            // a lower bound: only raises the average, and only as much as one sample would
            Outcome::Slower(ms) if (*ms as f64) > s.ms && s.ok > 0 => s.ms = s.ms * (1.0 - ALPHA) + *ms as f64 * ALPHA,
            Outcome::Slower(_) => continue,
        }
        s.last = util::now();
        if s.ok + s.miss + s.fail > WINDOW {
            s.ok = s.ok.div_ceil(2);
            s.miss /= 2;
            s.fail /= 2;
        }
    }
    save(&all);
}

/// the cost of asking a source first, in ms (lower is better): its usual time to a working stream, plus a penalty for
/// failing, for missing titles, and for a copy below 1080p (a 720p stream that starts 300 ms sooner should not beat a
/// 1080p one). None until it has a few samples
pub fn score(s: &Stat) -> Option<f64> {
    let n = (s.ok + s.miss + s.fail) as f64;
    if n < 3.0 || s.ok == 0 {
        return (n >= 3.0).then_some(f64::MAX / 4.0);
    }
    let fail = s.fail as f64 / n;
    let miss = s.miss as f64 / n;
    let low = if s.height > 0 && s.height < 1080 { (1080 - s.height) as f64 * 4.0 } else { 0.0 };
    Some(s.ms + fail * 6000.0 + miss * 1500.0 + low + bias(&s.name))
}

/// a fixed handicap (ms) for what speed doesn't show: a11 serves whole remux files (tens of GB, 4K at 60 Mbps, no
/// subtitles), quick to answer but heavy to play, so it stays the fallback unless the others keep failing
fn bias(name: &str) -> f64 {
    match name {
        "a11" => 2500.0,
        // MovieBox mp4 files: whole files, no subtitles
        "rive/arcturus" => 1200.0,
        _ => 0.0,
    }
}

/// `names` reordered by measured speed: sources with enough samples by score, those without keep their place among
/// them (the configured order is the prior). ANI_CLI_SOURCE_ORDER=fixed keeps the configured order
pub fn rank(names: &[String]) -> Vec<String> {
    if var_or("ANI_CLI_SOURCE_ORDER", "fastest") == "fixed" {
        return names.to_vec();
    }
    let all = stats();
    // a source without samples counts as its configured position allows: 600 ms, then 150 ms more per place
    let mut l: Vec<(f64, usize, String)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let sc = all.iter().find(|s| &s.name == n).and_then(score).unwrap_or(600.0 + i as f64 * 150.0);
            (sc, i, n.clone())
        })
        .collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    l.into_iter().map(|x| x.2).collect()
}

// ----- per-title memory -----------------------------------------------------------------------------------------------

fn best_file() -> std::path::PathBuf {
    cfg().c("best.tsv")
}

/// how long remembered stream urls are tried first (minutes; their tokens run out). The source name itself is kept
/// for BEST_DAYS
pub fn url_ttl() -> u64 {
    var_or("ANI_CLI_SOURCE_CACHE_TTL", "360").parse().unwrap_or(360)
}
const BEST_DAYS: u64 = 30;

/// what is remembered for one title + episode: when, which source won, and the streams that worked (json array of
/// {name, quality, url, referer, ua, opts}) with the subtitles they came with ([[lang, url]])
#[derive(Clone, Debug, Default)]
pub struct Best {
    pub at: u64,
    pub source: String,
    pub cands: Vec<Value>,
    pub subs: Vec<(String, String)>,
}

pub fn key(id: &str, ep: &str) -> String {
    format!("{id}:{ep}")
}

pub fn best(key: &str) -> Option<Best> {
    let now = util::now();
    util::lines(&best_file()).iter().rev().find_map(|l| {
        let mut p = l.splitn(4, '\t');
        if p.next()? != key {
            return None;
        }
        let at: u64 = p.next()?.parse().ok()?;
        if now.saturating_sub(at) > BEST_DAYS * 86400 {
            return None;
        }
        let source = p.next()?.to_string();
        let v: Value = serde_json::from_str(p.next().unwrap_or("{}")).unwrap_or(Value::Null);
        let fresh = now.saturating_sub(at) < url_ttl() * 60;
        let cands = if fresh { v["cands"].as_array().cloned().unwrap_or_default() } else { Vec::new() };
        let subs = if fresh {
            v["subs"].as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_str()?.to_string(), x[1].as_str()?.to_string()))).collect()
        } else {
            Vec::new()
        };
        Some(Best { at, source, cands, subs })
    })
}

/// remembers what worked for a title (newest line wins; the file is trimmed to the last 2000 titles)
pub fn remember(key: &str, source: &str, cands: &[Value], subs: &[(String, String)]) {
    if var("ANI_CLI_NO_STATS").is_some() {
        return;
    }
    let _g = LOCK.lock();
    let v = json!({ "cands": cands, "subs": subs.iter().map(|(l, u)| json!([l, u])).collect::<Vec<_>>() });
    let line = format!("{key}\t{}\t{source}\t{v}", util::now());
    let mut l: Vec<String> = util::lines(&best_file()).into_iter().filter(|x| !x.starts_with(&format!("{key}\t"))).collect();
    l.push(line);
    let skip = l.len().saturating_sub(2000);
    write_atomic(&best_file(), &(l[skip..].join("\n") + "\n"));
}

/// forgets the remembered streams of a title (they failed in the player), keeping the source name
pub fn forget_urls(key: &str) {
    if let Some(b) = best(key) {
        remember(key, &b.source, &[], &[]);
    }
}

// ----- the table -------------------------------------------------------------------------------------------------------

fn ago(t: u64) -> String {
    if t == 0 {
        return "never".into();
    }
    let s = util::now().saturating_sub(t);
    match s {
        0..=89 => "just now".into(),
        90..=5399 => format!("{} min ago", s / 60),
        5400..=129_599 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86400),
    }
}

/// the sources in the order the next search asks them, with what is known about each
pub fn table(names: &[String]) -> Vec<(String, Option<Stat>, Option<f64>)> {
    let all = stats();
    rank(names)
        .into_iter()
        .map(|n| {
            let s = all.iter().find(|s| s.name == n).cloned();
            let sc = s.as_ref().and_then(score);
            (n, s, sc)
        })
        .collect()
}

pub fn print_table(title: &str, names: &[String]) {
    println!("\x1b[1m{title}\x1b[0m  (asked in this order; fastest reliable first)");
    println!("  {:<16} {:>8} {:>6} {:>6} {:>6} {:>7}  {}", "source", "avg", "ok", "miss", "fail", "quality", "last used");
    for (i, (n, s, sc)) in table(names).iter().enumerate() {
        let s = s.clone().unwrap_or_default();
        let avg = if s.ok > 0 { format!("{:.1}s", s.ms / 1000.0) } else { "-".into() };
        let q = if s.height > 0 { format!("{}p", s.height) } else { "-".into() };
        let mark = match sc {
            Some(x) if *x >= f64::MAX / 8.0 => "\x1b[31m✗\x1b[0m",
            Some(_) => "\x1b[32m✓\x1b[0m",
            None => "\x1b[33m·\x1b[0m",
        };
        println!("{mark} {:<16} {avg:>8} {:>6} {:>6} {:>6} {q:>7}  {}{}", n, s.ok, s.miss, s.fail, ago(s.last), if i == 0 { "  ← first" } else { "" });
    }
}

pub fn table_json(names: &[String]) -> Value {
    Value::Array(
        table(names)
            .into_iter()
            .map(|(n, s, sc)| {
                let s = s.unwrap_or_default();
                json!({ "name": n, "ok": s.ok, "miss": s.miss, "fail": s.fail, "ms": s.ms.round(), "height": s.height, "last": s.last,
                        "score": sc.filter(|x| *x < f64::MAX / 8.0).map(|x| x.round()) })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{score, Stat};

    fn st(name: &str, ok: u32, miss: u32, fail: u32, ms: f64, h: u32) -> Stat {
        Stat { name: name.into(), ok, miss, fail, ms, height: h, last: 0 }
    }

    #[test]
    fn too_few_samples_keep_the_configured_order() {
        assert_eq!(score(&st("x", 1, 0, 0, 100.0, 1080)), None);
    }

    #[test]
    fn a_source_that_never_works_goes_last() {
        assert!(score(&st("cno", 0, 4, 0, 0.0, 0)).unwrap() > 1e9);
    }

    #[test]
    fn a_fast_720p_copy_does_not_beat_a_slightly_slower_1080p_one() {
        let vix = score(&st("vix", 5, 0, 0, 700.0, 720)).unwrap();
        let vidly = score(&st("vidly", 5, 0, 0, 1000.0, 1080)).unwrap();
        assert!(vidly < vix, "{vidly} {vix}");
    }

    #[test]
    fn failures_cost_more_than_misses() {
        let a = score(&st("a", 6, 4, 0, 800.0, 1080)).unwrap();
        let b = score(&st("b", 6, 0, 4, 800.0, 1080)).unwrap();
        assert!(a < b);
    }

    #[test]
    fn remux_host_stays_behind_an_equally_fast_stream() {
        assert!(score(&st("a11", 5, 0, 0, 900.0, 1080)).unwrap() > score(&st("vidly", 5, 0, 0, 900.0, 1080)).unwrap());
    }
}
