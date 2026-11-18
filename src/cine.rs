//! Movies + series. Cinemeta (Stremio's public catalog, no key) does search, details and episode lists; stream
//! resolvers keyed by TMDB id find the streams. ids: "mv-tt…" (a movie, one episode "1") and "tv-tt…" (a series,
//! episodes numbered 1..N straight through the seasons; season/episode of every number in $cache/eps/<id>.se).

use crate::config::{cfg, die, CINE_AGENT};
use crate::http;
use crate::model::{Ep, Row, Stream, SubCand};
use crate::util::{self, alt, fresh, hash_of, vstr, write_atomic};
use serde_json::{json, Value};

/// search results (cached an hour). Movies and series are asked at once; exact title matches first, then both lists
/// take turns
pub fn search(q: &str) -> Result<Vec<Row>, String> {
    let key = q.replace(' ', "+");
    let f = cfg().c(&format!("search/c-{}.tsv", hash_of(&key)));
    if fresh(&f, 60) {
        return Ok(crate::model::rows_from(&util::read(&f).unwrap_or_default()));
    }
    let text = key.replace('+', " ");
    let qq = util::uri(&text);
    let [mv, tv] = std::thread::scope(|s| {
        let h = ["movie", "series"].map(|t| {
            let url = format!("{}/catalog/{t}/top/search={qq}.json", cfg().cine_api);
            s.spawn(move || http::get(&url).send().ok().filter(|r| !r.body.is_empty()).map(|r| r.json()))
        });
        h.map(|x| x.join().ok().flatten())
    });
    if mv.is_none() && tv.is_none() {
        return Err(format!("Connection error: could not reach Cinemeta ({})", cfg().cine_api));
    }
    let nq = util::norm(&text);
    let mut all: Vec<(u8, usize, u8, Row)> = Vec::new();
    for (k, v) in [(0u8, mv), (1u8, tv)] {
        let Some(v) = v else { continue };
        let movie = k == 0;
        for (i, m) in v["metas"].as_array().into_iter().flatten().filter(|m| vstr(&m["id"]).starts_with("tt")).enumerate() {
            let rel = vstr(&m["releaseInfo"]);
            let r = Row {
                id: format!("{}{}", if movie { "mv-" } else { "tv-" }, vstr(&m["id"])),
                title: util::flat(&vstr(&m["name"])),
                poster: vstr(&m["poster"]).replacen("/poster/small/", "/poster/medium/", 1),
                eps: if movie { "1".into() } else { String::new() },
                desc: util::flat(&vstr(&m["description"])),
                hint: format!("{}{}", if movie { "movie" } else { "series" }, if rel.is_empty() { String::new() } else { format!(" · {rel}") }),
                ..Default::default()
            };
            all.push(((util::norm(&r.title) != nq) as u8, i + 1, k, r));
        }
    }
    all.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
    let rows: Vec<Row> = all.into_iter().map(|x| x.3).collect();
    if !rows.is_empty() {
        write_atomic(&f, &crate::model::rows_tsv(&rows, true));
    }
    Ok(rows)
}

/// the Cinemeta details of `id` ({} when unknown), kept `ttl` minutes (0 = fresh)
pub fn meta(id: &str, ttl: u64) -> Value {
    let f = cfg().c(&format!("cine/{id}.json"));
    if ttl > 0 && fresh(&f, ttl) {
        if let Some(v) = util::read(&f).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
            return v;
        }
    }
    let t = if id.starts_with("tv-") { "series" } else { "movie" };
    let imdb = id.split_once('-').map(|x| x.1).unwrap_or(id);
    let v = http::get(&format!("{}/meta/{t}/{imdb}.json", cfg().cine_api)).json();
    let m = &v["meta"];
    if m.is_object() {
        write_atomic(&f, &(m.to_string() + "\n"));
        return m.clone();
    }
    util::read(&f).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

fn year_of(m: &Value) -> String {
    vstr(alt(&[&m["year"], &m["releaseInfo"]])).chars().take(4).collect()
}

