//! Playing: mpv opens at once with a loading screen and gets its stream through a file (ani.lua reads it), a small
//! detached watcher process waits for mpv to close and then saves the position, marks the episode watched, syncs the
//! trackers and starts the next episode when asked to. Other players (IINA, VLC, …) are started and forgotten.

use crate::config::{cfg, die, info, status, var, LOAD_FILE};
use crate::episodes::{self, Mode};
use crate::model::{is_cine, select_quality, Alt, Ep, Stream, SubCand};
use crate::state;
use crate::util::{self, fnum, which, write_atomic};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// maps a friendly name (mpv, iina, vlc, syncplay) to the command; anything else is used as given
pub fn resolve_player(name: &str) -> String {
    let first = |c: &[&str]| c.iter().find_map(|x| which(x));
    let home = std::env::var("HOME").unwrap_or_default();
    match name {
        "iina" => first(&["iina-cli", "/Applications/IINA.app/Contents/MacOS/iina-cli", "iina"]).unwrap_or_else(|| die("IINA not found (brew install --cask iina)")),
        "mpv" => first(&["mpv", "/Applications/mpv.app/Contents/MacOS/mpv", "/opt/homebrew/bin/mpv", "/usr/local/bin/mpv"]).unwrap_or_else(|| die("mpv not found")),
        "vlc" => first(&["vlc", "/Applications/VLC.app/Contents/MacOS/VLC"]).unwrap_or_else(|| die("VLC not found")),
        "syncplay" => first(&["syncplay", "/Applications/Syncplay.app/Contents/MacOS/syncplay"]).unwrap_or_else(|| die("Syncplay not found")),
        "" => die("--player needs a name: mpv, iina, vlc, syncplay or a command"),
        other => {
            let _ = home;
            other.to_string()
        }
    }
}

/// mpv first: skip, resume and finish detection need it
pub fn default_player() -> String {
    if let Some(p) = var("ANI_CLI_PLAYER") {
        return resolve_player(&p);
    }
    let cands: &[&str] = if cfg!(target_os = "macos") {
        &["mpv", "/Applications/mpv.app/Contents/MacOS/mpv", "/opt/homebrew/bin/mpv", "iina", "/Applications/IINA.app/Contents/MacOS/iina-cli", "vlc", "/Applications/VLC.app/Contents/MacOS/VLC"]
    } else {
        &["mpv", "vlc"]
    };
    cands.iter().find_map(|c| which(c)).unwrap_or_else(|| die("No player found. Looked for mpv, iina and vlc"))
}

