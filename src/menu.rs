//! fzf pickers (Catppuccin Mocha): results with a text preview and a tab filter (All → Anime → Movies → Series),
//! the episode list, continue watching, MAL and Letterboxd lists. Without fzf (or a terminal) the numbered prompts
//! in main.rs are used. ANI_CLI_MENU=plain turns fzf off, --no-preview / ANI_CLI_PREVIEW=0 hides the preview.

use crate::config::{cfg, var};
use crate::model::Row;
use crate::util::{self, vstr};
use std::io::{IsTerminal, Write};
use std::process::{Command, Stdio};

const THEME: &str = "--color=bg+:#313244,bg:#1E1E2E,spinner:#F5E0DC,hl:#F38BA8,fg:#CDD6F4,header:#F38BA8,info:#CBA6F7,pointer:#F5E0DC,marker:#B4BEFE,fg+:#CDD6F4,prompt:#CBA6F7,hl+:#F38BA8,selected-bg:#45475A,border:#6C7086,label:#CDD6F4,query:#CDD6F4";
const FILTERS: [(&str, &str); 4] = [("all", "All"), ("anime", "Anime"), ("movies", "Movies"), ("series", "Series")];

pub fn available() -> bool {
    var("ANI_CLI_MENU").map(|m| m == "fzf").unwrap_or(true) && util::have("fzf") && std::io::stderr().is_terminal()
}

fn preview_on() -> bool {
    var("ANI_CLI_PREVIEW").as_deref() != Some("0") && !std::env::args().any(|a| a == "--no-preview")
}

fn exe() -> String {
    let e = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "ani".into());
    shell_path(&e)
}

fn shell_path(e: &str) -> String {
    if cfg!(windows) {
        return format!("\"{e}\"");
    }
    format!("'{}'", e.replace('\'', "'\\''"))
}

fn tag(id: &str) -> &'static str {
    if id.starts_with("mv-tt") {
        "\x1b[38;5;216mmovie \x1b[0m"
    } else if id.starts_with("tv-tt") {
        "\x1b[38;5;117mseries\x1b[0m"
    } else if id.starts_with("lbx-") || id.starts_with("mal-") {
        ""
    } else {
        "\x1b[38;5;183manime \x1b[0m"
    }
}

/// one fzf line: id <tab> what you see
fn line(r: &Row, tags: bool) -> String {
    let hint = if !r.hint.is_empty() {
        r.hint.clone()
    } else if !r.sub.is_empty() || !r.dub.is_empty() {
        format!("SUB {} · DUB {}", if r.sub.is_empty() { "-" } else { &r.sub }, if r.dub.is_empty() { "-" } else { &r.dub })
    } else {
        String::new()
    };
    let hint = hint.strip_prefix("anime · ").unwrap_or(&hint).to_string();
    format!("{}\t{}{}  \x1b[38;5;245m{hint}\x1b[0m", r.id, if tags { format!("{} ", tag(&r.id)) } else { String::new() }, r.title)
}

fn base(prompt: &str, header: &str) -> Command {
    let mut c = Command::new("fzf");
    c.args(["--ansi", "--reverse", "--cycle", "--height=~70%", "--min-height=12", "--info=inline-right", "--pointer=▶", "--marker=✓", "--delimiter=\t", "--with-nth=2..", "--prompt", prompt]);
    c.arg(var("ANI_CLI_FZF_THEME").unwrap_or_else(|| THEME.into()));
    if !header.is_empty() {
        c.args(["--header", header]);
    }
    c
}

fn run(mut c: Command, input: &str) -> Option<Vec<String>> {
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut ch = c.spawn().ok()?;
    let _ = ch.stdin.take()?.write_all(input.as_bytes());
    let out = ch.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let v: Vec<String> = s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect();
    (!v.is_empty()).then_some(v)
}

fn with_preview(c: &mut Command) {
    if preview_on() {
        c.args(["--preview", &format!("{} --_preview {{1}}", exe()), "--preview-window=right,50%,wrap,border-left"]);
    }
}

/// a plain list (continue watching, MAL, Letterboxd). None = cancelled
pub fn pick(rows: &[Row], prompt: &str, header: &str) -> Option<Row> {
    let mut c = base(&format!("{prompt} › "), header);
    with_preview(&mut c);
    let input: String = rows.iter().map(|r| line(r, true) + "\n").collect();
    let sel = run(c, &input)?;
    let id = sel[0].split('\t').next()?;
    rows.iter().find(|r| r.id == id).cloned()
}

