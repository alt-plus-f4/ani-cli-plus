//! Episode lists for every provider, the details file next to them (number, filler, title) and the
//! next / previous episode logic.

use crate::config::cfg;
use crate::model::{prov_of, Ep};
use crate::util::{self, fresh, same_ep};
use std::path::{Path, PathBuf};

pub fn read_list(f: &Path) -> Vec<Ep> {
    util::lines(f)
        .iter()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let k = p.next()?.to_string();
            let n = p.next().unwrap_or(&k).to_string();
            (!k.is_empty()).then_some(Ep { key: k, num: n })
        })
        .collect()
}

pub fn meta_file(id: &str) -> PathBuf {
    cfg().c(&format!("eps/{id}.meta"))
}

/// (number, filler, title) rows of the details file
pub fn meta(id: &str) -> Vec<(String, bool, String)> {
    util::lines(&meta_file(id))
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (!f[0].is_empty()).then(|| (f[0].to_string(), f.get(1) == Some(&"1"), f.get(2).unwrap_or(&"").to_string()))
        })
        .collect()
}

pub fn is_filler(id: &str, ep: &str) -> bool {
    meta(id).iter().any(|(n, f, _)| *f && same_ep(n, ep))
}

/// " · filler" after an episode number, nothing for canon
pub fn filler_note(id: &str, ep: &str) -> &'static str {
    if is_filler(id, ep) {
        " · filler"
    } else {
        ""
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// the cache when it is younger than 10 minutes
    Normal,
    /// continue watching only needs the next number: a list up to 6 hours old will do
    Stale,
    /// always ask the provider
    Fresh,
}

fn provider_episodes(id: &str, refresh: bool, title: &str) -> Vec<Ep> {
    match prov_of(id) {
        "miruro" => crate::miruro::episodes(id, refresh, title),
        "cine" => crate::cine::episodes(id, refresh),
        _ => crate::hianime::episodes(id, refresh, 10.0),
    }
}

/// the episode list of any show. A refresh that fails or comes back empty never wipes out a list we already had
pub fn list(id: &str, mode: Mode, title: &str) -> Option<Vec<Ep>> {
    let f = cfg().c(&format!("eps/{id}"));
    if mode == Mode::Stale && fresh(&f, 360) && meta_file(id).exists() {
        return Some(read_list(&f));
    }
    let out = provider_episodes(id, mode == Mode::Fresh, title);
    if out.is_empty() {
        let old = read_list(&f);
        return (!old.is_empty()).then_some(old);
    }
    Some(out)
}

pub fn nums(eps: &[Ep]) -> Vec<String> {
    eps.iter().map(|e| e.num.clone()).collect()
}

/// filler skip: one switch shared with mpv (ani.lua keeps auto_skip / auto_next / skip_filler in this file).
/// ANI_CLI_SKIP_FILLER=1/0 overrides it for one run
pub fn skip_filler_on() -> bool {
    match crate::config::var("ANI_CLI_SKIP_FILLER").as_deref() {
        Some("1") => return true,
        Some("0") => return false,
        _ => {}
    }
    util::lines(&cfg().auto_state).iter().any(|l| l.starts_with("skip_filler=1"))
}

pub fn skip_filler_set(on: bool) {
    let f = &cfg().auto_state;
    let mut l: Vec<String> = util::lines(f).into_iter().filter(|l| !l.starts_with("skip_filler=")).collect();
    l.push(format!("skip_filler={}", on as u8));
    util::write_atomic(f, &(l.join("\n") + "\n"));
}

/// the episode after (or before) `ep` in `list`, passing over filler while filler skip is on. None at the end.
/// "0" that is not in the list = nothing watched yet (a movie that was opened but not finished): the first episode
pub fn neighbour(id: &str, list: &[String], ep: &str, prev: bool) -> Option<String> {
    let fl: Vec<String> = if skip_filler_on() { meta(id).into_iter().filter(|m| m.1).map(|m| m.0).collect() } else { Vec::new() };
    let ok = |e: &String| !fl.iter().any(|f| same_ep(f, e));
    let at = list.iter().position(|e| same_ep(e, ep));
    match at {
        None if ep == "0" && !prev => list.iter().find(|e| ok(e)).cloned(),
        None => None,
        Some(i) if prev => list[..i].iter().rev().find(|e| ok(e)).cloned(),
        Some(i) => list[i + 1..].iter().find(|e| ok(e)).cloned(),
    }
}

/// "S1E2" for episode number `ep` of series `id`, "" for anything else
pub fn se_label(id: &str, ep: &str) -> String {
    util::lines(&cfg().c(&format!("eps/{id}.se")))
        .iter()
        .find_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 3 && f[0] == ep).then(|| format!("S{}E{}", f[1], f[2]))
        })
        .unwrap_or_default()
}

/// (season, episode) of series episode number `ep`
pub fn se_of(id: &str, ep: &str) -> Option<(String, String)> {
    util::lines(&cfg().c(&format!("eps/{id}.se"))).iter().find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        (f.len() >= 3 && f[0] == ep).then(|| (f[1].to_string(), f[2].to_string()))
    })
}
