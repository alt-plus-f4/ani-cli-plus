//! Movies + series. Cinemeta (Stremio's public catalog, no key) does search, details and episode lists; stream
//! resolvers keyed by TMDB id find the streams. ids: "mv-tt…" (a movie, one episode "1") and "tv-tt…" (a series,
//! episodes numbered 1..N straight through the seasons; season/episode of every number in $cache/eps/<id>.se).

use crate::config::{cfg, CINE_AGENT};
use crate::http;
use crate::model::{Alt, Ep, Row, Stream, SubCand};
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
    all.sort_by_key(|a| (a.0, a.1, a.2));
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
        // empty, not die(): prewarm and the source race call this from worker threads, and one bad title must
        // not end the whole run. Interactive callers report "Could not load the episode list"
        return Vec::new();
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
    /// an Origin header the host wants ("" = none)
    origin: String,
}

/// (streams, subtitles (lang, url), why there are no streams)
type Found = (Vec<Cand>, Vec<(String, String)>, String);

/// a short reason for a reply that carries no stream
fn why(r: &Result<http::Resp, String>) -> String {
    match r {
        Err(e) => if e.is_empty() { "no answer".into() } else { e.clone() },
        Ok(r) => {
            let b = r.body.to_lowercase();
            if b.contains("attention required") || b.contains("cf-chl") || b.contains("just a moment") {
                "blocked by Cloudflare's bot check".into()
            } else if b.contains("error code: 1027") {
                "over its daily quota".into()
            } else if r.status == 404 || b.contains("not on this server") || b.contains("not found") {
                "doesn't have it".into()
            } else if !r.ok() {
                format!("HTTP {}", r.status)
            } else {
                "doesn't have it".into()
            }
        }
    }
}

fn cand(name: &str, q: &str, url: &str, referer: &str) -> Cand {
    Cand { name: name.into(), quality: q.into(), url: url.into(), referer: referer.into(), ua: String::new(), opts: String::new(), origin: String::new() }
}

struct Job {
    id: String,
    tmdb: String,
    tv: bool,
    s: String,
    e: String,
    /// streams that worked for this title lately (crate::sources), probed first as the source "saved"
    saved: Vec<Cand>,
    saved_subs: Vec<(String, String)>,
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
    let mut r = http::get(&format!("{}/api/resolve", cfg().solis_api)).ua(CINE_AGENT).header("Accept", "application/json").timeout(7.0).query("id", &j.tmdb).query("type", if j.tv { "tv" } else { "movie" });
    if j.tv {
        r = r.query("season", &j.s).query("episode", &j.e);
    }
    let resp = r.send();
    let v = resp.as_ref().map(|r| r.json()).unwrap_or(Value::Null);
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
        let opts = if vstr(alt(&[&s["type"], &json!("hls")])) == "hls" { PICKY.to_string() } else { String::new() };
        c.push(Cand {
            name: format!("solis/{}", if be.is_empty() { "?".into() } else { be }),
            quality: q.to_lowercase().replace("4k", "2160p"),
            url: vstr(&s["url"]),
            referer: vstr(&s["referer"]),
            ua: vstr(&s["userAgent"]),
            opts,
            origin: String::new(),
        });
    }
    let mut subs: Vec<Value> = v["subtitles"].as_array().cloned().unwrap_or_default();
    for s in v["sources"].as_array().into_iter().flatten() {
        subs.extend(s["subtitles"].as_array().cloned().unwrap_or_default());
    }
    subs.sort_by_key(|x| vstr(&x["url"]));
    subs.dedup_by_key(|x| vstr(&x["url"]));
    let subs = subs.iter().filter(|x| !vstr(&x["url"]).is_empty()).map(|x| (vstr(alt(&[&x["language"], &json!("und")])), vstr(&x["url"]).replace(' ', "%20"))).collect();
    let w = if c.is_empty() { why(&resp) } else { String::new() };
    (c, subs, w)
}

/// cno.to: the api answers with the HLS master itself (the probe tells whether it has the title)
fn res_cno(j: &Job) -> Found {
    let p = j.path();
    let c = vec![cand("cno", "1080p", &format!("https://cno.to/api/s/21/{p}?v=3"), "https://cno.to/")];
    let v = http::get(&format!("https://cno.to/api/subs/list/{p}")).ua(CINE_AGENT).referer("https://cno.to/").timeout(10.0).json();
    let subs = v["files"].as_array().into_iter().flatten().filter(|f| !vstr(&f["id"]).is_empty()).map(|f| (vstr(alt(&[&f["lang"], &json!("und")])), format!("https://cno.to/api/subs/file/{p}/{}.vtt", vstr(&f["id"])))).collect();
    (c, subs, String::new())
}

/// vidrift: the embed page carries the stream urls and subtitles in a json blob
fn res_vidrift(j: &Job) -> Found {
    let resp = http::get(&format!("https://embed.vidrift.net/embed/{}", j.path())).ua(CINE_AGENT).referer("https://vidrift.net/").timeout(12.0).send();
    let page = match &resp {
        Ok(r) if r.ok() => r.body.clone(),
        _ => return (Vec::new(), Vec::new(), why(&resp)),
    };
    let blob = util::after(&page, "var embedMeta = ");
    let blob = blob.split('<').next().unwrap_or("");
    let Some(Ok(v)) = serde_json::Deserializer::from_str(blob).into_iter::<Value>().next() else { return (Vec::new(), Vec::new(), "doesn't have it".into()) };
    let c: Vec<Cand> = [("bigbang", "bigbangUrl"), ("vexon", "vexonUrl"), ("evion", "evionUrl")]
        .iter()
        .filter(|(_, k)| vstr(&v[*k]).starts_with("http"))
        .map(|(n, k)| cand(&format!("vidrift/{n}"), "1080p", &vstr(&v[*k]), "https://embed.vidrift.net/"))
        .collect();
    let w = if c.is_empty() { "doesn't have it".to_string() } else { String::new() };
    (c, subs_of(&v["bigbangSubtitles"], "lang"), w)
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
    let res: Vec<(String, Result<http::Resp, String>)> = std::thread::scope(|s| {
        let h: Vec<_> = ["s40", "s70", "s62"]
            .iter()
            .map(|srv| {
                let mut b = body.clone();
                b["srv"] = json!(srv);
                s.spawn(move || {
                    let r = http::request("POST", "https://api.bingr.st/api/stream").ua(CINE_AGENT).header("Origin", "https://bingr.st").referer("https://bingr.st/").timeout(15.0).send_json(&b);
                    (srv.to_string(), r)
                })
            })
            .collect();
        h.into_iter().filter_map(|x| x.join().ok()).collect()
    });
    let mut c = Vec::new();
    let mut subs = Vec::new();
    for (srv, r) in &res {
        let v = r.as_ref().map(|r| r.json()).unwrap_or(Value::Null);
        for s in v["sources"].as_array().into_iter().flatten() {
            let label = vstr(alt(&[&s["label"], &json!("Original")]));
            if vstr(&s["url"]).starts_with("http") && label.to_lowercase().starts_with("original") {
                c.push(cand(&format!("bingr/{srv}"), &vstr(alt(&[&s["quality"], &json!("1080p")])).to_lowercase(), &vstr(&s["url"]), "https://bingr.st/"));
            }
        }
        subs.extend(subs_of(&v["subtitles"], "lang"));
    }
    let w = if c.is_empty() { res.first().map(|(_, r)| why(r)).unwrap_or_default() } else { String::new() };
    (c, subs, w)
}

