//! History (continue watching), resume positions and the watched set. Same files and formats as the shell version:
//!   ani-hsts  "episode <tab> id <tab> title", newest last
//!   progress  "id <tab> episode <tab> position <tab> duration", one row per show
//!   watched   "id <tab> episode"

use crate::config::cfg;
use crate::episodes::{self, Mode};
use crate::model::{prov_of, Row};
use crate::util::{self, fnum, fresh, mmss, same_ep, write_atomic};
use serde_json::{json, Value};

fn rows(path: &std::path::Path) -> Vec<Vec<String>> {
    util::lines(path).iter().filter(|l| !l.is_empty()).map(|l| l.split('\t').map(str::to_string).collect()).collect()
}

/// rows for a read-modify-write; None when the file exists but cannot be read (the write is then skipped)
fn rows_rw(path: &std::path::Path) -> Option<Vec<Vec<String>>> {
    Some(util::lines_for_edit(path)?.iter().filter(|l| !l.is_empty()).map(|l| l.split('\t').map(str::to_string).collect()).collect())
}

fn write_rows(path: &std::path::Path, r: &[Vec<String>]) {
    write_atomic(path, &r.iter().map(|x| x.join("\t") + "\n").collect::<String>());
}

/// (episode, id, title) of every history line, oldest first
pub fn history() -> Vec<(String, String, String)> {
    rows(&cfg().histfile)
        .into_iter()
        .filter(|r| r.len() >= 2 && !r[1].is_empty())
        .map(|r| (r[0].clone(), r[1].clone(), r.get(2).cloned().unwrap_or_default()))
        .collect()
}

/// the last watched episode of `id` in history
pub fn last_watched(id: &str) -> Option<String> {
    history().into_iter().filter(|h| h.1 == id).map(|h| h.0).next_back()
}

/// sets (or with None removes) the history entry of `id` without reordering
pub fn history_set(id: &str, ep: Option<&str>) {
    let Some(r) = rows_rw(&cfg().histfile) else { return };
    let r: Vec<Vec<String>> = r
        .into_iter()
        .filter_map(|mut r| {
            if r.get(1).map(String::as_str) == Some(id) {
                let e = ep?;
                r[0] = e.to_string();
            }
            Some(r)
        })
        .collect();
    write_rows(&cfg().histfile, &r);
}

/// moves the entry to the end (the file stays ordered by recency) with `ep` as the last watched episode
pub fn update_history(id: &str, ep: &str, title: &str) {
    let Some(r) = rows_rw(&cfg().histfile) else { return };
    let mut r: Vec<Vec<String>> = r.into_iter().filter(|r| r.get(1).map(String::as_str) != Some(id)).collect();
    r.push(vec![ep.into(), id.into(), title.into()]);
    write_rows(&cfg().histfile, &r);
}

/// an episode is opened but not finished yet: the show moves to the top but keeps its last watched episode. A new
/// show is entered as "the episode before this one watched" (a movie as "0"); a first episode gets its entry when done
pub fn history_touch(id: &str, ep: &str, title: &str, list: &[String]) {
    let cur = last_watched(id).or_else(|| {
        let i = list.iter().position(|e| e == ep)?;
        (i > 0).then(|| list[i - 1].clone())
    });
    let cur = match cur {
        Some(c) => c,
        None if id.starts_with("mv-") => "0".into(),
        None => return,
    };
    update_history(id, &cur, title);
}

/// the position to resume episode `ep` of `id` at, when there is one
pub fn progress_get(id: &str, ep: &str) -> Option<u64> {
    rows(&cfg().progressfile).into_iter().find_map(|r| {
        if r.len() < 4 || r[0] != id || r[1] != ep {
            return None;
        }
        let (p, d) = (fnum(&r[2]), fnum(&r[3]));
        (p > 30.0 && p < d * 0.92).then_some(p as u64)
    })
}

/// keeps a single row per show; None removes it
pub fn progress_set(id: &str, ep: &str, pos: Option<(&str, &str)>) {
    let Some(r) = rows_rw(&cfg().progressfile) else { return };
    let mut r: Vec<Vec<String>> = r.into_iter().filter(|r| r.first().map(String::as_str) != Some(id)).collect();
    if let Some((p, d)) = pos {
        r.push(vec![id.into(), ep.into(), p.into(), d.into()]);
    }
    write_rows(&cfg().progressfile, &r);
}

pub fn watched_list(id: &str) -> Vec<String> {
    rows(&cfg().watchedfile).into_iter().filter(|r| r.len() >= 2 && r[0] == id).map(|r| r[1].clone()).collect()
}

