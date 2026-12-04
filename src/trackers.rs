//! AniList metadata, MAL ratings, AniSkip, and progress tracking on MyAnimeList + AniList.

use crate::config::{cfg, die, info, var, ANILIST_API, MAL_API};
use crate::http;
use crate::util::{self, alt, fresh, hash_of, vstr, write_atomic};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const ANILIST_SEARCH: &str = "query($s:String){Page(perPage:8){media(search:$s,type:ANIME,sort:SEARCH_MATCH){id idMal title{romaji english} format status episodes season seasonYear averageScore genres studios(isMain:true){nodes{name}} nextAiringEpisode{episode timeUntilAiring} description(asHtml:false) coverImage{large}}}}";

/// the AniList Media of a title (exact title match first), cached a day. None when AniList could not be asked
pub fn anilist_info(title: &str) -> Option<Value> {
    let f = cfg().c(&format!("anilist/{}.json", hash_of(title)));
    if !fresh(&f, 1440) {
        if let Ok(r) = http::request("POST", ANILIST_API).timeout(8.0).send_json(&json!({ "query": ANILIST_SEARCH, "variables": { "s": title } })) {
            let v = r.json();
            if let Some(m) = v["data"]["Page"]["media"].as_array() {
                let t = util::norm(title);
                let pick = m.iter().find(|x| util::norm(&vstr(&x["title"]["english"])) == t || util::norm(&vstr(&x["title"]["romaji"])) == t).or(m.first()).cloned().unwrap_or_else(|| json!({}));
                write_atomic(&f, &(pick.to_string() + "\n"));
            }
        }
    }
    util::read(&f).and_then(|s| serde_json::from_str(&s).ok())
}

/// MAL rating (+ your list entry when logged in) for a title. Logged in -> your token, client id -> public api,
/// nothing -> Jikan. Cached 2 min when logged in, a day otherwise
pub fn mal_info(title: &str) -> Option<Value> {
    let mid = vstr(&anilist_info(title)?["idMal"]);
    if mid.is_empty() {
        return None;
    }
    let tok = mal_token();
    let (f, ttl) = if tok.is_some() { (cfg().c(&format!("mal/{mid}.me.json")), 2) } else { (cfg().c(&format!("mal/{mid}.pub.json")), 1440) };
    if cfg().mal_fresh || !fresh(&f, ttl) {
        let fields = "mean,rank,popularity,num_scoring_users,num_episodes,my_list_status{status,score,num_episodes_watched,is_rewatching,comments,tags}";
        let url = format!("{MAL_API}/anime/{mid}?fields={fields}");
        let v = if let Some(t) = &tok {
            http::get(&url).header("Authorization", &format!("Bearer {t}")).timeout(8.0).json()
        } else if !cfg().mal_client_id.is_empty() {
            http::get(&url).header("X-MAL-CLIENT-ID", &cfg().mal_client_id).timeout(8.0).json()
        } else {
            let d = http::get(&format!("https://api.jikan.moe/v4/anime/{mid}")).timeout(8.0).json();
            let d = &d["data"];
            json!({ "id": d["mal_id"], "mean": d["score"], "rank": d["rank"], "popularity": d["popularity"], "num_scoring_users": d["scored_by"], "num_episodes": d["episodes"] })
        };
        if !v["id"].is_null() {
            let g = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
            let my = alt(&[&v["my_list_status"]]).clone();
            let o = json!({ "id": g("id"), "mean": g("mean"), "rank": g("rank"), "popularity": g("popularity"), "scored_by": g("num_scoring_users"), "episodes": g("num_episodes"), "my": my });
            write_atomic(&f, &(o.to_string() + "\n"));
        }
    }
    util::read(&f).and_then(|s| serde_json::from_str(&s).ok())
}

/// "op:3.2:93.2|ed:1417:1507" for a mal id + episode, "" when nothing is known
pub fn aniskip(mal: &str, ep: &str) -> String {
    let types: String = cfg().skip_types.split(',').map(|t| format!("&types={t}")).collect();
    let v = http::get(&format!("https://api.aniskip.com/v2/skip-times/{mal}/{ep}?episodeLength=0{types}")).timeout(5.0).json();
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| format!("{}:{}:{}", vstr(&r["skipType"]), vstr(&r["interval"]["startTime"]), vstr(&r["interval"]["endTime"])))
        .collect::<Vec<_>>()
        .join("|")
}