/// 111477: raw mkv/mp4 remux files, very large, no subtitles: last in line, and the source that takes over when the
/// others only have a poor copy (see LOW_KBPS)
fn res_a11(j: &Job) -> Found {
    let cfgs = util::b64_url(b"https://a.111477.xyz/::sort=file-desc::limit=5");
    let p = if j.tv { format!("series/{}:{}:{}", j.id.trim_start_matches("tv-"), j.s, j.e) } else { format!("movie/tmdb:{}", j.tmdb) };
    let resp = http::get(&format!("https://st.111477.xyz/config/{cfgs}/stream/{p}.json")).ua(CINE_AGENT).timeout(7.0).send();
    let v = resp.as_ref().map(|r| r.json()).unwrap_or(Value::Null);
    // the order to try: 1080p, 720p, then 4K (60 Mbps remuxes stutter over a home connection), then the rest; a file
    // dubbed into another language (its title names no English) after those; smaller files first ("[a11 36.4 GB]")
    let mut l: Vec<(u8, bool, f64, Cand)> = v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| vstr(&s["url"]).starts_with("http"))
        .map(|s| {
            let t = vstr(alt(&[&s["title"], &s["name"]]));
            let q = ["2160", "1080", "720", "480"].iter().find(|q| t.contains(&format!("{q}p"))).unwrap_or(&"1080");
            let up = t.to_uppercase();
            let dub = ["TELUGU", "TAMIL", "HINDI", "MALAYALAM", "KANNADA"].iter().any(|x| up.contains(x)) && !up.contains("ENG") && !up.contains("MULTI");
            let gb = util::between(&t, "[a11 ", "]").split_whitespace().collect::<Vec<_>>();
            let size = gb.first().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) * if gb.get(1) == Some(&"MB") { 0.001 } else { 1.0 };
            let rank = match *q { "1080" => 0, "720" => 1, "2160" => 2, _ => 3 };
            (rank, dub, size, cand("a11", &format!("{q}p"), &vstr(&s["url"]), ""))
        })
        .collect();
    l.sort_by(|a, b| (a.1, a.0).cmp(&(b.1, b.0)).then(a.2.total_cmp(&b.2)));
    let c: Vec<Cand> = l.into_iter().map(|x| x.3).collect();
    let w = if c.is_empty() { why(&resp) } else { String::new() };
    (c, Vec::new(), w)
}

/// vixsrc: the api names an embed page, which carries the playlist url and its token. HLS 720p with an Italian and an
/// English audio track (lang=en makes English the default) and its subtitles inside the master. Never add h=1 (1080p):
/// it answers 403 unless the page says canPlayFHD
fn res_vix(j: &Job) -> Found {
    let get = |u: &str| http::get(u).ua(CINE_AGENT).referer("https://vixsrc.to/").header("Origin", "https://vixsrc.to").timeout(6.0).send();
    let resp = get(&format!("https://vixsrc.to/api/{}", j.path()));
    let src = match &resp {
        Ok(r) if r.ok() => vstr(&r.json()["src"]),
        _ => return (Vec::new(), Vec::new(), why(&resp)),
    };
    if !src.starts_with('/') {
        return (Vec::new(), Vec::new(), "doesn't have it".into());
    }
    let page = match get(&format!("https://vixsrc.to{src}")) {
        Ok(r) if r.ok() => r.body,
        r => return (Vec::new(), Vec::new(), why(&r)),
    };
    // window.masterPlaylist = { params: { 'token': '…', 'expires': '…', … }, url: 'https://vixsrc.to/playlist/<id>' }
    let mp = util::after(&page, "masterPlaylist");
    let quoted = |key: &str| util::between(util::after(mp, key), "'", "'").to_string();
    let (token, expires, url) = (quoted("'token'"), quoted("'expires'"), quoted("url:"));
    if token.is_empty() || !url.starts_with("http") {
        return (Vec::new(), Vec::new(), "page changed, no playlist".into());
    }
    let mut c = cand("vix", "720p", &format!("{url}?token={token}&expires={expires}&lang=en"), "https://vixsrc.to/");
    c.opts = "alang=eng,en".into();
    (vec![c], Vec::new(), String::new())
}

/// Vidly (vidly.pro, also behind embed.filmu.in): the server-rendered embed page carries the HLS master itself (a
/// preload link), no api, token or key. Often 1080p with English (and other) audio tracks and English subtitles inside
/// the master; some titles come from a proxy in 480p only, and those are left to the other sources (the search ranks by
/// source, not quality)
fn res_vidly(j: &Job) -> Found {
    let resp = http::get(&format!("https://vidly.pro/{}", j.path())).ua(CINE_AGENT).timeout(8.0).send();
    let page = match &resp {
        Ok(r) if r.ok() => r.body.clone(),
        _ => return (Vec::new(), Vec::new(), why(&resp)),
    };
    let Some(url) = page
        .split("href=\"")
        .skip(1)
        .filter_map(|x| x.split('"').next())
        .map(|x| x.replace("&amp;", "&"))
        .find(|x| x.starts_with("https://") && x.contains(".m3u8"))
    else {
        return (Vec::new(), Vec::new(), "doesn't have it".into());
    };
    let master = http::get(&url).ua(CINE_AGENT).referer("https://vidly.pro/").timeout(6.0).text().unwrap_or_default();
    let top = master.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")).filter_map(crate::model::height).max().unwrap_or(0);
    if top > 0 && top < 720 {
        return (Vec::new(), Vec::new(), format!("only {top}p"));
    }
    let mut c = cand("vidly", &format!("{}p", if top > 0 { top } else { 1080 }), &url, "https://vidly.pro/");
    c.opts = "alang=eng,en".into();
    (vec![c], Vec::new(), String::new())
}

/// subs2.wing.st, the subtitle index behind cinejoy: OpenSubtitles and ShowBox subtitles by TMDB id in ~50
/// languages, no key. Only the wanted languages (ANI_CLI_SUB_LANGS), SRT/VTT only (the MicroDVD ".sub" files have no
/// timestamps the player can read), OpenSubtitles first: those come re-encoded to UTF-8. (lang, url)
fn wing_subs(j: &Job) -> Vec<(String, String)> {
    let mut r = http::get("https://subs2.wing.st/subtitles").ua(CINE_AGENT).timeout(6.0).query("type", if j.tv { "tv" } else { "movie" }).query("tmdb", &j.tmdb);
    if j.tv {
        r = r.query("season", &j.s).query("episode", &j.e);
    }
    let v = r.json();
    let langs = &cfg().sub_langs;
    let mut l: Vec<(bool, String, String)> = v["subtitles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| matches!(vstr(&x["type"]).as_str(), "srt" | "vtt") && vstr(&x["url"]).starts_with("http"))
        .map(|x| (vstr(&x["source"]) != "opensubs", crate::model::lang2(&vstr(&x["language"])), vstr(&x["url"])))
        .filter(|x| langs.contains(&x.1))
        .collect();
    l.sort_by_key(|x| x.0);
    l.into_iter().map(|x| (x.1, x.2)).collect()
}

/// percent-decoding of a url query value ('+' is a space)
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 3 <= b.len()).then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match (b[i], hex) {
            (_, Some(v)) => {
                out.push(v);
                i += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(url: &str, key: &str) -> String {
    let q = url.split_once('?').map(|x| x.1).unwrap_or("");
    q.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| pct_decode(v))).unwrap_or_default()
}

