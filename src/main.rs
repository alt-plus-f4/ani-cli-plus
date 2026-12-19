//! ani-cli-plus: anime, movies and series from the command line.
//! A rewrite of the ani-cli-plus shell script (itself a fork of pystardust/ani-cli, GPLv3). Same flags, same files,
//! same JSON for the Raycast extension; the terminal side is plain commands (no fzf, no previews).

mod cards;
mod cine;
mod config;
mod episodes;
mod hianime;
mod http;
mod lbapi;
mod letterboxd;
mod menu;
mod miruro;
mod model;
mod notify;
mod player;
mod review;
mod search;
mod setup;
mod sources;
mod state;
mod trackers;
mod util;

use config::{cfg, die, info, var, VERSION};
use episodes::Mode;
use model::Row;
use serde_json::Value;
use std::io::{BufRead, IsTerminal, Write};

#[derive(Default)]
struct Args {
    provider: Option<String>,
    player: Option<String>,
    quality: Option<String>,
    index: Option<usize>,
    source: String,
    raycast: bool,
    mark: Option<String>,
    unmark: bool,
    upto: bool,
    mal_id: String,
    id: Option<String>,
    title: Option<String>,
    episode: Option<String>,
    mode: Option<String>,
    media: Option<String>,
    lb_which: String,
    mal_status: String,
    mal_sort: String,
    no_detach: bool,
    exit_after_play: bool,
    skip: Option<bool>,
    resume: bool,
    fresh: bool,
    query: Vec<String>,
    /// a mode that prints something and exits
    action: Option<(String, Vec<String>)>,
}

fn usage() -> ! {
    println!(
        "ani-cli-plus {VERSION}: anime, movies and series from the command line

Usage:
  ani [options] <query>          search, pick (fzf, or a number), play
  ani -c                         continue watching
  ani --id ID [-e EP]            play a known id (what Raycast does)

Searching
  --media all|anime|cine|movies|series   what to search (default all, ANI_CLI_MEDIA)
  -m, --cine | --movies | --series | --anime | --all
  -S, --select-nth N             take result N without asking
  --provider miruro|hianime      where anime comes from (ANI_CLI_PROVIDER)
Playing
  -e, --episode EP               an episode, a range (5-8), all, or -1 for the last
  --dub / --sub                  audio track (anime)
  -q, --quality best|worst|1080|720|…
  -p, --player mpv|iina|vlc|syncplay|CMD   (ANI_CLI_PLAYER) · -v, --vlc · -s, --syncplay
  -d, --download                 download instead, to ~/Downloads/ani (ANI_CLI_DOWNLOAD_DIR);
                                 with a range or -e all, every episode (yt-dlp or ffmpeg)
  --no-skip / --skip             AniSkip openings and endings in mpv (default on)
  --skip-filler [on|off]         pass over filler episodes
  --no-resume                    start from the beginning
  --no-detach, --exit-after-play wait for the player
  --kill-player                  force-close a stuck player
Lists
  -M, --mal                      your MyAnimeList watching list
  --mal-list [status]            your whole MAL list by rating
  --letterboxd [diary|watchlist] your Letterboxd (ANI_CLI_LETTERBOXD_USER)
  --letterboxd-login             sign in with your Letterboxd API key: finished movies are logged
  --letterboxd-log ID [RATING]   log a movie (mv-tt…) on Letterboxd now
  ANI_CLI_REVIEW=ask|notify|off  after a movie or the last episode: ask for a rating (Raycast form, dialog)
  -N, --nextep-countdown         when the next episode of <query> airs
Accounts and setup
  --mal-login, --anilist-login   connect a tracker (ANI_CLI_MAL_TRACK=1 to sync)
  -n, --notify                   check history for new episodes
  --notify-install, --notify-uninstall   run that every hour
  -R, --raycast                  open the Raycast extension
  --doctor · --clear-cache · -D, --delete (history) · -l, --logview · -V, --version
Sources
  --sources [test|anime|cine]    which source is asked first (fastest reliable first); test = measure them now
  --prewarm [movies|series|all] [N]   find and remember working streams for the top N and newest titles
                                 (ANI_CLI_PREWARM=1 runs it with the hourly --notify job)
JSON (for Raycast and scripts)
  --sources-json · --top-json [movies|series|all] · --search-json Q · --episodes-json ID · --history-json · --info-json T · --mal-json T [--fresh]
  --cine-json ID · --card-json {{title,poster,kind,rating,year}} · --review-json {{id,title,mal}} · --review-set {{id,title,mal,rating,text,like,spoilers}} · --letterboxd-json [diary|watchlist] · --letterboxd-resolve SLUG · --mal-list-json [status]
  --mark ID -e EP [--upto] [--unmark] [--mal-id N] · --mal-rate ID SCORE · --mal-status ID STATUS"
    );
    std::process::exit(0)
}