fn base_name(p: &str) -> String {
    Path::new(p).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_mpv(p: &str) -> bool {
    base_name(p).contains("mpv") && !p.contains("flatpak")
}

/// started in its own session, so it outlives the terminal (and Raycast)
fn detach(c: &mut Command) -> &mut Command {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    c
}

pub fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let r = unsafe { libc::kill(pid as i32, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        use sysinfo::{Pid, ProcessesToUpdate, System};
        let mut s = System::new();
        let p = Pid::from_u32(pid);
        s.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
        s.process(p).is_some()
    }
}

/// a log per player (the last 5 are kept): when a player hangs, its log shows where it stopped
fn log_arg() -> String {
    let dir = cfg().c("logs");
    let _ = std::fs::create_dir_all(&dir);
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("mpv-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    logs.sort_by_key(|x| std::cmp::Reverse(x.0));
    for (_, p) in logs.iter().skip(4) {
        let _ = std::fs::remove_file(p);
    }
    let st = util::stamp().replace(['-', ':'], "").replace(' ', "-");
    format!("--log-file={}", dir.join(format!("mpv-{st}-{}.log", std::process::id())).display())
}

/// everything a playback needs to know
#[derive(Clone)]
pub struct Ctx {
    pub id: String,
    pub title: String,
    pub mode: String,
    pub quality: String,
    pub player: String,
    pub no_detach: bool,
    pub skip_intro: bool,
    pub resume: bool,
    pub extra: Vec<String>,
    pub list: Vec<Ep>,
}

impl Ctx {
    fn nums(&self) -> Vec<String> {
        episodes::nums(&self.list)
    }
}

/// "episode 5", "Show S1E2" or the movie
pub fn media_label(id: &str, title: &str, ep: &str) -> String {
    if id.starts_with("mv-") {
        title.to_string()
    } else if id.starts_with("tv-") {
        format!("{title} {}", episodes::se_label(id, ep))
    } else {
        format!("episode {ep}")
    }
}

/// the player title: "Show Episode 5 · filler", "Show · S1E2 · Name" or "Movie (2021)"
fn media_title(c: &Ctx, ep: &str) -> String {
    let meta_title = || episodes::meta(&c.id).into_iter().find(|m| m.0 == ep).map(|m| m.2).unwrap_or_default();
    let fallback = format!("{} Episode {ep}{}", c.title, episodes::filler_note(&c.id, ep));
    let t = if c.id.starts_with("mv-") {
        episodes::meta(&c.id).first().map(|m| m.2.clone()).unwrap_or_default()
    } else if c.id.starts_with("tv-") {
        let m = meta_title();
        if m.is_empty() { String::new() } else { format!("{} · {m}", c.title) }
    } else {
        fallback.clone()
    };
    if t.is_empty() { fallback } else { t }
}

fn anime_stream(c: &Ctx, ep: &str, mode: &str) -> Option<Stream> {
    match crate::model::prov_of(&c.id) {
        "miruro" => crate::miruro::stream(&c.id, ep, mode, &c.title),
        _ => crate::hianime::stream(&c.list, ep, mode),
    }
}

/// finds the stream (retries once; anime falls back to the other audio track when the chosen one has none)
fn get_stream(c: &mut Ctx, ep: &str) -> (Stream, String) {
    try_stream(c, ep).unwrap_or_else(|e| die(&e))
}

/// get_stream without dying, so a bulk download can move on to the next episode
fn try_stream(c: &mut Ctx, ep: &str) -> Result<(Stream, String), String> {
    status("finding a stream");
    let s = if is_cine(&c.id) {
        // no second full round: every resolver and stream was already tried, a repeat only doubles the wait
        crate::cine::stream(&c.id, ep)
            .map_err(|why| format!("No stream found for {} ({why})", media_label(&c.id, &c.title, ep)))?
    } else {
        match anime_stream(c, ep, &c.mode.clone()).or_else(|| anime_stream(c, ep, &c.mode.clone())) {
            Some(s) => s,
            None => {
                let other = if c.mode == "dub" { "sub" } else { "dub" };
                crate::config::warn(&format!("No {} sources for episode {ep}, trying {other}", c.mode));
                let s = anime_stream(c, ep, other).ok_or_else(|| format!("No sources found for episode {ep}!"))?;
                c.mode = other.to_string();
                s
            }
        }
    };
    info(&format!("{} links fetched{}", s.note, if is_cine(&c.id) { String::new() } else { format!(" ({})", c.mode) }));
    let link = select_quality(&s.links, &c.quality).ok_or("Episode is released, but no valid sources!")?;
    Ok((s, link))
}

/// how many candidates of one language are tried at once (the first in order that is a real file wins)
const SUB_TRIES: usize = 4;

/// English versions kept (the menu shows SUB_SHOWN of them, "Load more" the rest) and candidates asked at once for them
const SUB_VERSIONS: usize = 12;
const SUB_SHOWN: usize = 3;
const SUB_FIRST: usize = 16;

/// the subtitles: of the first wanted language (ANI_CLI_SUB_LANGS, "en" by default) every distinct version that
/// answers with a real subtitle file, up to SUB_VERSIONS, in the candidates' order; of any other language the first.
/// Every download runs at once. (lang, body)
fn pick_subs(cands: &[SubCand], referer: &str) -> Vec<(String, String)> {
    let langs = &cfg().sub_langs;
    // each language's candidates, in order
    let by_lang: Vec<Vec<&SubCand>> = langs.iter().map(|l| cands.iter().filter(|c| !c.url.is_empty() && c.lang2() == *l).collect()).collect();
    let quota = |k: usize| if k == 0 { SUB_VERSIONS } else { 1 };
    let mut got_by: Vec<Vec<String>> = vec![Vec::new(); langs.len()];
    let mut asked = vec![0usize; langs.len()];
    // rounds: the first language's first SUB_FIRST and the others' first SUB_TRIES, then the next SUB_TRIES of every
    // language that has none yet (a dead host must not cost a language its subtitles)
    for round in 0..3 {
        let mut list: Vec<(usize, &SubCand)> = Vec::new();
        for (k, v) in by_lang.iter().enumerate() {
            if got_by[k].len() >= quota(k) || (round > 0 && !got_by[k].is_empty()) {
                continue;
            }
            let n = if k == 0 && round == 0 { SUB_FIRST } else { SUB_TRIES };
            list.extend(v.iter().skip(asked[k]).take(n).map(|c| (k, *c)));
            asked[k] += n;
        }
        if list.is_empty() {
            break;
        }
        let got: Vec<Option<String>> = std::thread::scope(|s| {
            let h: Vec<_> = list
                .iter()
                .map(|(_, c)| {
                    s.spawn(move || {
                        let r = crate::http::get(&c.url).header("Origin", &c.origin).referer(if c.referer.is_empty() { referer } else { &c.referer }).timeout(8.0).send().ok()?;
                        (r.ok() && r.body.contains("-->")).then_some(r.body)
                    })
                })
                .collect();
            h.into_iter().map(|x| x.join().ok().flatten()).collect()
        });
        for ((k, _), body) in list.iter().zip(got) {
            let Some(b) = body else { continue };
            // the same timings are the same version, whatever the host
            if got_by[*k].len() < quota(*k) && !got_by[*k].iter().any(|x| sub_timing(x) == sub_timing(&b)) {
                got_by[*k].push(b);
            }
        }
    }
    langs.iter().zip(got_by).flat_map(|(l, v)| v.into_iter().map(move |b| (l.clone(), b))).collect()
}

/// a subtitle file's timing: its first 40 start times
fn sub_timing(body: &str) -> String {
    body.lines().filter(|l| l.contains("-->")).take(40).map(|l| l.split("-->").next().unwrap_or("").trim().replace('.', ",")).collect::<Vec<_>>().join(" ")
}

/// subtitles for the deaf and hard of hearing: a fair share of its lines are sounds ("[door slams]", "(SIGHS)")
fn sub_sdh(body: &str) -> bool {
    let lines: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains("-->") && l.parse::<u32>().is_err()).collect();
    let sounds = lines.iter().filter(|l| (l.starts_with('[') && l.ends_with(']')) || (l.starts_with('(') && l.ends_with(')'))).count();
    lines.len() >= 20 && sounds * 25 >= lines.len()
}

/// fetches the subtitles (pick_subs) next to `load`. The player adds them as soon as `<load>.sub` lists them, one
/// "path<TAB>lang<TAB>title<TAB>shown" a line (shown 0: added only on "Load more"), the first shown at start (an
/// empty file means none)
fn fetch_subs(load: &Path, cands: &[SubCand], referer: &str) {
    let mut lines = Vec::new();
    let mut count: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, (l, body)) in pick_subs(cands, referer).into_iter().enumerate() {
        let n = {
            let c = count.entry(l.clone()).or_default();
            *c += 1;
            *c
        };
        let mut p = load.as_os_str().to_owned();
        p.push(format!(".{i}.{l}.{}", sub_ext(&body)));
        let title = match (n, sub_sdh(&body)) {
            (1, false) => String::new(),
            (1, true) => "SDH".into(),
            (n, false) => format!("Version {n}"),
            (n, true) => format!("Version {n} SDH"),
        };
        if std::fs::write(&p, &body).is_ok() {
            lines.push(format!("{}\t{l}\t{title}\t{}", PathBuf::from(p).to_string_lossy(), u8::from(n <= SUB_SHOWN)));
        }
    }
    write_atomic(&with_ext(load, ".sub"), &lines.join("\n"));
}