/// rivestream hands out its links through a relay (proxy.nimuda.top: "/m3u8?url=…&headers={json}", "/proxy?url=…",
/// "/?destination=…") that is over its daily quota most of the day. The link names the real host and the headers
/// it wants, so the host is asked directly with those: (url, user agent, referer, origin)
fn rive_unwrap(u: &str) -> (String, String, String, String) {
    if crate::miruro::host_of(u) != "proxy.nimuda.top" {
        return (u.to_string(), String::new(), "https://www.rivestream.app/".into(), String::new());
    }
    let real = match query_param(u, "url") {
        x if x.is_empty() => query_param(u, "destination"),
        x => x,
    };
    let h: Value = serde_json::from_str(&query_param(u, "headers")).unwrap_or(Value::Null);
    let g = |k: &str| h.as_object().and_then(|o| o.iter().find(|(x, _)| x.eq_ignore_ascii_case(k))).map(|(_, v)| vstr(v)).unwrap_or_default();
    (real, g("User-Agent"), g("Referer"), g("Origin"))
}

/// the rivestream sub-providers asked, fastest with 1080p and subtitles first (lobster's v5 branch). Left out: ridge
/// (vidly, asked on its own), horizon (its segments fail), primetime and faye (video wrapped in images), asiacloud (its segment relay answers 429 to players), and
/// the ones that answer null for everything
const RIVE: &[&str] = &["electra", "fortress", "citadel", "primevids", "astron", "kismet", "lumen", "arcturus"];

/// rivestream's scraper api (scrapper.rivestream.app), one sub-provider (`p`), keyed by TMDB id. Every
/// sub-provider is a source of its own ("rive/electra", …), so each is probed as soon as it answers and ranked by
/// its own speed
fn res_rive(j: &Job, p: &str) -> Found {
    let mut r = http::get("https://scrapper.rivestream.app/api/provider").ua(CINE_AGENT).header("Accept", "application/json").timeout(6.0).query("provider", p).query("id", &j.tmdb).query("cb", &(util::now() / 3000).to_string());
    if j.tv {
        r = r.query("season", &j.s).query("episode", &j.e);
    }
    let resp = r.send();
    let v = resp.as_ref().map(|r| r.json()).unwrap_or(Value::Null);
    let d = &v["data"];
    let (mut c, mut subs) = (Vec::new(), Vec::new());
    for s in d["sources"].as_array().into_iter().flatten() {
        // "1080p | English", "720p | Tamil", "4K", "HLS": other languages' dubs are left out
        let ql = vstr(&s["quality"]);
        let (q, lang) = ql.split_once('|').map(|(a, b)| (a.trim().to_string(), b.trim().to_lowercase())).unwrap_or((ql.trim().to_string(), String::new()));
        if !lang.is_empty() && !lang.starts_with("en") && lang != "original" {
            continue;
        }
        let (url, ua, referer, origin) = rive_unwrap(&vstr(&s["url"]));
        if !url.starts_with("http") {
            continue;
        }
        let q = q.to_lowercase();
        let quality = if q == "4k" { "2160p".to_string() } else if q.len() > 1 && q.ends_with('p') && q[..q.len() - 1].chars().all(|x| x.is_ascii_digit()) { q } else { "1080p".into() };
        let opts = if vstr(&s["format"]) == "mp4" { String::new() } else { PICKY.to_string() };
        c.push(Cand { name: format!("rive/{p}"), quality, url, referer, ua, opts, origin });
    }
    // whole mp4 files (arcturus): 1080p, 720p, then 4K (60 Mbps stutters over a home line), like a11
    if c.iter().all(|x| x.opts.is_empty()) {
        c.sort_by_key(|x| match x.quality.as_str() { "1080p" => 0, "720p" => 1, "2160p" => 2, _ => 3 });
    }
    // subtitles the player can fetch without special headers
    for cap in d["captions"].as_array().into_iter().flatten() {
        let (url, _, referer, origin) = rive_unwrap(&vstr(&cap["file"]));
        if !url.starts_with("http") || !origin.is_empty() || (!referer.is_empty() && referer != "https://www.rivestream.app/") {
            continue;
        }
        let label = vstr(alt(&[&cap["language"], &cap["label"]]));
        subs.push((label.split(" - ").next().unwrap_or("").trim().to_string(), url.replace(' ', "%20")));
    }
    let w = if c.is_empty() { why(&resp) } else { String::new() };
    (c, subs, w)
}

/// the configured sources with "rive" spelled out as its sub-providers
fn expand(names: &[String]) -> Vec<String> {
    names.iter().flat_map(|n| if n == "rive" { RIVE.iter().map(|p| format!("rive/{p}")).collect() } else { vec![n.clone()] }).collect()
}

/// the source names `ani --sources` lists
pub fn source_names() -> Vec<String> {
    expand(&cfg().resolvers)
}

fn run_resolver(name: &str, j: &Job) -> Found {
    match name {
        "saved" => (j.saved.clone(), j.saved_subs.clone(), String::new()),
        "vix" => res_vix(j),
        "vidly" => res_vidly(j),
        n if n.starts_with("rive/") => res_rive(j, &n[5..]),
        "solis" => res_solis(j),
        "cno" => res_cno(j),
        "vidrift" => res_vidrift(j),
        "bingr" => res_bingr(j),
        "a11" => res_a11(j),
        _ => (Vec::new(), Vec::new(), "unknown source".into()),
    }
}

/// HLS from these hosts hides its segments behind other extensions (.png, .jpg, .webp), which ffmpeg refuses otherwise
/// HLS only (other demuxers refuse the options): segments named .png and the like, and a segment the host turns
/// down (429 when busy) asked again instead of skipped
const PICKY: &str = "demuxer-lavf-o=extension_picky=0,seg_max_retry=3";

/// `range`: only the first that many bytes (0 = all of it)
fn fetch(url: &str, c: &Cand, range: u64) -> Result<http::Resp, String> {
    let r = http::get(url).ua(if c.ua.is_empty() { CINE_AGENT } else { &c.ua }).referer(&c.referer).header("Origin", &c.origin).timeout(6.0);
    if range > 0 { r.range(range) } else { r }.send()
}

/// the first media url of a playlist: its init section (EXT-X-MAP) or its first segment
fn first_media(pl: &str, base: &str) -> Option<String> {
    for l in pl.lines().map(str::trim) {
        if l.starts_with("#EXT-X-MAP:") {
            return Some(crate::model::resolve(base, util::between(l, "URI=\"", "\"")));
        }
        if !l.is_empty() && !l.starts_with('#') {
            return Some(crate::model::resolve(base, l));
        }
    }
    None
}