pub fn watched_del(id: &str, ep: &str) {
    let f = &cfg().watchedfile;
    if !f.exists() {
        return;
    }
    let Some(r) = rows_rw(f) else { return };
    let r: Vec<Vec<String>> = r.into_iter().filter(|r| !(r.len() >= 2 && r[0] == id && r[1] == ep)).collect();
    write_rows(f, &r);
}

pub fn watched_add(id: &str, ep: &str) {
    watched_del(id, ep);
    util::append(&cfg().watchedfile, &format!("{id}\t{ep}"));
}

/// moves every record of `old` over to `new` (history, watched, resume positions, notifications)
pub fn migrate_id(old: &str, new: &str) {
    let c = cfg();
    for (f, col) in [(&c.histfile, 1), (&c.watchedfile, 0), (&c.progressfile, 0), (&c.notifiedfile, 0)] {
        let Some(r) = rows_rw(f) else { continue };
        if r.is_empty() {
            continue;
        }
        let has = r.iter().any(|x| x.get(col).map(String::as_str) == Some(new));
        let out: Vec<Vec<String>> = r
            .into_iter()
            .filter_map(|mut x| {
                if x.get(col).map(String::as_str) == Some(old) {
                    if has {
                        return None;
                    }
                    x[col] = new.into();
                }
                Some(x)
            })
            .collect();
        write_rows(f, &out);
    }
}

/// an id from the other anime provider (older history): find the same show on the active one by its exact title and
/// move its records over. Keeps the old id when nothing matches
pub fn remap_legacy(id: &str, title: &str) -> String {
    let p = prov_of(id);
    if p == cfg().provider || p == "cine" || title.is_empty() {
        return id.to_string();
    }
    let t = title.to_lowercase();
    match crate::search::anime_search(title).ok().and_then(|r| r.into_iter().find(|x| x.title.to_lowercase() == t)) {
        Some(n) => {
            migrate_id(id, &n.id);
            n.id
        }
        None => id.to_string(),
    }
}

/// history entries without a provider prefix (ani-cli 4) go to a backup file
pub fn backup_old_hist() {
    let Some(r) = rows_rw(&cfg().histfile) else { return };
    let (keep, old): (Vec<_>, Vec<_>) = r.into_iter().partition(|x| x.get(1).map(|i| i.contains('-')).unwrap_or(false));
    if old.is_empty() {
        return;
    }
    let mut b = cfg().histfile.clone().into_os_string();
    b.push(".v4");
    for o in &old {
        util::append(std::path::Path::new(&b), &o.join("\t"));
    }
    write_rows(&cfg().histfile, &keep);
}

/// continue watching: most recent first, only shows with something left; episode lists are looked at in parallel.
/// hint = "next: ep 209 · resume at 3:46 (watched 207)", eps column = the next episode
pub fn history_rows() -> Vec<Row> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };
    let h = history();
    // read once for every row, not once per thread
    let prog = rows(&cfg().progressfile);
    // a small pool, not one thread per entry: a long history used to start hundreds of requests at once
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Row>>> = h.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..h.len().min(12) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((ep, id, title)) = h.get(i) else { break };
                let r = history_row(ep, id, title, &prog);
                if let Ok(mut o) = out[i].lock() {
                    *o = r;
                }
            });
        }
    });
    out.into_iter().rev().filter_map(|m| m.into_inner().ok().flatten()).collect()
}

fn history_row(hep: &str, id: &str, title: &str, prog: &[Vec<String>]) -> Option<Row> {
    let c = cfg();
    if prov_of(id) == "hianime" {
        // hianime.at no longer answers on some networks and each try costs a timeout: after one failure these
        // entries are skipped for an hour (continue watching stays fast)
        let dead = c.c("hianime-dead");
        if fresh(&dead, 60) {
            return None;
        }
        // a list cached within the continue-watching window (6 h) needs no network check
        if !fresh(&c.c(&format!("eps/{id}")), 360) && crate::hianime::episodes(id, false, 4.0).is_empty() {
            write_atomic(&dead, &format!("{}\n", util::now()));
            return None;
        }
    }
    let list = episodes::nums(&episodes::list(id, Mode::Stale, title)?);
    let mut next = episodes::neighbour(id, &list, hep, false)?;
    let poster = util::read(&c.c(&format!("items/{id}.tsv"))).and_then(|l| l.lines().next().map(|l| l.split('\t').nth(2).unwrap_or("").to_string())).unwrap_or_default();
    let prog = prog.iter().find(|r| r.len() >= 4 && r[0] == id);
    let hint = if id.starts_with("mv-") {
        match prog.filter(|r| fnum(&r[2]) > 30.0) {
            Some(r) => format!("movie · resume at {}", mmss(fnum(&r[2]))),
            None => "movie · not finished".into(),
        }
    } else {
        // the episode you were last in the middle of wins when it is further along than the next unfinished one
        let mut res = String::new();
        if let Some(r) = prog.filter(|r| fnum(&r[2]) > 30.0 && fnum(&r[2]) < fnum(&r[3]) * 0.92) {
            let pe = &r[1];
            if *pe == next || (list.contains(pe) && fnum(pe) > fnum(&next)) {
                next = pe.clone();
                res = format!(" · resume at {}", mmss(fnum(&r[2])));
            }
        }
        if id.starts_with("tv-") {
            format!("next: {}{res} (watched {hep})", episodes::se_label(id, &next))
        } else {
            format!("next: ep {next}{}{res} (watched {hep})", episodes::filler_note(id, &next))
        }
    };
    Some(Row { id: id.into(), title: title.into(), poster, hint, eps: next, ..Default::default() })
}