/// the file extension a subtitle body calls for: players pick the parser by it (wing.st and others serve SRT)
fn sub_ext(body: &str) -> &'static str {
    if body.trim_start_matches('\u{feff}').trim_start().starts_with("WEBVTT") { "vtt" } else { "srt" }
}

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

fn script_args(app: &Path, opts: &str) -> Vec<String> {
    let mut a = Vec::new();
    if var("ANI_CLI_MPV_UI").as_deref() != Some("0") && app.join("mpv-ui").is_dir() {
        a.push(format!("--config-dir={}", app.join("mpv-ui").display()));
    }
    a.push(format!("--script={}", app.join("ani.lua").display()));
    // the wanted subtitle languages: mpv picks a built-in track in the first (timed to that very file), and the
    // subtitle menu lists only these
    a.push(format!("--slang={}", cfg().sub_langs.join(",")));
    a.push(format!("--script-opts={opts}"));
    a
}

fn spawn(c: &Ctx, args: &[String], wait: bool) -> Child {
    let mut cmd = Command::new(&c.player);
    cmd.args(args);
    if !wait {
        detach(&mut cmd);
    }
    cmd.spawn().unwrap_or_else(|e| die(&format!("Could not start {}: {e}", c.player)))
}

/// what the watcher needs once mpv is up
fn watch_state(c: &Ctx, ep: &str, s: &Stream, report: &Path, load: Option<&Path>, pid: u32) -> Value {
    json!({
        "id": c.id, "title": c.title, "ep": ep, "mode": c.mode, "quality": c.quality, "player": c.player, "no_detach": c.no_detach,
        "resume": c.resume, "skip_intro": c.skip_intro,
        "mal_id": s.mal_id, "report": report, "load": load, "pid": pid, "referer": s.referer,
        "subs": s.sub_cands.iter().map(|x| json!({ "origin": x.origin, "referer": x.referer, "url": x.url, "lang": x.lang })).collect::<Vec<_>>(),
        "sub": s.sub,
    })
}

fn start_watcher(state: &Value, report: &Path) {
    let f = with_ext(report, ".state");
    write_atomic(&f, &state.to_string());
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ani"));
    let _ = detach(Command::new(exe).arg("--_after").arg(&f)).spawn();
}