/// probes one stream all the way down to real video bytes, so a dead video server is found before the player opens:
/// the master playlist, the variant mpv will play (the best one) and its first segment. Ok(playlist text) for HLS,
/// Ok("") for a direct video file, Err(reason)
/// a stream's video bitrate below this is a poor copy (blocky, smeared): one that works better is preferred
const LOW_KBPS: u32 = 600;

/// whether a stream plays: its playlist, the variant mpv will take and one of its segments answer. Ok((playlist,
/// kbps)): the bitrate from that segment's size and length, when the host says its size
fn probe(c: &Cand) -> Result<(String, Option<u32>), String> {
    let r = fetch(&c.url, c, 65536)?;
    if !r.ok() {
        return Err(why(&Ok(r)));
    }
    if !r.body.starts_with("#EXTM3U") {
        let head: String = r.body.chars().take(400).collect::<String>().to_lowercase();
        let bad = head.is_empty() || ["<html", "<!doctype", "error code", "\"error\""].iter().any(|m| head.contains(m));
        return if bad { Err(why(&Ok(r))) } else { Ok((String::new(), None)) };
    }
    let master = r.body;
    let (vars, _) = crate::model::parse_master(&master, &c.url);
    let (pl, base) = match vars.first() {
        Some((_, v)) => {
            let r = fetch(v, c, 0).map_err(|e| format!("video server: {e}"))?;
            if !r.ok() || !r.body.starts_with("#EXTM3U") {
                return Err(format!("video server: {}", why(&Ok(r))));
            }
            (r.body, v.clone())
        }
        None => (master.clone(), c.url.clone()),
    };
    // a segment a third of the way in (the first are titles and dark scenes, smaller than the film), else the first
    let mut kbps = None;
    let segs: Vec<(f64, String)> = pl
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|w| w[0].starts_with("#EXTINF:") && !w[1].is_empty() && !w[1].starts_with('#'))
        .map(|w| (util::between(w[0], "#EXTINF:", ",").trim().parse().unwrap_or(0.0), crate::model::resolve(&base, w[1])))
        .collect();
    let pick = segs.get(segs.len() / 3).filter(|_| !pl.contains("#EXT-X-MAP") && !pl.contains("#EXT-X-BYTERANGE"));
    if let Some(seg) = pick.map(|x| x.1.clone()).or_else(|| first_media(&pl, &base)) {
        let r = fetch(&seg, c, 1024).map_err(|e| format!("video server: {e}"))?;
        if !r.ok() || r.body.is_empty() {
            return Err(format!("video server: {}", why(&Ok(r))));
        }
        // video hidden inside an image file (a 1x1 PNG header in front of the stream): browsers' players cut it off,
        // mpv can't read it. Hosts that only name their segments .png still send plain video, and pass
        let head: String = r.body.chars().take(48).collect();
        if head.contains("PNG\r\n") || head.contains("IHDR") || head.starts_with("GIF8") || head.contains("JFIF") || (head.starts_with("RIFF") && head.contains("WEBP")) {
            return Err("video server: segments wrapped in images (not playable in mpv)".into());
        }
        if let (Some((len, _)), Some(size)) = (pick, r.size) {
            if *len > 1.0 && size > 1024 {
                kbps = Some((size as f64 * 8.0 / len / 1000.0) as u32);
            }
        }
    }
    Ok((master, kbps))
}

fn links_of(c: &Cand, playlist: &str) -> Vec<(String, String)> {
    if playlist.contains("#EXT-X-STREAM-INF") {
        parse_master(playlist, &c.url)
    } else {
        vec![(if c.quality.is_empty() { "1080p".into() } else { c.quality.clone() }, c.url.clone())]
    }
}

fn opts_of(c: &Cand, playlist: &str) -> String {
    // never force demuxer-lavf-format=hls: mpv applies it to every file, the subtitle file too
    let hls = playlist.starts_with("#EXTM3U") || c.url.contains(".m3u8") || c.name == "vix";
    let mut o: Vec<&str> = c.opts.split('|').filter(|x| !x.is_empty()).collect();
    if hls && !o.contains(&PICKY) {
        o.push(PICKY);
    }
    o.join("|")
}

/// a stream that works is held back this long for a better-ranked source still being asked or probed (vidly answers
/// in 0.3-0.7 s on most days; when it is slower, a working stream now beats waiting for it)
const GRACE: std::time::Duration = std::time::Duration::from_millis(800);
/// how long a poor copy (under LOW_KBPS) that works waits for a better stream
const POOR_GRACE: std::time::Duration = std::time::Duration::from_millis(3000);
/// streams on hosts that failed lately are probed after this, if nothing works by then
const HELD_AFTER: std::time::Duration = std::time::Duration::from_millis(2500);
/// the whole search gives up after this (a probe is at most three 6s requests)
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);

enum Ev {
    Res(usize, Found),
    Probe(usize, Result<(String, Option<u32>), String>),
}

struct Gathered {
    /// (resolver, what it found), only the resolvers that answered
    found: Vec<(String, Found)>,
    cands: Vec<Cand>,
    /// (stream name, why its probe failed)
    fails: Vec<(String, String)>,
    /// (index into cands, playlist)
    won: Option<(usize, String)>,
    /// the resolver of every stream in `cands`
    from: Vec<String>,
    /// the streams whose probe worked (indexes into cands)
    working: Vec<usize>,
    /// the streams whose probe failed (indexes into cands)
    failed: Vec<usize>,
    /// how each resolver did, for crate::sources
    outcomes: Vec<(String, crate::sources::Outcome)>,
}

/// the tallest variant a master lists (0 when it is not a master)
fn top_height(playlist: &str) -> u32 {
    playlist.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")).filter_map(crate::model::height).max().unwrap_or(0)
}