pub fn history_json() -> Value {
    history_rows()
        .into_iter()
        .map(|r| {
            let watched = util::after(&r.hint, "watched ");
            let watched = (!watched.is_empty()).then(|| watched.split(')').next().unwrap_or("").to_string());
            let mut label = r.hint.strip_prefix("next: ").map(|x| x.strip_prefix("ep ").unwrap_or(x).to_string()).unwrap_or_else(|| r.hint.clone());
            if let Some(i) = label.rfind(" (watched ") {
                if label.ends_with(')') {
                    label.truncate(i);
                }
            }
            json!({ "id": r.id, "title": r.title, "poster": r.poster, "hint": r.hint, "next": r.eps, "watched": watched, "label": label })
        })
        .collect()
}

pub fn episodes_json(id: &str) -> Value {
    let list = episodes::list(id, Mode::Normal, "").map(|l| episodes::nums(&l)).unwrap_or_default();
    let w: Vec<String> = history().into_iter().filter(|h| h.1 == id).map(|h| h.0).collect();
    let m = episodes::meta(id);
    let mut titles = serde_json::Map::new();
    for (n, _, t) in &m {
        if !t.is_empty() {
            titles.insert(n.clone(), json!(t));
        }
    }
    let se_rows = util::lines(&cfg().c(&format!("eps/{id}.se")));
    let se = if cfg().c(&format!("eps/{id}.se")).exists() {
        let mut o = serde_json::Map::new();
        for l in &se_rows {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() >= 3 {
                o.insert(f[0].into(), json!({ "s": util::num(f[1]), "e": util::num(f[2]) }));
            }
        }
        if o.is_empty() { Value::Null } else { Value::Object(o) }
    } else {
        Value::Null
    };
    json!({
        "watched": w.join("\n"), "seen": watched_list(id), "episodes": list,
        "filler": m.iter().filter(|x| x.1).map(|x| x.0.clone()).collect::<Vec<_>>(),
        "titles": titles, "skipFiller": episodes::skip_filler_on(), "se": se
    })
}

/// --mark ID -e EP [--upto] [--unmark] [--mal-id N]: edits the watched set, keeps continue watching in line and
/// syncs the trackers (the count of watched episodes)
pub fn mark(id: &str, ep: &str, upto: bool, undo: bool, mal: &str) -> Value {
    let all = episodes::list(id, Mode::Normal, "").map(|l| episodes::nums(&l)).unwrap_or_default();
    let targets: Vec<String> = if upto { all.iter().filter(|e| fnum(e) <= fnum(ep)).cloned().collect() } else { vec![ep.to_string()] };
    // one read and one write for the whole set (--upto 1000 used to rewrite the file a thousand times)
    let f = &cfg().watchedfile;
    if let Some(r) = rows_rw(f) {
        let hit = |x: &Vec<String>| x.len() >= 2 && x[0] == id && targets.contains(&x[1]);
        let mut r: Vec<Vec<String>> = r.into_iter().filter(|x| !hit(x)).collect();
        if !undo {
            r.extend(targets.iter().map(|e| vec![id.to_string(), e.clone()]));
        }
        write_rows(f, &r);
    }
    if let Some(hl) = last_watched(id) {
        if undo {
            if same_ep(&hl, ep) {
                let prev = all.iter().rfind(|e| fnum(e) < fnum(ep)).cloned().unwrap_or_default();
                history_set(id, if prev.is_empty() { None } else { Some(&prev) });
            }
        } else if fnum(ep) > fnum(&hl) {
            history_set(id, Some(ep));
        }
    }
    let mut seen = watched_list(id);
    seen.sort();
    seen.dedup();
    let count = seen.len() as i64;
    if !mal.is_empty() {
        if cfg().mal_file.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            crate::trackers::mal_set_progress(mal, count, true);
        }
        if crate::trackers::anilist_token().is_some() {
            crate::trackers::anilist_set_progress(mal, count, true);
        }
        crate::trackers::clear_after_mark(mal);
    }
    json!({ "watched": count, "total": all.len() })
}