/// the episode list (cached 10 minutes); only episodes that are out are listed
pub fn episodes(id: &str, refresh: bool) -> Vec<Ep> {
    let f = cfg().c(&format!("eps/{id}"));
    let mf = cfg().c(&format!("eps/{id}.meta"));
    let sef = cfg().c(&format!("eps/{id}.se"));
    if !refresh && fresh(&f, 10) && mf.exists() {
        return crate::episodes::read_list(&f);
    }
    let m = meta(id, if refresh { 0 } else { 60 });
    if m.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        die(&format!("Connection error: could not load '{id}' from Cinemeta"));
    }
    if id.starts_with("mv-") {
        let y = vstr(&m["year"]);
        write_atomic(&f, "1\t1\n");
        write_atomic(&mf, &format!("1\t0\t{}{}\n", vstr(&m["name"]), if y.is_empty() { String::new() } else { format!(" ({y})") }));
        write_atomic(&sef, "1\t1\t1\n");
        return vec![Ep { key: "1".into(), num: "1".into() }];
    }
    // released episodes of real seasons (specials, season 0, are left out), sorted by season and episode
    let now = util::now() as i64;
    let mut v: Vec<(i64, i64, String)> = m["videos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let s = x["season"].as_f64().unwrap_or(0.0) as i64;
            let e = alt(&[&x["episode"], &x["number"]]).as_f64().unwrap_or(0.0) as i64;
            let rel = vstr(alt(&[&x["released"], &x["firstAired"]]));
            let out = rel.is_empty() || util::parse_iso(&rel.chars().take(19).collect::<String>()).map(|t| t <= now).unwrap_or(false);
            (s > 0 && e > 0 && out).then(|| (s, e, vstr(alt(&[&x["name"], &x["title"]]))))
        })
        .collect();
    v.sort_by_key(|x| (x.0, x.1));
    v.dedup_by_key(|x| (x.0, x.1));
    if v.is_empty() {
        return Vec::new();
    }
    let (mut l, mut mm, mut se) = (String::new(), String::new(), String::new());
    for (i, (s, e, name)) in v.iter().enumerate() {
        let n = i + 1;
        let name = name.split(['\t', '\r', '\n']).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
        let generic = name.strip_prefix("Episode ").map(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())).unwrap_or(false);
        l.push_str(&format!("{n}\t{n}\n"));
        mm.push_str(&format!("{n}\t0\tS{s}E{e}{}\n", if name.is_empty() || generic { String::new() } else { format!(" · {name}") }));
        se.push_str(&format!("{n}\t{s}\t{e}\n"));
    }
    write_atomic(&f, &l);
    write_atomic(&mf, &mm);
    write_atomic(&sef, &se);
    (1..=v.len()).map(|n| Ep { key: n.to_string(), num: n.to_string() }).collect()
}

/// the TMDB id (the resolvers want it): Cinemeta knows it, a TMDB title index is the fallback
fn tmdb(id: &str) -> Option<String> {
    let m = meta(id, 1440);
    let t = vstr(&m["moviedb_id"]);
    if !t.is_empty() {
        return Some(t);
    }
    let name = vstr(&m["name"]);
    if name.is_empty() {
        return None;
    }
    let y = year_of(&m);
    let kind = if id.starts_with("tv-") { "tv" } else { "movies" };
    let v = http::get(&format!("https://noobsearch.broggl.farm/{kind}")).ua(CINE_AGENT).timeout(10.0).query("q", &name).query("limit", "10").json();
    let res: Vec<&Value> = v["results"].as_array().into_iter().flatten().collect();
    let yr = |r: &&Value| vstr(&r["year"]) == y;
    res.iter()
        .find(|r| yr(r) && vstr(&r["title"]).to_lowercase() == name.to_lowercase())
        .or_else(|| res.iter().find(|r| yr(r)))
        .or(res.first())
        .map(|r| vstr(&r["tmdb_id"]))
        .filter(|s| !s.is_empty())
}

/// a stream one resolver offers
#[derive(Clone, Debug)]
struct Cand {
    name: String,
    quality: String,
    url: String,
    referer: String,
    ua: String,
    opts: String,
}

type Found = (Vec<Cand>, Vec<(String, String)>);

fn cand(name: &str, q: &str, url: &str, referer: &str) -> Cand {
    Cand { name: name.into(), quality: q.into(), url: url.into(), referer: referer.into(), ua: String::new(), opts: String::new() }
}

struct Job {
    id: String,
    tmdb: String,
    tv: bool,
    s: String,
    e: String,
}

impl Job {
    fn path(&self) -> String {
        if self.tv {
            format!("tv/{}/{}/{}", self.tmdb, self.s, self.e)
        } else {
            format!("movie/{}", self.tmdb)
        }
    }
}

fn subs_of(arr: &Value, lang: &str) -> Vec<(String, String)> {
    arr.as_array()
        .into_iter()
        .flatten()
        .filter(|x| vstr(&x["url"]).starts_with("http"))
        .map(|x| (vstr(alt(&[&x[lang], &json!("und")])), vstr(&x["url"])))
        .collect()
}