/// plays one episode. `in_range`: every episode but the last of a range; it waits for the player to close (as
/// --no-detach does) and leaves the next episode to the range loop instead of n / auto-next
pub fn play_episode(c: &mut Ctx, ep: &str, in_range: bool) {
    let app = cfg().app_dir.clone();
    let mpv = is_mpv(&c.player);
    let wait = in_range || c.no_detach;
    let title = media_title(c, ep);
    if var("ANI_CLI_LOG").as_deref() != Some("0") && !matches!(c.player.as_str(), "debug" | "download") {
        if cfg!(windows) {
            util::append(&cfg().hist_dir.join("playback.log"), &format!("{} {} {ep}", util::stamp(), c.title));
        } else if which("logger").is_some() {
            let _ = Command::new("logger").args(["-t", "ani-cli", &format!("{} {ep}", c.title)]).status();
        }
    }
    let start = if mpv && c.resume { state::progress_get(&c.id, ep) } else { None };
    if let Some(s) = start {
        info(&format!("Resuming at {}", util::mmss(s as f64)));
    }
    let run = cfg().c("run");
    let _ = std::fs::create_dir_all(&run);
    sweep_run(&run);
    let tag = format!("{}.{}", std::process::id(), ep.replace(['/', '\\'], "_"));
    let report = run.join(format!("{tag}.pos"));
    let early = mpv && var("ANI_CLI_EARLY_PLAYER").as_deref() != Some("0") && app.as_ref().map(|a| a.join("ani.lua").is_file()).unwrap_or(false);

    // mpv: the window opens now (loading screen) and the stream follows as soon as it is found
    let mut child: Option<Child> = None;
    let mut load: Option<PathBuf> = None;
    if early {
        let app = app.as_ref().unwrap();
        let lf = run.join(format!("{tag}.load"));
        for x in [&report, &lf, &with_ext(&lf, ".skip"), &with_ext(&lf, ".sub")] {
            let _ = std::fs::remove_file(x);
        }
        status("starting the player");
        let mut a = vec![format!("--force-media-title={title}"), "--idle=yes".into(), "--force-window=immediate".into(), "--autofit=70%x70%".into(), log_arg()];
        a.extend(script_args(app, &format!("ani-load={},ani-report={},ani-state={}", lf.display(), report.display(), cfg().auto_state.display())));
        a.extend(c.extra.clone());
        child = Some(spawn(c, &a, wait));
        *LOAD_FILE.lock().unwrap() = Some(lf.clone());
        load = Some(lf);
    }

    let (s, mut link) = get_stream(c, ep);
    let mut opts = s.opts.clone();
    let start_s = start.map(|x| x.to_string()).unwrap_or_default();
    // mpv plays the cut-down master (only the renditions it will use: far fewer requests before the first frame)
    if mpv && !s.hls.is_empty() && s.links.first().is_some_and(|l| l.1 == link) {
        let p = load.as_ref().map(|lf| with_ext(lf, ".m3u8")).unwrap_or_else(|| run.join(format!("{tag}.m3u8")));
        if std::fs::write(&p, &s.hls).is_ok() {
            link = p.to_string_lossy().to_string();
            // a local file to mpv, so its network cache would stay off: 1 s read ahead, and every hiccup a stall
            opts = [opts.as_str(), "cache=yes"].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join("|");
        }
    }

    if let Some(lf) = &load {
        let mut body = format!("link={link}\nreferrer={}\nhdr={}\naudio={}\nstart={start_s}\nua={}\nopts={}\nnote={}\n", s.referer, s.hdr, s.audio, s.ua, opts, s.note);
        // the player falls back to these, in order, when the stream fails to open or stalls
        for a in &s.alts {
            body.push_str(&a.line());
        }
        write_atomic(lf, &body);
        *LOAD_FILE.lock().unwrap() = None;
    }
    let pid = child.as_ref().map(|c| c.id()).unwrap_or(0);
    // the subtitles are fetched on the side (a slow host must not hold the video back)
    let mut sub_thread = None;
    if let Some(lf) = &load {
        if wait {
            let (lf, cands, referer) = (lf.clone(), sub_list(&s), s.referer.clone());
            sub_thread = Some(std::thread::spawn(move || fetch_subs(&lf, &cands, &referer)));
        } else {
            start_watcher(&watch_state(c, ep, &s, &report, Some(lf), pid), &report);
        }
    }
    let skip = if mpv && c.skip_intro && !s.mal_id.is_empty() { crate::trackers::aniskip(&s.mal_id, ep) } else { String::new() };
    if let Some(lf) = &load {
        write_atomic(&with_ext(lf, ".skip"), &skip);
    }

    let mut has_report = false;
    if !early {
        status("starting the player");
        if c.player.as_str() == "debug" {
            println!("All links:\n{}\nSelected link:\n{link}\nAudio:\n{}\nSubtitles:\n{}\nMAL id: {}\nSkip: {skip}\nResume: {start_s}\nSource: {}\nFallbacks:\n{}", s.links.iter().map(|l| format!("{} >{}", l.0, l.1)).collect::<Vec<_>>().join("\n"), s.audio, s.sub, s.mal_id, s.note, s.alts.iter().map(|a| format!("{} >{}", a.note, a.link)).collect::<Vec<_>>().join("\n"));
            return;
        }
        let mut a: Vec<String> = Vec::new();
        let p = base_name(&c.player);
        if mpv {
            a.push(format!("--referrer={}", s.referer));
            if !s.hdr.is_empty() {
                a.push(format!("--http-header-fields={}", s.hdr));
            }
            a.push(format!("--force-media-title={title}"));
            a.push(log_arg());
            if !s.audio.is_empty() {
                a.push(format!("--audio-file={}", s.audio));
            }
            if !s.sub.is_empty() {
                a.push(format!("--sub-file={}", s.sub));
            }
            if !start_s.is_empty() {
                a.push(format!("--start={start_s}"));
            }
            if !s.ua.is_empty() {
                a.push(format!("--user-agent={}", s.ua));
            }
            a.extend(opts.split('|').filter(|o| !o.is_empty()).map(|o| format!("--{o}")));
            if let Some(app) = app.as_ref().filter(|a| a.join("ani.lua").is_file()) {
                a.extend(script_args(app, &format!("ani-skip={skip},ani-report={},ani-state={}", report.display(), cfg().auto_state.display())));
                has_report = true;
            }
            a.extend(c.extra.clone());
            a.push(link.clone());
        } else if p.contains("iina") {
            // mpv splits file lists on ':', so the urls have to be escaped for IINA
            let esc = |x: &str| x.replace(':', "\\:");
            a.push(format!("--mpv-referrer={}", s.referer));
            if !s.hdr.is_empty() {
                a.push(format!("--mpv-http-header-fields={}", s.hdr));
            }
            if !s.audio.is_empty() {
                a.push(format!("--mpv-audio-files={}", esc(&s.audio)));
            }
            if !s.sub.is_empty() {
                a.push(format!("--mpv-sub-files={}", esc(&s.sub)));
            }
            // --no-resume counts for IINA too
            if let Some(st) = c.resume.then(|| state::progress_get(&c.id, ep)).flatten() {
                a.push(format!("--mpv-start={st}"));
            }
            if !s.ua.is_empty() {
                a.push(format!("--mpv-user-agent={}", s.ua));
            }
            a.extend(c.extra.clone());
            a.push("--no-stdin".into());
            // --keep-running only when no IINA is open yet (it would hang otherwise)
            if !Command::new("pgrep").args(["-f", "IINA"]).stdout(Stdio::null()).status().map(|x| x.success()).unwrap_or(false) {
                a.push("--keep-running".into());
            }
            a.push(format!("--mpv-force-media-title={title}"));
            a.push(link.clone());
        } else if p.contains("vlc") {
            a.push(format!("--http-referrer={}", s.referer));
            a.extend(c.extra.clone());
            a.extend(["--play-and-exit".into(), format!("--meta-title={title}"), link.clone()]);
            if !s.audio.is_empty() || !s.sub.is_empty() {
                a.push(format!(":input-slave={}{}", if s.audio.is_empty() { String::new() } else { format!("{}#", s.audio) }, s.sub));
            }
        } else if p.contains("yncpla") {
            a.extend(c.extra.clone());
            a.extend([link.clone(), "--".into(), format!("--referrer={}", s.referer), format!("--force-media-title={title}")]);
            if !s.sub.is_empty() {
                a.push(format!("--sub-file={}", s.sub));
            }
        } else {
            a.extend(c.extra.clone());
            a.push(link.clone());
        }
        child = Some(spawn(c, &a, wait && mpv));
    }
    status("playing");

    if !mpv {
        // players that cannot report back count as watched when they start
        state::watched_add(&c.id, ep);
        state::update_history(&c.id, ep, &c.title);
        crate::trackers::track_progress(&s.mal_id, ep, &c.title);
        return;
    }
    if early || has_report {
        state::history_touch(&c.id, ep, &c.title, &c.nums());
    } else {
        state::update_history(&c.id, ep, &c.title);
    }
    let pid = child.as_ref().map(|c| c.id()).unwrap_or(pid);
    if wait {
        if let Some(mut ch) = child {
            let _ = ch.wait();
        }
        if let Some(t) = sub_thread {
            let _ = t.join();
        }
        if early || has_report {
            let st = watch_state(c, ep, &s, &report, load.as_deref(), pid);
            // inside a range the loop plays the next one: following n / auto-next here as well played it twice
            after_play(&st, !in_range);
        }
    } else if !early && has_report {
        start_watcher(&watch_state(c, ep, &s, &report, None, pid), &report);
    }
}

