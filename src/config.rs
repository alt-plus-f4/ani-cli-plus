//! Paths, settings from the environment / config file / flags, and the few process-wide pieces of state
//! (the status file frontends poll, the load file of a player that is waiting for its stream).

use std::env;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
pub const CINE_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const ANILIST_API: &str = "https://graphql.anilist.co";
pub const MAL_API: &str = "https://api.myanimelist.net/v2";
pub const HIANIME: &str = "https://hianime.fm";

pub struct Config {
    pub cache: PathBuf,
    pub hist_dir: PathBuf,
    pub histfile: PathBuf,
    pub progressfile: PathBuf,
    pub watchedfile: PathBuf,
    pub notifiedfile: PathBuf,
    pub mal_file: PathBuf,
    pub al_file: PathBuf,
    pub track_log: PathBuf,
    pub auto_state: PathBuf,
    pub conf_file: PathBuf,
    /// where ani.lua and mpv-ui/ live (next to the binary, or an install dir)
    pub app_dir: Option<PathBuf>,
    pub provider: String,
    pub miruro_base: String,
    pub cine_api: String,
    pub solis_api: String,
    pub resolvers: Vec<String>,
    /// subtitles from subs2.wing.st for movies and series (ANI_CLI_WING_SUBS=0 turns it off)
    pub wing_subs: bool,
    /// subtitle languages for movies and series, first = shown at start (ANI_CLI_SUB_LANGS="en,bg"); the rest are
    /// extra tracks to switch to in the player
    pub sub_langs: Vec<String>,
    pub letterboxd_user: String,
    pub mal_client_id: String,
    pub mal_client_secret: String,
    pub mal_redirect: String,
    pub skip_types: String,
    pub complete_pct: f64,
    pub quiet: bool,
    /// --fresh: skip the MAL caches
    pub mal_fresh: bool,
}

static CFG: OnceLock<Config> = OnceLock::new();
static STATUS: OnceLock<Option<PathBuf>> = OnceLock::new();
pub static LOAD_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn cfg() -> &'static Config {
    CFG.get().expect("config not initialised")
}

pub fn var(k: &str) -> Option<String> {
    env::var(k).ok().filter(|v| !v.is_empty())
}

pub fn var_or(k: &str, d: &str) -> String {
    var(k).unwrap_or_else(|| d.to_string())
}

fn home() -> PathBuf {
    env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// XDG dirs on macOS and Linux (the same folders the shell version used), AppData on Windows
fn base_dir(xdg: &str, unix_default: &str, win_env: &str) -> PathBuf {
    if let Some(p) = var(xdg) {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        if let Some(p) = var(win_env) {
            return PathBuf::from(p);
        }
    }
    home().join(unix_default)
}

pub fn conf_path() -> PathBuf {
    var("ANI_CLI_CONFIG").map(PathBuf::from).unwrap_or_else(|| base_dir("XDG_CONFIG_HOME", ".config", "APPDATA").join("ani-cli").join("config"))
}

/// the optional config file: KEY=value lines (also `export KEY=value`), set before anything else is read.
/// Variables already in the environment win.
pub fn load_config_file() {
    let Ok(text) = std::fs::read_to_string(conf_path()) else { return };
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l).trim();
        let Some((k, v)) = l.split_once('=') else { continue };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || env::var_os(k).is_some() {
            continue;
        }
        let v = v.trim();
        let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))).unwrap_or(v);
        env::set_var(k, v);
    }
}

/// ani.lua + mpv-ui: ANI_CLI_PLUS_HOME, then the binary's folder and its parents, then the usual install folders
fn find_app_dir() -> Option<PathBuf> {
    let ok = |d: &Path| d.join("ani.lua").is_file() && d.join("mpv-ui").is_dir();
    if let Some(h) = var("ANI_CLI_PLUS_HOME") {
        let p = PathBuf::from(h);
        if ok(&p) {
            return Some(p);
        }
    }
    if let Ok(exe) = env::current_exe() {
        // Windows canonical paths use a verbatim prefix that some mpv scripts cannot join.
        #[cfg(not(windows))]
        let exe = exe.canonicalize().unwrap_or(exe);
        let mut d = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(dir) = d else { break };
            if ok(&dir) {
                return Some(dir);
            }
            let share = dir.join("share").join("ani-cli-plus");
            if ok(&share) {
                return Some(share);
            }
            d = dir.parent().map(Path::to_path_buf);
        }
    }
    let local = base_dir("XDG_DATA_HOME", ".local/share", "LOCALAPPDATA").join("ani-cli-plus");
    ok(&local).then_some(local)
}