// ----- MyAnimeList --------------------------------------------------------------------------------------------

fn track_log(msg: &str) {
    util::append(&cfg().track_log, &format!("{} {msg}", util::stamp()));
}

fn save_tokens(v: &Value) -> bool {
    if v["access_token"].is_null() {
        return false;
    }
    let exp = util::now() as i64 + v["expires_in"].as_i64().unwrap_or(3600) - 60;
    let o = json!({ "access_token": v["access_token"], "refresh_token": v["refresh_token"], "expires_at": exp });
    let ok = write_atomic(&cfg().mal_file, &(o.to_string() + "\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&cfg().mal_file, std::fs::Permissions::from_mode(0o600));
    }
    ok
}

fn token_request(extra: &[(&str, &str)]) -> Value {
    let mut form: Vec<(&str, &str)> = extra.to_vec();
    form.push(("client_id", &cfg().mal_client_id));
    if !cfg().mal_client_secret.is_empty() {
        form.push(("client_secret", &cfg().mal_client_secret));
    }
    http::request("POST", "https://myanimelist.net/v1/oauth2/token").timeout(15.0).send_form(&form).map(|r| r.json()).unwrap_or(Value::Null)
}

/// a valid access token, refreshed when needed
pub fn mal_token() -> Option<String> {
    let v: Value = serde_json::from_str(&util::read(&cfg().mal_file)?).ok()?;
    if util::now() as i64 >= v["expires_at"].as_i64().unwrap_or(0) {
        if cfg().mal_client_id.is_empty() {
            return None;
        }
        let rt = vstr(&v["refresh_token"]);
        if rt.is_empty() {
            return None;
        }
        let r = token_request(&[("grant_type", "refresh_token"), ("refresh_token", &rt)]);
        if !save_tokens(&r) {
            return None;
        }
        return r["access_token"].as_str().map(str::to_string);
    }
    v["access_token"].as_str().map(str::to_string)
}

fn mal_auth() -> String {
    match mal_token() {
        Some(t) => format!("Bearer {t}"),
        None => die("Not logged in to MyAnimeList. Run: ani --mal-login"),
    }
}

fn prompt(msg: &str) -> String {
    print!("{msg}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    s.trim().to_string()
}

pub fn open_url(url: &str) {
    let r = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).status()
    } else if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", "", url]).status()
    } else {
        std::process::Command::new("xdg-open").arg(url).status()
    };
    let _ = r;
}