fn sub_list(s: &Stream) -> Vec<SubCand> {
    if s.sub_cands.is_empty() && !s.sub.is_empty() {
        vec![SubCand { url: s.sub.clone(), ..Default::default() }]
    } else {
        s.sub_cands.clone()
    }
}

/// the detached watcher (`ani --_after <state>`): fetches the subtitles, waits for mpv to close, then after_play
pub fn watcher(state_file: &Path) -> ! {
    let st: Value = util::read(state_file).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let _ = std::fs::remove_file(state_file);
    if st.is_null() {
        std::process::exit(1);
    }
    if let Some(lf) = st["load"].as_str() {
        let s = Stream {
            sub: util::vstr(&st["sub"]),
            sub_cands: st["subs"].as_array().into_iter().flatten().map(|x| SubCand { origin: util::vstr(&x["origin"]), referer: util::vstr(&x["referer"]), url: util::vstr(&x["url"]), lang: util::vstr(&x["lang"]) }).collect(),
            ..Default::default()
        };
        fetch_subs(Path::new(lf), &sub_list(&s), st["referer"].as_str().unwrap_or(""));
    }
    let pid = st["pid"].as_u64().unwrap_or(0) as u32;
    while pid > 0 && pid_alive(pid) {
        std::thread::sleep(Duration::from_millis(700));
    }
    after_play(&st, true);
    std::process::exit(0)
}

// Lua text-mode reports use CRLF on Windows. An empty fourth field means Quit.
fn parse_report(report: &str) -> (&str, &str, bool, Option<&str>) {
    let mut fields = report.lines().next().unwrap_or_default().split('\t');
    let pos = fields.next().unwrap_or_default();
    let dur = fields.next().unwrap_or_default();
    let eof = fields.next() == Some("1");
    let action = fields.next().filter(|a| matches!(*a, "next" | "prev" | "autonext"));
    (pos, dur, eof, action)
}

#[test]
fn report_only_follows_explicit_navigation() {
    for ending in ["\r\n", "\n", ""] {
        for action in ["", "unknown", "next", "prev", "autonext"] {
            let report = format!("12.5\t60.0\t0\t{action}{ending}");
            let expected = if matches!(action, "" | "unknown") { None } else { Some(action) };
            assert_eq!(parse_report(&report), ("12.5", "60.0", false, expected));
        }
    }
    assert_eq!(parse_report("60\t60\t1\t\r\n"), ("60", "60", true, None));
    assert_eq!(parse_report("60\t60\t1\tautonext\r\n").3, Some("autonext"));
    assert_eq!(parse_report("12\t60\t0\r\n").3, None);
}

/// once the player has closed: position or watched, trackers, and with `follow` the next episode (n / b / auto-next)
fn after_play(st: &Value, follow: bool) {
    let s = |k: &str| util::vstr(&st[k]);
    let (id, ep, title) = (s("id"), s("ep"), s("title"));
    let report = PathBuf::from(s("report"));
    if let Some(lf) = st["load"].as_str() {
        let lf = Path::new(lf);
        // the subtitle files `.sub` lists, then the lists themselves
        for l in util::lines(&with_ext(lf, ".sub")) {
            let p = l.split('\t').next().unwrap_or("");
            if !p.is_empty() && p.starts_with(&*lf.to_string_lossy()) {
                let _ = std::fs::remove_file(p);
            }
        }
        for e in [".skip", ".sub", ".m3u8"] {
            let _ = std::fs::remove_file(with_ext(lf, e));
        }
        let _ = std::fs::remove_file(lf);
    }
    let Some(r) = util::read(&report) else { return };
    let _ = std::fs::remove_file(&report);
    let (pos, dur, eof, act) = parse_report(&r);
    if fnum(dur) > 0.0 {
        let pct = (fnum(pos) * 100.0 / fnum(dur)) as i64;
        if eof || pct as f64 >= cfg().complete_pct {
            state::progress_set(&id, &ep, None);
            state::watched_add(&id, &ep);
            state::update_history(&id, &ep, &title);
            crate::trackers::track_progress(&s("mal_id"), &ep, &title);
            // with the Letterboxd API the movie is logged to your diary; without it the notification opens the film's
            // page, ready to log
            let logged = id.starts_with("mv-") && crate::lbapi::logged_in() && match crate::lbapi::log(&id, None) {
                Ok(m) => {
                    crate::notify::notify_user(&format!("Finished {title}"), &m, None);
                    true
                }
                Err(e) => {
                    crate::notify::notify_user(&format!("Finished {title}"), &format!("Letterboxd log failed: {e}"), None);
                    false
                }
            };
            // the end of a movie or a show: ask for a rating (review.rs)
            let asked = crate::review::finished(&id, &ep, &title, &s("mal_id"));
            if id.starts_with("mv-") && !logged && !asked && !cfg().letterboxd_user.is_empty() {
                let url = crate::letterboxd::info(&id).map(|v| util::vstr(&v["url"])).filter(|u| !u.is_empty()).unwrap_or_else(|| format!("https://letterboxd.com/imdb/{}/", id.trim_start_matches("mv-")));
                crate::notify::notify_user(&format!("Finished {title}"), "Log it on Letterboxd", Some(&url));
            }
        } else {
            state::progress_set(&id, &ep, Some((pos, dur)));
        }
    }
    if follow {
        if let Some(action) = act {
            play_neighbour(st, action);
        }
    }
}

