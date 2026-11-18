//! Letterboxd: movie ratings, and your public diary / watchlist (ANI_CLI_LETTERBOXD_USER, no login: Letterboxd has
//! no public api).

use crate::config::{cfg, die, CINE_AGENT};
use crate::http;
use crate::model::Row;
use crate::util::{self, after, between, fresh, num, write_atomic};
use serde_json::{json, Value};

/// the rating of movie `id`: {rating (out of 5), count, url}, {} when Letterboxd does not know it. None for non-movies
pub fn info(id: &str) -> Option<Value> {
    let imdb = id.strip_prefix("mv-")?;
    let f = cfg().c(&format!("letterboxd/{imdb}.json"));
    if !fresh(&f, 1440) {
        let out = match http::get(&format!("https://letterboxd.com/imdb/{imdb}/")).ua(CINE_AGENT).timeout(10.0).send() {
            Ok(r) if r.url.starts_with("https://letterboxd.com/film/") => {
                let grab = |k: &str| after(&r.body, k).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>();
                json!({ "rating": num(&grab("\"ratingValue\":")), "count": num(&grab("\"ratingCount\":")), "url": r.url })
            }
            Ok(_) => json!({}),
            Err(_) => return util::read(&f).and_then(|s| serde_json::from_str(&s).ok()),
        };
        write_atomic(&f, &(out.to_string() + "\n"));
        return Some(out);
    }
    util::read(&f).and_then(|s| serde_json::from_str(&s).ok())
}

fn user() -> &'static str {
    &cfg().letterboxd_user
}

/// your diary (cached 15 min): tmdb id, slug, title, year, rating, watched date, rewatch, liked, poster
pub fn diary() -> Vec<[String; 9]> {
    let u = user();
    if u.is_empty() {
        return Vec::new();
    }
    let f = cfg().c(&format!("letterboxd/diary-{u}.tsv"));
    if !fresh(&f, 15) {
        if let Some(rss) = http::get(&format!("https://letterboxd.com/{u}/rss/")).ua(CINE_AGENT).timeout(12.0).text() {
            let rss = rss.replace(['\n', '\t'], " ");
            let mut out = String::new();
            for rec in rss.split("</item>") {
                if !rec.contains("<letterboxd:filmTitle>") {
                    continue;
                }
                // the first record also holds the feed header and its own <link>
                let rec = rec.rsplit_once("<item>").map(|x| x.1).unwrap_or(rec);
                let tag = |t: &str| {
                    let v = between(rec, &format!("<{t}>"), &format!("</{t}>"));
                    if v.contains('<') { String::new() } else { v.to_string() }
                };
                let link = tag("link");
                let slug = after(&link, "/film/").split('/').next().unwrap_or("").to_string();
                let poster = between(rec, "<img src=\"", "\"").to_string();
                let title = tag("letterboxd:filmTitle").replace("&amp;", "&").replace("&#039;", "'").replace("&apos;", "'").replace("&quot;", "\"");
                let yes = |t: &str| (tag(t) == "Yes") as u8;
                out.push_str(&format!(
                    "{}\t{slug}\t{title}\t{}\t{}\t{}\t{}\t{}\t{poster}\n",
                    tag("tmdb:movieId"),
                    tag("letterboxd:filmYear"),
                    tag("letterboxd:memberRating"),
                    tag("letterboxd:watchedDate"),
                    yes("letterboxd:rewatch"),
                    yes("letterboxd:memberLike")
                ));
            }
            if !out.is_empty() {
                write_atomic(&f, &out);
            }
        }
    }
    util::lines(&f)
        .iter()
        .map(|l| {
            let p: Vec<&str> = l.split('\t').collect();
            std::array::from_fn(|i| p.get(i).unwrap_or(&"").to_string())
        })
        .collect()
}

/// your watchlist (cached 6 h, up to 20 pages asked at once): slug, title, year in Letterboxd's order
pub fn watchlist() -> Vec<[String; 3]> {
    let u = user();
    if u.is_empty() {
        return Vec::new();
    }
    let f = cfg().c(&format!("letterboxd/watchlist-{u}.tsv"));
    if !fresh(&f, 360) {
        let page = |n: usize| {
            let url = if n == 1 { format!("https://letterboxd.com/{u}/watchlist/") } else { format!("https://letterboxd.com/{u}/watchlist/page/{n}/") };
            http::get(&url).ua(CINE_AGENT).timeout(12.0).text().unwrap_or_default()
        };
        let first = page(1);
        let pages = first
            .split("watchlist/page/")
            .skip(1)
            .filter_map(|s| s.split('/').next().and_then(|n| n.parse::<usize>().ok()))
            .max()
            .unwrap_or(1)
            .min(20);
        let mut all = vec![first];
        all.extend(std::thread::scope(|s| {
            let h: Vec<_> = (2..=pages).map(|n| s.spawn(move || page(n))).collect();
            h.into_iter().map(|x| x.join().unwrap_or_default()).collect::<Vec<_>>()
        }));
        let mut out = String::new();
        let mut seen = std::collections::HashSet::new();
        for p in &all {
            let p = p.replace('\n', " ");
            for chunk in p.split("data-item-name=\"").skip(1) {
                let name = chunk.split('"').next().unwrap_or("");
                let rest = &chunk[name.len()..];
                if !rest.starts_with("\" data-item-slug=\"") {
                    continue;
                }
                let slug = between(rest, "data-item-slug=\"", "\"");
                let name = util::unescape_html(name);
                let (t, y) = match name.rfind(" (") {
                    Some(i) if name.ends_with(')') && name.len() - i == 7 && name[i + 2..i + 6].chars().all(|c| c.is_ascii_digit()) => (name[..i].to_string(), name[i + 2..i + 6].to_string()),
                    _ => (name.clone(), String::new()),
                };
                if seen.insert(slug.to_string()) {
                    out.push_str(&format!("{slug}\t{t}\t{y}\n"));
                }
            }
        }
        if !out.is_empty() {
            write_atomic(&f, &out);
        }
    }
    util::lines(&f)
        .iter()
        .map(|l| {
            let p: Vec<&str> = l.split('\t').collect();
            std::array::from_fn(|i| p.get(i).unwrap_or(&"").to_string())
        })
        .collect()
}