/// every resolver at once; each stream is probed the moment its resolver answers (not once all of them have), so a
/// slow or hung resolver no longer holds up the others. The best-ranked working stream wins, or, GRACE after the
/// first stream works, the best-ranked one working by then
fn gather(job: std::sync::Arc<Job>, names: &[String]) -> Gathered {
    use std::sync::mpsc;
    use std::time::Instant;
    let (tx, rx) = mpsc::channel::<Ev>();
    for (i, n) in names.iter().enumerate() {
        let (tx, j, n) = (tx.clone(), job.clone(), n.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Ev::Res(i, run_resolver(&n, &j)));
        });
    }
    let spawn_probe = |k: usize, c: Cand| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Ev::Probe(k, probe(&c)));
        });
    };
    let mut found: Vec<Option<Found>> = vec![None; names.len()];
    // (resolver index, stream), in arrival order; state: None = not probed yet / probing
    let mut cands: Vec<(usize, Cand)> = Vec::new();
    let mut state: Vec<Option<Result<String, String>>> = Vec::new();
    let mut rate: Vec<Option<u32>> = Vec::new(); // kbps, when the probe could tell
    let mut held: Vec<usize> = Vec::new(); // hosts that failed lately: probed only when nothing else works
    let mut probing = 0usize;
    let mut seen = std::collections::HashSet::new();
    let (start, mut first_ok) = (Instant::now(), None::<Instant>);
    // per resolver: when its first stream worked (ms) and how tall it was
    let mut ok_at: Vec<Option<(u64, u32)>> = vec![None; names.len()];
    // the best-ranked working stream that is not a poor copy, and whether a better-ranked one may still turn up; with
    // only poor copies working, the best-ranked of those, held back while anything else is still being asked
    let best = |found: &[Option<Found>], cands: &[(usize, Cand)], state: &[Option<Result<String, String>>], rate: &[Option<u32>], held: &[usize]| {
        let (mut blocked, mut low) = (false, None);
        for (i, f) in found.iter().enumerate() {
            if f.is_none() {
                blocked = true;
                continue;
            }
            for (k, _) in cands.iter().enumerate().filter(|(_, (r, _))| *r == i) {
                match &state[k] {
                    Some(Ok(_)) if rate[k].is_some_and(|r| r < LOW_KBPS) => low = low.or(Some(k)),
                    Some(Ok(_)) => return Some((k, blocked, false)),
                    None if !held.contains(&k) => blocked = true,
                    _ => {}
                }
            }
        }
        // a host that failed lately may still have a good copy: worth asking before settling for a poor one
        let held_left = held.iter().any(|&k| state[k].is_none());
        low.map(|k| (k, blocked || held_left, true))
    };
    let won = loop {
        if let Some((k, blocked, poor)) = best(&found, &cands, &state, &rate, &held) {
            // a poor copy waits longer for a better one (the remux hosts answer in 1-3 s)
            let waited = first_ok.map(|t| t.elapsed() >= if poor { POOR_GRACE } else { GRACE }).unwrap_or(false);
            if !blocked || waited || start.elapsed() >= DEADLINE {
                break Some(k);
            }
        }
        let resolvers_done = found.iter().all(Option::is_some);
        // a host that failed lately gets its turn once the rest is done, or once HELD_AFTER has passed with nothing
        // working yet: a slow resolver timing out must not keep a fast host that merely failed once waiting
        let impatient = first_ok.is_none() && start.elapsed() >= HELD_AFTER && !held.is_empty();
        if (resolvers_done && probing == 0) || impatient {
            if held.is_empty() {
                break None;
            }
            for k in std::mem::take(&mut held) {
                probing += 1;
                spawn_probe(k, cands[k].1.clone());
            }
            continue;
        }
        if start.elapsed() >= DEADLINE {
            break None;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(Ev::Res(i, f)) => {
                for c in f.0.iter().filter(|c| seen.insert(c.url.clone())) {
                    let k = cands.len();
                    cands.push((i, c.clone()));
                    state.push(None);
                    rate.push(None);
                    if crate::miruro::host_dead(&crate::miruro::host_of(&c.url)) {
                        held.push(k);
                    } else {
                        probing += 1;
                        spawn_probe(k, c.clone());
                    }
                }
                found[i] = Some(f);
            }
            Ok(Ev::Probe(k, r)) => {
                probing -= 1;
                match &r {
                    Ok((pl, kbps)) => {
                        first_ok.get_or_insert_with(Instant::now);
                        rate[k] = *kbps;
                        let ri = cands[k].0;
                        if ok_at[ri].is_none() {
                            let h = match top_height(pl) {
                                0 => cands[k].1.quality.trim_end_matches('p').parse().unwrap_or(0),
                                h => h,
                            };
                            ok_at[ri] = Some((start.elapsed().as_millis() as u64, h));
                        }
                        if std::env::var_os("ANI_CLI_PROBE_LOG").is_some() {
                            eprintln!("probe {:.1}s {}: {}", start.elapsed().as_secs_f64(), cands[k].1.name, kbps.map(|x| format!("{x} kbps")).unwrap_or("? kbps".into()));
                        }
                    }
                    // a source that just doesn't have this title is not a dead host, and neither is one whose remembered
                    // ("saved") url has merely expired: that only says the old token ran out
                    Err(e) if !e.ends_with("doesn't have it") && names[cands[k].0] != "saved" => crate::miruro::dead_note(&crate::miruro::host_of(&cands[k].1.url)),
                    Err(_) => {}
                }
                state[k] = Some(r.map(|x| x.0));
            }
            Err(_) => {}
        }
    };
    // subtitles: when no track in the first wanted language is in yet, give the resolvers still asking a moment longer
    let first = cfg().sub_langs[0].clone();
    let has_en = |found: &[Option<Found>]| found.iter().flatten().any(|f| f.1.iter().any(|(l, _)| crate::model::lang2(l) == first));
    if won.is_some() && !has_en(&found) {
        let until = Instant::now() + std::time::Duration::from_millis(1500);
        while !has_en(&found) && found.iter().any(Option::is_none) {
            let Some(left) = until.checked_duration_since(Instant::now()) else { break };
            match rx.recv_timeout(left) {
                Ok(Ev::Res(i, f)) => found[i] = Some(f),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    use crate::sources::Outcome;
    let elapsed = start.elapsed().as_millis() as u64;
    let outcomes = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mine: Vec<usize> = (0..cands.len()).filter(|&k| cands[k].0 == i).collect();
            let o = if let Some((ms, h)) = ok_at[i] {
                Outcome::Ok(ms, h)
            } else if let Some(f) = &found[i] {
                let errs: Vec<&String> = mine.iter().filter_map(|&k| state[k].as_ref().and_then(|r| r.as_ref().err())).collect();
                if mine.iter().any(|&k| state[k].is_none()) {
                    Outcome::Slower(elapsed)
                } else if (f.0.is_empty() && (f.2.is_empty() || f.2.contains("doesn't have it") || f.2.starts_with("only "))) || (!errs.is_empty() && errs.iter().all(|e| e.ends_with("doesn't have it"))) {
                    Outcome::Miss
                } else {
                    Outcome::Fail
                }
            } else if won.is_some() {
                Outcome::Slower(elapsed)
            } else {
                Outcome::Fail
            };
            (n.clone(), o)
        })
        .filter(|(n, _)| n != "saved")
        .collect();
    let fails = cands.iter().zip(&state).filter_map(|((_, c), s)| match s {
        Some(Err(e)) => Some((c.name.clone(), e.clone())),
        _ => None,
    });
    let fails = fails.collect();
    // streams in preference order (resolver order, then the resolver's own order), not arrival order
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by_key(|&k| cands[k].0);
    let won = won.map(|k| (order.iter().position(|&x| x == k).unwrap_or(0), state[k].clone().and_then(Result::ok).unwrap_or_default()));
    let working = order.iter().enumerate().filter(|(_, &k)| matches!(state[k], Some(Ok(_)))).map(|(i, _)| i).collect();
    let failed = order.iter().enumerate().filter(|(_, &k)| matches!(state[k], Some(Err(_)))).map(|(i, _)| i).collect();
    Gathered {
        found: names.iter().cloned().zip(found).filter_map(|(n, f)| f.map(|f| (n, f))).collect(),
        from: order.iter().map(|&k| names[cands[k].0].clone()).collect(),
        cands: order.into_iter().map(|k| cands[k].1.clone()).collect(),
        fails,
        won,
        working,
        failed,
        outcomes,
    }
}