/// n / b in mpv, or auto-next at the end: start that episode once the player has closed
fn play_neighbour(st: &Value, act: &str) {
    let s = |k: &str| util::vstr(&st[k]);
    let (id, ep) = (s("id"), s("ep"));
    let quiet = act == "autonext";
    let prev = act == "prev";
    let list = episodes::list(&id, Mode::Stale, &s("title")).map(|l| episodes::nums(&l)).unwrap_or_default();
    let Some(n) = episodes::neighbour(&id, &list, &ep, prev) else {
        if !quiet {
            crate::notify::notify_user("ani-cli", &format!("There is no {} episode (this is {ep})", if prev { "previous" } else { "next" }), None);
        }
        return;
    };
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ani"));
    let mut cmd = Command::new(exe);
    cmd.args(["--id", &id, "--title", &s("title"), "-e", &n, &format!("--{}", s("mode")), "--player", &s("player")]);
    let q = s("quality");
    if !q.is_empty() && q != "best" {
        cmd.args(["-q", &q]);
    }
    // the flags of this run carry over to the next episode
    if st["resume"] == Value::Bool(false) {
        cmd.arg("--no-resume");
    }
    match st["skip_intro"].as_bool() {
        Some(true) => cmd.arg("--skip"),
        Some(false) => cmd.arg("--no-skip"),
        None => &mut cmd,
    };
    if st["no_detach"] == Value::Bool(true) {
        let _ = cmd.arg("--no-detach").status();
    } else {
        let _ = detach(&mut cmd).spawn();
    }
}

// ---------------------------------------------------------------- downloads

/// where downloads go: ANI_CLI_DOWNLOAD_DIR, else ~/Downloads/ani
pub fn download_dir() -> PathBuf {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    match var("ANI_CLI_DOWNLOAD_DIR").filter(|d| !d.trim().is_empty()) {
        Some(d) if d == "~" || d.starts_with("~/") || d.starts_with("~\\") => PathBuf::from(format!("{home}{}", &d[1..])),
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(home).join("Downloads").join("ani"),
    }
}

/// a title made safe as a file name on every OS
fn file_safe(s: &str) -> String {
    let t = s.replace(": ", " - ");
    let t: String = t.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').trim().to_string();
    if t.is_empty() { "untitled".into() } else { t }
}

/// the file (without extension) an episode is saved as: "Movie (2014)", "<Show>/Show - S01E02 - Name",
/// "<Show>/Show - Episode 05"
fn download_base(c: &Ctx, ep: &str) -> PathBuf {
    let dir = download_dir();
    if c.id.starts_with("mv-") {
        return dir.join(file_safe(&media_title(c, ep)));
    }
    let show = dir.join(file_safe(&c.title));
    if c.id.starts_with("tv-") {
        let se = episodes::se_of(&c.id, ep).map(|(s, e)| format!("S{s:0>2}E{e:0>2}")).unwrap_or_else(|| format!("E{ep}"));
        let name = episodes::meta(&c.id).into_iter().find(|m| m.0 == ep).map(|m| m.2).unwrap_or_default();
        // the meta title can carry the show and the SxEy label already: keep just the episode's own name
        let name = name.rsplit(" · ").next().unwrap_or("").trim().to_string();
        let name = if name.is_empty() || name.starts_with('S') && name[1..].starts_with(|ch: char| ch.is_ascii_digit()) && name.contains('E') && !name.contains(' ') {
            String::new()
        } else {
            format!(" - {name}")
        };
        return show.join(file_safe(&format!("{} - {se}{name}", c.title)));
    }
    let width = c.nums().iter().map(|n| n.split('.').next().unwrap_or("").len()).max().unwrap_or(2).max(2);
    show.join(file_safe(&format!("{} - Episode {ep:0>width$}", c.title)))
}

/// one subtitle per wanted language, saved next to the video so players pick them up by themselves: the first
/// language as "<name>.srt", the others as "<name>.<lang>.srt"
fn download_subs(base: &Path, s: &Stream) {
    for (i, (l, body)) in pick_subs(&sub_list(s), &s.referer).into_iter().enumerate() {
        let ext = if i == 0 { format!(".{}", sub_ext(&body)) } else { format!(".{l}.{}", sub_ext(&body)) };
        let _ = std::fs::write(with_ext(base, &ext), &body);
    }
}

