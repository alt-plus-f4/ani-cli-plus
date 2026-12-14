//! Desktop notifications, the new-episode check, and running it every hour (launchd / systemd / Task Scheduler).

use crate::config::{cfg, die, info, var};
use crate::episodes::{self, Mode};
use crate::util::{self, fnum, which};
use std::process::{Command, Stdio};

/// a desktop notification; `open` = a url to open when it is clicked (macOS with terminal-notifier)
pub fn notify_user(title: &str, body: &str, open: Option<&str>) {
    if var("ANI_CLI_NOTIFY_DRYRUN").as_deref() == Some("1") {
        println!("[notify] {title} | {body}{}", open.map(|o| format!(" | {o}")).unwrap_or_default());
        return;
    }
    let quiet = |c: &mut Command| {
        let _ = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    if cfg!(target_os = "macos") {
        if let Some(tn) = which("terminal-notifier") {
            let mut c = Command::new(tn);
            c.args(["-title", title, "-message", body, "-group", "ani-cli"]);
            if let Some(o) = open {
                c.args(["-open", o]);
            }
            quiet(&mut c);
        } else {
            quiet(Command::new("osascript").args(["-e", "on run argv", "-e", "display notification (item 1 of argv) with title (item 2 of argv)", "-e", "end run", "--", body, title]));
        }
    } else if cfg!(windows) {
        let esc = |s: &str| s.replace('\'', "''");
        let ps = format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
             $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
             $x = $t.GetElementsByTagName('text'); $x.Item(0).AppendChild($t.CreateTextNode('{}')) > $null; $x.Item(1).AppendChild($t.CreateTextNode('{}')) > $null; \
             [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('ani-cli').Show([Windows.UI.Notifications.ToastNotification]::new($t))",
            esc(title),
            esc(body)
        );
        quiet(Command::new("powershell").args(["-NoProfile", "-Command", &ps]));
    } else if which("notify-send").is_some() {
        quiet(Command::new("notify-send").args(["-a", "ani-cli", title, body]));
    }
}

/// checks every history entry for episodes newer than the one you watched last
pub fn check_new() -> ! {
    let c = cfg();
    // ANI_CLI_PREWARM=1 (env or the config file): keep working streams for the top and newest movies and series ready
    // (only titles whose remembered streams are getting old are asked again)
    if var("ANI_CLI_PREWARM").as_deref() == Some("1") {
        let n = var("ANI_CLI_PREWARM_COUNT").and_then(|v| v.parse().ok()).unwrap_or(20);
        crate::cine::prewarm(&var("ANI_CLI_PREWARM_KIND").unwrap_or_else(|| "all".into()), n, true);
    }
    let hist = crate::state::history();
    if hist.is_empty() {
        die("History is empty, watch something first.");
    }
    let first_run = !c.notifiedfile.exists();
    if first_run {
        let _ = std::fs::write(&c.notifiedfile, "");
    }
    let latest: Vec<Option<(String, String, String, String)>> = std::thread::scope(|s| {
        let h: Vec<_> = hist
            .iter()
            .map(|(ep, id, title)| {
                s.spawn(move || {
                    let l = episodes::list(id, Mode::Fresh, title)?.last()?.num.clone();
                    Some((id.clone(), l, ep.clone(), title.clone()))
                })
            })
            .collect();
        h.into_iter().map(|x| x.join().ok().flatten()).collect()
    });
    let mut notified: Vec<(String, String)> = util::lines(&c.notifiedfile).iter().filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
    let mut new = Vec::new();
    for (id, l, ep, title) in latest.into_iter().flatten() {
        let prev = notified.iter().find(|n| n.0 == id).map(|n| n.1.clone());
        if prev.as_deref() != Some(l.as_str()) {
            if prev.is_some() && !first_run && fnum(&l) > fnum(&ep) {
                new.push((title.clone(), l.clone(), ep.clone(), episodes::filler_note(&id, &l)));
            }
            notified.retain(|n| n.0 != id);
            notified.push((id, l));
        }
    }
    util::write_atomic(&c.notifiedfile, &notified.iter().map(|(a, b)| format!("{a}\t{b}\n")).collect::<String>());
    if new.is_empty() {
        if first_run {
            info(&format!("Baseline stored for {} series, you will be notified about episodes released from now on.", hist.len()));
        } else {
            info("No new episodes.");
        }
    } else {
        if new.len() > 3 {
            let names: Vec<&str> = new.iter().take(5).map(|n| n.0.as_str()).collect();
            notify_user(&format!("ani-cli: {} series have new episodes", new.len()), &format!("{}…", names.join(",")), None);
        } else {
            for (t, l, w, f) in &new {
                notify_user(&format!("New episode: {t}"), &format!("Episode {l}{f} is out (you are at {w})"), None);
            }
        }
        for (t, l, w, f) in &new {
            println!("{t}: episode {l}{f} (you are at {w})");
        }
    }
    std::process::exit(0)
}

fn self_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "ani".into())
}