/// you and movie `id`: {user, watchlist, rating, watched, rewatch, liked} (null without a username)
pub fn me(id: &str) -> Value {
    let u = user();
    if u.is_empty() {
        return Value::Null;
    }
    let tmdb = util::vstr(&crate::cine::meta(id, 1440)["moviedb_id"]);
    let slug = info(id).map(|v| util::vstr(&v["url"])).unwrap_or_default();
    let slug = after(&slug, "/film/").split('/').next().unwrap_or("").to_string();
    let row = diary().into_iter().find(|r| (!tmdb.is_empty() && r[0] == tmdb) || (!slug.is_empty() && r[1] == slug));
    let wl = !slug.is_empty() && watchlist().iter().any(|w| w[0] == slug);
    let mut o = json!({ "user": u, "watchlist": wl });
    if let Some(r) = row {
        o["rating"] = num(&r[4]);
        o["watched"] = json!(r[5]);
        o["rewatch"] = json!(r[6] == "1");
        o["liked"] = json!(r[7] == "1");
    }
    o
}

/// the IMDb id of a film slug (its page links to IMDb), remembered for good: "mv-tt…"
pub fn resolve(slug: &str) -> Option<String> {
    let map = cfg().c("letterboxd/imdb-map");
    if let Some(t) = util::lines(&map).iter().find_map(|l| l.split_once('\t').filter(|(s, _)| *s == slug).map(|x| x.1.to_string())) {
        return Some(format!("mv-{t}"));
    }
    let page = http::get(&format!("https://letterboxd.com/film/{slug}/")).ua(CINE_AGENT).timeout(12.0).text()?;
    let t = after(&page, "imdb.com/title/");
    let tt: String = t.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if !tt.starts_with("tt") || tt.len() < 3 {
        return None;
    }
    util::append(&map, &format!("{slug}\t{tt}"));
    Some(format!("mv-{tt}"))
}

/// --letterboxd-json [diary|watchlist]
pub fn lists_json(only: &str) -> Value {
    if user().is_empty() {
        die("Set your Letterboxd username: export ANI_CLI_LETTERBOXD_USER=you (or the Raycast preference)");
    }
    let mut o = json!({ "user": user() });
    if only != "watchlist" {
        o["diary"] = diary()
            .iter()
            .map(|r| json!({ "tmdb": r[0], "slug": r[1], "title": r[2], "year": r[3], "rating": num(&r[4]), "watched": r[5], "rewatch": r[6] == "1", "liked": r[7] == "1", "poster": r[8] }))
            .collect();
    }
    if only != "diary" {
        o["watchlist"] = watchlist().iter().map(|r| json!({ "slug": r[0], "title": r[1], "year": r[2] })).collect();
    }
    o
}

fn stars(r: f64) -> String {
    if r <= 0.0 {
        return String::new();
    }
    "★".repeat(r as usize) + if r - r.floor() >= 0.5 { "½" } else { "" }
}

/// rows for the terminal list: diary and/or watchlist ("lbx-<slug>" ids, resolved when picked)
pub fn rows(which: &str) -> Vec<Row> {
    let mut out = Vec::new();
    if which == "diary" || which == "all" {
        for r in diary() {
            let s = stars(util::fnum(&r[4]));
            out.push(Row {
                id: format!("lbx-{}", r[1]),
                title: r[2].clone(),
                poster: r[8].clone(),
                eps: "1".into(),
                hint: format!("diary · {}{}watched {}{}", if r[3].is_empty() { String::new() } else { format!("{} · ", r[3]) }, if s.is_empty() { String::new() } else { format!("{s} · ") }, r[5], if r[6] == "1" { " (rewatch)" } else { "" }),
                ..Default::default()
            });
        }
    }
    if which == "watchlist" || which == "all" {
        for r in watchlist() {
            out.push(Row { id: format!("lbx-{}", r[0]), title: r[1].clone(), eps: "1".into(), hint: format!("watchlist{}", if r[2].is_empty() { String::new() } else { format!(" · {}", r[2]) }), ..Default::default() });
        }
    }
    out
}