fn parse() -> Args {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { source: var("ANI_CLI_DEFAULT_SOURCE").unwrap_or_else(|| "search".into()), resume: var("ANI_CLI_RESUME").as_deref() != Some("0"), ..Default::default() };
    let mut i = 0;
    let need = |i: usize, what: &str| -> String { argv.get(i + 1).cloned().unwrap_or_else(|| die(&format!("{what} needs an argument"))) };
    let opt_next = |i: usize, ok: &[&str]| argv.get(i + 1).filter(|v| ok.contains(&v.as_str())).cloned();
    let act = |a: &mut Args, name: &str, v: Vec<String>| {
        if a.action.is_none() {
            a.action = Some((name.to_string(), v));
        }
    };
    while i < argv.len() {
        let x = argv[i].as_str();
        match x {
            "--provider" | "--source" => { a.provider = Some(need(i, x)); i += 1; }
            "-p" | "--player" => { a.player = Some(need(i, x)); i += 1; }
            "-v" | "--vlc" => a.player = Some("vlc".into()),
            "-s" | "--syncplay" => a.player = Some("syncplay".into()),
            "-q" | "--quality" => { a.quality = Some(need(i, x)); i += 1; }
            "-S" | "--select-nth" => { a.index = need(i, x).parse().ok(); i += 1; }
            "-c" | "--continue" => a.source = "history".into(),
            "-R" | "--raycast" => a.raycast = true,
            "--mark" => { a.mark = Some(need(i, x)); i += 1; }
            "--unmark" => a.unmark = true,
            "--upto" => a.upto = true,
            "--mal-id" => { a.mal_id = need(i, x); i += 1; }
            "--mal-rate" | "--mal-status" => {
                let v = vec![need(i, x), argv.get(i + 2).cloned().unwrap_or_default()];
                act(&mut a, x, v);
                i += 2;
            }
            "--id" => { a.id = Some(need(i, x)); a.source = "direct".into(); i += 1; }
            "--title" => { a.title = Some(need(i, x)); i += 1; }
            "--search-json" | "--episodes-json" | "--mal-json" | "--info-json" | "--cine-json" | "--card-json" | "--review-json" | "--review-set" | "--setup-set" | "--sign-out" | "--letterboxd-resolve" | "--_after" | "--_preview" => {
                let v = argv.get(i + 1).cloned().unwrap_or_default();
                act(&mut a, x, vec![v]);
                i += 1;
            }
            "--_filter" | "--letterboxd-log" => {
                let v = vec![argv.get(i + 1).cloned().unwrap_or_default(), argv.get(i + 2).filter(|v| !v.starts_with('-')).cloned().unwrap_or_default()];
                if !v[1].is_empty() { i += 1; }
                act(&mut a, x, v);
                i += 1;
            }
            "--mal-list-json" => {
                let v = argv.get(i + 1).filter(|v| !v.starts_with('-')).cloned();
                if v.is_some() { i += 1; }
                act(&mut a, x, vec![v.unwrap_or_else(|| "all".into())]);
            }
            "--letterboxd-json" => {
                let v = opt_next(i, &["diary", "watchlist"]);
                if v.is_some() { i += 1; }
                act(&mut a, x, vec![v.unwrap_or_default()]);
            }
            "--sources" | "--sources-json" => {
                let v = opt_next(i, &["test", "anime", "cine"]);
                if v.is_some() { i += 1; }
                act(&mut a, x, vec![v.unwrap_or_default()]);
            }
            "--top-json" => {
                let k = opt_next(i, &["movies", "series", "all"]);
                if k.is_some() { i += 1; }
                act(&mut a, x, vec![k.unwrap_or_else(|| "all".into())]);
            }
            "--prewarm" => {
                let k = opt_next(i, &["movies", "series", "all"]);
                if k.is_some() { i += 1; }
                let n = argv.get(i + 1).filter(|v| v.parse::<usize>().is_ok()).cloned();
                if n.is_some() { i += 1; }
                act(&mut a, x, vec![k.unwrap_or_else(|| "all".into()), n.unwrap_or_else(|| "20".into())]);
            }
            "--skip-filler" => {
                let v = opt_next(i, &["on", "off", "1", "0"]);
                if v.is_some() { i += 1; }
                act(&mut a, x, vec![v.unwrap_or_default()]);
            }
            "--history-json" | "--setup-json" | "--mal-login-url" | "--mal-login-code" | "--anilist-token" | "--letterboxd-signin" | "--kill-player" | "--doctor" | "--clear-cache" | "-n" | "--notify" | "--notify-install" | "--notify-uninstall" | "--mal-login" | "--anilist-login" | "--letterboxd-login"
            | "-D" | "--delete" | "-l" | "--logview" | "-V" | "--version" | "-h" | "--help" | "-U" | "--update" => act(&mut a, x, vec![]),
            "--fresh" => a.fresh = true,
            "-M" | "--mal" => { a.source = "mal".into(); a.mal_status = "watching".into(); a.mal_sort = "updated".into(); }
            "--mal-list" => {
                a.source = "mal".into();
                a.mal_sort = "rating".into();
                a.mal_status = "all".into();
                if let Some(s) = opt_next(i, &["all", "watching", "completed", "on_hold", "dropped", "plan_to_watch"]) { a.mal_status = s; i += 1; }
            }
            "-d" | "--download" => a.player = Some("download".into()),
            "-e" | "--episode" | "-r" | "--range" => { a.episode = Some(need(i, x)); i += 1; }
            "--dub" => a.mode = Some("dub".into()),
            "--sub" => a.mode = Some("sub".into()),
            "--media" => { a.media = Some(need(i, x)); i += 1; }
            "-m" | "--cine" => a.media = Some("cine".into()),
            "--movies" | "--movie" => a.media = Some("movies".into()),
            "--series" | "--tv" => a.media = Some("series".into()),
            "--anime" => a.media = Some("anime".into()),
            "--all" => a.media = Some("all".into()),
            "--letterboxd" | "--lb" => {
                a.source = "letterboxd".into();
                a.lb_which = "all".into();
                if let Some(s) = opt_next(i, &["diary", "watchlist"]) { a.lb_which = s; i += 1; }
            }
            "--no-detach" => a.no_detach = true,
            "--exit-after-play" => { a.exit_after_play = true; a.no_detach = true; }
            "--skip" => a.skip = Some(true),
            "--no-skip" => a.skip = Some(false),
            "--no-resume" => a.resume = false,
            "-N" | "--nextep-countdown" => a.source = "nextep".into(),
            // fzf / launcher options of the shell version: there are no menus any more
            "--no-preview" | "--rofi" | "--dmenu" => {}
            "--menu" => i += 1,
            _ => a.query.push(argv[i].clone()),
        }
        i += 1;
    }
    a
}

