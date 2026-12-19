//! The Letterboxd API (invite-only; needs your API key + secret): sign in once with `ani --letterboxd-login`, then
//! finished movies are logged to your diary by themselves (`ani --letterboxd-log ID` by hand).
//! ANI_CLI_LETTERBOXD_API_KEY + ANI_CLI_LETTERBOXD_API_SECRET. Every request is signed: apikey, nonce and timestamp
//! query parameters plus an HMAC-SHA256 signature of "METHOD\0URL\0BODY" keyed with the secret.
//! Reading your diary / watchlist keeps using the public pages (letterboxd.rs), which need no key.

use crate::config::{cfg, die, info, var, CINE_AGENT};
use crate::util::{self, vstr};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

const API: &str = "https://api.letterboxd.com/api/v0";

fn keys() -> Option<(String, String)> {
    Some((var("ANI_CLI_LETTERBOXD_API_KEY")?, var("ANI_CLI_LETTERBOXD_API_SECRET")?))
}

pub fn configured() -> bool {
    keys().is_some()
}

fn token_file() -> std::path::PathBuf {
    cfg().hist_dir.join("letterboxd.json")
}

pub fn logged_in() -> bool {
    configured() && token_file().metadata().map(|m| m.len() > 0).unwrap_or(false)
}

/// url with apikey / nonce / timestamp and the signature of method + url + body
fn signed(method: &str, path: &str, body: &str) -> String {
    let (key, secret) = keys().unwrap_or_else(|| die("Set ANI_CLI_LETTERBOXD_API_KEY and ANI_CLI_LETTERBOXD_API_SECRET first"));
    let sep = if path.contains('?') { '&' } else { '?' };
    let nonce = util::random_string(32, b"0123456789abcdef");
    let url = format!("{API}{path}{sep}apikey={}&nonce={nonce}&timestamp={}", util::uri(&key), util::now());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(format!("{method}\0{url}\0{body}").as_bytes());
    let sig: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
    format!("{url}&signature={sig}")
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", util::uri(k), util::uri(v))).collect::<Vec<_>>().join("&")
}

fn token_request(pairs: &[(&str, &str)]) -> Result<Value, String> {
    let body = form(pairs);
    let r = crate::http::request("POST", &signed("POST", "/auth/token", &body))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .timeout(15.0)
        .send_body(&body)?;
    let v = r.json();
    if v["access_token"].is_null() {
        return Err(format!("HTTP {}: {}", r.status, vstr(util::alt(&[&v["error_description"], &v["message"], &v["error"], &Value::String(r.body.chars().take(200).collect())]))));
    }
    Ok(v)
}

fn save(v: &Value) {
    let exp = util::now() as i64 + v["expires_in"].as_i64().unwrap_or(3600) - 60;
    util::write_private(&token_file(), &(json!({ "access_token": v["access_token"], "refresh_token": v["refresh_token"], "expires_at": exp }).to_string() + "\n"));
}

fn token() -> Result<String, String> {
    let v: Value = util::read(&token_file()).and_then(|s| serde_json::from_str(&s).ok()).ok_or("not signed in to Letterboxd (ani --letterboxd-login)")?;
    if util::now() as i64 >= v["expires_at"].as_i64().unwrap_or(0) {
        let rt = vstr(&v["refresh_token"]);
        let r = token_request(&[("grant_type", "refresh_token"), ("refresh_token", &rt)])?;
        save(&r);
        return Ok(vstr(&r["access_token"]));
    }
    Ok(vstr(&v["access_token"]))
}

fn call(method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let b = body.map(|v| v.to_string()).unwrap_or_default();
    let mut req = crate::http::request(method, &signed(method, path, &b)).header("Authorization", &format!("Bearer {}", token()?)).header("Accept", "application/json").timeout(15.0);
    let r = if body.is_some() {
        req = req.header("Content-Type", "application/json");
        req.send_body(&b)?
    } else {
        req.send()?
    };
    if !r.ok() {
        return Err(format!("HTTP {}: {}", r.status, r.body.chars().take(200).collect::<String>()));
    }
    Ok(if r.body.trim().is_empty() { Value::Null } else { r.json() })
}

fn read_secret(prompt: &str) -> String {
    use std::io::{BufRead, Write};
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    #[cfg(unix)]
    let tty = std::fs::File::open("/dev/tty").ok();
    #[cfg(unix)]
    if let Some(t) = &tty {
        let _ = std::process::Command::new("stty").arg("-echo").stdin(t.try_clone().unwrap()).status();
    }
    #[cfg(windows)]
    use windows_sys::Win32::System::Console::*;
    #[cfg(windows)]
    let console = unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0;
        if GetConsoleMode(handle, &mut mode) != 0 {
            if SetConsoleMode(handle, mode & !ENABLE_ECHO_INPUT) == 0 {
                crate::config::die("Cannot hide password input");
            }
            Some((handle, mode))
        } else {
            None
        }
    };
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    #[cfg(unix)]
    if let Some(t) = &tty {
        let _ = std::process::Command::new("stty").arg("echo").stdin(t.try_clone().unwrap()).status();
    }
    #[cfg(windows)]
    if let Some((handle, mode)) = console {
        unsafe { SetConsoleMode(handle, mode); }
    }
    eprintln!();
    s.trim_end_matches(['\n', '\r']).to_string()
}