/// search results with the tab filter; `media` is what was searched (the filter only cycles for "all")
pub fn pick_results(rows: &[Row], media: &str) -> Option<Row> {
    if media != "all" {
        return pick(rows, "Select", "");
    }
    let run_dir = cfg().c("run");
    let _ = std::fs::create_dir_all(&run_dir);
    let f = run_dir.join(format!("{}.rows", std::process::id()));
    let _ = std::fs::write(&f, crate::model::rows_tsv(rows, true));
    let _ = std::fs::write(util_state(&f), "all");
    let fq = shell_path(&f.to_string_lossy());
    let mut c = base("All › ", "tab: all / anime / movies / series");
    c.args(["--bind", &format!("tab:transform-prompt({e} --_filter next {fq})+reload({e} --_filter rows {fq})", e = exe())]);
    c.args(["--bind", &format!("shift-tab:transform-prompt({e} --_filter prev {fq})+reload({e} --_filter rows {fq})", e = exe())]);
    with_preview(&mut c);
    let input: String = rows.iter().map(|r| line(r, true) + "\n").collect();
    let sel = run(c, &input);
    let _ = std::fs::remove_file(util_state(&f));
    let _ = std::fs::remove_file(&f);
    let id = sel?.first()?.split('\t').next()?.to_string();
    rows.iter().find(|r| r.id == id).cloned()
}

fn util_state(f: &std::path::Path) -> std::path::PathBuf {
    let mut s = f.as_os_str().to_owned();
    s.push(".filter");
    std::path::PathBuf::from(s)
}

/// `ani --_filter next|prev|prompt FILE`: called by fzf's tab binding
pub fn filter_cmd(what: &str, file: &str) -> ! {
    let f = std::path::Path::new(file);
    let st = util_state(f);
    let cur = util::read(&st).unwrap_or_else(|| "all".into());
    let i = FILTERS.iter().position(|x| x.0 == cur.trim()).unwrap_or(0);
    match what {
        // tab / shift-tab: switch the filter and print the new prompt (fzf runs this before the reload)
        "next" | "prev" => {
            let n = if what == "prev" { (i + FILTERS.len() - 1) % FILTERS.len() } else { (i + 1) % FILTERS.len() };
            let _ = std::fs::write(&st, FILTERS[n].0);
            print!("{} › ", FILTERS[n].1);
        }
        "rows" => {
            let rows = crate::model::rows_from(&util::read(f).unwrap_or_default());
            for r in rows.iter().filter(|r| match FILTERS[i].0 {
                "anime" => crate::search::kind(&r.id) == "anime",
                "movies" => r.id.starts_with("mv-"),
                "series" => r.id.starts_with("tv-"),
                _ => true,
            }) {
                println!("{}", line(r, true));
            }
        }
        _ => print!("{} › ", FILTERS[i].1),
    }
    std::process::exit(0)
}

/// the episode list: ✓ watched, ▶ up next, FILLER tags, titles. Several with tab = a range. None = cancelled
pub fn pick_episodes(id: &str, title: &str, nums: &[String]) -> Option<Vec<String>> {
    let meta = crate::episodes::meta(id);
    let seen = crate::state::watched_list(id);
    let last = crate::state::last_watched(id);
    let next = match &last {
        Some(l) => crate::episodes::neighbour(id, nums, l, false),
        None => nums.first().cloned(),
    };
    let w = nums.iter().map(|n| n.len()).max().unwrap_or(1);
    let input: String = nums
        .iter()
        .map(|n| {
            let m = meta.iter().find(|m| &m.0 == n);
            let filler = m.map(|m| m.1).unwrap_or(false);
            let t = m.map(|m| m.2.clone()).unwrap_or_default();
            let t = if t.is_empty() || t == format!("Episode {n}") { String::new() } else { t };
            let mark = if seen.contains(n) {
                "\x1b[38;5;114m✓\x1b[0m"
            } else if next.as_ref() == Some(n) {
                "\x1b[38;5;117m▶\x1b[0m"
            } else {
                " "
            };
            format!("{n}\t{mark} \x1b[1m{n:>w$}\x1b[0m  {}{t}\n", if filler { "\x1b[1;38;5;232;48;5;173m FILLER \x1b[0m " } else { "" })
        })
        .collect();
    let mut c = base("Episode › ", &format!("{title} · enter plays · tab selects several"));
    c.arg("--multi");
    if let Some(n) = &next {
        if let Some(pos) = nums.iter().position(|x| x == n) {
            c.args(["--bind", &format!("load:pos({})", pos + 1)]);
        }
    }
    let sel = run(c, &input)?;
    let mut v: Vec<String> = sel.iter().filter_map(|l| l.split('\t').next().map(str::to_string)).collect();
    v.sort_by_key(|e| nums.iter().position(|n| n == e));
    Some(v)
}

fn p(color: u8, s: &str) {
    if !s.is_empty() {
        println!("\x1b[38;5;{color}m{s}\x1b[0m");
    }
}