fn print_json(v: &Value) -> ! {
    println!("{}", serde_json::to_string(v).unwrap_or_else(|_| "null".into()));
    std::process::exit(0)
}

fn print_opt(v: Option<Value>) -> ! {
    if let Some(v) = v {
        println!("{v}");
    }
    std::process::exit(0)
}

fn run_action(a: &Args, name: &str, v: &[String]) -> ! {
    let arg = || v.first().cloned().unwrap_or_default();
    let media = a.media.clone().unwrap_or_else(|| var("ANI_CLI_MEDIA").unwrap_or_else(|| "all".into()));
    match name {
        "--search-json" => print_json(&search::search_json(&arg(), &media)),
        "--episodes-json" => print_json(&state::episodes_json(&arg())),
        "--history-json" => print_json(&state::history_json()),
        "--info-json" => print_opt(trackers::anilist_info(&arg())),
        "--mal-json" => print_opt(trackers::mal_info(&arg())),
        "--cine-json" => print_json(&cine::info(&arg())),
        "--card-json" => print_json(&cards::card_json(&arg())),
        "--review-json" => print_json(&review::info_json(&arg())),
        "--setup-json" | "--setup-set" | "--mal-login-url" | "--mal-login-code" | "--anilist-token" | "--sign-out" => setup::run(name, &arg()),
        "--letterboxd-signin" => lbapi::sign_in_stdin(),
        "--review-set" => match review::set_json(&arg()) {
            Ok(m) => print_json(&serde_json::json!({ "message": m })),
            Err(e) => die(&e),
        },
        "--mal-list-json" => print_json(&trackers::mal_list(&arg())),
        "--letterboxd-json" => print_json(&letterboxd::lists_json(&arg())),
        "--letterboxd-resolve" => match letterboxd::resolve(&arg()) {
            Some(id) => {
                println!("{id}");
                std::process::exit(0)
            }
            None => die(&format!("Could not find '{}' on Letterboxd", arg())),
        },
        "--mal-rate" => {
            println!("{}", trackers::mal_rate(&v[0], &v[1]));
            std::process::exit(0)
        }
        "--mal-status" => {
            println!("{}", trackers::mal_status(&v[0], &v[1]));
            std::process::exit(0)
        }
        "--skip-filler" => {
            match arg().as_str() {
                "on" | "1" => episodes::skip_filler_set(true),
                "off" | "0" => episodes::skip_filler_set(false),
                _ => episodes::skip_filler_set(!episodes::skip_filler_on()),
            }
            print_json(&serde_json::json!({ "skipFiller": episodes::skip_filler_on() }))
        }
        "--kill-player" => print_json(&player::kill_player()),
        "--_after" => player::watcher(std::path::Path::new(&arg())),
        "--_preview" => menu::preview(&arg()),
        "--_filter" => menu::filter_cmd(&v[0], &v[1]),
        "--letterboxd-login" => lbapi::login(),
        "--letterboxd-log" => match lbapi::log(&v[0], v.get(1).and_then(|r| r.parse().ok())) {
            Ok(m) => {
                info(&m);
                std::process::exit(0)
            }
            Err(e) => die(&format!("Letterboxd: {e}")),
        },
        "--doctor" => doctor(),
        "--sources" => sources_cmd(&arg()),
        "--top-json" => print_json(&search::top_json(&arg())),
        "--sources-json" => print_json(&serde_json::json!({ "cine": sources::table_json(&cine::source_names()), "anime": sources::table_json(&anime_sources()) })),
        "--prewarm" => {
            cine::prewarm(&v[0], v[1].parse().unwrap_or(20), false);
            std::process::exit(0)
        }
        "--clear-cache" => {
            let _ = std::fs::remove_dir_all(&cfg().cache);
            info("Cache cleared.");
            std::process::exit(0)
        }
        "-n" | "--notify" => notify::check_new(),
        "--notify-install" => notify::install(),
        "--notify-uninstall" => notify::uninstall(),
        "--mal-login" => trackers::mal_login(),
        "--anilist-login" => trackers::anilist_login(),
        "-D" | "--delete" => {
            let _ = std::fs::write(&cfg().histfile, "");
            let _ = std::fs::write(&cfg().progressfile, "");
            std::process::exit(0)
        }
        "-l" | "--logview" => {
            if cfg!(windows) {
                print!("{}", util::read(&cfg().hist_dir.join("playback.log")).unwrap_or_default());
                std::process::exit(0)
            }
            let _ = if cfg!(target_os = "macos") {
                std::process::Command::new("log").args(["show", "--predicate", "process == \"logger\""]).status()
            } else {
                std::process::Command::new("journalctl").args(["-t", "ani-cli"]).status()
            };
            std::process::exit(0)
        }
        "-V" | "--version" => {
            println!("{VERSION}");
            std::process::exit(0)
        }
        "-U" | "--update" if cfg!(windows) => die("Rebuild with build-windows.ps1 or replace the Windows release files."),
        "-U" | "--update" => die("Update by running the installer again: curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh"),
        _ => usage(),
    }
}

