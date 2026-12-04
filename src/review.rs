//! Rating what you just finished: a movie (Letterboxd), or the last episode of an anime (MAL / AniList) or a series
//! (IMDb, the only one that rates shows). When the player closes on it, ani asks right away:
//!   Raycast installed   the extension's Rate & Review form opens (rating, like, review / notes)
//!   macOS without it    a native list of ratings
//!   otherwise           a notification that opens the right page
//! ANI_CLI_REVIEW=ask (default) | notify (only the notification) | off.

use crate::config::var;
use crate::episodes::{self, Mode};
use crate::util::{self, vstr};
use serde_json::{json, Value};
use std::process::Command;

const MAL_SCORES: [&str; 10] = ["Appalling", "Horrible", "Very Bad", "Bad", "Average", "Fine", "Good", "Very Good", "Great", "Masterpiece"];

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Movie,
    Series,
    Anime,
}

fn kind(id: &str) -> Kind {
    if id.starts_with("mv-") {
        Kind::Movie
    } else if id.starts_with("tv-") {
        Kind::Series
    } else {
        Kind::Anime
    }
}

fn imdb(id: &str) -> String {
    format!("https://www.imdb.com/title/{}/", id.trim_start_matches("mv-").trim_start_matches("tv-"))
}

fn letterboxd_url(id: &str) -> String {
    crate::letterboxd::info(id).map(|v| vstr(&v["url"])).filter(|u| !u.is_empty()).unwrap_or_else(|| format!("https://letterboxd.com/imdb/{}/", id.trim_start_matches("mv-")))
}

/// the MAL id of an anime: given, or looked up by its title
fn mal_of(mal: &str, title: &str) -> String {
    if !mal.is_empty() {
        return mal.to_string();
    }
    crate::trackers::mal_info(title).map(|v| vstr(&v["id"])).unwrap_or_default()
}

/// the Raycast extension is there (install.sh --raycast, or npm run dev)
fn raycast() -> bool {
    cfg!(target_os = "macos") && var("HOME").map(|h| std::path::Path::new(&h).join(".config/raycast/extensions/ani").is_dir()).unwrap_or(false)
}

fn deeplink(id: &str, title: &str, mal: &str) -> String {
    let ctx = json!({ "id": id, "title": title, "mal": mal });
    format!("raycast://extensions/valentin/ani/review?context={}", util::uri(&ctx.to_string()))
}

/// the player closed on a finished episode / movie: ask for a rating when it was the end of it. True when it asked
pub fn finished(id: &str, ep: &str, title: &str, mal: &str) -> bool {
    let how = var("ANI_CLI_REVIEW").unwrap_or_else(|| "ask".into());
    if how == "off" || how == "0" {
        return false;
    }
    let k = kind(id);
    let mut mal = mal.to_string();
    if k != Kind::Movie {
        // only the last episode counts: the show's episode count on MAL, else the last one there is
        let mut last = None;
        if k == Kind::Anime {
            mal = mal_of(&mal, title);
            if let Some((total, score)) = (!mal.is_empty()).then(|| crate::trackers::mal_entry(&mal)).flatten() {
                if score > 0 {
                    return false; // rated already
                }
                last = (total > 0).then(|| total.to_string());
            }
        }
        let last = last.or_else(|| episodes::list(id, Mode::Stale, title).and_then(|l| episodes::nums(&l).last().cloned()));
        if !last.map(|l| util::same_ep(&l, ep) || util::fnum(ep) >= util::fnum(&l) && util::fnum(&l) > 0.0).unwrap_or(false) {
            return false;
        }
    }
    let note = |body: &str, url: &str| crate::notify::notify_user(&format!("Finished {title}"), body, Some(url));
    match k {
        // IMDb has no API for ratings: the page, one click from rating it
        Kind::Series => note("Rate it on IMDb", &imdb(id)),
        _ if how == "ask" && raycast() => {
            let _ = Command::new("open").arg(deeplink(id, title, &mal)).status();
        }
        Kind::Movie if how == "ask" && cfg!(target_os = "macos") && crate::lbapi::logged_in() => {
            let opts: Vec<String> = (1..=10).rev().map(|h| stars(h as f64 / 2.0)).collect();
            if let Some(i) = choose(&format!("Finished {title}"), "Rate it on Letterboxd", &opts) {
                let r = (10 - i) as f64 / 2.0;
                let m = crate::lbapi::review(id, Some(r), "", false, false).unwrap_or_else(|e| format!("Letterboxd: {e}"));
                crate::notify::notify_user(title, &m, None);
            }
        }
        Kind::Anime if how == "ask" && cfg!(target_os = "macos") && !mal.is_empty() && crate::trackers::mal_token().is_some() => {
            let opts: Vec<String> = (1..=10).rev().map(|s| format!("{s} · {}", MAL_SCORES[s - 1])).collect();
            if let Some(i) = choose(&format!("Finished {title}"), "Your score on MyAnimeList", &opts) {
                let m = crate::trackers::review_anime(&mal, (10 - i) as u8, "").unwrap_or_else(|e| e);
                crate::notify::notify_user(title, &m, None);
            }
        }
        Kind::Movie => note("Rate it on Letterboxd", &if raycast() { deeplink(id, title, &mal) } else { letterboxd_url(id) }),
        Kind::Anime => {
            let url = if raycast() { deeplink(id, title, &mal) } else if mal.is_empty() { return false } else { format!("https://myanimelist.net/anime/{mal}") };
            note("Rate it on MyAnimeList", &url)
        }
    }
    true
}

