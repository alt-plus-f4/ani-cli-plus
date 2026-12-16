//! hianime (hianime.fm, was hianime.at; the older anime provider; history entries from it keep working).

use crate::config::{cfg, die, HIANIME};
use crate::http;
use crate::model::{parse_master, Ep, Row, Stream};
use crate::util::{self, after, between, fresh, hash_of, write_atomic};

fn fetch(url: &str, referer: &str, timeout: f64) -> String {
    match http::get(url).referer(referer).timeout(timeout).send() {
        Ok(r) if r.ok() || r.body.contains("Just a moment") => r.body,
        Ok(r) => die(&format!("Request failed: HTTP {} from {url}", r.status)),
        Err(e) => die(&format!("Connection error: could not fetch {url} ({e})")),
    }
}

/// fetch for stream(): a failed request is None (the caller tries another source), not the end of the program
fn fetch_opt(url: &str, referer: &str, timeout: f64) -> Option<String> {
    http::get(url).referer(referer).timeout(timeout).send().ok().filter(|r| r.ok()).map(|r| r.body)
}

/// like fetch, but a dead host returns None instead of exiting (continue watching skips it)
fn try_fetch(url: &str, timeout: f64) -> Option<String> {
    http::get(url).timeout(timeout).text()
}

pub fn search(q: &str) -> Result<Vec<Row>, String> {
    let key = q.replace(' ', "+");
    let f = cfg().c(&format!("search/{}.tsv", hash_of(&key)));
    if fresh(&f, 60) {
        return Ok(crate::model::rows_from(&util::read(&f).unwrap_or_default()));
    }
    // encoded: a title with & or # used to cut the query short
    let page = fetch(&format!("{HIANIME}/search?keyword={}", util::uri(q)), "", 10.0);
    if page.to_lowercase().contains("<title>just a moment") {
        return Err("Blocked by cloudflare.".into());
    }
    // the top-10 sidebar repeats the result markup: cut it off first
    let main = page.split("id=\"main-sidebar\"").next().unwrap_or("").replace('\n', " ");
    let mut rows = Vec::new();
    for item in main.split("<div class=\"film-poster\">").skip(1) {
        let id = between(item, "/watch/", "\"");
        if id.is_empty() {
            continue;
        }
        let t = |s: &str| util::unescape_html(s.trim());
        rows.push(Row {
            id: id.to_string(),
            title: t(between(after(item, "film-name"), "title=\"", "\"")),
            poster: t(between(item, "<img src=\"", "\"")),
            sub: t(between(after(item, "tick-sub"), "</i>", "</div>")),
            dub: t(between(after(item, "tick-dub"), "</i>", "</div>")),
            eps: t(between(item, "tick-eps\">", "</div>")),
            desc: t(&util::strip_tags(between(item, "class=\"description\">", "</div>"))),
            hint: String::new(),
        });
    }
    if !rows.is_empty() {
        write_atomic(&f, &crate::model::rows_tsv(&rows, false));
    }
    Ok(rows)
}

/// the episode list: (hianime episode id, number). `timeout` short for continue watching (the host is often dead)
pub fn episodes(id: &str, refresh: bool, timeout: f64) -> Vec<Ep> {
    let f = cfg().c(&format!("eps/{id}"));
    let meta = cfg().c(&format!("eps/{id}.meta"));
    if !refresh && fresh(&f, 10) && meta.exists() {
        return crate::episodes::read_list(&f);
    }
    let num_id = id.rsplit('-').next().unwrap_or(id);
    let Some(page) = try_fetch(&format!("{HIANIME}/api/theme/episode/list/{num_id}"), timeout) else { return Vec::new() };
    let page = page.replace('\\', "");
    let want = format!("/watch/{id}?ep=");
    let mut eps = Vec::new();
    let mut m = String::new();
    for item in page.split("ep-item").skip(1) {
        if !item.contains(&want) {
            continue;
        }
        let num = between(item, "data-number=\"", "\"");
        let key = between(item, "data-id=\"", "\"");
        if num.is_empty() || key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        m.push_str(&format!("{num}\t{}\t\n", item.contains("ssl-item-filler") as u8));
        eps.push(Ep { key: key.to_string(), num: num.to_string() });
    }
    if !eps.is_empty() {
        write_atomic(&f, &eps.iter().map(|e| format!("{}\t{}\n", e.key, e.num)).collect::<String>());
        write_atomic(&meta, &m);
    }
    eps
}

/// the embed page ships its config as base64(json XOR "otaku-embed-v1")
fn deobfuscate(blob: &str) -> String {
    let key = b"otaku-embed-v1";
    let bytes: Vec<u8> = util::b64_decode(blob).iter().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn stream(eps: &[Ep], ep: &str, mode: &str) -> Option<Stream> {
    let key = eps.iter().find(|e| e.num == ep)?.key.clone();
    let servers = fetch_opt(&format!("{HIANIME}/api/theme/episode/servers?episodeId={key}"), "", 10.0)?.replace("\\\"", "\"");
    // only the ZokoAnime embed is understood, the other servers use other players
    let item = servers.split("server-item").find(|s| s.contains(&format!("data-type=\"{mode}\"")) && s.contains("data-server-name=\"ZokoAnime\""))?;
    let embed = String::from_utf8_lossy(&util::b64_decode(between(item, "data-hash=\"", "\""))).into_owned();
    if embed.is_empty() {
        return None;
    }
    let host_end = embed.find("://").map(|i| i + 3).and_then(|s| embed[s..].find('/').map(|j| s + j)).unwrap_or(embed.len());
    let referer = format!("{}/", &embed[..host_end]);
    let mal_id = between(&embed, "/mal/", "/").to_string();
    let page = fetch_opt(&embed, "", 10.0)?;
    let blob = between(&page, "window.__P=\"", "\"");
    if blob.is_empty() {
        return None;
    }
    let json = deobfuscate(blob);
    let master = json.split("\"src\":\"").skip(1).map(upto_quote).filter(|s| s.contains(".m3u8")).last()?.to_string();
    let subs = between(&json, "\"subtitles\":[", "}]");
    let sub = subs.split("},{").find(|s| s.contains("\"default\":true")).map(|s| between(s, "\"src\":\"", "\"").to_string()).unwrap_or_default();
    let playlist = fetch_opt(&master, &referer, 10.0)?;
    let (links, audio) = parse_master(&playlist, &master);
    let mal_id = if mal_id.chars().all(|c| c.is_ascii_digit()) { mal_id } else { String::new() };
    (!links.is_empty()).then(|| Stream { links, audio, sub, referer, mal_id, note: "hianime".into(), ..Default::default() })
}

fn upto_quote(s: &str) -> &str {
    s.split('"').next().unwrap_or("")
}