fn doctor() -> ! {
    let ok = |s: &str| println!("  \x1b[32m✓\x1b[0m {s}");
    let no = |s: &str| println!("  \x1b[31m✗\x1b[0m {s}");
    let opt = |s: &str| println!("  \x1b[33m·\x1b[0m {s}");
    let c = cfg();
    println!("ani-cli-plus {VERSION}\n\nPlayer");
    match var("ANI_CLI_PLAYER").map(|p| player::resolve_player(&p)).or_else(|| ["mpv", "iina", "vlc"].iter().find_map(|p| util::which(p))) {
        Some(p) => ok(&format!("player: {p}")),
        None => no("no player (mpv, iina or vlc)"),
    }
    if util::have("mpv") || std::path::Path::new("/Applications/mpv.app").exists() {
        ok("mpv (skip, resume and finish detection)");
    } else {
        opt("mpv missing: no skip / resume with other players");
    }
    match &c.app_dir {
        Some(d) => ok(&format!("mpv UI + ani.lua: {}", d.display())),
        None => no("ani.lua / mpv-ui not found (set ANI_CLI_PLUS_HOME)"),
    }
    if util::have("yt-dlp") || util::have("ffmpeg") { ok("yt-dlp / ffmpeg (downloads)") } else { opt("yt-dlp and ffmpeg missing: no downloads") }
    println!("\nSources\n  · anime provider: {} (miruro default, hianime available)\n  · movies & series: Cinemeta + {}", c.provider, sources::rank(&cine::source_names()).join(", "));
    println!("  · fastest first (measured, --sources for details); remembered streams: {} min", sources::url_ttl());
    println!("\nAccounts");
    if c.mal_client_id.is_empty() { opt("ANI_CLI_MAL_CLIENT_ID not set") } else { ok("MAL client id set") }
    if c.mal_file.metadata().map(|m| m.len() > 0).unwrap_or(false) { ok("MAL logged in") } else { opt("MAL not logged in (--mal-login)") }
    if var("ANI_CLI_MAL_TRACK").as_deref() == Some("1") { ok("MAL tracking on") } else { opt("ANI_CLI_MAL_TRACK is not 1") }
    if trackers::anilist_token().is_some() { ok("AniList token present") } else { opt("AniList not connected (--anilist-login)") }
    if c.letterboxd_user.is_empty() { opt("ANI_CLI_LETTERBOXD_USER not set") } else { ok(&format!("Letterboxd: {}", c.letterboxd_user)) }
    if lbapi::logged_in() { ok("Letterboxd API signed in (finished movies are logged)") } else if lbapi::configured() { opt("Letterboxd API key set, not signed in (--letterboxd-login)") } else { opt("no Letterboxd API key (optional: ANI_CLI_LETTERBOXD_API_KEY / _SECRET)") }
    if util::have("ffmpeg") { ok("ffmpeg (subtitle auto sync)") } else { opt("ffmpeg missing: no subtitle auto sync") }
    if util::have("fzf") { ok("fzf (pickers with previews)") } else { opt("fzf missing: numbered prompts instead") }
    println!("\nPaths\n  history  {}\n  cache    {}\n  config   {}", c.histfile.display(), c.cache.display(), c.conf_file.display());
    std::process::exit(0)
}

