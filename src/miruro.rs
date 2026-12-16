//! Miruro (the default anime provider). The site's SvelteKit data endpoints (<page>/__data.json) answer in the
//! "devalue" format: one flat array where every value is an index into it.

use crate::config::{cfg, var_or};
use crate::http;
use crate::model::{parse_master, Alt, Ep, Row, Stream, SubCand};
use crate::util::{self, fresh, hash_of, write_atomic};
use serde_json::{Map, Value};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SPECIAL: &[&str] = &["Date", "Set", "Map", "RegExp", "BigInt", "Object", "null", "Reduced", "Symbol", "Error", "URL", "URLSearchParams"];

/// devalue -> plain json (the flat array `a`, value 0 is the root)
pub fn devalue(a: &Value) -> Value {
    fn r(a: &[Value], i: &Value, depth: u32) -> Value {
        let Some(n) = i.as_i64() else { return i.clone() };
        if n < 0 || depth > 200 {
            return Value::Null;
        }
        let Some(v) = a.get(n as usize) else { return Value::Null };
        match v {
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), r(a, x, depth + 1))).collect::<Map<_, _>>()),
            Value::Array(arr) => {
                if arr.first().and_then(Value::as_str).map(|s| SPECIAL.contains(&s)).unwrap_or(false) {
                    v.clone()
                } else {
                    Value::Array(arr.iter().map(|x| r(a, x, depth + 1)).collect())
                }
            }
            other => other.clone(),
        }
    }
    match a.as_array() {
        Some(arr) => r(arr, &Value::from(0), 0),
        None => Value::Null,
    }
}

/// GET with retries (the host now and then answers with an empty page)
fn mget(url: &str) -> Option<String> {
    for i in 0..3 {
        if let Some(b) = http::get(url).timeout(30.0).text() {
            return Some(b);
        }
        if i < 2 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    None
}

// ----- the id map: anilist id, miruro show id, slug, mal id ------------------------------------------------------

fn map_file() -> std::path::PathBuf {
    cfg().c("miruro-map")
}

fn map_row(al: &str) -> Option<[String; 4]> {
    util::lines(&map_file()).into_iter().find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        (f.first() == Some(&al)).then(|| [0, 1, 2, 3].map(|i| f.get(i).unwrap_or(&"").to_string()))
    })
}

/// merges rows into the map; a known slug survives an empty one
fn map_add(new: &[[String; 4]]) {
    if new.is_empty() {
        return;
    }
    let mut order: Vec<String> = Vec::new();
    let mut rows: std::collections::HashMap<String, [String; 4]> = Default::default();
    let old: Vec<[String; 4]> = util::lines(&map_file())
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 2).then(|| [0, 1, 2, 3].map(|i| f.get(i).unwrap_or(&"").to_string()))
        })
        .collect();
    for mut r in old.into_iter().chain(new.iter().cloned()) {
        let k = r[0].clone();
        if let Some(prev) = rows.get(&k) {
            if r[2].is_empty() && prev[1] == r[1] {
                r[2] = prev[2].clone();
            }
            if r[3].is_empty() {
                r[3] = prev[3].clone();
            }
        } else {
            order.push(k.clone());
        }
        rows.insert(k, r);
    }
    let start = order.len().saturating_sub(3000);
    let out: String = order[start..].iter().map(|k| rows[k].join("\t") + "\n").collect();
    write_atomic(&map_file(), &out);
}

// ----- search -------------------------------------------------------------------------------------------------