pub fn install() -> ! {
    let every: u64 = var("ANI_CLI_NOTIFY_INTERVAL").and_then(|v| v.parse().ok()).unwrap_or(3600);
    let exe = self_path();
    let log = cfg().hist_dir.join("notify.log");
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        let plist = format!("{home}/Library/LaunchAgents/com.ani-cli-plus.notify.plist");
        let _ = std::fs::create_dir_all(format!("{home}/Library/LaunchAgents"));
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.ani-cli-plus.notify</string>
  <key>ProgramArguments</key><array><string>{exe}</string><string>--notify</string></array>
  <key>StartInterval</key><integer>{every}</integer>
  <key>RunAtLoad</key><false/>
  <key>EnvironmentVariables</key><dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
  </dict>
  <key>StandardErrorPath</key><string>{log}</string>
  <key>StandardOutPath</key><string>{log}</string>
</dict></plist>
"#,
            log = log.display()
        );
        let _ = std::fs::write(&plist, body);
        let uid = unsafe_uid();
        let _ = Command::new("launchctl").args(["bootout", &format!("gui/{uid}/com.ani-cli-plus.notify")]).stderr(Stdio::null()).status();
        if !Command::new("launchctl").args(["bootstrap", &format!("gui/{uid}"), &plist]).status().map(|s| s.success()).unwrap_or(false) {
            die(&format!("launchctl failed, plist is at {plist}"));
        }
        info(&format!("Installed: new episodes are checked every {} minutes ({plist})", every / 60));
    } else if cfg!(windows) {
        let mins = (every / 60).max(1).to_string();
        let ok = Command::new("schtasks").args(["/Create", "/F", "/SC", "MINUTE", "/MO", &mins, "/TN", "ani-cli-plus notify", "/TR", &format!("\"{exe}\" --notify")]).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            die("schtasks failed");
        }
        info(&format!("Installed: new episodes are checked every {mins} minutes (Task Scheduler: ani-cli-plus notify)"));
    } else {
        let dir = std::path::PathBuf::from(std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))).join("systemd/user");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("ani-cli-plus-notify.service"), format!("[Unit]\nDescription=ani-cli-plus new episode check\n\n[Service]\nType=oneshot\nExecStart={exe} --notify\n"));
        let _ = std::fs::write(dir.join("ani-cli-plus-notify.timer"), format!("[Unit]\nDescription=ani-cli-plus new episode check\n\n[Timer]\nOnBootSec=5min\nOnUnitActiveSec={every}s\n\n[Install]\nWantedBy=timers.target\n"));
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        if Command::new("systemctl").args(["--user", "enable", "--now", "ani-cli-plus-notify.timer"]).status().map(|s| s.success()).unwrap_or(false) {
            info(&format!("Installed: new episodes are checked every {} minutes (systemd user timer)", every / 60));
        } else {
            info("No systemd here. Add this to your crontab (crontab -e) to check every hour:");
            println!("0 * * * * {exe} --notify >/dev/null 2>&1");
        }
    }
    std::process::exit(0)
}

pub fn uninstall() -> ! {
    if cfg!(target_os = "macos") {
        let uid = unsafe_uid();
        let _ = Command::new("launchctl").args(["bootout", &format!("gui/{uid}/com.ani-cli-plus.notify")]).stderr(Stdio::null()).status();
        let _ = std::fs::remove_file(format!("{}/Library/LaunchAgents/com.ani-cli-plus.notify.plist", std::env::var("HOME").unwrap_or_default()));
    } else if cfg!(windows) {
        let _ = Command::new("schtasks").args(["/Delete", "/F", "/TN", "ani-cli-plus notify"]).status();
    } else {
        let _ = Command::new("systemctl").args(["--user", "disable", "--now", "ani-cli-plus-notify.timer"]).status();
    }
    info("Removed the periodic new-episode check.");
    std::process::exit(0)
}

fn unsafe_uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe { libc::getuid() }
    }
    #[cfg(not(unix))]
    {
        0
    }
}