/// the anime stream sources the ranking knows (crate::sources)
fn anime_sources() -> Vec<String> {
    let mut l: Vec<String> = sources::stats().into_iter().map(|s| s.name).filter(|n| n.starts_with("anime/")).collect();
    l.sort();
    l
}

/// `ani --sources`: the ranking; `ani --sources test`: asks every movie source on its own for a few top titles first
fn sources_cmd(what: &str) -> ! {
    if what == "test" {
        let titles: Vec<Row> = cine::top_and_new("movies", 3).into_iter().take(3).chain(cine::catalog("series", "top", "").into_iter().take(1)).collect();
        for r in &titles {
            println!("\x1b[1m{}\x1b[0m  ({})", r.title, r.hint);
            let mut res = cine::test_sources(&r.id, "1");
            res.sort_by_key(|(_, x)| x.as_ref().map(|(ms, _)| *ms).unwrap_or(u64::MAX));
            for (n, x) in res {
                match x {
                    Ok((ms, q)) => println!("  \x1b[32m✓\x1b[0m {n:<16} {:>5.1}s  {q}", ms as f64 / 1000.0),
                    Err(e) => println!("  \x1b[31m✗\x1b[0m {n:<16}        {}", e.chars().take(80).collect::<String>()),
                }
            }
        }
        println!();
    }
    if what != "anime" {
        sources::print_table("Movies & series", &cine::source_names());
    }
    let a = anime_sources();
    if what != "cine" && !a.is_empty() {
        println!();
        sources::print_table("Anime", &a);
    }
    println!("\nRemembered streams last {} min (ANI_CLI_SOURCE_CACHE_TTL); ANI_CLI_SOURCE_ORDER=fixed keeps your own order.", sources::url_ttl());
    std::process::exit(0)
}

fn raycast_open(query: &str, source: &str) -> ! {
    let cmd = if source == "history" { "continue" } else { "search" };
    let args = util::uri(&serde_json::json!({ "query": query }).to_string());
    let url = format!("raycast://extensions/{}/ani/{cmd}?arguments={args}&fallbackText={}", var("ANI_CLI_RAYCAST_AUTHOR").unwrap_or_else(|| "valentin".into()), util::uri(query));
    trackers::open_url(&url);
    std::process::exit(0)
}

fn read_line(prompt: &str) -> String {
    if !std::io::stdin().is_terminal() {
        die("Nothing chosen: pass -S N (result) or -e EP (episode) when not running in a terminal");
    }
    eprint!("\x1b[1;36m{prompt}\x1b[0m");
    let _ = std::io::stderr().flush();
    let mut s = String::new();
    if std::io::stdin().lock().read_line(&mut s).unwrap_or(0) == 0 {
        std::process::exit(1);
    }
    s.trim().to_string()
}

/// numbered list, then a number (or -S N)
fn pick(rows: &[Row], what: &str, index: Option<usize>) -> Row {
    if rows.is_empty() {
        die(&format!("Nothing in {what}"));
    }
    if let Some(n) = index {
        return rows.get(n.saturating_sub(1)).cloned().unwrap_or_else(|| die("Invalid selection"));
    }
    if rows.len() == 1 {
        return rows[0].clone();
    }
    if menu::available() {
        return menu::pick(rows, what, "").unwrap_or_else(|| std::process::exit(1));
    }
    let w = rows.len().to_string().len();
    for (i, r) in rows.iter().enumerate() {
        let hint = if !r.hint.is_empty() {
            r.hint.clone()
        } else if !r.sub.is_empty() || !r.dub.is_empty() {
            format!("SUB {} · DUB {}", if r.sub.is_empty() { "-" } else { &r.sub }, if r.dub.is_empty() { "-" } else { &r.dub })
        } else {
            String::new()
        };
        eprintln!("\x1b[1;35m{:>w$}\x1b[0m  {}  \x1b[2m{hint}\x1b[0m", i + 1, r.title);
    }
    loop {
        let s = read_line(&format!("{what} [1-{}]: ", rows.len()));
        if s.is_empty() || s == "q" {
            std::process::exit(1);
        }
        if let Some(r) = s.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| rows.get(n)) {
            return r.clone();
        }
    }
}