fn stars(r: f64) -> String {
    format!("{}{} {r}", "★".repeat(r as usize), if r.fract() > 0.0 { "½" } else { "" })
}

/// a native macOS list: the index of the choice, None when cancelled
fn choose(title: &str, prompt: &str, opts: &[String]) -> Option<usize> {
    let script = ["on run argv", "set l to items 3 thru -1 of argv", "set r to choose from list l with title (item 1 of argv) with prompt (item 2 of argv) default items {item 3 of argv} OK button name \"Rate\" cancel button name \"Not now\"", "if r is false then return \"\"", "return item 1 of r", "end run"];
    let mut c = Command::new("osascript");
    for l in script {
        c.args(["-e", l]);
    }
    c.arg("--").args([title, prompt]).args(opts);
    let out = c.output().ok()?;
    let pick = String::from_utf8_lossy(&out.stdout).trim().to_string();
    opts.iter().position(|o| *o == pick)
}

/// --review-json {id, title, mal}: what the Rate & Review form needs
pub fn info_json(arg: &str) -> Value {
    let v: Value = serde_json::from_str(arg).unwrap_or(Value::Null);
    let (id, title) = (vstr(&v["id"]), vstr(&v["title"]));
    match kind(&id) {
        Kind::Movie => json!({ "kind": "movie", "url": letterboxd_url(&id), "api": crate::lbapi::logged_in(), "imdb": imdb(&id) }),
        Kind::Series => json!({ "kind": "series", "imdb": imdb(&id) }),
        Kind::Anime => {
            let mal = mal_of(&vstr(&v["mal"]), &title);
            let me = (!mal.is_empty()).then(|| crate::trackers::mal_info(&title)).flatten().map(|i| i["my"].clone()).unwrap_or(Value::Null);
            json!({
                "kind": "anime", "mal": mal, "url": if mal.is_empty() { String::new() } else { format!("https://myanimelist.net/anime/{mal}") },
                "malLoggedIn": crate::trackers::mal_token().is_some(), "anilist": crate::trackers::anilist_token().is_some(),
                "score": me["score"], "notes": me["comments"],
            })
        }
    }
}

/// --review-set {id, title, mal, rating, text, like, spoilers}: saves it. Movies: rating out of 5; anime: score 1-10
pub fn set_json(arg: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(arg).map_err(|e| e.to_string())?;
    let id = vstr(&v["id"]);
    let rating = v["rating"].as_f64().filter(|r| *r > 0.0);
    let text = vstr(&v["text"]);
    match kind(&id) {
        Kind::Movie => crate::lbapi::review(&id, rating, &text, v["like"].as_bool().unwrap_or(false), v["spoilers"].as_bool().unwrap_or(false)),
        Kind::Anime => {
            let mal = mal_of(&vstr(&v["mal"]), &vstr(&v["title"]));
            if mal.is_empty() {
                return Err("could not find it on MyAnimeList".into());
            }
            crate::trackers::review_anime(&mal, rating.map(|r| r.round() as u8).unwrap_or(0), &text)
        }
        Kind::Series => Err("series are rated on IMDb".into()),
    }
}