/// search results (cached an hour): id "miruro-<anilist id>", title, poster, sub, dub, episodes, description
pub fn search(q: &str) -> Result<Vec<Row>, String> {
    let key = q.replace(' ', "+");
    let f = cfg().c(&format!("search/m-{}.tsv", hash_of(&key)));
    if fresh(&f, 60) {
        return Ok(crate::model::rows_from(&util::read(&f).unwrap_or_default()));
    }
    let text = key.replace('+', " ");
    let url = format!("{}/search/__data.json?q={}", cfg().miruro_base, util::uri(&text));
    let page = mget(&url).ok_or_else(|| format!("Connection error: could not reach miruro ({})", cfg().miruro_base))?;
    let first = page.lines().next().unwrap_or("");
    let v: Value = serde_json::from_str(first).unwrap_or(Value::Null);
    let data = devalue(&v["nodes"][1]["data"]);
    let mut rows = Vec::new();
    let mut maps = Vec::new();
    for it in data["items"].as_array().into_iter().flatten() {
        let al = util::vstr(&it["external_ids"]["anilist"][0]);
        if al.is_empty() {
            continue;
        }
        let t = &it["title"];
        let title = util::vstr(util::alt(&[&t["english"], &t["romaji"], &t["native"]]));
        let ec = &it["episode_counts"];
        rows.push(Row {
            id: format!("miruro-{al}"),
            title: util::flat(&title),
            poster: util::vstr(&it["cover_url"]),
            sub: util::vstr(util::alt(&[&ec["sub"], &it["episode_count"]])),
            dub: util::vstr(&ec["dub"]),
            eps: util::vstr(&it["episode_count"]),
            desc: util::flat(&util::strip_tags(&util::vstr(&it["description"]))),
            hint: String::new(),
        });
        maps.push([al, util::vstr(&it["id"]), String::new(), util::vstr(&it["external_ids"]["mal"][0])]);
    }
    if rows.is_empty() {
        return Ok(rows);
    }
    map_add(&maps);
    write_atomic(&f, &crate::model::rows_tsv(&rows, false));
    Ok(rows)
}