/// step 1 of signing in to MAL: the page to approve the app on (the PKCE verifier waits in the state folder)
pub fn mal_login_url() -> Result<String, String> {
    let c = cfg();
    if c.mal_client_id.is_empty() {
        return Err("Set ANI_CLI_MAL_CLIENT_ID first: create an app at https://myanimelist.net/apiconfig (type: other, redirect url: http://localhost/callback)".into());
    }
    let verifier = util::random_string(96, b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789");
    let state = util::random_string(12, b"abcdefghijklmnopqrstuvwxyz0123456789");
    write_atomic(&c.hist_dir.join("mal.verifier"), &verifier);
    let mut url = format!("https://myanimelist.net/v1/oauth2/authorize?response_type=code&client_id={}&code_challenge={verifier}&code_challenge_method=plain&state={state}", c.mal_client_id);
    if !c.mal_redirect.is_empty() {
        url.push_str(&format!("&redirect_uri={}", c.mal_redirect));
    }
    Ok(url)
}

/// step 2: the address MAL sent you to (or just its code) -> signed in. Returns your MAL name
pub fn mal_login_code(input: &str) -> Result<String, String> {
    let c = cfg();
    let vf = c.hist_dir.join("mal.verifier");
    let verifier = util::read(&vf).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or("Open the MAL sign-in page first")?;
    let input = input.trim();
    let code = if input.contains("code=") { util::after(input, "code=").split(['&', '#']).next().unwrap_or("").to_string() } else { input.to_string() };
    if code.is_empty() {
        return Err("No code given".into());
    }
    let mut form = vec![("grant_type", "authorization_code"), ("code", code.as_str()), ("code_verifier", verifier.as_str())];
    if !c.mal_redirect.is_empty() {
        form.push(("redirect_uri", &c.mal_redirect));
    }
    let r = token_request(&form);
    if !save_tokens(&r) {
        return Err(format!("MAL sign-in failed: {}", vstr(alt(&[&r["message"], &r["error"], &r]))));
    }
    let _ = std::fs::remove_file(&vf);
    let me = http::get(&format!("{MAL_API}/users/@me")).header("Authorization", &mal_auth()).json();
    Ok(vstr(&me["name"]))
}

pub fn mal_login() -> ! {
    let url = mal_login_url().unwrap_or_else(|e| die(&e));
    info("Opening MyAnimeList in your browser. Approve the app, then copy the address of the page you land on");
    info("(it may show an error page, that is fine, the code is in the address bar).");
    println!("{url}");
    open_url(&url);
    let input = prompt("Paste the full redirect URL (or just the code): ");
    let name = mal_login_code(&input).unwrap_or_else(|e| die(&e));
    info(&format!("Logged in to MyAnimeList{}. Set ANI_CLI_MAL_TRACK=1 to sync watched episodes.", if name.is_empty() { String::new() } else { format!(" as {name}") }));
    std::process::exit(0)
}

/// an AniList token pasted in (what --anilist-login asks for)
pub fn anilist_token_set(tk: &str) -> Result<(), String> {
    let tk = tk.trim();
    if tk.is_empty() {
        return Err("No token given".into());
    }
    write_atomic(&cfg().al_file, tk);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&cfg().al_file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// the page that shows a new AniList token for your client id
pub fn anilist_login_url() -> Option<String> {
    var("ANI_CLI_ANILIST_CLIENT_ID").map(|cid| format!("https://anilist.co/api/v2/oauth/authorize?client_id={cid}&response_type=token"))
}

/// episodes watched -> MAL. `force` for manual edits (may lower it), otherwise forward only
pub fn mal_set_progress(mal: &str, count: i64, force: bool) {
    let Some(t) = mal_token() else {
        track_log("MAL: not logged in (run --mal-login)");
        return;
    };
    let auth = format!("Bearer {t}");
    let mi = http::get(&format!("{MAL_API}/anime/{mal}?fields=num_episodes,my_list_status")).header("Authorization", &auth).timeout(10.0).json();
    let total = mi["num_episodes"].as_i64().unwrap_or(0);
    let cur = mi["my_list_status"]["num_episodes_watched"].as_i64().unwrap_or(0);
    if !force && count <= cur {
        return;
    }
    let st = if count == 0 { "plan_to_watch" } else if total > 0 && count >= total { "completed" } else { "watching" };
    let r = http::request("PATCH", &format!("{MAL_API}/anime/{mal}/my_list_status")).header("Authorization", &auth).timeout(10.0).send_form(&[("status", st), ("num_watched_episodes", &count.to_string())]);
    match r {
        Ok(r) if !r.json()["status"].is_null() => track_log(&format!("MAL: {mal} -> episode {count} ({st})")),
        Ok(r) => track_log(&format!("MAL: update of {mal} failed: {}", r.body)),
        Err(e) => track_log(&format!("MAL: update of {mal} failed: {e}")),
    }
}

/// your whole MAL list (or one status), following the paging; cached 5 minutes
pub fn mal_list(status: &str) -> Value {
    let auth = mal_auth();
    let f = cfg().c(&format!("mal/list.{status}.json"));
    if !cfg().mal_fresh && fresh(&f, 5) {
        if let Some(v) = util::read(&f).and_then(|s| serde_json::from_str(&s).ok()) {
            return v;
        }
    }
    let mut url = format!("{MAL_API}/users/@me/animelist?limit=1000&fields=list_status{{status,score,num_episodes_watched,updated_at,comments}},num_episodes,mean,main_picture");
    if status != "all" {
        url.push_str(&format!("&status={status}"));
    }
    let mut out = Vec::new();
    for _ in 0..20 {
        let v = http::get(&url).header("Authorization", &auth).timeout(20.0).json();
        for d in v["data"].as_array().into_iter().flatten() {
            let (n, l) = (&d["node"], &d["list_status"]);
            out.push(json!({
                "id": n["id"], "title": n["title"], "poster": vstr(&n["main_picture"]["medium"]), "status": l["status"],
                "score": alt(&[&l["score"], &json!(0)]), "watched": alt(&[&l["num_episodes_watched"], &json!(0)]),
                "episodes": alt(&[&n["num_episodes"], &json!(0)]), "mean": n["mean"], "updated": l["updated_at"],
                "comments": alt(&[&l["comments"], &json!("")])
            }));
        }
        match v["paging"]["next"].as_str() {
            Some(n) => url = n.to_string(),
            None => break,
        }
    }
    let v = Value::Array(out);
    write_atomic(&f, &(v.to_string() + "\n"));
    v
}

fn clear_mal_cache(mal: &str) {
    if let Ok(rd) = std::fs::read_dir(cfg().c("mal")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with(&format!("{mal}.")) && n.ends_with(".json") || n.starts_with("list.") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn mal_patch(mal: &str, field: &str, value: &str, what: &str) -> String {
    let r = http::request("PATCH", &format!("{MAL_API}/anime/{mal}/my_list_status")).header("Authorization", &mal_auth()).timeout(10.0).send_form(&[(field, value)]);
    let body = r.map(|r| r.body).unwrap_or_default();
    if serde_json::from_str::<Value>(&body).map(|v| v["status"].is_null()).unwrap_or(true) {
        die(&format!("MAL did not accept the {what}: {body}"));
    }
    clear_mal_cache(mal);
    body
}

/// --mal-rate MAL_ID SCORE (0 removes the score)
pub fn mal_rate(mal: &str, score: &str) -> String {
    if !matches!(score.parse::<u8>(), Ok(0..=10)) {
        die("score must be 0-10");
    }
    mal_patch(mal, "score", score, "score")
}

/// --mal-status MAL_ID STATUS
pub fn mal_status(mal: &str, status: &str) -> String {
    if !["plan_to_watch", "watching", "completed", "on_hold", "dropped"].contains(&status) {
        die("status must be plan_to_watch, watching, completed, on_hold or dropped");
    }
    mal_patch(mal, "status", status, "status")
}

// ----- AniList ------------------------------------------------------------------------------------------------

pub fn anilist_token() -> Option<String> {
    var("ANI_CLI_ANILIST_TOKEN").or_else(|| util::read(&cfg().al_file).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

pub fn anilist_login() -> ! {
    let Some(cid) = var("ANI_CLI_ANILIST_CLIENT_ID") else {
        die("Set ANI_CLI_ANILIST_CLIENT_ID first: create a client at https://anilist.co/settings/developer (redirect url: https://anilist.co/api/v2/oauth/pin)")
    };
    let url = format!("https://anilist.co/api/v2/oauth/authorize?client_id={cid}&response_type=token");
    info("Opening AniList in your browser. Approve the app and copy the token it shows.");
    println!("{url}");
    open_url(&url);
    let tk = prompt("Paste the token: ");
    if tk.is_empty() {
        die("No token given");
    }
    write_atomic(&cfg().al_file, &tk);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&cfg().al_file, std::fs::Permissions::from_mode(0o600));
    }
    info("Saved. Watched episodes will be synced to AniList.");
    std::process::exit(0)
}

pub fn anilist_set_progress(mal: &str, count: i64, force: bool) {
    let Some(tok) = anilist_token() else { return };
    let Ok(m) = mal.parse::<i64>() else { return };
    let auth = format!("Bearer {tok}");
    let q = "query($m:Int){Media(idMal:$m,type:ANIME){id episodes mediaListEntry{progress}}}";
    let am = http::request("POST", ANILIST_API).header("Authorization", &auth).timeout(10.0).send_json(&json!({ "query": q, "variables": { "m": m } })).map(|r| r.json()).unwrap_or(Value::Null);
    let media = &am["data"]["Media"];
    let Some(aid) = media["id"].as_i64() else {
        track_log(&format!("AniList: no media for mal id {mal}"));
        return;
    };
    let eps = media["episodes"].as_i64().unwrap_or(0);
    let cur = media["mediaListEntry"]["progress"].as_i64().unwrap_or(0);
    if !force && count <= cur {
        return;
    }
    let st = if count == 0 { "PLANNING" } else if eps > 0 && count >= eps { "COMPLETED" } else { "CURRENT" };
    let mq = "mutation($id:Int,$p:Int,$s:MediaListStatus){SaveMediaListEntry(mediaId:$id,progress:$p,status:$s){id progress}}";
    let r = http::request("POST", ANILIST_API).header("Authorization", &auth).timeout(10.0).send_json(&json!({ "query": mq, "variables": { "id": aid, "p": count, "s": st } }));
    match r {
        Ok(r) if !r.json()["data"]["SaveMediaListEntry"]["id"].is_null() => track_log(&format!("AniList: {aid} -> episode {count} ({st})")),
        Ok(r) => track_log(&format!("AniList: update failed: {}", r.body)),
        Err(e) => track_log(&format!("AniList: update failed: {e}")),
    }
}

/// which trackers are on: MAL needs a login and ANI_CLI_MAL_TRACK=1, AniList a token
pub fn trackers_on() -> (bool, bool) {
    let mal = var("ANI_CLI_MAL_TRACK").as_deref() == Some("1") && cfg().mal_file.metadata().map(|m| m.len() > 0).unwrap_or(false);
    (mal, anilist_token().is_some())
}

/// mal id + episode -> every connected tracker
pub fn track_progress(mal: &str, ep: &str, title: &str) {
    let Ok(n) = ep.parse::<i64>() else { return };
    if mal.is_empty() {
        track_log(&format!("no mal id for '{title}' episode {ep}, nothing synced"));
        return;
    }
    let (m, a) = trackers_on();
    if m {
        mal_set_progress(mal, n, false);
    }
    if a {
        anilist_set_progress(mal, n, false);
    }
}

pub fn clear_after_mark(mal: &str) {
    clear_mal_cache(mal);
}

// ----- reviews --------------------------------------------------------------------------------------------------

/// your MAL entry of an anime by MAL id: (episodes the show has, your score). None without a MAL login
pub fn mal_entry(mal: &str) -> Option<(i64, i64)> {
    let t = mal_token()?;
    let v = http::get(&format!("{MAL_API}/anime/{mal}?fields=num_episodes,my_list_status")).header("Authorization", &format!("Bearer {t}")).timeout(8.0).json();
    v["id"].as_i64()?;
    Some((v["num_episodes"].as_i64().unwrap_or(0), v["my_list_status"]["score"].as_i64().unwrap_or(0)))
}

/// a score (1-10, 0 = keep it) and notes on MAL, and on AniList when it is connected
pub fn review_anime(mal: &str, score: u8, notes: &str) -> Result<String, String> {
    if score > 10 {
        return Err("the score must be 1-10".into());
    }
    let mut done = Vec::new();
    if let Some(t) = mal_token() {
        let s = score.to_string();
        let mut form: Vec<(&str, &str)> = vec![("comments", notes)];
        if score > 0 {
            form.push(("score", &s));
        }
        let r = http::request("PATCH", &format!("{MAL_API}/anime/{mal}/my_list_status")).header("Authorization", &format!("Bearer {t}")).timeout(10.0).send_form(&form)?;
        if r.json()["status"].is_null() {
            return Err(format!("MAL did not take it: {}", r.body.chars().take(200).collect::<String>()));
        }
        clear_mal_cache(mal);
        done.push("MAL");
    }
    if let (Some(tok), Ok(m)) = (anilist_token(), mal.parse::<i64>()) {
        let auth = format!("Bearer {tok}");
        let q = "query($m:Int){Media(idMal:$m,type:ANIME){id}}";
        let am = http::request("POST", ANILIST_API).header("Authorization", &auth).timeout(10.0).send_json(&json!({ "query": q, "variables": { "m": m } })).map(|r| r.json()).unwrap_or(Value::Null);
        if let Some(aid) = am["data"]["Media"]["id"].as_i64() {
            let mq = "mutation($id:Int,$s:Int,$n:String){SaveMediaListEntry(mediaId:$id,scoreRaw:$s,notes:$n){id}}";
            let mut vars = json!({ "id": aid, "n": notes });
            if score > 0 {
                vars["s"] = json!(score as i64 * 10);
            }
            let r = http::request("POST", ANILIST_API).header("Authorization", &auth).timeout(10.0).send_json(&json!({ "query": mq, "variables": vars }));
            if r.map(|r| !r.json()["data"]["SaveMediaListEntry"]["id"].is_null()).unwrap_or(false) {
                done.push("AniList");
            }
        }
    }
    if done.is_empty() {
        return Err("not signed in to MAL or AniList (ani --mal-login)".into());
    }
    Ok(format!("Saved on {}", done.join(" and ")))
}