/// Solis: one hosted api that asks several stream hosts
fn res_solis(j: &Job) -> Found {
    let mut r = http::get(&format!("{}/api/resolve", cfg().solis_api)).ua(CINE_AGENT).header("Accept", "application/json").timeout(30.0).query("id", &j.tmdb).query("type", if j.tv { "tv" } else { "movie" });
    if j.tv {
        r = r.query("season", &j.s).query("episode", &j.e);
    }
    let v = r.json();
    let mut c = Vec::new();
    for s in v["sources"].as_array().into_iter().flatten().filter(|s| vstr(&s["url"]).starts_with("http")) {
        // "1080p (backend)" or "4K"
        let ql = vstr(&s["quality"]);
        let (q, b) = match ql.split_once(" (") {
            Some((q, b)) if b.ends_with(')') => (q.to_string(), b.trim_end_matches(')').to_string()),
            _ => (ql.clone(), String::new()),
        };
        let valid = q.eq_ignore_ascii_case("4k") || (q.ends_with('p') && q[..q.len() - 1].chars().all(|c| c.is_ascii_digit()) && q.len() > 1);
        let (q, b) = if valid { (q, b) } else { ("1080p".to_string(), String::new()) };
        let be = vstr(alt(&[&s["backend"], &s["source"], &Value::String(b)]));
        let opts = if vstr(alt(&[&s["type"], &json!("hls")])) == "hls" { "demuxer-lavf-o=extension_picky=0".to_string() } else { String::new() };
        c.push(Cand {
            name: format!("solis/{}", if be.is_empty() { "?".into() } else { be }),
            quality: q.to_lowercase().replace("4k", "2160p"),
            url: vstr(&s["url"]),
            referer: vstr(&s["referer"]),
            ua: vstr(&s["userAgent"]),
            opts,
        });
    }
    let mut subs: Vec<Value> = v["subtitles"].as_array().cloned().unwrap_or_default();
    for s in v["sources"].as_array().into_iter().flatten() {
        subs.extend(s["subtitles"].as_array().cloned().unwrap_or_default());
    }
    subs.sort_by_key(|x| vstr(&x["url"]));
    subs.dedup_by_key(|x| vstr(&x["url"]));
    let subs = subs.iter().filter(|x| !vstr(&x["url"]).is_empty()).map(|x| (vstr(alt(&[&x["language"], &json!("und")])), vstr(&x["url"]).replace(' ', "%20"))).collect();
    (c, subs)
}

/// cno.to: the api answers with the HLS master itself
fn res_cno(j: &Job) -> Found {
    let p = j.path();
    let c = vec![cand("cno", "1080p", &format!("https://cno.to/api/s/21/{p}?v=3"), "https://cno.to/")];
    let v = http::get(&format!("https://cno.to/api/subs/list/{p}")).ua(CINE_AGENT).referer("https://cno.to/").timeout(10.0).json();
    let subs = v["files"].as_array().into_iter().flatten().filter(|f| !vstr(&f["id"]).is_empty()).map(|f| (vstr(alt(&[&f["lang"], &json!("und")])), format!("https://cno.to/api/subs/file/{p}/{}.vtt", vstr(&f["id"])))).collect();
    (c, subs)
}

/// vidrift: the embed page carries the stream urls and subtitles in a json blob
fn res_vidrift(j: &Job) -> Found {
    let Some(page) = http::get(&format!("https://embed.vidrift.net/embed/{}", j.path())).ua(CINE_AGENT).referer("https://vidrift.net/").timeout(12.0).text() else { return Default::default() };
    let blob = util::after(&page, "var embedMeta = ");
    let blob = blob.split('<').next().unwrap_or("");
    let Some(Ok(v)) = serde_json::Deserializer::from_str(blob).into_iter::<Value>().next() else { return Default::default() };
    let c = [("bigbang", "bigbangUrl"), ("vexon", "vexonUrl"), ("evion", "evionUrl")]
        .iter()
        .filter(|(_, k)| vstr(&v[*k]).starts_with("http"))
        .map(|(n, k)| cand(&format!("vidrift/{n}"), "1080p", &vstr(&v[*k]), "https://embed.vidrift.net/"))
        .collect();
    (c, subs_of(&v["bigbangSubtitles"], "lang"))
}

