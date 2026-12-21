import { useEffect, useState, type ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, errorText, loadSettings, saveSettings, type Settings as S } from "../api";
import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { acceleratorOf, HOTKEY_ACTIONS, hotkeyLabel } from "../hotkey";
import { isMac } from "../keys";
import { Ambient, Icon, useApp, useAsync } from "../ui";

export default function Settings() {
  const [s, setS] = useState<S>(loadSettings);
  const set = <K extends keyof S>(k: K, v: S[K]) =>
    setS((cur) => {
      const next = { ...cur, [k]: v };
      saveSettings(next);
      return next;
    });
  const where = useAsync(() => api.location(), [s.aniPath]);

  return (
    <>
      <Ambient
        blobs={[
          { color: "#CBA6F7", x: "-10%", y: "-14%", size: 680, opacity: 0.2 },
          { color: "#94E2D5", x: "72%", y: "40%", size: 560, opacity: 0.12 },
        ]}
      />
      <div className="screen">
        <h1 style={{ fontSize: 40 }}>Settings</h1>
        <div className="settings-grid">
          <Card title="Player">
            <Row label="Play in">
              <Seg value={s.player} onChange={(v) => set("player", v)} options={[["default", "Auto"], ["mpv", "mpv"], ["iina", "IINA"], ["vlc", "VLC"]]} />
            </Row>
            <p className="hint" style={{ margin: 0 }}>
              Auto uses mpv when it is installed. mpv gets skip intro, resume and the ani menus.
            </p>
            <Row label="Quality">
              <Seg value={s.quality} onChange={(v) => set("quality", v)} options={[["best", "Best"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"]]} />
            </Row>
            <Row label="Audio">
              <Seg value={s.audio} onChange={(v) => set("audio", v)} options={[["sub", "Sub"], ["dub", "Dub"]]} />
            </Row>
          </Card>

          <Card title="Playback">
            <Toggle label="Resume where you stopped" on={s.resume} set={(v) => set("resume", v)} />
            <Toggle label="Skip intros (mpv)" on={s.skipIntro} set={(v) => set("skipIntro", v)} />
            <Row label="Count as watched at">
              <select className="field" value={s.completePct} onChange={(e) => set("completePct", Number(e.target.value))} aria-label="Count as watched at">
                {[70, 75, 80, 85, 90, 95].map((p) => (
                  <option key={p} value={p}>
                    {p}%
                  </option>
                ))}
              </select>
            </Row>
          </Card>

          <Card title="Sources and downloads">
            <Row label="Anime source">
              <Seg value={s.provider} onChange={(v) => set("provider", v)} options={[["default", "Default"], ["miruro", "Miruro"], ["hianime", "HiAnime"]]} />
            </Row>
            <p className="hint" style={{ margin: 0 }}>
              Movies and series always try the fastest source first.
            </p>
            <Row label="Download folder">
              <input className="field" style={{ flex: "1 1 220px" }} placeholder="~/Downloads/ani (default)" value={s.downloadDir} onChange={(e) => set("downloadDir", e.target.value)} />
            </Row>
            <Row label="ani binary">
              <input className="field" style={{ flex: "1 1 220px" }} placeholder="Found automatically" value={s.aniPath} onChange={(e) => set("aniPath", e.target.value)} />
            </Row>
            <p className="hint" style={{ margin: 0 }}>
              {where.data ? (
                <>
                  Using <span className="ok">{where.data}</span>
                </>
              ) : where.loading ? (
                "Looking for ani…"
              ) : (
                <span className="bad">ani was not found. Install ani-cli-plus or set its path.</span>
              )}
            </p>
          </Card>

          <Keyboard hotkeys={s.hotkeys} setHotkeys={(v) => set("hotkeys", v)} />
          <Accounts />
          <Health />
        </div>
      </div>
    </>
  );
}

function Keyboard({ hotkeys, setHotkeys }: { hotkeys: S["hotkeys"]; setHotkeys: (v: S["hotkeys"]) => void }) {
  const { openHelp, toast } = useApp();
  const [atLogin, setAtLogin] = useState<boolean | null>(null);
  useEffect(() => {
    isEnabled().then(setAtLogin, () => setAtLogin(null));
  }, []);
  const toggleLogin = async (on: boolean) => {
    try {
      await (on ? enable() : disable());
      setAtLogin(on);
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };
  return (
    <Card
      title="Keyboard"
      action={
        <button className="btn small" onClick={openHelp}>
          All shortcuts <kbd>?</kbd>
        </button>
      }
    >
      <p className="hint" style={{ margin: "0 0 4px" }}>
        These work from any app, like your Raycast hotkeys. Remove them in Raycast first so both don't want the same keys.
      </p>
      {HOTKEY_ACTIONS.map(({ action, label }) => (
        <Row key={action} label={label}>
          <HotkeyField value={hotkeys[action]} onChange={(v) => setHotkeys({ ...hotkeys, [action]: v })} />
        </Row>
      ))}
      {atLogin !== null && <Toggle label="Open at login, in the background" on={atLogin} set={toggleLogin} />}
      <p className="hint" style={{ margin: 0 }}>
        They open just the search box, not this window. ani waits in the {isMac ? "menu bar" : "system tray"} for them and starts with your computer; quit it from that icon.
      </p>
    </Card>
  );
}

/** Click, then press the new keys. Esc cancels, Delete turns the hotkey off. */
function HotkeyField({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [recording, setRecording] = useState(false);
  return (
    <div className="row" style={{ gap: 8 }}>
      <button
        className="btn small"
        style={{ minWidth: 104, ...(recording ? { borderColor: "var(--mauve)", color: "var(--mauve)" } : {}) }}
        title="Click, then press the keys. Esc cancels, Delete turns it off."
        onClick={() => setRecording(true)}
        onBlur={() => setRecording(false)}
        onKeyDown={(e) => {
          if (!recording) return;
          e.preventDefault();
          e.stopPropagation();
          if (e.key === "Escape") return setRecording(false);
          if (e.key === "Backspace" || e.key === "Delete") {
            onChange("");
            return setRecording(false);
          }
          const acc = acceleratorOf(e.nativeEvent);
          if (acc) {
            onChange(acc);
            setRecording(false);
          }
        }}
      >
        {recording ? "Press keys…" : hotkeyLabel(value)}
      </button>
    </div>
  );
}

function Accounts() {
  const { toast } = useApp();
  const setup = useAsync(() => api.setup(), []);
  const [lbUser, setLbUser] = useState("");
  const [malStep, setMalStep] = useState(false);
  const [malCode, setMalCode] = useState("");
  const [anilistStep, setAnilistStep] = useState(false);
  const [token, setToken] = useState("");
  const d = setup.data;
  useEffect(() => {
    const v = d?.keys?.ANI_CLI_LETTERBOXD_USER?.value;
    if (v) setLbUser(v);
  }, [d]);

  const run = async (fn: () => Promise<unknown>, ok: string) => {
    try {
      await fn();
      toast(ok);
      setup.reload();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  const startMal = () =>
    run(async () => {
      const { url } = await api.malLoginUrl();
      await openUrl(url);
      setMalStep(true);
    }, "Sign in on the page that opened, then paste the address you land on");

  return (
    <Card title="Accounts">
      <Row label={<Status on={!!d?.mal.signedIn} name="MyAnimeList" />}>
        {d?.mal.signedIn ? (
          <button className="btn small" onClick={() => run(() => api.signOut("mal"), "Signed out of MyAnimeList")}>
            Sign out
          </button>
        ) : (
          <button className="btn small" onClick={startMal} disabled={!d?.keys?.ANI_CLI_MAL_CLIENT_ID?.set}>
            Sign in
          </button>
        )}
      </Row>
      {!d?.mal.signedIn && d && !d.keys?.ANI_CLI_MAL_CLIENT_ID?.set && <p className="hint" style={{ margin: 0 }}>Add a MAL client id first: run ani --setup in a terminal.</p>}
      {malStep && (
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault();
            run(() => api.malLoginCode(malCode.trim()), "Signed in to MyAnimeList").then(() => setMalStep(false));
          }}
        >
          <input className="field" style={{ flex: "1 1 240px" }} placeholder="Paste the address after signing in" value={malCode} onChange={(e) => setMalCode(e.target.value)} aria-label="MAL redirect address" />
          <button className="btn small" type="submit" disabled={!malCode.trim()}>
            Finish
          </button>
        </form>
      )}

      <Row label={<Status on={!!d?.anilist.signedIn} name="AniList" />}>
        {d?.anilist.signedIn ? (
          <button className="btn small" onClick={() => run(() => api.signOut("anilist"), "Signed out of AniList")}>
            Sign out
          </button>
        ) : (
          <button
            className="btn small"
            disabled={!d?.anilist.loginUrl}
            onClick={() => {
              if (d?.anilist.loginUrl) openUrl(d.anilist.loginUrl);
              setAnilistStep(true);
            }}
          >
            Sign in
          </button>
        )}
      </Row>
      {anilistStep && (
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault();
            run(() => api.anilistToken(token.trim()), "Signed in to AniList").then(() => setAnilistStep(false));
          }}
        >
          <input className="field" type="password" style={{ flex: "1 1 240px" }} placeholder="Paste the token AniList shows" value={token} onChange={(e) => setToken(e.target.value)} aria-label="AniList token" />
          <button className="btn small" type="submit" disabled={!token.trim()}>
            Finish
          </button>
        </form>
      )}

      <Row label={<Status on={!!d?.keys?.ANI_CLI_LETTERBOXD_USER?.set} name="Letterboxd" />}>
        <form
          className="row"
          style={{ gap: 8 }}
          onSubmit={(e) => {
            e.preventDefault();
            run(() => api.setupSet({ ANI_CLI_LETTERBOXD_USER: lbUser.trim() }), "Letterboxd username saved");
          }}
        >
          <input className="field" style={{ width: 170 }} placeholder="username" value={lbUser} onChange={(e) => setLbUser(e.target.value)} aria-label="Letterboxd username" />
          <button className="btn small" type="submit">
            Save
          </button>
        </form>
      </Row>
      {setup.error && <p className="hint bad" style={{ margin: 0 }}>{setup.error}</p>}
    </Card>
  );
}

function Health() {
  const doctor = useAsync(() => api.doctor(), []);
  const lines = (doctor.data ?? "")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => /^[✓✗·]/.test(l));
  return (
    <Card
      title="Health check"
      action={
        <button className="btn small" onClick={doctor.reload} disabled={doctor.loading} aria-label="Run the health check again">
          <Icon name="refresh" size={14} /> {doctor.loading ? "Checking…" : "Check again"}
        </button>
      }
    >
      {doctor.error && <p className="bad" style={{ margin: 0 }}>{doctor.error}</p>}
      <div style={{ display: "grid", gap: 8 }}>
        {lines.map((l, i) => {
          const mark = l[0];
          return (
            <div key={i} className="row" style={{ flexWrap: "nowrap", gap: 10, fontSize: 14, fontWeight: 700 }}>
              <span className={mark === "✓" ? "ok" : mark === "✗" ? "bad" : "warn"} style={{ width: 14, flex: "none", fontWeight: 900 }}>
                {mark}
              </span>
              <span className="sub" style={{ minWidth: 0, overflowWrap: "anywhere" }}>
                {l.slice(1).trim()}
              </span>
            </div>
          );
        })}
      </div>
    </Card>
  );
}

// ---------------------------------------------------------------- small pieces
function Card({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <section className="settings-card g">
      <div className="section-head" style={{ marginBottom: 6 }}>
        <h2 style={{ fontSize: 18 }}>{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

function Row({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="srow">
      <span>{label}</span>
      {children}
    </div>
  );
}

function Seg<T extends string>({ value, onChange, options }: { value: T; onChange: (v: T) => void; options: [T, string][] }) {
  return (
    <div className="seg plate-seg" role="group">
      {options.map(([v, l]) => (
        <button key={v} type="button" aria-pressed={value === v} onClick={() => onChange(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}

function Toggle({ label, on, set }: { label: string; on: boolean; set: (v: boolean) => void }) {
  return (
    <label className="srow" style={{ cursor: "pointer" }}>
      <span>{label}</span>
      <input type="checkbox" className="check" checked={on} onChange={(e) => set(e.target.checked)} />
    </label>
  );
}

function Status({ on, name }: { on: boolean; name: string }) {
  return (
    <span className="row" style={{ gap: 10 }}>
      <span aria-hidden="true" style={{ width: 9, height: 9, borderRadius: "50%", background: on ? "var(--green)" : "var(--surface1)", boxShadow: on ? "0 0 8px var(--green)" : undefined }} />
      {name}
      <span className="sr">{on ? "connected" : "not connected"}</span>
    </span>
  );
}