/// the episodes to play: one, a range ("5-8", "5 8"), a list ("1,4,7"), "all", -1 = the last
fn episodes_to_play(spec: &str, list: &[String]) -> Vec<String> {
    let s = spec.trim();
    if s == "all" {
        return list.to_vec();
    }
    if s.contains(',') {
        // "1, 3" and "01,02" too: each part is trimmed and matched like a range bound, then spelled as the list does
        return s.split(',').filter_map(|e| list.iter().find(|x| util::same_ep(x, e.trim())).cloned()).collect();
    }
    let first = list.first().cloned().unwrap_or_default();
    let last = list.last().cloned().unwrap_or_default();
    // "5 8", "5-8", "5 -1", "5--1"
    let parts: Vec<&str> = if s.contains(char::is_whitespace) {
        s.split_whitespace().collect()
    } else if let Some(i) = s.get(1..).and_then(|r| r.find('-')) {
        vec![&s[..i + 1], &s[i + 2..]]
    } else {
        vec![s]
    };
    let fix = |x: &str| match x {
        "-1" => last.clone(),
        "0" => first.clone(),
        o => o.to_string(),
    };
    let start = fix(parts[0]);
    let end = fix(parts.last().copied().unwrap_or(""));
    if parts.len() == 1 || end.is_empty() || util::same_ep(&start, &end) {
        return match list.iter().find(|e| util::same_ep(e, &start)) {
            Some(e) => vec![e.clone()],
            None => die("Invalid episode! (not released yet?)"),
        };
    }
    let Some(a) = list.iter().position(|e| util::same_ep(e, &start)) else { die("Invalid range!") };
    let b = list.iter().position(|e| util::same_ep(e, &end)).unwrap_or(list.len() - 1);
    if b < a {
        die("Invalid range!");
    }
    list[a..=b].to_vec()
}

fn next_ep_countdown(query: &str) -> ! {
    let v = http::get("https://animeschedule.net/api/v3/anime").query("q", query).timeout(10.0).json();
    for e in v["anime"].as_array().into_iter().flatten() {
        let eng = util::vstr(util::alt(&[&e["names"]["english"], &e["title"]]));
        let st = util::vstr(&e["status"]);
        println!("Eng: {}\nJpn: {}\nStatus: {}", if eng.is_empty() { "N/A".into() } else { eng }, util::vstr(&e["names"]["romaji"]), if st.is_empty() { "Unknown".into() } else { st.clone() });
        if st != "Finished" {
            let page = http::get(&format!("https://animeschedule.net/anime/{}", util::vstr(&e["route"]))).text().unwrap_or_default();
            let ep = |cls: &str| util::between(util::after(&page, cls), "release-time-episode-number\">Episode ", "<").to_string();
            let when = |cls: &str| util::between(&page, &format!("class=\"{cls}\" datetime=\""), "\"").to_string();
            let (se, de, sc, dc) = (ep("release-time-type-subs"), ep("release-time-type-dub"), when("countdown-time"), when("countdown-time countdown-time-dub"));
            println!("Next Sub: {}", if se.is_empty() || sc.is_empty() { "N/A".into() } else { format!("Episode {se} at {sc}") });
            println!("Next Dub: {}", if de.is_empty() || dc.is_empty() { "N/A".into() } else { format!("Episode {de} at {dc}") });
        }
        println!();
    }
    std::process::exit(0)
}