/// bingr: three servers at once; only the original-language tracks (the others are dubs)
fn res_bingr(j: &Job) -> Found {
    let m = meta(&j.id, 1440);
    let mut q = json!({ "title": vstr(&m["name"]), "year": year_of(&m) });
    if j.tv {
        q["season"] = json!(j.s);
        q["episode"] = json!(j.e);
    }
    let body = json!({ "t": if j.tv { "tv" } else { "movie" }, "id": j.tmdb, "query": q });
    let res: Vec<(String, Value)> = std::thread::scope(|s| {
        let h: Vec<_> = ["s40", "s70", "s62"]
            .iter()
            .map(|srv| {
                let mut b = body.clone();
                b["srv"] = json!(srv);
                s.spawn(move || {
                    let v = http::request("POST", "https://api.bingr.st/api/stream").ua(CINE_AGENT).header("Origin", "https://bingr.st").referer("https://bingr.st/").timeout(15.0).send_json(&b).map(|r| r.json()).unwrap_or(Value::Null);
                    (srv.to_string(), v)
                })
            })
            .collect();
        h.into_iter().filter_map(|x| x.join().ok()).collect()
    });
    let mut c = Vec::new();
    let mut subs = Vec::new();
    for (srv, v) in &res {
        for s in v["sources"].as_array().into_iter().flatten() {
            let label = vstr(alt(&[&s["label"], &json!("Original")]));
            if vstr(&s["url"]).starts_with("http") && label.to_lowercase().starts_with("original") {
                c.push(cand(&format!("bingr/{srv}"), &vstr(alt(&[&s["quality"], &json!("1080p")])).to_lowercase(), &vstr(&s["url"]), "https://bingr.st/"));
            }
        }
    }
    for (_, v) in &res {
        subs.extend(subs_of(&v["subtitles"], "lang"));
    }
    (c, subs)
}

/// 111477: raw mkv/mp4 remux files, very large, no subtitles: the last resort
fn res_a11(j: &Job) -> Found {
    let cfgs = util::b64_url(b"https://a.111477.xyz/::sort=file-desc::limit=5");
    let p = if j.tv { format!("series/{}:{}:{}", j.id.trim_start_matches("tv-"), j.s, j.e) } else { format!("movie/tmdb:{}", j.tmdb) };
    let v = http::get(&format!("https://st.111477.xyz/config/{cfgs}/stream/{p}.json")).ua(CINE_AGENT).timeout(12.0).json();
    let c = v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| vstr(&s["url"]).starts_with("http"))
        .map(|s| {
            let t = vstr(alt(&[&s["title"], &s["name"]]));
            let q = ["2160", "1080", "720", "480"].iter().find(|q| t.contains(&format!("{q}p"))).unwrap_or(&"1080");
            cand("a11", &format!("{q}p"), &vstr(&s["url"]), "")
        })
        .collect();
    (c, Vec::new())
}

fn run_resolver(name: &str, j: &Job) -> Found {
    match name {
        "solis" => res_solis(j),
        "cno" => res_cno(j),
        "vidrift" => res_vidrift(j),
        "bingr" => res_bingr(j),
        "a11" => res_a11(j),
        _ => Default::default(),
    }
}

/// probes one stream: Some(playlist text) for HLS, Some("") for a direct video file, None for an error page
fn probe(c: &Cand) -> Option<String> {
    let r = http::get(&c.url).ua(if c.ua.is_empty() { CINE_AGENT } else { &c.ua }).referer(&c.referer).timeout(10.0).range(65536).send().ok()?;
    if !r.ok() {
        return None;
    }
    if r.body.starts_with("#EXTM3U") {
        return Some(r.body);
    }
    let head: String = r.body.chars().take(400).collect::<String>().to_lowercase();
    let bad = head.is_empty() || ["<html", "<!doctype", "error code", "\"error\""].iter().any(|m| head.contains(m));
    (!bad).then(String::new)
}