/// `ani --_preview ID`: the text shown next to the list
pub fn preview(id: &str) -> ! {
    let item = util::read(&cfg().c(&format!("items/{id}.tsv"))).and_then(|l| crate::model::Row::from_tsv(l.lines().next().unwrap_or("")));
    let r = item.unwrap_or_else(|| Row { id: id.to_string(), title: crate::search::item_title(id).unwrap_or_default(), ..Default::default() });
    println!("\x1b[1;38;5;183m{}\x1b[0m", r.title);
    let mut desc = r.desc.clone();
    if crate::model::is_cine(id) {
        let i = crate::cine::info(id);
        let lb = &i["letterboxd"];
        let mut ratings = Vec::new();
        if !i["imdbRating"].is_null() {
            ratings.push(format!("IMDb ★ {}", vstr(&i["imdbRating"])));
        }
        if !lb["rating"].is_null() {
            ratings.push(format!("Letterboxd ★ {}/5", vstr(&lb["rating"])));
        }
        p(111, &ratings.join("  ·  "));
        let mut l2 = vec![vstr(&i["year"]), vstr(&i["runtime"])];
        let seasons = i["seasons"].as_i64().unwrap_or(0);
        if vstr(&i["type"]) == "series" && seasons > 0 {
            l2.push(format!("{seasons} season{} · {} eps", if seasons > 1 { "s" } else { "" }, i["episodes"]));
        }
        p(146, &l2.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  "));
        let list = |v: &serde_json::Value, n: usize| v.as_array().map(|a| a.iter().take(n).map(vstr).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        p(151, &list(&i["genres"], 6).replace(", ", " · "));
        let d = list(&i["director"], 3);
        p(216, &if d.is_empty() { d } else { format!("Dir. {d}") });
        p(146, &list(&i["cast"], 4));
        let me = &lb["me"];
        if !me["watched"].is_null() {
            p(114, &format!("You: {}watched {}", me["rating"].as_f64().map(|r| format!("{} · ", "★".repeat(r as usize) + if r.fract() >= 0.5 { "½" } else { "" })).unwrap_or_default(), vstr(&me["watched"])));
        } else if me["watchlist"] == serde_json::Value::Bool(true) {
            p(114, "On your watchlist");
        }
        let d = vstr(&i["description"]);
        if !d.is_empty() {
            desc = d;
        }
    } else if !id.starts_with("lbx-") {
        if !r.hint.is_empty() {
            p(103, &r.hint);
        }
        let fl = crate::episodes::meta(id).iter().filter(|m| m.1).count();
        if fl > 0 {
            p(173, &format!("Filler: {fl} of {} episodes", crate::episodes::meta(id).len()));
        }
        let t = if r.title.is_empty() { id.to_string() } else { r.title.clone() };
        if let Some(m) = crate::trackers::anilist_info(&t).filter(|m| !m["id"].is_null()) {
            p(111, &format!("★ {}  ·  {}  ·  {} eps  ·  {}", vstr(util::alt(&[&m["averageScore"], &serde_json::json!("?")])), vstr(&m["format"]), vstr(util::alt(&[&m["episodes"], &serde_json::json!("?")])), vstr(&m["status"])));
            p(146, &[vstr(&m["season"]), vstr(&m["seasonYear"]), vstr(&m["studios"]["nodes"][0]["name"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  "));
            p(151, &m["genres"].as_array().map(|a| a.iter().map(vstr).collect::<Vec<_>>().join(" · ")).unwrap_or_default());
            if let Some(n) = m["nextAiringEpisode"].as_object() {
                p(216, &format!("Next: episode {} in {}h", vstr(&n["episode"]), n["timeUntilAiring"].as_i64().unwrap_or(0) / 3600));
            }
            let d = util::strip_tags(&vstr(&m["description"]).replace("<br>", " "));
            if !d.is_empty() {
                desc = d;
            }
            if let Some(mal) = crate::trackers::mal_info(&t) {
                p(111, &format!("MAL ★ {}{}", vstr(util::alt(&[&mal["mean"], &serde_json::json!("?")])), if mal["rank"].is_null() { String::new() } else { format!("  ·  #{}", vstr(&mal["rank"])) }));
                let my = &mal["my"];
                if my.is_object() {
                    let sc = my["score"].as_i64().unwrap_or(0);
                    p(216, &format!("You: {}{}  ·  {}/{} eps", vstr(&my["status"]).replace('_', " "), if sc > 0 { format!("  ·  scored {sc}/10") } else { String::new() }, my["num_episodes_watched"].as_i64().unwrap_or(0), mal["episodes"].as_i64().filter(|e| *e > 0).map(|e| e.to_string()).unwrap_or_else(|| "?".into())));
                }
            }
        }
    } else {
        p(103, &r.hint);
    }
    if !desc.is_empty() {
        println!("\n\x1b[38;5;146m{desc}\x1b[0m");
    }
    std::process::exit(0)
}