fn main() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::*;
        for stream in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(stream);
            let mut mode = 0;
            if GetConsoleMode(handle, &mut mode) != 0 {
                SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
    config::load_config_file();
    let a = parse();
    config::init(a.provider.clone(), a.fresh);
    if let Some((name, v)) = &a.action {
        run_action(&a, name, v);
    }
    if let Some(id) = &a.mark {
        let ep = a.episode.clone().unwrap_or_else(|| die("--mark needs -e EPISODE"));
        print_json(&state::mark(id, &ep, a.upto, a.unmark, &a.mal_id));
    }
    let query = a.query.join(" ");
    if (a.raycast || var("ANI_CLI_RAYCAST").as_deref() == Some("1")) && !["direct", "mal", "nextep"].contains(&a.source.as_str()) {
        raycast_open(&query, &a.source);
    }

    let player = a.player.as_deref().map(|p| if matches!(p, "debug" | "download") { p.to_string() } else { player::resolve_player(p) }).unwrap_or_else(player::default_player);
    let mpv = player::is_mpv(&player);
    let skip_env = var("ANI_CLI_SKIP_INTRO").as_deref() != Some("0");
    if a.skip == Some(true) && !mpv {
        die("--skip needs mpv as the player");
    }
    let (mal_on, _) = trackers::trackers_on();
    if var("ANI_CLI_MAL_TRACK").as_deref() == Some("1") && !mal_on {
        config::warn("MAL tracking is on but you are not logged in: run ani --mal-login");
    }
    let mut media = a.media.clone().unwrap_or_else(|| var("ANI_CLI_MEDIA").unwrap_or_else(|| "all".into()));
    let mut ctx = player::Ctx {
        id: String::new(),
        title: String::new(),
        mode: a.mode.clone().unwrap_or_else(|| var("ANI_CLI_MODE").unwrap_or_else(|| "sub".into())),
        quality: a.quality.clone().unwrap_or_else(|| var("ANI_CLI_QUALITY").unwrap_or_else(|| "best".into())),
        player,
        no_detach: a.no_detach || var("ANI_CLI_NO_DETACH").as_deref() == Some("1"),
        skip_intro: a.skip.unwrap_or(skip_env) && mpv,
        resume: a.resume,
        extra: var("ANI_CLI_PLAYER_FLAGS").map(|f| f.split_whitespace().map(str::to_string).collect()).unwrap_or_default(),
        list: Vec::new(),
    };
    let mut ep = a.episode.clone();
    let mut source = a.source.clone();
    let mut direct_id = a.id.clone();
    let mut direct_title = a.title.clone();
    let mut query = query;
    let mut mal_title = String::new();

    if source == "letterboxd" {
        if cfg().letterboxd_user.is_empty() {
            die("Set your Letterboxd username first: export ANI_CLI_LETTERBOXD_USER=you");
        }
        let r = pick(&letterboxd::rows(&a.lb_which), &format!("Letterboxd {}", a.lb_which), a.index);
        direct_title = Some(r.title.clone());
        direct_id = Some(letterboxd::resolve(r.id.trim_start_matches("lbx-")).unwrap_or_else(|| die(&format!("Could not find '{}' on IMDb through Letterboxd", r.title))));
        source = "direct".into();
    }
    if source == "mal" {
        media = "anime".into();
        let list = trackers::mal_list(&a.mal_status);
        let mut items: Vec<&Value> = list.as_array().into_iter().flatten().collect();
        if a.mal_sort == "rating" {
            items.sort_by(|x, y| y["score"].as_i64().cmp(&x["score"].as_i64()).then(util::vstr(&x["title"]).cmp(&util::vstr(&y["title"]))));
        } else {
            items.sort_by(|x, y| util::vstr(&y["updated"]).cmp(&util::vstr(&x["updated"])));
        }
        let rows: Vec<Row> = items
            .iter()
            .map(|e| {
                let (score, w, n) = (e["score"].as_i64().unwrap_or(0), e["watched"].as_i64().unwrap_or(0), e["episodes"].as_i64().unwrap_or(0));
                let st = util::vstr(&e["status"]);
                Row {
                    id: format!("mal-{}", util::vstr(&e["id"])),
                    title: util::vstr(&e["title"]),
                    hint: format!("{} · {} {w}/{}", if score > 0 { format!("★ {score}") } else { "unrated".into() }, st.replace('_', " "), if n == 0 { "?".into() } else { n.to_string() }),
                    eps: if st == "watching" || st == "on_hold" { (w + 1).to_string() } else { String::new() },
                    ..Default::default()
                }
            })
            .collect();
        let r = pick(&rows, &format!("MAL {}", a.mal_status), a.index);
        mal_title = r.title.clone();
        query = r.title.clone();
        if ep.is_none() && !r.eps.is_empty() {
            ep = Some(r.eps.clone());
        }
        source = "search".into();
    }

    match source.as_str() {
        "history" => {
            state::backup_old_hist();
            let rows = state::history_rows();
            if rows.is_empty() {
                die("No unwatched series in history!");
            }
            let r = pick(&rows, "Continue", a.index);
            ctx.title = r.title.clone();
            ctx.id = state::remap_legacy(&r.id, &r.title);
            ctx.list = episodes::list(&ctx.id, Mode::Normal, &ctx.title).unwrap_or_else(|| die("Could not load the episode list"));
            if ep.is_none() {
                ep = Some(r.eps.clone());
            }
        }
        "direct" => {
            let id = direct_id.clone().unwrap_or_default();
            config::status("loading the episode list");
            ctx.title = direct_title.clone().filter(|t| !t.is_empty()).or_else(|| search::item_title(&id)).unwrap_or_else(|| id.clone());
            ctx.id = state::remap_legacy(&id, &ctx.title);
            ctx.list = episodes::list(&ctx.id, Mode::Normal, &ctx.title).unwrap_or_else(|| die("Could not load the episode list"));
            if ep.is_none() {
                let nums = episodes::nums(&ctx.list);
                ep = match state::last_watched(&ctx.id) {
                    Some(last) => Some(episodes::neighbour(&ctx.id, &nums, &last, false).unwrap_or(last)),
                    None => nums.first().cloned(),
                };
            }
        }
        _ => {
            if query.trim().is_empty() {
                let what = match media.as_str() { "anime" => "anime", "cine" => "movies & series", "movies" => "movies", "series" => "series", _ => "anime, movies & series" };
                while query.trim().is_empty() {
                    query = read_line(&format!("Search {what}: "));
                }
            }
            if source == "nextep" {
                next_ep_countdown(&query);
            }
            let mut rows = search::media_search(&query, &media).unwrap_or_else(|e| die(&e));
            if rows.is_empty() {
                die("No results found!");
            }
            search::store_items(&rows);
            if var("ANI_CLI_EXACT").as_deref() == Some("1") {
                let q = query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
                rows.retain(|r| r.title.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() == q);
                if rows.is_empty() {
                    die(&format!("No exact match found for '{query}'!"));
                }
            }
            let r = if !mal_title.is_empty() && a.index.is_none() {
                let t = mal_title.to_lowercase();
                rows.iter().find(|r| r.title.to_lowercase() == t).cloned().unwrap_or_else(|| pick(&rows, "Select", None))
            } else if a.index.is_none() && rows.len() > 1 && menu::available() {
                menu::pick_results(&rows, &media).unwrap_or_else(|| std::process::exit(1))
            } else {
                pick(&rows, "Select", a.index)
            };
            ctx.title = r.title.clone();
            ctx.id = r.id.clone();
            ctx.list = episodes::list(&ctx.id, Mode::Normal, &ctx.title).unwrap_or_else(|| die("Could not load the episode list"));
            if ep.is_none() {
                let nums = episodes::nums(&ctx.list);
                ep = if nums.len() <= 1 {
                    nums.first().cloned()
                } else if menu::available() {
                    let sel = menu::pick_episodes(&ctx.id, &ctx.title, &nums).unwrap_or_else(|| std::process::exit(1));
                    Some(sel.join(","))
                } else {
                    let first = nums.first().cloned().unwrap_or_default();
                    let s = read_line(&format!("Episode [{}-{}] (enter = {first}): ", first, nums.last().cloned().unwrap_or_default()));
                    Some(if s.is_empty() { first } else { s })
                };
            }
        }
    }

    let spec = ep.filter(|e| !e.is_empty()).unwrap_or_else(|| die("Invalid episode selection"));
    let eps = episodes_to_play(&spec, &episodes::nums(&ctx.list));
    if eps.is_empty() {
        die(&format!("No episode matches '{spec}'"));
    }
    let n = eps.len();
    if ctx.player == "download" {
        // one by one; an episode without a stream doesn't stop the rest
        let (mut saved, mut failed) = (Vec::new(), Vec::new());
        for (i, e) in eps.iter().enumerate() {
            if n > 1 {
                info(&format!("Downloading episode {e} ({}/{n})...", i + 1));
            }
            match player::download_episode(&mut ctx, e) {
                Ok(p) => saved.push(p),
                Err(m) => {
                    config::warn(&m);
                    failed.push(e.clone());
                }
            }
        }
        player::download_done(&ctx, &saved, &failed);
        std::process::exit(if saved.is_empty() { 1 } else { 0 });
    }
    for (i, e) in eps.iter().enumerate() {
        if n > 1 {
            info(&format!("Playing episode {e}{}...", episodes::filler_note(&ctx.id, e)));
        }
        player::play_episode(&mut ctx, e, i + 1 < n);
    }
    let _ = a.exit_after_play;
}

#[cfg(test)]
mod tests {
    use super::episodes_to_play;

    #[test]
    fn comma_lists_trim_and_match_like_ranges() {
        let list: Vec<String> = ["1", "2", "3", "4"].iter().map(|s| s.to_string()).collect();
        assert_eq!(episodes_to_play("1, 3", &list), ["1", "3"]);
        assert_eq!(episodes_to_play("01,02", &list), ["1", "2"]);
        assert!(episodes_to_play("9,10", &list).is_empty());
    }
}