/// episode `ep`: every resolver at once, every stream probed at once, the first in preference order that answers wins
pub fn stream(id: &str, ep: &str) -> Option<Stream> {
    let tmdb = tmdb(id)?;
    let tv = id.starts_with("tv-");
    let (s, e) = if tv {
        if crate::episodes::se_of(id, ep).is_none() {
            episodes(id, false);
        }
        crate::episodes::se_of(id, ep)?
    } else {
        (String::new(), String::new())
    };
    let job = Job { id: id.to_string(), tmdb, tv, s, e };
    let names = cfg().resolvers.clone();
    let found: Vec<(String, Found)> = std::thread::scope(|sc| {
        let h: Vec<_> = names.iter().map(|n| { let j = &job; sc.spawn(move || (n.clone(), run_resolver(n, j))) }).collect();
        h.into_iter().filter_map(|x| x.join().ok()).collect()
    });
    let mut seen = std::collections::HashSet::new();
    let cands: Vec<Cand> = found.iter().flat_map(|(_, f)| f.0.clone()).filter(|c| seen.insert(c.url.clone())).collect();
    if cands.is_empty() {
        return None;
    }
    let (win, playlist) = crate::miruro::race(&cands, |c| crate::miruro::host_of(&c.url), |c: Cand| probe(&c))?;
    let c = &cands[win];
    // english subtitles of every resolver, the winner's first; the player takes the first one that answers
    let wname = c.name.split('/').next().unwrap_or("");
    let mut order: Vec<&str> = vec![wname];
    order.extend(names.iter().map(String::as_str));
    let mut sseen = std::collections::HashSet::new();
    let mut sub_cands = Vec::new();
    for r in order {
        if let Some((_, f)) = found.iter().find(|(n, _)| n == r) {
            for (lang, url) in &f.1 {
                if lang.starts_with("en") && sseen.insert(url.clone()) {
                    sub_cands.push(SubCand { url: url.clone(), ..Default::default() });
                }
            }
        }
    }
    // HLS from these hosts often hides its segments behind other extensions (.png, .jpg), which ffmpeg refuses.
    // Never force demuxer-lavf-format=hls: mpv applies it to every file, the subtitle file too
    let opts = if playlist.starts_with("#EXTM3U") { "demuxer-lavf-o=extension_picky=0".to_string() } else { c.opts.clone() };
    let links = if playlist.contains("#EXT-X-STREAM-INF") {
        parse_master(&playlist, &c.url)
    } else {
        vec![(if c.quality.is_empty() { "1080p".into() } else { c.quality.clone() }, c.url.clone())]
    };
    Some(Stream { links, referer: c.referer.clone(), ua: c.ua.clone(), opts, sub_cands, note: c.name.clone(), ..Default::default() })
}

/// the master itself first (mpv picks the best variant and the default audio); single variants only when they carry
/// their own audio, since with separate audio renditions a lone variant would play silent
fn parse_master(text: &str, base: &str) -> Vec<(String, String)> {
    let top = text.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")).filter_map(crate::model::height).max().unwrap_or(1080);
    let mut links = vec![(format!("{top}p"), base.to_string())];
    if text.contains("TYPE=AUDIO") {
        return links;
    }
    let (vars, _) = crate::model::parse_master(text, base);
    let mut seen = std::collections::HashSet::new();
    links.extend(vars.into_iter().filter(|(q, _)| q != "0p" && seen.insert(q.clone())));
    links
}

/// details for Raycast: Cinemeta fields, seasons/episodes, and the Letterboxd rating (movies)
pub fn info(id: &str) -> Value {
    let lb = crate::letterboxd::info(id);
    let me = if id.starts_with("mv-") { crate::letterboxd::me(id) } else { Value::Null };
    let m = meta(id, 1440);
    let vids: Vec<&Value> = m["videos"].as_array().into_iter().flatten().filter(|v| v["season"].as_f64().unwrap_or(0.0) > 0.0).collect();
    let mut seasons: Vec<i64> = vids.iter().map(|v| v["season"].as_f64().unwrap_or(0.0) as i64).collect();
    seasons.sort();
    seasons.dedup();
    let cast: Vec<Value> = m["cast"].as_array().map(|a| a.iter().take(6).cloned().collect()).unwrap_or_default();
    let lbv = match lb {
        Some(Value::Object(o)) if !o.is_empty() => {
            let mut o = o;
            o.insert("me".into(), me);
            Value::Object(o)
        }
        _ => Value::Null,
    };
    let g = |k: &str| m.get(k).cloned().unwrap_or(Value::Null);
    json!({
        "type": g("type"), "name": g("name"), "year": alt(&[&m["year"], &m["releaseInfo"]]).clone(), "releaseInfo": g("releaseInfo"),
        "imdbRating": g("imdbRating"), "runtime": g("runtime"), "genres": g("genres"), "director": g("director"), "writer": g("writer"),
        "cast": cast, "country": g("country"), "awards": g("awards"), "description": g("description"), "poster": g("poster"),
        "background": g("background"), "logo": g("logo"), "status": g("status"),
        "seasons": seasons.len(), "episodes": vids.len(), "letterboxd": lbv
    })
}