/// downloads one episode or movie, trying the stream's fallback sources in turn. Already downloaded = done
pub fn download_episode(c: &mut Ctx, ep: &str) -> Result<PathBuf, String> {
    let base = download_base(c, ep);
    let out = with_ext(&base, ".mp4");
    let label = media_label(&c.id, &c.title, ep);
    if out.is_file() {
        info(&format!("Already downloaded: {}", out.display()));
        return Ok(out);
    }
    if let Some(p) = base.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("Could not create {}: {e}", p.display()))?;
    }
    let mut why = String::new();
    // the subtitles download alongside the video (they used to hold it up, up to ~24 s of timeouts), and are waited
    // for before this returns, however it returns
    struct JoinOnDrop(Option<std::thread::JoinHandle<()>>);
    impl Drop for JoinOnDrop {
        fn drop(&mut self) {
            if let Some(h) = self.0.take() {
                let _ = h.join();
            }
        }
    }
    let mut subs = JoinOnDrop(None);
    // two rounds: when every source of the first lookup fails, their hosts are noted dead (30 minutes) and the
    // stream is looked up again, which then picks other servers
    for round in 0..2 {
        let (s, link) = try_stream(c, ep)?;
        if round == 0 {
            let (b, st) = (base.clone(), s.clone());
            subs.0 = Some(std::thread::spawn(move || download_subs(&b, &st)));
        }
        let first = Alt { link, referer: s.referer.clone(), hdr: s.hdr.clone(), ua: s.ua.clone(), opts: s.opts.clone(), note: s.note.clone() };
        let srcs: Vec<Alt> = std::iter::once(first).chain(s.alts.iter().cloned()).collect();
        for (i, a) in srcs.iter().enumerate() {
            if i > 0 {
                crate::config::warn(&format!("{} failed ({why}), trying {}", srcs[i - 1].note, a.note));
            }
            status(&format!("downloading {label}"));
            // a separate audio track belongs to the first source only
            match fetch_media(a, if i == 0 { &s.audio } else { "" }, &out) {
                Ok(()) => {
                    info(&format!("Saved {}", out.display()));
                    return Ok(out);
                }
                Err(e) => why = e,
            }
        }
        if round == 0 {
            crate::config::warn(&format!("Every source failed ({why}), looking for others"));
            for a in &srcs {
                crate::miruro::dead_note(&crate::miruro::host_of(&a.link));
            }
        }
    }
    Err(format!("Could not download {label}: {why}"))
}

/// yt-dlp (parallel fragments, retries) with ffmpeg as the fallback. Written to a .part file, renamed when complete
fn fetch_media(a: &Alt, audio: &str, out: &Path) -> Result<(), String> {
    let part = out.with_extension("part.mp4");
    clear_partial(&part);
    let english = a.opts.contains("alang=eng");
    let mut why = String::from("neither yt-dlp nor ffmpeg is installed");
    if audio.is_empty() && which("yt-dlp").is_some() {
        let mut c = Command::new("yt-dlp");
        c.args(["--referer", &a.referer]);
        if !a.hdr.is_empty() {
            c.args(["--add-header", &a.hdr]);
        }
        if !a.ua.is_empty() {
            c.args(["--user-agent", &a.ua]);
        }
        // a stream with several audio languages (vix): the English one, as the player would pick
        let fmt = if english { "bv*+ba[language^=en]/bv*+ba/b" } else { "bv*+ba/b" };
        c.args(["-f", fmt, "--merge-output-format", "mp4", "--no-playlist", "--no-part", "--force-overwrites"]);
        c.args(["-N", "8", "--retries", "5", "--fragment-retries", "5", "--socket-timeout", "15", "--newline", "--no-warnings"]);
        c.args(["--progress-template", "download:ANI %(progress._percent_str)s|%(progress._eta_str)s", "-o"]).arg(&part).arg(&a.link);
        match run_with_progress(c, |l| l.strip_prefix("ANI ").map(|x| {
            let (pct, eta) = x.split_once('|').unwrap_or((x, ""));
            format!("{} · {} left", pct.trim(), eta.trim())
        })) {
            Ok(()) if good_file(&part) && playable(&part) => return finish(&part, out),
            // some hosts hide their segments behind fake image headers: yt-dlp joins them as they are, ffmpeg strips them
            Ok(()) => why = "yt-dlp saved an unplayable file".into(),
            Err(e) => why = format!("yt-dlp: {e}"),
        }
    }
    if which("ffmpeg").is_some() {
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"]);
        let input = |c: &mut Command, url: &str| {
            c.args(["-extension_picky", "0", "-referer", &a.referer]);
            if !a.hdr.is_empty() {
                c.args(["-headers", &format!("{}\r\n", a.hdr)]);
            }
            if !a.ua.is_empty() {
                c.args(["-user_agent", &a.ua]);
            }
            c.args(["-i", url]);
        };
        // every input before the first -map, or ffmpeg reads the maps as options of the next input
        input(&mut c, &a.link);
        if !audio.is_empty() {
            input(&mut c, audio);
        }
        c.args(["-map", "0:v:0"]);
        if !audio.is_empty() {
            c.args(["-map", "1:a:0"]);
        } else if english {
            c.args(["-map", "0:a:m:language:eng?"]);
        } else {
            c.args(["-map", "0:a:0?"]);
        }
        c.args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"]).arg(&part);
        match run_with_progress(c, |l| l.strip_prefix("out_time=").map(|t| format!("{} done", t.split('.').next().unwrap_or(t)))) {
            Ok(()) if good_file(&part) => return finish(&part, out),
            Ok(()) => why = "ffmpeg saved an empty file".into(),
            Err(e) => why = format!("ffmpeg: {e}"),
        }
    }
    clear_partial(&part);
    Err(why)
}