/// ani --letterboxd-login: your username + password once, then only the (refreshing) token is kept
pub fn login() -> ! {
    if !configured() {
        die("Set ANI_CLI_LETTERBOXD_API_KEY and ANI_CLI_LETTERBOXD_API_SECRET first (in your shell rc or ~/.config/ani-cli/config)");
    }
    let user = if cfg().letterboxd_user.is_empty() {
        use std::io::{BufRead, Write};
        eprint!("Letterboxd username: ");
        let _ = std::io::stderr().flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        s.trim().to_string()
    } else {
        cfg().letterboxd_user.clone()
    };
    let pass = read_secret(&format!("Letterboxd password for {user} (not stored): "));
    match sign_in(&user, &pass) {
        Ok(name) => info(&format!("Signed in to Letterboxd as {name}. Finished movies are now logged to your diary.")),
        Err(e) => die(&format!("Letterboxd sign-in failed: {e}")),
    }
    std::process::exit(0)
}

/// username + password -> the token (the password is not kept). Returns your Letterboxd username
pub fn sign_in(user: &str, pass: &str) -> Result<String, String> {
    if !configured() {
        return Err("the Letterboxd API key and secret are not set".into());
    }
    if user.is_empty() || pass.is_empty() {
        return Err("username and password are needed".into());
    }
    let v = token_request(&[("grant_type", "password"), ("username", user), ("password", pass)])?;
    save(&v);
    let me = call("GET", "/me", None).unwrap_or(Value::Null);
    Ok(me["member"]["username"].as_str().unwrap_or(user).to_string())
}

/// --letterboxd-signin: the setup screen's sign-in, the password on stdin (never in the arguments)
pub fn sign_in_stdin() -> ! {
    use std::io::BufRead;
    let mut pass = String::new();
    let _ = std::io::stdin().lock().read_line(&mut pass);
    match sign_in(&cfg().letterboxd_user, pass.trim_end_matches(['\n', '\r'])) {
        Ok(name) => {
            println!("{}", json!({ "username": name }));
            std::process::exit(0)
        }
        Err(e) => die(&format!("Letterboxd sign-in failed: {e}")),
    }
}

/// signs out: the saved token goes
pub fn sign_out() {
    let _ = std::fs::remove_file(token_file());
}

/// the film's Letterboxd id (the code in its boxd.it short link), remembered
fn lid(id: &str) -> Option<String> {
    let map = cfg().c("letterboxd/lid-map");
    if let Some(l) = util::lines(&map).iter().find_map(|l| l.split_once('\t').filter(|(k, _)| *k == id).map(|x| x.1.to_string())) {
        return Some(l);
    }
    let url = crate::letterboxd::info(id).map(|v| vstr(&v["url"])).filter(|u| !u.is_empty())?;
    let page = crate::http::get(&url).ua(CINE_AGENT).timeout(10.0).text()?;
    let code: String = util::after(&page, "https://boxd.it/").chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if code.is_empty() {
        return None;
    }
    util::append(&map, &format!("{id}\t{code}"));
    Some(code)
}

#[cfg(windows)]
fn today() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t); }
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

#[cfg(not(windows))]
fn today() -> String {
    std::process::Command::new("date")
        .arg("+%F")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|d| d.len() == 10)
        .unwrap_or_else(|| util::stamp()[..10].to_string())
}

/// logs movie `id` (mv-tt…) as watched today; a film already in your diary counts as a rewatch.
/// `rating` out of 5 (0.5 steps), optional
pub fn log(id: &str, rating: Option<f64>) -> Result<String, String> {
    log_with(id, rating.map(|r| json!({ "rating": r })).unwrap_or_else(|| json!({})))
}

/// a new diary entry with `extra` (rating, like, review) on top
fn log_with(id: &str, extra: Value) -> Result<String, String> {
    if !id.starts_with("mv-") {
        return Err("only movies can be logged".into());
    }
    let film = lid(id).ok_or("could not find the film on Letterboxd")?;
    let slug = crate::letterboxd::info(id).map(|v| vstr(&v["url"])).unwrap_or_default();
    let slug = util::after(&slug, "/film/").split('/').next().unwrap_or("").to_string();
    let rewatch = !slug.is_empty() && crate::letterboxd::diary().iter().any(|r| r[1] == slug);
    let mut body = json!({ "filmId": film, "diaryDetails": { "diaryDate": today(), "rewatch": rewatch }, "tags": [] });
    if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
        b.extend(e.clone());
    }
    let entry = call("POST", "/log-entries", Some(&body))?;
    // remembered, so rating it right after (the review prompt) changes this entry instead of logging it twice
    if let Some(e) = entry["id"].as_str() {
        util::append(&cfg().c("letterboxd/entries"), &format!("{id}\t{e}\t{}", today()));
    }
    // the public diary cache is out of date now
    let _ = std::fs::remove_file(cfg().c(&format!("letterboxd/diary-{}.tsv", cfg().letterboxd_user)));
    Ok(format!("Logged on Letterboxd{}", if rewatch { " (rewatch)" } else { "" }))
}

/// rates and reviews a movie: changes the diary entry logged today when the movie finished, else logs a new one.
/// `rating` out of 5 (0.5 steps)
pub fn review(id: &str, rating: Option<f64>, text: &str, like: bool, spoilers: bool) -> Result<String, String> {
    let mut extra = json!({ "like": like });
    if let Some(r) = rating {
        extra["rating"] = json!(r);
    }
    if !text.trim().is_empty() {
        extra["review"] = json!({ "text": text.trim(), "containsSpoilers": spoilers });
    }
    let day = today();
    let entry = util::lines(&cfg().c("letterboxd/entries"))
        .iter()
        .rev()
        .find_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 3 && f[0] == id && f[2] == day).then(|| f[1].to_string())
        });
    match entry {
        Some(e) => {
            call("PATCH", &format!("/log-entry/{e}"), Some(&extra))?;
            let _ = std::fs::remove_file(cfg().c(&format!("letterboxd/diary-{}.tsv", cfg().letterboxd_user)));
            Ok("Saved on Letterboxd".into())
        }
        None => log_with(id, extra),
    }
}
