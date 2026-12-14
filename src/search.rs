//! The search the user sees: anime, movies + series, or all of them at once.

use crate::config::cfg;
use crate::model::{rows_tsv, Row};
use crate::util::{self, norm};
use serde_json::{json, Value};

pub fn anime_search(q: &str) -> Result<Vec<Row>, String> {
    match cfg().provider.as_str() {
        "miruro" => crate::miruro::search(q),
        "hianime" => crate::hianime::search(q),
        p => Err(format!("Unknown provider '{p}', use miruro or hianime")),
    }
}

/// `media`: anime, cine (movies + series), movies, series or all. "all" asks both at once (one failing does not stop
/// the other); exact title matches come first, then the kinds take turns. Anime rows get "anime · SUB n · DUB n"
pub fn media_search(q: &str, media: &str) -> Result<Vec<Row>, String> {
    match media {
        "anime" => anime_search(q),
        "cine" => crate::cine::search(q),
        "movies" => Ok(crate::cine::search(q)?.into_iter().filter(|r| r.id.starts_with("mv-")).collect()),
        "series" => Ok(crate::cine::search(q)?.into_iter().filter(|r| r.id.starts_with("tv-")).collect()),
        "all" => {
            let (a, c) = std::thread::scope(|s| {
                let a = s.spawn(|| anime_search(q).unwrap_or_default());
                let c = s.spawn(|| crate::cine::search(q).unwrap_or_default());
                (a.join().unwrap_or_default(), c.join().unwrap_or_default())
            });
            let nq = norm(q);
            let mut all: Vec<(u8, usize, u8, Row)> = Vec::new();
            for (i, mut r) in a.into_iter().enumerate() {
                let mut h = "anime".to_string();
                if !r.sub.is_empty() {
                    h.push_str(&format!(" · SUB {}", r.sub));
                }
                if !r.dub.is_empty() {
                    h.push_str(&format!(" · DUB {}", r.dub));
                }
                r.hint = h;
                all.push(((norm(&r.title) != nq) as u8, i + 1, 1, r));
            }
            let (mut nm, mut ns) = (0, 0);
            for r in c {
                let (k, n) = if r.id.starts_with("mv-") {
                    nm += 1;
                    (2, nm)
                } else {
                    ns += 1;
                    (3, ns)
                };
                all.push(((norm(&r.title) != nq) as u8, n, k, r));
            }
            all.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
            Ok(all.into_iter().map(|x| x.3).collect())
        }
        m => Err(format!("Unknown --media '{m}': use all, anime, cine, movies or series")),
    }
}

/// one file per result, so continue watching and playing by id can find the title and poster later
pub fn store_items(rows: &[Row]) {
    let dir = cfg().c("items");
    let _ = std::fs::create_dir_all(&dir);
    for r in rows {
        let _ = std::fs::write(dir.join(format!("{}.tsv", r.id)), rows_tsv(std::slice::from_ref(r), true));
    }
}

pub fn kind(id: &str) -> &'static str {
    if id.starts_with("mv-tt") {
        "movie"
    } else if id.starts_with("tv-tt") {
        "series"
    } else {
        "anime"
    }
}

pub fn search_json(q: &str, media: &str) -> Value {
    let rows = media_search(q, media).unwrap_or_else(|e| crate::config::die(&e));
    store_items(&rows);
    rows.iter()
        .map(|r| json!({ "id": r.id, "title": r.title, "poster": r.poster, "sub": r.sub, "dub": r.dub, "eps": r.eps, "desc": r.desc, "hint": r.hint, "kind": kind(&r.id) }))
        .collect()
}

/// the top and newest movies and series (Cinemeta), in search_json's shape: Raycast shows them before you type
pub fn top_json(which: &str) -> Value {
    let rows = crate::cine::top_and_new(which, 30);
    store_items(&rows);
    rows.iter()
        .map(|r| json!({ "id": r.id, "title": r.title, "poster": r.poster, "sub": r.sub, "dub": r.dub, "eps": r.eps, "desc": r.desc, "hint": r.hint, "kind": kind(&r.id) }))
        .collect()
}

pub fn item_title(id: &str) -> Option<String> {
    util::read(&cfg().c(&format!("items/{id}.tsv"))).and_then(|l| l.split('\t').nth(1).map(str::to_string)).filter(|s| !s.is_empty())
}