/// episode `ep`: every resolver at once, every stream probed at once, the first in preference order that answers wins.
/// The rest go along as fallbacks for the player. Err says, per source, why nothing played
pub fn stream(id: &str, ep: &str) -> Result<Stream, String> {
    let tmdb = tmdb(id).ok_or("no TMDB id for it, so no source can be asked")?;
    let tv = id.starts_with("tv-");
    let (s, e) = if tv {
        if crate::episodes::se_of(id, ep).is_none() {
            episodes(id, false);
        }
        crate::episodes::se_of(id, ep).ok_or("unknown episode")?
    } else {
        (String::new(), String::new())
    };
    // the sources by measured speed; the one that won for this title last time first, and the streams that worked
    // then ahead of everything (they are probed like the rest, so stale ones only cost a request)
    let bkey = crate::sources::key(id, ep);
    let remembered = crate::sources::best(&bkey);
    let mut names = crate::sources::rank(&source_names());
    let (mut saved, mut saved_subs) = (Vec::new(), Vec::new());
    if let Some(b) = &remembered {
        if let Some(i) = names.iter().position(|n| *n == b.source) {
            let n = names.remove(i);
            names.insert(0, n);
        }
        saved = b.cands.iter().filter_map(cand_from).collect();
        saved_subs = b.subs.clone();
        if !saved.is_empty() {
            names.insert(0, "saved".into());
        }
    }
    let job = std::sync::Arc::new(Job { id: id.to_string(), tmdb, tv, s, e, saved, saved_subs });
    // the subtitle index is asked alongside the stream search (it is not a resolver: it has no streams to wait for)
    let (wtx, wrx) = std::sync::mpsc::channel();
    let wing_since = std::time::Instant::now();
    if cfg().wing_subs {
        let j = job.clone();
        std::thread::spawn(move || {
            let _ = wtx.send(wing_subs(&j));
        });
    }
    let g = gather(job, &names);
    crate::sources::record(&g.outcomes);
    let (found, cands, fails, from) = (g.found, g.cands, g.fails, g.from);
    let Some((win, playlist)) = g.won else {
        // "cno: doesn't have it · solis: over its daily quota · …"
        let mut why: Vec<String> = Vec::new();
        crate::sources::forget_urls(&bkey);
        let mut rive_seen = false;
        for n in names.iter().filter(|n| *n != "saved") {
            // rivestream's sub-providers: one line for all of them unless one of them had more to say
            if n.starts_with("rive/") {
                let f = found.iter().find(|(x, _)| x == n);
                let quiet = f.map(|(_, f)| f.0.is_empty() && (f.2.is_empty() || f.2 == "doesn't have it")).unwrap_or(false);
                if quiet {
                    if !rive_seen {
                        rive_seen = true;
                        why.push("rive: doesn't have it".to_string());
                    }
                    continue;
                }
            }
            let w = match found.iter().find(|(x, _)| x == n) {
                None => "no answer in time".to_string(),
                Some((_, f)) if !f.2.is_empty() => f.2.clone(),
                Some((_, f)) => {
                    // a stream's name is its source ("vix", "rive/electra") or the source plus its server ("solis/x")
                    let mine: Vec<&String> = fails.iter().filter(|(c, _)| c == n || c.strip_prefix(n.as_str()).is_some_and(|r| r.starts_with('/'))).map(|(_, e)| e).collect();
                    if f.0.is_empty() { "doesn't have it".into() } else if let Some(e) = mine.first() { (*e).clone() } else { "no answer in time".into() }
                }
            };
            why.push(format!("{n}: {w}"));
        }
        return Err(why.join(" · "));
    };
    let c = &cands[win];
    // the winner's resolver ("saved" stands for the source that found it the first time)
    let wsrc = from.get(win).cloned().unwrap_or_default();
    // subtitles in the wanted languages: the winner's own first (timed to its cut), then wing.st's (reliable, and it
    // answers in well under a second, so this rarely waits, never past 3s from the start), then the other resolvers'
    // (some list subtitles for titles they cannot play, on hosts that refuse bots). The player takes, per language,
    // the first one that answers
    let wname = wsrc.as_str();
    let mut sseen = std::collections::HashSet::new();
    let mut sub_cands = Vec::new();
    let mut add = |lang: &str, url: &str, sub_cands: &mut Vec<SubCand>| {
        let l = crate::model::lang2(lang);
        if cfg().sub_langs.contains(&l) && sseen.insert(url.to_string()) {
            sub_cands.push(SubCand { url: url.to_string(), lang: l, ..Default::default() });
        }
    };
    let of = |r: &str| found.iter().find(|(n, _)| n == r).map(|(_, f)| f.1.clone()).unwrap_or_default();
    for (lang, url) in of(wname) {
        add(&lang, &url, &mut sub_cands);
    }
    let left = std::time::Duration::from_secs(3).saturating_sub(wing_since.elapsed());
    for (lang, url) in wrx.recv_timeout(left).unwrap_or_default() {
        add(&lang, &url, &mut sub_cands);
    }
    for r in names.iter().filter(|n| n.as_str() != wname) {
        for (lang, url) in of(r) {
            add(&lang, &url, &mut sub_cands);
        }
    }
    // fallbacks: every other stream that did not fail its probe, in preference order
    // by index, not name: several streams share a name (a11 gives up to five), and one failing hid all of them
    let alts = cands
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != win && !g.failed.contains(i))
        .take(8)
        .map(|(_, x)| Alt { link: x.url.clone(), referer: x.referer.clone(), hdr: origin_hdr(x), ua: x.ua.clone(), opts: opts_of(x, ""), note: x.name.clone() })
        .collect();
    // remember what worked: the winner first, then the other streams whose probe worked
    let keep: Vec<Value> = std::iter::once(win).chain(g.working.iter().copied().filter(|&i| i != win)).take(5).map(|i| cand_json(&cands[i])).collect();
    let src = if wsrc == "saved" { remembered.as_ref().map(|b| b.source.clone()).unwrap_or_default() } else { wsrc.clone() };
    let subs_kept: Vec<(String, String)> = sub_cands.iter().map(|s| (s.lang.clone(), s.url.clone())).collect();
    crate::sources::remember(&bkey, &src, &keep, &subs_kept);
    let hls = trim_master(&playlist, &c.url, &cfg().sub_langs);
    Ok(Stream { links: links_of(c, &playlist), referer: c.referer.clone(), hdr: origin_hdr(c), ua: c.ua.clone(), opts: opts_of(c, &playlist), sub_cands, note: if wsrc == "saved" { format!("{} (remembered)", c.name) } else { c.name.clone() }, alts, hls, ..Default::default() })
}

fn origin_hdr(c: &Cand) -> String {
    if c.origin.is_empty() { String::new() } else { format!("Origin: {}", c.origin) }
}

fn cand_json(c: &Cand) -> Value {
    json!({ "name": c.name, "quality": c.quality, "url": c.url, "referer": c.referer, "ua": c.ua, "opts": c.opts, "origin": c.origin })
}

fn cand_from(v: &Value) -> Option<Cand> {
    let g = |k: &str| vstr(&v[k]);
    g("url").starts_with("http").then(|| Cand { name: g("name"), quality: g("quality"), url: g("url"), referer: g("referer"), ua: g("ua"), opts: g("opts"), origin: g("origin") })
}