pub fn init(provider: Option<String>, mal_fresh: bool) {
    let cache = var("ANI_CLI_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|| {
        if cfg!(windows) {
            base_dir("XDG_CACHE_HOME", ".cache", "LOCALAPPDATA").join("ani-cli").join("cache")
        } else {
            base_dir("XDG_CACHE_HOME", ".cache", "").join("ani-cli")
        }
    });
    let hist_dir = var("ANI_CLI_HIST_DIR").map(PathBuf::from).unwrap_or_else(|| {
        if cfg!(windows) {
            base_dir("XDG_STATE_HOME", ".local/state", "LOCALAPPDATA").join("ani-cli").join("state")
        } else {
            base_dir("XDG_STATE_HOME", ".local/state", "").join("ani-cli")
        }
    });
    let c = Config {
        histfile: hist_dir.join("ani-hsts"),
        progressfile: hist_dir.join("progress"),
        watchedfile: hist_dir.join("watched"),
        notifiedfile: hist_dir.join("notified"),
        mal_file: hist_dir.join("mal.json"),
        al_file: hist_dir.join("anilist.token"),
        track_log: hist_dir.join("track.log"),
        auto_state: hist_dir.join("mpv-auto.conf"),
        conf_file: conf_path(),
        app_dir: find_app_dir(),
        provider: provider.unwrap_or_else(|| var_or("ANI_CLI_PROVIDER", "miruro")),
        miruro_base: var_or("ANI_CLI_MIRURO_URL", "https://miruro.cx"),
        cine_api: var_or("ANI_CLI_CINEMETA_URL", "https://v3-cinemeta.strem.io"),
        solis_api: var_or("ANI_CLI_SOLIS_URL", "https://solis-api.vercel.app"),
        resolvers: var_or("ANI_CLI_CINE_RESOLVERS", "vidly vix rive cno solis a11").split_whitespace().map(str::to_string).collect(),
        wing_subs: var_or("ANI_CLI_WING_SUBS", "1") != "0",
        sub_langs: {
            let l: Vec<String> = var_or("ANI_CLI_SUB_LANGS", "en").split([',', ' ']).map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect();
            if l.is_empty() { vec!["en".into()] } else { l }
        },
        letterboxd_user: var_or("ANI_CLI_LETTERBOXD_USER", ""),
        mal_client_id: var_or("ANI_CLI_MAL_CLIENT_ID", ""),
        mal_client_secret: var_or("ANI_CLI_MAL_CLIENT_SECRET", ""),
        mal_redirect: var_or("ANI_CLI_MAL_REDIRECT", ""),
        skip_types: var_or("ANI_CLI_SKIP_TYPES", "op,ed,recap,mixed-op,mixed-ed"),
        complete_pct: var_or("ANI_CLI_COMPLETE_PCT", "80").parse().unwrap_or(80.0),
        quiet: var("ANI_CLI_QUIET").as_deref() == Some("1"),
        mal_fresh,
        cache,
        hist_dir,
    };
    let _ = std::fs::create_dir_all(&c.cache);
    let _ = std::fs::create_dir_all(&c.hist_dir);
    if !c.histfile.exists() {
        let _ = std::fs::write(&c.histfile, "");
    }
    let _ = CFG.set(c);
    let _ = STATUS.set(var("ANI_CLI_STATUS_FILE").map(PathBuf::from));
}

impl Config {
    pub fn c(&self, rel: &str) -> PathBuf {
        self.cache.join(rel)
    }
}

/// a line for frontends that poll ANI_CLI_STATUS_FILE while an episode loads ("finding a stream", "playing", "error: …")
pub fn status(msg: &str) {
    if let Some(Some(f)) = STATUS.get() {
        crate::util::append(f, msg);
    }
}

pub fn info(msg: &str) {
    eprintln!("\x1b[2K\r\x1b[1;34m{msg}\x1b[0m");
}

pub fn warn(msg: &str) {
    eprintln!("\x1b[2K\r\x1b[1;33m{msg}\x1b[0m");
}

/// prints the error, tells a waiting player and the frontend about it, and exits
pub fn die(msg: &str) -> ! {
    status(&format!("error: {msg}"));
    if let Ok(g) = LOAD_FILE.lock() {
        if let Some(f) = g.as_ref() {
            if !f.exists() {
                let _ = std::fs::write(f, format!("fail={msg}\n"));
            }
        }
    }
    eprintln!("\x1b[2K\r\x1b[1;31m{msg}\x1b[0m");
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() && CFG.get().map(|c| !c.quiet).unwrap_or(true) {
        crate::notify::notify_user("ani-cli", msg, None);
    }
    std::process::exit(1)
}