fn al_titles(al: &str) -> Vec<String> {
    let q = format!("{{Media(id:{al},type:ANIME){{title{{english romaji}}}}}}");
    let v = http::request("POST", crate::config::ANILIST_API).timeout(10.0).send_json(&serde_json::json!({ "query": q })).map(|r| r.json()).unwrap_or(Value::Null);
    let t = &v["data"]["Media"]["title"];
    [&t["english"], &t["romaji"]].iter().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

struct Show {
    show: String,
    slug: String,
    mal: String,
}

fn slug_of(body: &str) -> String {
    let loc = util::after(body, "\"location\":\"/watch/");
    let rest = util::after(loc, "/");
    rest.split(['/', '?', '"']).next().unwrap_or("").to_string()
}

/// miruro's show id, slug and mal id for anilist id `al` (`hint` = a title to look it up with)
fn resolve(al: &str, hint: &str) -> Option<Show> {
    let mut row = map_row(al);
    if row.as_ref().map(|r| r[1].is_empty()).unwrap_or(true) {
        // not seen yet: search by title until a result carries this anilist id
        let mut titles = vec![hint.to_string()];
        titles.extend(al_titles(al));
        for t in titles.iter().filter(|t| !t.is_empty()) {
            let _ = search(t);
            row = map_row(al);
            if row.as_ref().map(|r| !r[1].is_empty()).unwrap_or(false) {
                break;
            }
        }
    }
    let r = row?;
    if r[1].is_empty() {
        return None;
    }
    let mut s = Show { show: r[1].clone(), slug: r[2].clone(), mal: r[3].clone() };
    if s.slug.is_empty() {
        // the site redirects an unknown slug to the real one
        let body = mget(&format!("{}/watch/{}/x/__data.json?ep=1", cfg().miruro_base, s.show))?;
        s.slug = slug_of(&body);
        if s.slug.is_empty() {
            s.slug = "x".into();
        }
        map_add(&[[al.to_string(), s.show.clone(), s.slug.clone(), s.mal.clone()]]);
    }
    Some(s)
}

/// the watch payload of episode `ep` (it carries the whole roster and that episode's streams), kept 3 minutes
fn watch(al: &str, ep: &str, hint: &str) -> Option<(String, Show)> {
    let mut s = resolve(al, hint)?;
    let f = cfg().c(&format!("miruro/watch-{al}-{ep}.json"));
    if fresh(&f, 3) {
        return Some((util::read(&f)?, s));
    }
    for _ in 0..3 {
        let body = mget(&format!("{}/watch/{}/{}/__data.json?ep={ep}", cfg().miruro_base, s.show, s.slug))?;
        if body.starts_with("{\"type\":\"redirect\"") {
            // the slug changed: follow it and remember it
            s.slug = slug_of(&body);
            if s.slug.is_empty() {
                return None;
            }
            map_add(&[[al.to_string(), s.show.clone(), s.slug.clone(), s.mal.clone()]]);
            continue;
        }
        // sometimes a 200 page comes without data chunks, or cut off before the roster: ask again
        if !body.contains("\"episodeNumber\"") || !body.contains("data\":[{\"episodes\":") {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        write_atomic(&f, &(body.clone() + "\n"));
        return Some((body, s));
    }
    None
}

/// the devalue chunk line whose data starts with `marker` ("episodes" or "episodeNumber")
fn chunk(body: &str, marker: &str) -> Value {
    let pat = format!(",\"data\":[{{\"{marker}\":");
    body.lines()
        .find(|l| l.starts_with("{\"type\":\"chunk\",\"id\":") && l.contains(&pat))
        .and_then(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| devalue(&v["data"]))
        .unwrap_or(Value::Null)
}

/// the episode list (cached 10 minutes) plus the details file (number, filler, title)
pub fn episodes(id: &str, refresh: bool, title_hint: &str) -> Vec<Ep> {
    let f = cfg().c(&format!("eps/{id}"));
    let meta = cfg().c(&format!("eps/{id}.meta"));
    if !refresh && fresh(&f, 10) && meta.exists() {
        return crate::episodes::read_list(&f);
    }
    let al = id.trim_start_matches("miruro-");
    let mut rows: Vec<(String, bool, String)> = Vec::new();
    for _ in 0..2 {
        // no die() here: this also runs in worker threads (notify, continue watching); an empty list lets
        // episodes::list fall back to the cached one, and interactive callers report the error themselves
        let Some((body, _)) = watch(al, "1", title_hint) else { return Vec::new() };
        let d = chunk(&body, "episodes");
        for e in d["episodes"].as_array().into_iter().flatten() {
            if e["number"].is_null() {
                continue;
            }
            let title = util::vstr(&e["title"]).split(['\t', '\r', '\n']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            rows.push((util::vstr(&e["number"]), e["filler"] == Value::Bool(true), title));
        }
        if !rows.is_empty() {
            break;
        }
        // a cached payload without the roster (a cut-off reply) is thrown away and fetched once more
        let _ = std::fs::remove_file(cfg().c(&format!("miruro/watch-{al}-1.json")));
    }
    if rows.is_empty() {
        return Vec::new();
    }
    let m: String = rows.iter().map(|(n, fl, t)| format!("{n}\t{}\t{t}\n", *fl as u8)).collect();
    let l: String = rows.iter().map(|(n, _, _)| format!("{n}\t{n}\n")).collect();
    write_atomic(&meta, &m);
    write_atomic(&f, &l);
    rows.into_iter().map(|(n, _, _)| Ep { key: n.clone(), num: n }).collect()
}

// ----- streams ------------------------------------------------------------------------------------------------

/// stream hosts that failed in the last 30 minutes are tried last
pub fn host_dead(host: &str) -> bool {
    let now = util::now();
    // the file is read at most once a second, not once per candidate: a race asks this for every stream twice
    let mut c = DEAD.lock().unwrap_or_else(|e| e.into_inner());
    if c.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(1)) {
        let rows = util::lines(&cfg().c("miruro-dead"))
            .iter()
            .filter_map(|l| {
                let mut p = l.split_whitespace();
                Some((p.next()?.parse().ok()?, p.next()?.to_string()))
            })
            .collect();
        *c = Some((std::time::Instant::now(), rows));
    }
    c.as_ref().is_some_and(|(_, rows)| rows.iter().any(|(t, h): &(u64, String)| h == host && now.saturating_sub(*t) < 1800))
}

/// (when read, (time, host)) of the miruro-dead file
type DeadCache = Option<(std::time::Instant, Vec<(u64, String)>)>;
static DEAD: std::sync::Mutex<DeadCache> = std::sync::Mutex::new(None);

pub fn dead_note(host: &str) {
    if host.is_empty() {
        return;
    }
    // seen by the next host_dead at once
    if let Ok(mut c) = DEAD.lock() {
        *c = None;
    }
    let f = cfg().c("miruro-dead");
    util::append(&f, &format!("{} {host}", util::now()));
    let l = util::lines(&f);
    if l.len() > 200 {
        write_atomic(&f, &(l[l.len() - 100..].join("\n") + "\n"));
    }
}

pub fn host_of(url: &str) -> String {
    let h = url.split_once("://").map(|x| x.1).unwrap_or(url);
    h.split('/').next().unwrap_or("").to_string()
}

/// probes candidates at once (at most 12) and returns the index of the first one, in order, that answered with
/// `ok`. Pass 1 leaves out hosts that failed lately, pass 2 tries all of them.
pub fn race<T: Clone + Send + 'static>(cands: &[T], host: impl Fn(&T) -> String, probe: impl Fn(T) -> Option<String> + Send + Sync + Clone + 'static) -> Option<(usize, String)> {
    for pass in 1..=2 {
        let idx: Vec<usize> = (0..cands.len()).filter(|&i| pass == 2 || !host_dead(&host(&cands[i]))).take(12).collect();
        if idx.is_empty() {
            continue;
        }
        let (tx, rx) = mpsc::channel::<(usize, Option<String>)>();
        for (slot, &i) in idx.iter().enumerate() {
            let (tx, c, p) = (tx.clone(), cands[i].clone(), probe.clone());
            std::thread::spawn(move || {
                let _ = tx.send((slot, p(c)));
            });
        }
        drop(tx);
        let mut got: Vec<Option<Option<String>>> = vec![None; idx.len()];
        let mut cur = 0;
        let mut since = Instant::now();
        while cur < idx.len() {
            // the preferred one is slow and a later one already works: take that after a short grace
            if got[cur].is_none() && since.elapsed() > Duration::from_secs(2) {
                if let Some(j) = (cur + 1..idx.len()).find(|&j| matches!(got[j], Some(Some(_)))) {
                    return Some((idx[j], got[j].clone().flatten().unwrap_or_default()));
                }
            }
            if let Some(r) = got[cur].clone() {
                match r {
                    Some(body) => return Some((idx[cur], body)),
                    None => {
                        dead_note(&host(&cands[idx[cur]]));
                        cur += 1;
                        since = Instant::now();
                        continue;
                    }
                }
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok((slot, r)) => got[slot] = Some(r),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if got[cur].is_none() {
                        got[cur] = Some(None);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if since.elapsed() > Duration::from_secs(6) {
                        cur += 1;
                        since = Instant::now();
                    }
                }
            }
        }
    }
    None
}

#[derive(Clone)]
struct Cand {
    track: String,
    provider: String,
    server: String,
    origin: String,
    referer: String,
    sub: String,
    streams: Vec<(String, String)>,
}

fn pick_sub(p: &Value) -> String {
    let vid_ext = |f: &str| {
        let low = f.to_ascii_lowercase();
        let path = low.split(['?', '#']).next().unwrap_or("");
        [".m3u8", ".mpd", ".mp4", ".m4s", ".webm", ".mkv"].iter().any(|e| path.ends_with(e))
    };
    let l: Vec<&Value> = p["subtitles"].as_array().into_iter().flatten().filter(|s| {
        let f = util::vstr(&s["file"]);
        !f.is_empty() && !vid_ext(&f)
    }).collect();
    let en = |s: &&Value| util::vstr(&s["language"]).starts_with("en");
    let def = |s: &&Value| s["default"] == Value::Bool(true);
    l.iter().find(|s| def(s) && en(s)).or_else(|| l.iter().find(|s| en(s))).or_else(|| l.iter().find(|s| def(s))).or(l.first()).map(|s| util::vstr(&s["file"])).unwrap_or_default()
}

/// ZokoAnime (zokoanime.video, the player behind hianime): asked straight by MAL id, no search. The page carries its
/// data base64'd and XORed with "otaku-embed-v1". (master playlist, default subtitle .vtt) or None when it doesn't
/// have the episode in that language
fn zoko(mal: &str, ep: &str, mode: &str) -> Option<(String, String)> {
    if mal.is_empty() || var_or("ANI_CLI_ZOKO", "1") == "0" {
        return None;
    }
    let lang = if mode == "dub" { "dub" } else { "sub" };
    let page = http::get(&format!("https://zokoanime.video/stream/mal/{mal}/{ep}/{lang}")).referer("https://hianime.fm/").timeout(6.0).text()?;
    let enc = util::between(&page, "window.__P=\"", "\"");
    if enc.is_empty() {
        return None;
    }
    const KEY: &[u8] = b"otaku-embed-v1";
    let raw: Vec<u8> = util::b64_decode(enc).iter().enumerate().map(|(i, b)| b ^ KEY[i % KEY.len()]).collect();
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let src = util::vstr(&v["src"]);
    if !src.starts_with("http") {
        return None;
    }
    let subs: Vec<&Value> = v["subtitles"].as_array().into_iter().flatten().collect();
    let sub = subs
        .iter()
        .find(|x| x["default"] == Value::Bool(true))
        .or_else(|| subs.iter().find(|x| util::vstr(&x["lang"]).starts_with("en")))
        .map(|x| util::vstr(&x["src"]))
        .unwrap_or_default();
    Some((src, sub))
}

fn zoko_cand(src: String, sub: String, mode: &str) -> Cand {
    Cand {
        track: if mode == "dub" { "dub".into() } else if sub.is_empty() { "sub".into() } else { "ssub".into() },
        provider: "zoko".into(),
        server: "zokoanime".into(),
        origin: String::new(),
        referer: "https://zokoanime.video/".into(),
        sub,
        streams: vec![("1080p".into(), src)],
    }
}

/// episode `ep` in `mode` (sub/dub): every server of every provider is probed at once, the best that answers wins
pub fn stream(id: &str, ep: &str, mode: &str, title_hint: &str) -> Option<Stream> {
    let al = id.trim_start_matches("miruro-");
    // ZokoAnime is asked alongside when the MAL id is known already (it is raced with Miruro's servers), else after
    let known_mal = map_row(al).map(|r| r[3].clone()).unwrap_or_default();
    let zk = {
        let (m, e, md) = (known_mal.clone(), ep.to_string(), mode.to_string());
        std::thread::spawn(move || zoko(&m, &e, &md))
    };
    let Some((body, show)) = watch(al, ep, title_hint) else {
        // Miruro is down or doesn't have it: ZokoAnime alone
        let (src, sub) = zk.join().ok().flatten().or_else(|| if known_mal.is_empty() { map_row(al).and_then(|r| zoko(&r[3], ep, mode)) } else { None })?;
        // one request: the master playlist is small, so fetch it whole and check it (was a range probe, then again)
        let master = http::get(&src).referer("https://zokoanime.video/").timeout(8.0).text().filter(|b| b.starts_with("#EXTM3U"))?;
        let (links, audio) = parse_master(&master, &src);
        let links = if links.is_empty() { vec![("1080p".to_string(), src.clone())] } else { links };
        return Some(Stream { links, audio, sub, referer: "https://zokoanime.video/".into(), note: "zokoanime".into(), ..Default::default() });
    };
    let d = chunk(&body, "episodeNumber");
    let want: Vec<&str> = if mode == "dub" { vec!["dub"] } else { vec!["ssub", "sub"] };
    let mut tracks: Vec<&Value> = d["tracks"].as_array().into_iter().flatten().filter(|t| want.contains(&t["track"].as_str().unwrap_or(""))).collect();
    tracks.sort_by_key(|t| want.iter().position(|w| Some(*w) == t["track"].as_str()));
    let mut cands: Vec<Cand> = Vec::new();
    for t in &tracks {
        for p in t["providers"].as_array().into_iter().flatten() {
            let sub = pick_sub(p);
            for s in p["servers"].as_array().into_iter().flatten() {
                let st: Vec<(String, String)> = s["streams"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|x| x["format"] == "hls" || util::vstr(&x["url"]).contains("m3u8"))
                    .map(|x| (util::vstr(&x["quality"]), util::vstr(&x["url"])))
                    .collect();
                if st.is_empty() {
                    continue;
                }
                cands.push(Cand {
                    track: util::vstr(&t["track"]),
                    provider: util::vstr(&p["provider"]),
                    server: util::vstr(&s["server"]),
                    origin: util::vstr(&s["headers"]["Origin"]),
                    referer: util::vstr(&s["headers"]["Referer"]),
                    sub: sub.clone(),
                    streams: st,
                });
            }
        }
    }
    // hop (KickAssAnime's host) turns segments down without its Origin
    for c in cands.iter_mut().filter(|c| c.provider == "hop" && c.origin.is_empty()) {
        c.origin = "https://krussdomi.com".into();
    }
    let zk = zk.join().ok().flatten().or_else(|| if known_mal.is_empty() { zoko(&show.mal, ep, mode) } else { None });
    if let Some((src, sub)) = zk {
        cands.push(zoko_cand(src, sub, mode));
    }
    if cands.is_empty() {
        return None;
    }
    // within a track type (soft subs first, then hard subs), Miruro's providers by measured speed (crate::sources)
    let names: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        for c in &cands {
            let n = format!("anime/{}", c.provider);
            if !v.contains(&n) {
                v.push(n);
            }
        }
        crate::sources::rank(&v)
    };
    let pos = |c: &Cand| (want.iter().position(|w| *w == c.track).unwrap_or(9), names.iter().position(|n| n[6..] == c.provider).unwrap_or(99));
    cands.sort_by_key(|c| pos(c));
    // every probe's time and outcome, for the ranking
    let t0 = Instant::now();
    let log: std::sync::Arc<std::sync::Mutex<Vec<(String, Option<u64>)>>> = Default::default();
    let lg = log.clone();
    let won = race(&cands, |c| host_of(&c.streams[0].1), move |c: Cand| {
        let r = http::get(&c.streams[0].1).header("Origin", &c.origin).referer(&c.referer).timeout(9.0).range(98304).send().ok();
        let r = r.filter(|r| r.ok() && r.body.starts_with("#EXTM3U")).map(|r| r.body);
        if let Ok(mut l) = lg.lock() {
            l.push((format!("anime/{}", c.provider), r.as_ref().map(|_| t0.elapsed().as_millis() as u64)));
        }
        r
    });
    {
        use crate::sources::Outcome;
        let l = log.lock().map(|l| l.clone()).unwrap_or_default();
        let ms = t0.elapsed().as_millis() as u64;
        let samples: Vec<(String, Outcome)> = names
            .iter()
            .map(|n| {
                let mine: Vec<&Option<u64>> = l.iter().filter(|(x, _)| x == n).map(|(_, t)| t).collect();
                let o = match mine.iter().filter_map(|t| **t).min() {
                    Some(t) => Outcome::Ok(t, 0),
                    None if !mine.is_empty() => Outcome::Fail,
                    None => Outcome::Slower(ms),
                };
                (n.clone(), o)
            })
            .collect();
        crate::sources::record(&samples);
    }
    let (win, playlist) = won?;
    let c = &cands[win];
    let mut s = Stream {
        referer: if c.referer.is_empty() { format!("{}/", cfg().miruro_base) } else { c.referer.clone() },
        hdr: if c.origin.is_empty() { String::new() } else { format!("Origin: {}", c.origin) },
        sub: c.sub.clone(),
        mal_id: show.mal,
        note: format!("miruro: {}/{} ({})", c.provider, c.server, c.track),
        ..Default::default()
    };
    // every English subtitle of every provider (the winner's first): the player takes the first that answers
    let mut subs: Vec<(String, SubCand)> = Vec::new();
    for t in &tracks {
        for p in t["providers"].as_array().into_iter().flatten() {
            let h = &p["servers"][0]["headers"];
            let mut l: Vec<&Value> = p["subtitles"].as_array().into_iter().flatten().filter(|x| !util::vstr(&x["file"]).is_empty() && util::vstr(&x["language"]).starts_with("en")).collect();
            l.sort_by_key(|x| x["default"] != Value::Bool(true));
            for x in l {
                subs.push((util::vstr(&p["provider"]), SubCand { origin: util::vstr(&h["Origin"]), referer: util::vstr(&h["Referer"]), url: util::vstr(&x["file"]), lang: "en".into() }));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let (mine, rest): (Vec<_>, Vec<_>) = subs.into_iter().partition(|(p, _)| *p == c.provider);
    s.sub_cands = mine.into_iter().chain(rest).map(|x| x.1).filter(|x| seen.insert(x.url.clone())).collect();
    // every other server, in miruro's order: the player falls back to them and lists them in its Source menu
    let mut links = std::collections::HashSet::from([c.streams[0].1.clone()]);
    s.alts = cands
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != win)
        .filter_map(|(_, o)| {
            // a master playlist (mpv picks the quality), or the best of the per-quality media playlists
            let link = o.streams.iter().max_by_key(|(q, _)| q.trim_end_matches('p').parse::<u32>().unwrap_or(0)).map(|x| x.1.clone())?;
            links.insert(link.clone()).then(|| Alt {
                link,
                referer: if o.referer.is_empty() { format!("{}/", cfg().miruro_base) } else { o.referer.clone() },
                hdr: if o.origin.is_empty() { String::new() } else { format!("Origin: {}", o.origin) },
                note: format!("miruro: {}/{} ({})", o.provider, o.server, o.track),
                ..Default::default()
            })
        })
        .collect();
    if playlist.contains("#EXT-X-STREAM-INF") {
        let (links, audio) = parse_master(&playlist, &c.streams[0].1);
        s.links = links;
        s.audio = audio;
    } else {
        // media playlists, one url per quality
        let mut l: Vec<(u32, String)> = c.streams.iter().map(|(q, u)| (q.trim_end_matches('p').parse().unwrap_or(1080), u.clone())).collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.0));
        s.links = l.into_iter().map(|(q, u)| (format!("{q}p"), u)).collect();
    }
    (!s.links.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn devalue_works() {
        let v: Value = serde_json::from_str(r#"[{"a":1,"b":2},"x",[3,4],5,-1]"#).unwrap();
        let d = devalue(&v);
        assert_eq!(d, serde_json::json!({"a":"x","b":[5,-1]}));
    }
}