/// the attributes of an HLS tag line ("#EXT-X-MEDIA:TYPE=AUDIO,URI=\"a,b.m3u8\"" → [("TYPE","AUDIO"), ("URI","a,b.m3u8")])
fn hls_attrs(line: &str) -> Vec<(String, String)> {
    let body = line.split_once(':').map(|x| x.1).unwrap_or("");
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for ch in body.chars().chain(std::iter::once(',')) {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                if let Some((k, v)) = cur.split_once('=') {
                    out.push((k.trim().to_string(), v.trim().to_string()));
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    out
}

/// mpv's HLS reader opens every rendition a master lists before the first frame: each subtitle playlist, each audio
/// playlist and the first segments of every audio track, one after another. vidly lists 25 subtitle and 18 audio
/// languages, 40+ requests: seconds, and on a slow host 10 and more. mpv gets a copy with only what it will play:
/// the best video variant, the default and English audio, and the subtitles in ANI_CLI_SUB_LANGS, every url made
/// absolute. "" when there is nothing to leave out
fn trim_master(text: &str, base: &str, sub_langs: &[String]) -> String {
    if !text.contains("#EXT-X-MEDIA") || !text.contains("#EXT-X-STREAM-INF") {
        return String::new();
    }
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let attr = |l: &str, k: &str| hls_attrs(l).into_iter().find(|(x, _)| x == k).map(|(_, v)| v).unwrap_or_default();
    // the best variant: the tallest, then the highest bandwidth
    let best = (0..lines.len())
        .filter(|&i| lines[i].starts_with("#EXT-X-STREAM-INF") && lines.get(i + 1).is_some_and(|u| !u.starts_with('#')))
        .max_by_key(|&i| (crate::model::height(lines[i]).unwrap_or(0), attr(lines[i], "BANDWIDTH").parse::<u64>().unwrap_or(0)));
    let Some(bi) = best else { return String::new() };
    let (agroup, sgroup) = (attr(lines[bi], "AUDIO"), attr(lines[bi], "SUBTITLES"));
    let medias: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with("#EXT-X-MEDIA:")).collect();
    let in_group = |l: &str, t: &str, g: &str| attr(l, "TYPE") == t && !g.is_empty() && attr(l, "GROUP-ID") == g;
    let lang = |l: &str| crate::model::lang2(&attr(l, "LANGUAGE"));
    let mut audio: Vec<&str> = medias.iter().copied().filter(|l| in_group(l, "AUDIO", &agroup) && (attr(l, "DEFAULT") == "YES" || lang(l) == "en")).collect();
    if audio.is_empty() {
        audio = medias.iter().copied().filter(|l| in_group(l, "AUDIO", &agroup)).take(1).collect();
    }
    let subs: Vec<&str> = medias.iter().copied().filter(|l| in_group(l, "SUBTITLES", &sgroup) && sub_langs.contains(&lang(l))).collect();
    let kept = 1 + audio.len() + subs.len();
    let total = medias.len() + lines.iter().filter(|l| l.starts_with("#EXT-X-STREAM-INF") || l.starts_with("#EXT-X-I-FRAME")).count();
    if kept >= total {
        return String::new();
    }
    let abs = |l: &str| match util::between(l, "URI=\"", "\"") {
        "" => l.to_string(),
        u => l.replacen(&format!("URI=\"{u}\""), &format!("URI=\"{}\"", crate::model::resolve(base, u)), 1),
    };
    let mut out: Vec<String> = lines.iter().filter(|l| l.starts_with("#EXTM3U") || l.starts_with("#EXT-X-VERSION") || l.starts_with("#EXT-X-INDEPENDENT")).map(|l| l.to_string()).collect();
    out.extend(audio.iter().chain(&subs).map(|l| abs(l)));
    out.extend(medias.iter().filter(|l| in_group(l, "CLOSED-CAPTIONS", &attr(lines[bi], "CLOSED-CAPTIONS"))).map(|l| abs(l)));
    // no subtitles kept: the variant must not point at a group that is gone
    let inf = if subs.is_empty() && !sgroup.is_empty() { lines[bi].replacen(&format!(",SUBTITLES=\"{sgroup}\""), "", 1) } else { lines[bi].to_string() };
    out.push(inf);
    out.push(crate::model::resolve(base, lines[bi + 1]));
    out.join("\n") + "\n"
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

// ----- top and new titles: browse, pre-warm, benchmark --------------------------------------------------------------

/// a Cinemeta catalog as rows: `kind` movie|series, `cat` top|year|imdbRating, `genre` (for year: the year)
pub fn catalog(kind: &str, cat: &str, genre: &str) -> Vec<Row> {
    let g = if genre.is_empty() { String::new() } else { format!("/genre={}", util::uri(genre)) };
    let f = cfg().c(&format!("search/cat-{kind}-{cat}-{}.tsv", hash_of(&g)));
    if fresh(&f, 360) {
        return crate::model::rows_from(&util::read(&f).unwrap_or_default());
    }
    let v = http::get(&format!("{}/catalog/{kind}/{cat}{g}.json", cfg().cine_api)).timeout(10.0).json();
    let movie = kind == "movie";
    let rows: Vec<Row> = v["metas"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| vstr(&m["id"]).starts_with("tt"))
        .map(|m| {
            let rel = vstr(&m["releaseInfo"]);
            Row {
                id: format!("{}{}", if movie { "mv-" } else { "tv-" }, vstr(&m["id"])),
                title: util::flat(&vstr(&m["name"])),
                poster: vstr(&m["poster"]).replacen("/poster/small/", "/poster/medium/", 1),
                eps: if movie { "1".into() } else { String::new() },
                desc: util::flat(&vstr(&m["description"])),
                hint: format!("{}{}", if movie { "movie" } else { "series" }, if rel.is_empty() { String::new() } else { format!(" · {rel}") }),
                ..Default::default()
            }
        })
        .collect();
    if !rows.is_empty() {
        write_atomic(&f, &crate::model::rows_tsv(&rows, true));
    }
    rows
}

/// popular now (Cinemeta's "top") and this year's releases, without repeats: `kind` movies|series|all
pub fn top_and_new(kind: &str, n: usize) -> Vec<Row> {
    let year = (1970 + util::now() / 31_556_952).to_string();
    let mut out: Vec<Row> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for k in ["movie", "series"].iter().filter(|k| kind == "all" || (kind == "movies") == (**k == "movie")) {
        for (cat, g) in [("top", ""), ("year", year.as_str())] {
            for r in catalog(k, cat, g).into_iter().take(n) {
                if seen.insert(r.id.clone()) {
                    out.push(r);
                }
            }
        }
    }
    out
}

/// finds and remembers a working stream for the top and newest titles ahead of time, so playing one of them starts
/// with a stream already known to work and the fastest source for it (`ani --prewarm [movies|series|all] [N]`). A
/// series gets its first and its newest episode. Titles warmed within half the url lifetime are skipped
pub fn prewarm(kind: &str, n: usize, quiet: bool) {
    let rows = top_and_new(kind, n);
    let mut jobs: Vec<(Row, String)> = Vec::new();
    for r in &rows {
        let eps: Vec<String> = if r.id.starts_with("mv-") {
            vec!["1".into()]
        } else {
            let l = episodes(&r.id, false);
            let mut v: Vec<String> = l.first().into_iter().chain(l.last()).map(|e| e.num.clone()).collect();
            v.dedup();
            v
        };
        for ep in eps {
            let fresh = crate::sources::best(&crate::sources::key(&r.id, &ep)).map(|b| !b.cands.is_empty() && util::now().saturating_sub(b.at) < crate::sources::url_ttl() * 30).unwrap_or(false);
            if !fresh {
                jobs.push((r.clone(), ep));
            }
        }
    }
    if !quiet {
        crate::config::info(&format!("Warming {} streams ({} titles, {} already warm)", jobs.len(), rows.len(), rows.len().saturating_sub(jobs.iter().map(|j| &j.0.id).collect::<std::collections::HashSet<_>>().len())));
    }
    let jobs = std::sync::Mutex::new(jobs.into_iter());
    let (okc, failc) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
    std::thread::scope(|s| {
        // two at a time: more and the remux host answers 429
        for _ in 0..2 {
            s.spawn(|| while let Some((r, ep)) = jobs.lock().ok().and_then(|mut j| j.next()) {
                let t = std::time::Instant::now();
                let res = stream(&r.id, &ep);
                let label = if r.id.starts_with("tv-") { format!("{} {}", r.title, crate::episodes::se_label(&r.id, &ep)) } else { r.title.clone() };
                match res {
                    Ok(st) => {
                        okc.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if !quiet {
                            println!("  \x1b[32m✓\x1b[0m {:<44} {:<16} {:.1}s", label.chars().take(44).collect::<String>(), st.note, t.elapsed().as_secs_f64());
                        }
                    }
                    Err(e) => {
                        failc.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if !quiet {
                            println!("  \x1b[31m✗\x1b[0m {:<44} {}", label.chars().take(44).collect::<String>(), e.chars().take(90).collect::<String>());
                        }
                    }
                }
            });
        }
    });
    if !quiet {
        crate::config::info(&format!("Warm: {} found, {} without a stream", okc.into_inner(), failc.into_inner()));
    }
}

/// asks every source on its own for `id` episode `ep` (no remembered streams, no race): (source, Ok((ms, quality)) or
/// Err(why)). Each result is also a sample for the ranking
pub fn test_sources(id: &str, ep: &str) -> Vec<(String, Result<(u64, String), String>)> {
    let Some(tmdb) = tmdb(id) else { return Vec::new() };
    let tv = id.starts_with("tv-");
    let (s, e) = if tv {
        if crate::episodes::se_of(id, ep).is_none() {
            episodes(id, false);
        }
        crate::episodes::se_of(id, ep).unwrap_or_default()
    } else {
        Default::default()
    };
    let job = std::sync::Arc::new(Job { id: id.to_string(), tmdb, tv, s, e, saved: Vec::new(), saved_subs: Vec::new() });
    let names = source_names();
    std::thread::scope(|sc| {
        let h: Vec<_> = names
            .iter()
            .map(|n| {
                let j = job.clone();
                sc.spawn(move || {
                    let g = gather(j, std::slice::from_ref(n));
                    crate::sources::record(&g.outcomes);
                    let r = match (g.won, g.outcomes.first().map(|x| &x.1)) {
                        (Some((w, pl)), Some(crate::sources::Outcome::Ok(ms, h))) => {
                            let h = if *h > 0 { *h } else { top_height(&pl) };
                            Ok((*ms, if h > 0 { format!("{h}p") } else { g.cands[w].quality.clone() }))
                        }
                        _ => Err(match g.found.first() {
                            Some((_, f)) if !f.2.is_empty() => f.2.clone(),
                            Some((_, f)) if f.0.is_empty() => "doesn't have it".into(),
                            Some(_) => g.fails.first().map(|x| x.1.clone()).unwrap_or_else(|| "no answer in time".into()),
                            None => "no answer in time".into(),
                        }),
                    };
                    (n.clone(), r)
                })
            })
            .collect();
        h.into_iter().filter_map(|x| x.join().ok()).collect()
    })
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

#[cfg(test)]
mod tests {
    use super::{rive_unwrap, trim_master};

    #[test]
    fn unwraps_the_rive_relay() {
        let u = "https://proxy.nimuda.top/m3u8?url=https%3A%2F%2Fimg.rousav.tech%2Fmedia%2Fx%2Findex.m3u8%3Fapi_key%3D1&headers=%7B%22User-Agent%22%3A%22Mozilla%2F5.0%20(X)%22%2C%22Origin%22%3A%22https%3A%2F%2Fvidbolt.st%22%2C%22Referer%22%3A%22https%3A%2F%2Fvidbolt.st%2F%22%7D";
        let (url, ua, r, o) = rive_unwrap(u);
        assert_eq!(url, "https://img.rousav.tech/media/x/index.m3u8?api_key=1");
        assert_eq!((ua.as_str(), r.as_str(), o.as_str()), ("Mozilla/5.0 (X)", "https://vidbolt.st/", "https://vidbolt.st"));
        assert_eq!(rive_unwrap("https://cdn2.ngcloud.app/a.m3u8").2, "https://www.rivestream.app/");
    }

    const VIDLY: &str = "#EXTM3U
#EXT-X-VERSION:3
#EXT-X-STREAM-INF:BANDWIDTH=5000000,AUDIO=\"aac\",RESOLUTION=1920x1080,SUBTITLES=\"subs\",CLOSED-CAPTIONS=NONE
tiles.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2000000,AUDIO=\"aac\",DEFAULT=YES,RESOLUTION=1280x720,SUBTITLES=\"subs\",CLOSED-CAPTIONS=NONE
video_720p.m3u8
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"Dansk\",LANGUAGE=\"da-dk\",URI=\"subtitles_dansk.m3u8\"
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"English  [CC]\",LANGUAGE=\"en-us.[CC]\",URI=\"subtitles_englishcc.m3u8\"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aac\",LANGUAGE=\"cze\",NAME=\"[1] Czech\",URI=\"track_czech.m3u8\"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aac\",LANGUAGE=\"eng\",NAME=\"[3] English\",DEFAULT=YES,URI=\"track_english.m3u8\"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aac\",LANGUAGE=\"hin\",NAME=\"[8] Hindi, Dub\",URI=\"track_hindi.m3u8\"
";

    #[test]
    fn trims_to_what_mpv_plays() {
        let t = trim_master(VIDLY, "https://h.example/media/x/index.m3u8", &["en".to_string()]);
        let b = "https://h.example/media/x/";
        // the 1080p variant, English audio, English subtitles; urls absolute
        assert!(t.contains(&format!("\n{b}tiles.m3u8")), "{t}");
        assert!(!t.contains("video_720p"), "{t}");
        assert!(t.contains(&format!("URI=\"{b}track_english.m3u8\"")), "{t}");
        assert!(!t.contains("track_czech") && !t.contains("track_hindi"), "{t}");
        assert!(t.contains("subtitles_englishcc") && !t.contains("subtitles_dansk"), "{t}");
        assert!(t.starts_with("#EXTM3U\n#EXT-X-VERSION:3\n"), "{t}");
    }

    #[test]
    fn leaves_simple_masters_alone() {
        let plain = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=1280x720\n720.m3u8\n";
        assert_eq!(trim_master(plain, "https://h.example/a.m3u8", &["en".to_string()]), "");
    }
}
