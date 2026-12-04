//! Keys and sign-ins in one place (the Raycast Setup screen): the keys go to ani's config file
//! (~/.config/ani-cli/config, KEY=value lines), which the terminal and Raycast both read. A variable set in your shell
//! still wins over the file, and the status says so.

use crate::config::{conf_path, die, var};
use crate::util::{self, write_atomic};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// what the setup screen may write, and whether the value is a secret (never sent back)
const KEYS: [(&str, bool); 8] = [
    ("ANI_CLI_LETTERBOXD_USER", false),
    ("ANI_CLI_LETTERBOXD_API_KEY", true),
    ("ANI_CLI_LETTERBOXD_API_SECRET", true),
    ("ANI_CLI_MAL_CLIENT_ID", false),
    ("ANI_CLI_MAL_CLIENT_SECRET", true),
    ("ANI_CLI_MAL_TRACK", false),
    ("ANI_CLI_ANILIST_CLIENT_ID", false),
    ("ANI_CLI_REVIEW", false),
];

/// the config file as KEY -> value
fn file_values() -> HashMap<String, String> {
    let mut m = HashMap::new();
    for l in util::read(&conf_path()).unwrap_or_default().lines() {
        let l = l.trim();
        let l = l.strip_prefix("export ").unwrap_or(l);
        if let Some((k, v)) = l.split_once('=').filter(|_| !l.starts_with('#')) {
            let v = v.trim();
            let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(v);
            m.insert(k.trim().to_string(), v.to_string());
        }
    }
    m
}

/// --setup-json: what is set (and where), and which services you are signed in to
pub fn status_json() -> Value {
    let file = file_values();
    let mut keys = Map::new();
    for (k, secret) in KEYS {
        let v = var(k).unwrap_or_default();
        // the config file is loaded into the environment at start, so a different value there came from your shell
        let source = if v.is_empty() { "" } else if file.get(k) == Some(&v) { "config" } else { "shell" };
        let mut o = json!({ "set": !v.is_empty(), "source": source });
        if !secret {
            o["value"] = json!(v);
        }
        keys.insert(k.to_string(), o);
    }
    json!({
        "configFile": conf_path(),
        "keys": keys,
        "letterboxd": { "signedIn": crate::lbapi::logged_in(), "configured": crate::lbapi::configured() },
        "mal": { "signedIn": crate::trackers::mal_token().is_some() },
        "anilist": { "signedIn": crate::trackers::anilist_token().is_some(), "loginUrl": crate::trackers::anilist_login_url() },
    })
}

/// --setup-set {KEY: value}: writes them to the config file ("" removes one); every other line stays as it is
pub fn set_json(arg: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(arg).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("expected {KEY: value}")?;
    let mut changes: Vec<(String, String)> = Vec::new();
    for (k, val) in obj {
        if !KEYS.iter().any(|(n, _)| n == k) {
            return Err(format!("{k} can't be set here"));
        }
        let val = val.as_str().unwrap_or("").trim().to_string();
        if val.contains(['\n', '\r', '"']) {
            return Err(format!("{k}: no line breaks or quotes"));
        }
        changes.push((k.clone(), val));
    }
    let path = conf_path();
    let mut lines: Vec<String> = util::read(&path).unwrap_or_default().lines().map(str::to_string).collect();
    for (k, val) in &changes {
        let is_key = |l: &String| {
            let t = l.trim();
            t.strip_prefix("export ").unwrap_or(t).split_once('=').map(|(n, _)| n.trim() == k).unwrap_or(false)
        };
        let line = format!("{k}=\"{val}\"");
        match lines.iter().position(is_key) {
            Some(i) if val.is_empty() => {
                lines.remove(i);
            }
            Some(i) => lines[i] = line,
            None if !val.is_empty() => lines.push(line),
            None => {}
        }
    }
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if !write_atomic(&path, &(lines.join("\n") + "\n")) {
        return Err(format!("could not write {}", path.display()));
    }
    // it holds API secrets
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn read_stdin() -> String {
    use std::io::BufRead;
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    s.trim().to_string()
}

/// the setup screen's actions, all answering JSON
pub fn run(name: &str, arg: &str) -> ! {
    let r: Result<Value, String> = match name {
        "--setup-json" => Ok(status_json()),
        "--setup-set" => set_json(arg).map(|_| json!({ "ok": true })),
        "--mal-login-url" => crate::trackers::mal_login_url().map(|u| json!({ "url": u })),
        // the address MAL sent you to, on stdin
        "--mal-login-code" => crate::trackers::mal_login_code(&read_stdin()).map(|n| json!({ "name": n })),
        "--anilist-token" => crate::trackers::anilist_token_set(&read_stdin()).map(|_| json!({ "ok": true })),
        "--sign-out" => {
            match arg {
                "letterboxd" => crate::lbapi::sign_out(),
                "mal" => {
                    let _ = std::fs::remove_file(&crate::config::cfg().mal_file);
                }
                "anilist" => {
                    let _ = std::fs::remove_file(&crate::config::cfg().al_file);
                }
                _ => die("sign out of letterboxd, mal or anilist"),
            }
            Ok(json!({ "ok": true }))
        }
        _ => Err(format!("unknown {name}")),
    };
    match r {
        Ok(v) => {
            println!("{v}");
            std::process::exit(0)
        }
        Err(e) => die(&e),
    }
}