/// removes a failed attempt: the .part file and yt-dlp's fragments and per-format files next to it
fn clear_partial(part: &Path) {
    let (Some(dir), Some(name)) = (part.parent(), part.file_name().map(|n| n.to_string_lossy().to_string())) else { return };
    let stem = name.trim_end_matches(".mp4");
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(stem) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// a real MP4 with a length (ffprobe, when it is installed)
fn playable(p: &Path) -> bool {
    let Some(fp) = which("ffprobe") else { return true };
    let o = Command::new(fp).args(["-v", "error", "-show_entries", "format=format_name,duration", "-of", "default=nw=1"]).arg(p).output();
    let t = o.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let dur = util::between(&t, "duration=", "\n").trim().parse::<f64>().unwrap_or(0.0);
    t.contains("mp4") && dur > 1.0
}

fn good_file(p: &Path) -> bool {
    std::fs::metadata(p).map(|m| m.len() > 256 * 1024).unwrap_or(false)
}

fn finish(part: &Path, out: &Path) -> Result<(), String> {
    std::fs::rename(part, out).map_err(|e| format!("could not rename the file: {e}"))
}

/// runs a downloader, turning the lines `progress` recognises into a progress line on the terminal and (every few
/// seconds) a status line for Raycast. A download that shows no progress for ANI_CLI_DOWNLOAD_STALL seconds (90) is
/// stopped, so a server that stops answering doesn't hold up the rest
fn run_with_progress(mut c: Command, progress: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    use std::io::{BufRead, IsTerminal};
    use std::sync::mpsc;
    let stall = Duration::from_secs(var("ANI_CLI_DOWNLOAD_STALL").and_then(|v| v.parse().ok()).unwrap_or(90));
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
    }
    let tty = std::io::stderr().is_terminal();
    let mut told = std::time::Instant::now() - Duration::from_secs(10);
    let (mut seen, mut moved) = (String::new(), std::time::Instant::now());
    let stalled = loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(l) => {
                if let Some(p) = progress(l.trim()).filter(|p| *p != seen) {
                    moved = std::time::Instant::now();
                    if tty {
                        eprint!("\x1b[2K\r{p}");
                    }
                    if told.elapsed() > Duration::from_secs(3) {
                        status(&format!("progress {p}"));
                        told = std::time::Instant::now();
                    }
                    seen = p;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break false,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if moved.elapsed() > stall {
            let _ = child.kill();
            break true;
        }
    };
    if tty {
        eprint!("\x1b[2K\r");
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    if stalled {
        return Err(format!("no progress for {}s", stall.as_secs()));
    }
    if st.success() { Ok(()) } else { Err(format!("exited with {}", st.code().unwrap_or(-1))) }
}

/// the summary after `ani -d`: printed, sent to the frontend and, for a bulk download or one started from Raycast, a
/// notification that opens the folder
pub fn download_done(c: &Ctx, saved: &[PathBuf], failed: &[String]) {
    let total = saved.len() + failed.len();
    let folder = saved.first().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_else(download_dir);
    let what = if total == 1 {
        saved.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| c.title.clone())
    } else {
        format!("{}: {} of {total} episodes", c.title, saved.len())
    };
    let missing = if failed.is_empty() { String::new() } else { format!(" · failed: {}", failed.join(", ")) };
    if saved.is_empty() {
        status(&format!("error: nothing was downloaded{missing}"));
    } else {
        info(&format!("Downloaded {what} to {}{missing}", folder.display()));
        status(&format!("downloaded {what}{missing}"));
    }
    if total > 1 || var("ANI_CLI_STATUS_FILE").is_some() {
        let title = if saved.is_empty() { "Download failed" } else { "Download finished" };
        crate::notify::notify_user(title, &format!("{what}{missing}"), Some(&format!("file://{}", folder.display())));
    }
}

/// force-closes ani's players (a frozen, black window that won't quit): only mpv started with this install's UI or
/// script is touched. Prints {"closed": N}
pub fn kill_player() -> Value {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};
    let Some(app) = cfg().app_dir.clone() else { return json!({ "closed": 0 }) };
    let a = format!("--config-dir={}", app.join("mpv-ui").display());
    let b = format!("--script={}", app.join("ani.lua").display());
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always));
    let pids: Vec<sysinfo::Pid> = sys
        .processes()
        .iter()
        .filter(|(_, p)| {
            let n = p.name().to_string_lossy().to_lowercase();
            let cmd: Vec<String> = p.cmd().iter().map(|x| x.to_string_lossy().to_string()).collect();
            (n == "mpv" || n == "mpv.exe") && cmd.iter().any(|x| *x == a || *x == b)
        })
        .map(|(pid, _)| *pid)
        .collect();
    for pid in &pids {
        if let Some(p) = sys.process(*pid) {
            if p.kill_with(Signal::Term).is_none() {
                p.kill();
            }
        }
    }
    if !pids.is_empty() {
        // up to 2 s for a clean exit, but done as soon as every player is gone (it used to always wait the full 2 s)
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(2) && pids.iter().any(|p| pid_alive(p.as_u32())) {
            std::thread::sleep(Duration::from_millis(100));
        }
        sys.refresh_processes(ProcessesToUpdate::Some(&pids), true);
        for pid in &pids {
            if let Some(p) = sys.process(*pid) {
                p.kill();
            }
        }
    }
    json!({ "closed": pids.len() })
}

/// files of plays that never got to clean up (ani killed, a crash, the Mac shut down): gone after two days; a play
/// still going touches its .pos file, so nothing in use is that old
fn sweep_run(run: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(run) else { return };
    let old = std::time::Duration::from_secs(2 * 86400);
    for e in rd.flatten() {
        let stale = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > old);
        if stale {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
