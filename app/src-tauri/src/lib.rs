//! The desktop app's backend: it finds the `ani` binary and runs it, the same way the Raycast extension does.
//! JSON modes (`--search-json`, `--history-json`, …) run and return their output; playback and downloads start
//! detached, so mpv keeps playing when the window closes, and report progress through ANI_CLI_STATUS_FILE.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EXE: &str = if cfg!(windows) { "ani.exe" } else { "ani" };
const STATUS_PREFIX: &str = "ani-app-status-";
/// the longest a JSON mode may take (a cold search asks several sources)
const TIMEOUT: Duration = Duration::from_secs(90);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What the window sends with every call: a custom `ani` path and the settings, as ANI_CLI_* variables.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Opts {
    ani_path: Option<String>,
    env: HashMap<String, String>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix('~') {
        Some(rest) => home().join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(p),
    }
}

/// The set path, else next to the app (a release zip), else where install.sh, Homebrew or PATH put it.
fn find_ani(custom: Option<&str>) -> Option<PathBuf> {
    if let Some(c) = custom.map(str::trim).filter(|c| !c.is_empty()) {
        let p = expand(c);
        return p.is_file().then_some(p);
    }
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(dir.join(EXE));
    }
    candidates.push(home().join(".local").join("bin").join(EXE));
    if cfg!(unix) {
        candidates.push("/opt/homebrew/bin/ani".into());
        candidates.push("/usr/local/bin/ani".into());
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join(EXE)));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn command(bin: &Path, args: &[String], env: &HashMap<String, String>) -> Command {
    let mut c = Command::new(bin);
    c.args(args).env("ANI_CLI_QUIET", "1");
    // apps started from the Dock or Finder get a short PATH: add the places mpv, ffmpeg and fzf live
    #[cfg(unix)]
    {
        let h = home();
        let mut dirs: Vec<PathBuf> =
            vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), h.join(".local/bin"), h.join(".cargo/bin")];
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
        if let Ok(joined) = std::env::join_paths(dirs) {
            c.env("PATH", joined);
        }
    }
    for (k, v) in env {
        if k.starts_with("ANI_CLI_") && !v.is_empty() {
            c.env(k, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// ani prints errors in colour; keep the words
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn not_found() -> String {
    "ani was not found. Install ani-cli-plus, or set where ani is in Settings.".into()
}

fn exec(args: Vec<String>, input: Option<String>, opts: Opts) -> Result<String, String> {
    let bin = find_ani(opts.ani_path.as_deref()).ok_or_else(not_found)?;
    let mut child = command(&bin, &args, &opts.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start ani: {e}"))?;
    // passwords and sign-in codes go on stdin, so they never show in the process list
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(text) = input.filter(|t| !t.is_empty()) {
            let _ = writeln!(stdin, "{text}");
        }
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = rx
        .recv_timeout(TIMEOUT)
        .map_err(|_| "ani took too long to answer".to_string())?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = strip_ansi(&String::from_utf8_lossy(&out.stderr));
        let last = err.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("ani failed");
        return Err(last.to_string());
    }
    Ok(strip_ansi(&String::from_utf8_lossy(&out.stdout)))
}

/// Runs ani and returns what it printed (JSON for the --*-json modes, text for --doctor).
#[tauri::command]
async fn ani_run(args: Vec<String>, input: Option<String>, opts: Opts) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || exec(args, input, opts)).await.map_err(|e| e.to_string())?
}

/// Starts ani in the background (playback or a download) and returns the status file it writes to.
#[tauri::command]
fn ani_spawn(args: Vec<String>, opts: Opts) -> Result<String, String> {
    let bin = find_ani(opts.ani_path.as_deref()).ok_or_else(not_found)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
    let status = std::env::temp_dir().join(format!("{STATUS_PREFIX}{}-{stamp}", std::process::id()));
    let mut c = command(&bin, &args, &opts.env);
    c.env("ANI_CLI_STATUS_FILE", &status).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // its own process group (Unix) or no console (Windows): the player outlives the window
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    let mut child = c.spawn().map_err(|e| format!("Could not start ani: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(status.to_string_lossy().into_owned())
}

/// The lines ani has written so far ("finding a stream", "playing", "error: …"). Only our own status files.
#[tauri::command]
fn read_status(path: String) -> Vec<String> {
    let p = PathBuf::from(&path);
    let ours = p.parent() == Some(std::env::temp_dir().as_path())
        && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(STATUS_PREFIX));
    if !ours {
        return Vec::new();
    }
    std::fs::read_to_string(p)
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// Where the ani in use is, for Settings.
#[tauri::command]
fn ani_location(ani_path: Option<String>) -> Option<String> {
    find_ani(ani_path.as_deref()).map(|p| p.to_string_lossy().into_owned())
}

/// macOS: a Dock icon only while the main window is open. With just the search palette, ani stays a
/// background app like Raycast (no Dock icon, and the palette can float over full-screen apps).
fn set_background(app: &tauri::AppHandle, background: bool) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(if background {
        tauri::ActivationPolicy::Accessory
    } else {
        tauri::ActivationPolicy::Regular
    });
    #[cfg(not(target_os = "macos"))]
    let _ = (app, background);
}

/// Brings the main window back (from hidden, minimized or behind other windows).
fn show_main(app: &tauri::AppHandle) {
    use tauri::Manager;
    set_background(app, false);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Opens the main window (from the palette: ⌘E, or a title's episodes).
#[tauri::command]
fn open_main(app: tauri::AppHandle) {
    show_main(&app);
}

/// Shows the search palette in the middle of the screen you are on, in front of everything.
#[tauri::command]
fn show_palette(app: tauri::AppHandle) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("palette") {
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Puts the palette away and gives the keyboard back to the app you were in.
#[tauri::command]
fn hide_palette(app: tauri::AppHandle) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("palette") {
        let _ = w.hide();
    }
    let main_open = app.get_webview_window("main").and_then(|w| w.is_visible().ok()).unwrap_or(false);
    #[cfg(target_os = "macos")]
    if !main_open {
        let _ = app.hide(); // macOS then activates the app that was in front before
    }
    #[cfg(not(target_os = "macos"))]
    let _ = main_open;
}

/// The menu bar / system tray icon: the way back to a hidden window, and the way to quit on Windows.
#[cfg(desktop)]
fn tray(app: &mut tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "open", "Open ani", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit ani", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("ani")
        .tooltip("ani")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            // Windows and Linux: a left click opens the window, the menu is on the right button
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                if !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    // Like Raycast, the app stays running so its hotkeys work from anywhere: closing the window only hides it
    // (⌘Q / Quit still quits), opening it again shows the same window, and it can start hidden at login.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                if window.label() == "main" {
                    use tauri::Manager;
                    set_background(window.app_handle(), true);
                }
            }
        });
    builder
        .setup(|app| {
            // the window starts hidden (tauri.conf.json); show it unless this is the quiet start at login
            if std::env::args().any(|a| a == "--hidden") {
                set_background(app.handle(), true);
            } else {
                show_main(app.handle());
            }
            #[cfg(desktop)]
            tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![ani_run, ani_spawn, read_status, ani_location, open_main, show_palette, hide_palette])
        .build(tauri::generate_context!())
        .expect("error while starting ani")
        .run(|_app, _event| {
            // clicking the Dock icon while the window is hidden
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows: false, .. } = _event {
                show_main(_app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colour_codes() {
        assert_eq!(strip_ansi("\x1b[2K\x1b[1;31mSet your username\x1b[0m"), "Set your username");
        assert_eq!(strip_ansi("  \x1b[32m✓\x1b[0m mpv"), "  ✓ mpv");
    }

    #[test]
    fn status_files_outside_temp_are_refused() {
        assert!(read_status("/etc/passwd".into()).is_empty());
        let other = std::env::temp_dir().join("not-ours");
        assert!(read_status(other.to_string_lossy().into_owned()).is_empty());
    }
}
