import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, download as startDownload, errorText, play as startPlay, readStatus, type PlayOptions } from "./api";
import { Ctx, Icon, isMac, Logo, useApp, type AppCtx, type Route } from "./ui";
import Home from "./screens/Home";
import Browse from "./screens/Browse";
import Details from "./screens/Details";
import Lists from "./screens/Lists";
import Settings from "./screens/Settings";
import QuickSearch from "./screens/QuickSearch";
import ShortcutSheet from "./screens/ShortcutSheet";
import { focusFirstCell, label, moveInGrid, useKeys } from "./keys";
import { listen } from "@tauri-apps/api/event";

interface Job {
  file: string;
  title: string;
  poster?: string;
  what: string; // "EP 252", "Movie", "Download EP 5"
  download: boolean;
  lines: string[];
  started: number;
}

export default function App() {
  const [stack, setStack] = useState<Route[]>([{ name: "home" }]);
  const route = stack[stack.length - 1];
  // the palette: quick search, or the Continue watching list (Raycast's two commands)
  const [palette, setPalette] = useState<"search" | null>(null);
  const setSearchOpen = (open: boolean) => setPalette(open ? "search" : null);
  const [job, setJob] = useState<Job | null>(null);
  const [toastMsg, setToastMsg] = useState<{ text: string; tone: "ok" | "bad" } | null>(null);
  const toastTimer = useRef<number>(undefined);

  const toast = useCallback((text: string, tone: "ok" | "bad" = "ok") => {
    setToastMsg({ text, tone });
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToastMsg(null), 4000);
  }, []);

  const go = useCallback((r: Route) => {
    setStack((s) => {
      const top = s[s.length - 1];
      // the top-level sections replace each other; details stack so Back returns to where you were
      if (r.name === "details") return [...s, r];
      if (JSON.stringify(top) === JSON.stringify(r)) return s;
      return [r];
    });
    window.scrollTo({ top: 0 });
  }, []);
  const back = useCallback(() => setStack((s) => (s.length > 1 ? s.slice(0, -1) : s)), []);

  const play = useCallback(
    (id: string, title: string, episode?: string, poster?: string, o?: PlayOptions) => {
      startPlay(id, title, episode, o).then(
        (file) => setJob({ file, title, poster, what: episode ? `EP ${episode}` : "Next episode", download: false, lines: [], started: Date.now() }),
        (e) => toast(errorText(e), "bad"),
      );
    },
    [toast],
  );
  const download = useCallback(
    (id: string, title: string, episodes: string, poster?: string, o?: PlayOptions) => {
      startDownload(id, title, episodes, o).then(
        (file) => setJob({ file, title, poster, what: `Downloading EP ${episodes}`, download: true, lines: [], started: Date.now() }),
        (e) => toast(errorText(e), "bad"),
      );
    },
    [toast],
  );

  // follow what ani writes to the status file while it finds a stream and starts the player
  useEffect(() => {
    if (!job) return;
    let stop = false;
    const tick = async () => {
      const lines = await readStatus(job.file).catch(() => []);
      if (stop) return;
      setJob((j) => (j && j.file === job.file && lines.length !== j.lines.length ? { ...j, lines } : j));
    };
    tick();
    const t = window.setInterval(tick, 1000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, [job?.file]);

  const [helpOpen, setHelpOpen] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const stopPlayer = useCallback(async () => {
    try {
      await api.killPlayer();
      toast("Player closed");
    } catch (e) {
      toast(errorText(e), "bad");
    }
    setJob(null);
  }, [toast]);

  // global shortcuts: these work on every screen (a screen's own keys are checked first)
  const nav: Record<string, Route> = {
    "mod+1": { name: "home" },
    "mod+2": { name: "browse", kind: "anime" },
    "mod+3": { name: "browse", kind: "movie" },
    "mod+4": { name: "browse", kind: "series" },
    "mod+5": { name: "lists" },
    "mod+,": { name: "settings" },
  };
  useKeys({
    ...Object.fromEntries(Object.entries(nav).map(([k, r]) => [k, () => go(r)])),
    "/": () => setSearchOpen(true),
    "?": () => setHelpOpen(true),
    escape: () => (stack.length > 1 ? back() : false),
    "mod+[": () => back(),
    "mod+arrowleft": () => back(),
    "mod+.": () => void stopPlayer(),
    "mod+r": () => setRefresh((n) => n + 1),
    arrowleft: () => moveInGrid("left"),
    arrowright: () => moveInGrid("right"),
    arrowup: () => moveInGrid("up"),
    arrowdown: () => moveInGrid("down") || focusFirstCell(),
  });
  // these also work while quick search or the shortcut sheet is open
  useKeys(
    {
      "mod+k": () => {
        setHelpOpen(false);
        setPalette((p) => (p === "search" ? null : "search"));
      },
    },
    true,
  );

  // the floating palette (hotkeys) hands bigger things, like a title's episodes, to this window
  useEffect(() => {
    const off = listen<Route>("ani:open", (e) => {
      setPalette(null);
      setHelpOpen(false);
      go(e.payload);
    });
    return () => void off.then((f) => f());
  }, [go]);

  const ctx: AppCtx = useMemo(
    () => ({ route, go, back, play, download, toast, openSearch: () => setSearchOpen(true), openHelp: () => setHelpOpen(true), stopPlayer }),
    [route, go, back, play, download, toast, stopPlayer],
  );

  return (
    <Ctx.Provider value={ctx}>
      <NavBar />
      <main key={refresh}>
        {route.name === "home" && <Home />}
        {route.name === "browse" && <Browse key={route.kind} kind={route.kind} initialQuery={route.q} />}
        {route.name === "details" && <Details key={route.id} id={route.id} title={route.title} poster={route.poster} />}
        {route.name === "lists" && <Lists />}
        {route.name === "settings" && <Settings />}
      </main>
      {job && <NowPlaying job={job} onClose={() => setJob(null)} />}
      {palette && <QuickSearch key={palette} mode={palette} onClose={() => setPalette(null)} />}
      {helpOpen && <ShortcutSheet onClose={() => setHelpOpen(false)} />}
      {toastMsg && (
        <div className="toast g" role="status" style={{ color: toastMsg.tone === "bad" ? "var(--red)" : "#fff" }}>
          {toastMsg.text}
        </div>
      )}
    </Ctx.Provider>
  );
}

function NavBar() {
  const { route, go, openSearch } = useApp();
  const [scrolled, setScrolled] = useState(false);
  useEffect(() => {
    const on = () => setScrolled(window.scrollY > 10);
    window.addEventListener("scroll", on, { passive: true });
    return () => window.removeEventListener("scroll", on);
  }, []);
  const active =
    route.name === "browse" ? route.kind : route.name === "details" ? null : route.name === "lists" ? "list" : route.name;
  const items: { id: string; label: string; icon: string; to: Route }[] = [
    { id: "home", label: "Home", icon: "home", to: { name: "home" } },
    { id: "anime", label: "Anime", icon: "anime", to: { name: "browse", kind: "anime" } },
    { id: "movie", label: "Movies", icon: "movie", to: { name: "browse", kind: "movie" } },
    { id: "series", label: "Series", icon: "series", to: { name: "browse", kind: "series" } },
    { id: "list", label: "My List", icon: "list", to: { name: "lists" } },
  ];
  return (
    <header className={`nav${isMac ? " mac" : ""}${scrolled ? " scrolled" : ""}`} data-tauri-drag-region>
      <div className="nav-scrim" />
      <button className="brand" onClick={() => go({ name: "home" })} aria-label="ani home">
        <Logo size={36} />
        <span>ani</span>
      </button>
      <nav aria-label="Main" className="nav-pill g">
        {items.map((it) => (
          <button key={it.id} className="nav-item" title={`${it.label} (${label(`mod+${items.indexOf(it) + 1}`)})`} aria-current={active === it.id ? "page" : undefined} onClick={() => go(it.to)}>
            <Icon name={it.icon} size={16} />
            <span className="nav-label">{it.label}</span>
          </button>
        ))}
        <span className="nav-sep" aria-hidden="true" />
        <button className="nav-item icon" aria-label="Search" title={`Quick search (${label("mod+k")})`} onClick={openSearch}>
          <Icon name="search" />
        </button>
        <button className="nav-item icon" aria-label="Settings" title={`Settings (${label("mod+,")})`} aria-current={active === "settings" ? "page" : undefined} onClick={() => go({ name: "settings" })}>
          <Icon name="settings" />
        </button>
      </nav>
      <button className="kbd-pill g" onClick={openSearch}>
        Quick search <kbd>{isMac ? "⌘ K" : "Ctrl K"}</kbd>
      </button>
    </header>
  );
}

const STATES: Record<string, string> = {
  "loading the episode list": "Loading the episode list…",
  "finding a stream": "Finding a stream…",
  "starting the player": "Starting the player…",
  playing: "Playing in your player",
};

function NowPlaying({ job, onClose }: { job: Job; onClose: () => void }) {
  const { stopPlayer } = useApp();
  const last = job.lines[job.lines.length - 1] ?? "";
  const error = last.startsWith("error") ? last.replace(/^error:\s*/, "") : null;
  const playing = last === "playing";
  const text = error ?? STATES[last] ?? (last || (job.download ? "Starting the download…" : "Starting…"));
  const busy = !error && !playing && !/done|finished|saved/i.test(last);

  // once the player is up, the bar steps aside after a while
  useEffect(() => {
    if (!playing || job.download) return;
    const t = window.setTimeout(onClose, 12000);
    return () => window.clearTimeout(t);
  }, [playing, job.download, onClose]);


  return (
    <section className="now-playing g" aria-label="Now playing" aria-live="polite">
      {job.poster ? <img src={job.poster} alt="" /> : <Logo size={30} />}
      <div className="np-body">
        <div className="np-title">
          {job.title} · {job.what}
        </div>
        <div className="np-state" style={error ? { color: "var(--red)" } : playing ? { color: "var(--green)" } : undefined}>
          {playing && "● "}
          {text}
        </div>
        {busy && <div className="indeterminate" />}
      </div>
      {!job.download && !error && (
        <button className="btn danger small" onClick={stopPlayer} title={`Stop (${label("mod+.")})`}>
          <Icon name="stop" size={14} /> Stop
        </button>
      )}
      <button className="btn small" aria-label="Hide" onClick={onClose} style={{ width: 38, padding: 0 }}>
        <Icon name="close" size={16} />
      </button>
    </section>
  );
}
