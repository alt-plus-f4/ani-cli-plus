// Talks to the `ani` binary through the Rust backend. Same commands and shapes as the Raycast extension
// (raycast/src/lib.ts), so the CLI stays the one place that knows the sources.
import { invoke } from "@tauri-apps/api/core";

export type Kind = "anime" | "movie" | "series";

export interface Result {
  id: string;
  title: string;
  poster: string;
  sub: string;
  dub: string;
  eps: string;
  desc: string;
  hint?: string; // "anime · SUB 12 · DUB 3", "movie · 2021", "series · 2008–2013"
  kind?: Kind;
}

export interface HistoryItem {
  id: string;
  title: string;
  poster: string;
  hint: string;
  next: string;
  watched?: string | null;
  label?: string; // "64 · filler", "S2E3", "movie · resume at 42:10"
}

export interface EpisodeData {
  watched: string;
  seen: string[];
  episodes: string[];
  filler?: string[];
  titles?: Record<string, string>;
  skipFiller?: boolean;
  se?: Record<string, { s: number; e: number }> | null;
}

export interface Info {
  averageScore?: number;
  format?: string;
  status?: string;
  episodes?: number;
  season?: string;
  seasonYear?: number;
  genres?: string[];
  studios?: { nodes: { name: string }[] };
  nextAiringEpisode?: { episode: number; timeUntilAiring: number } | null;
  description?: string;
}

export interface MalInfo {
  id: number;
  mean?: number | null;
  rank?: number | null;
  episodes?: number | null;
  my?: { status?: string; score?: number; num_episodes_watched?: number } | null;
}

export interface CineInfo {
  type?: "movie" | "series";
  name?: string;
  year?: string | null;
  imdbRating?: string | null;
  runtime?: string | null;
  genres?: string[] | null;
  description?: string | null;
  poster?: string | null;
  background?: string | null;
  seasons?: number;
  episodes?: number;
  letterboxd?: { rating?: number | null; url?: string } | null;
}

export interface MalEntry {
  id: number;
  title: string;
  poster: string;
  status: string;
  score: number;
  watched: number;
  episodes: number;
  mean?: number | null;
  updated?: string;
}

export interface DiaryEntry {
  slug: string;
  title: string;
  year: string;
  rating: number | null;
  watched: string;
  liked: boolean;
  poster: string;
}

export interface LetterboxdLists {
  user: string;
  diary?: DiaryEntry[];
  watchlist?: { slug: string; title: string; year: string; poster?: string }[];
}

export interface Setup {
  configFile: string;
  keys: Record<string, { set: boolean; source: string; value?: string }>;
  letterboxd: { signedIn: boolean; configured: boolean };
  mal: { signedIn: boolean };
  anilist: { signedIn: boolean; loginUrl: string | null };
}

// ---------------------------------------------------------------- settings (kept in the app, sent as ANI_CLI_*)
export interface Settings {
  aniPath: string;
  player: "default" | "mpv" | "vlc" | "iina";
  quality: "best" | "1080" | "720" | "480";
  audio: "sub" | "dub";
  provider: "default" | "miruro" | "hianime";
  downloadDir: string;
  resume: boolean;
  skipIntro: boolean;
  completePct: number;
  /** system-wide hotkeys, as Tauri accelerators ("Control+Shift+3"); empty is off */
  hotkeys: Record<HotkeyAction, string>;
}

export type HotkeyAction = "search" | "continue" | "list";

export const DEFAULTS: Settings = {
  aniPath: "",
  player: "default",
  quality: "best",
  audio: "sub",
  provider: "default",
  downloadDir: "",
  resume: true,
  skipIntro: true,
  completePct: 80,
  // the keys these commands had in Raycast
  hotkeys: { search: "Control+Shift+3", continue: "Control+Shift+4", list: "Control+Shift+5" },
};

const KEY = "ani.settings.v1";

export function loadSettings(): Settings {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) || "{}");
    return { ...DEFAULTS, ...saved, hotkeys: { ...DEFAULTS.hotkeys, ...saved.hotkeys } };
  } catch {
    return { ...DEFAULTS };
  }
}

export function saveSettings(s: Settings) {
  localStorage.setItem(KEY, JSON.stringify(s));
  window.dispatchEvent(new Event("ani:settings"));
}

/** Only what you changed: everything else comes from ani's own config file. */
function envFrom(s: Settings): Record<string, string> {
  const e: Record<string, string> = {};
  if (s.player !== "default") e.ANI_CLI_PLAYER = s.player;
  if (s.quality !== "best") e.ANI_CLI_QUALITY = s.quality;
  if (s.audio !== "sub") e.ANI_CLI_MODE = s.audio;
  if (s.provider !== "default") e.ANI_CLI_PROVIDER = s.provider;
  if (!s.resume) e.ANI_CLI_RESUME = "0";
  if (!s.skipIntro) e.ANI_CLI_SKIP_INTRO = "0";
  if (s.completePct !== DEFAULTS.completePct) e.ANI_CLI_COMPLETE_PCT = String(s.completePct);
  if (s.downloadDir.trim()) e.ANI_CLI_DOWNLOAD_DIR = s.downloadDir.trim();
  return e;
}

function opts() {
  const s = loadSettings();
  return { aniPath: s.aniPath.trim() || null, env: envFrom(s) };
}

// ---------------------------------------------------------------- running ani
export function aniText(args: string[], input?: string): Promise<string> {
  return invoke<string>("ani_run", { args, input: input ?? null, opts: opts() });
}

export async function aniJson<T>(args: string[], input?: string): Promise<T> {
  const out = await aniText(args, input);
  try {
    return JSON.parse(out.trim() || "null") as T;
  } catch {
    throw new Error("Unexpected output from ani");
  }
}

// ---------------------------------------------------------------- cache: show the last answer at once, refresh behind it
// Kept in memory and in localStorage (so a fresh start is instant too). Same call twice at once runs ani once.
const CACHE_KEY = "ani.cache.v1";
const CACHE_MAX = 80;
const mem = new Map<string, unknown>(loadCache());
const inflight = new Map<string, Promise<unknown>>();
let saveTimer: number | undefined;

function loadCache(): [string, unknown][] {
  try {
    return JSON.parse(localStorage.getItem(CACHE_KEY) || "[]");
  } catch {
    return [];
  }
}
function saveCache() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    const entries = [...mem.entries()].slice(-CACHE_MAX);
    try {
      localStorage.setItem(CACHE_KEY, JSON.stringify(entries));
    } catch {
      localStorage.removeItem(CACHE_KEY); // full: start over rather than fail
    }
  }, 400);
}
const keyOf = (args: string[]) => args.filter((a) => a !== "--fresh").join("\u0001");

/** The last answer for these arguments, if any (synchronous, for the first paint). */
export function peek<T>(args: string[]): T | undefined {
  return mem.get(keyOf(args)) as T | undefined;
}

function cachedJson<T>(args: string[]): Promise<T> {
  const k = keyOf(args);
  const running = inflight.get(k);
  if (running) return running as Promise<T>;
  const p = aniJson<T>(args).then(
    (v) => {
      mem.delete(k); // re-insert: most recently used goes last
      mem.set(k, v);
      saveCache();
      window.dispatchEvent(new Event("ani:cache")); // cards waiting for a rating redraw
      return v;
    },
    (e) => {
      throw e;
    },
  );
  inflight.set(k, p);
  p.finally(() => inflight.delete(k)).catch(() => {});
  return p;
}

/** A cached ani query: call it to refresh, .peek() for what is already known, .args() for its key. */
function query<P extends unknown[], T>(argsOf: (...p: P) => string[]) {
  const f = (...p: P) => cachedJson<T>(argsOf(...p));
  f.peek = (...p: P) => peek<T>(argsOf(...p));
  return f;
}

export function clearCache() {
  mem.clear();
  localStorage.removeItem(CACHE_KEY);
}

export const api = {
  top: query<["all" | "movies" | "series"], Result[]>((f) => ["--top-json", f]),
  search: query<[string], Result[]>((q) => ["--media", "all", "--search-json", q]),
  history: query<[], HistoryItem[]>(() => ["--history-json"]),
  episodes: query<[string], EpisodeData>((id) => ["--episodes-json", id]),
  info: query<[string], Info | null>((title) => ["--info-json", title]),
  mal: query<[string], MalInfo | null>((title) => ["--mal-json", title]),
  cine: query<[string], CineInfo>((id) => ["--cine-json", id]),
  malList: query<[string], MalEntry[]>((status) => ["--fresh", "--mal-list-json", status]),
  letterboxd: query<["diary" | "watchlist"], LetterboxdLists>((which) => ["--letterboxd-json", which]),
  // not cached: these change things, or hold account details
  resolveFilm: (slug: string) => aniText(["--letterboxd-resolve", slug]).then((s) => s.trim()),
  setup: () => aniJson<Setup>(["--setup-json"]),
  setupSet: (values: Record<string, string>) => aniJson<{ ok: boolean }>(["--setup-set", JSON.stringify(values)]),
  signOut: (service: "mal" | "anilist" | "letterboxd") => aniJson<unknown>(["--sign-out", service]),
  malLoginUrl: () => aniJson<{ url: string }>(["--mal-login-url"]),
  malLoginCode: (redirect: string) => aniJson<{ name: string }>(["--mal-login-code"], redirect),
  anilistToken: (token: string) => aniJson<{ ok: boolean }>(["--anilist-token"], token),
  skipFiller: (on: boolean) => aniText(["--skip-filler", on ? "on" : "off"]),
  mark: (id: string, ep: string, o: { upto?: boolean; unmark?: boolean; malId?: number } = {}) =>
    aniText(["--mark", id, "-e", ep, ...(o.unmark ? ["--unmark"] : o.upto ? ["--upto"] : []), ...(o.malId ? ["--mal-id", String(o.malId)] : [])]),
  doctor: () => aniText(["--doctor"]),
  killPlayer: () => aniText(["--kill-player"]),
  location: () => invoke<string | null>("ani_location", { aniPath: loadSettings().aniPath.trim() || null }),
};

/** The rating a card shows on hover: IMDb for movies and series, MAL for anime. From the cache only. */
export function ratingOf(id: string, title: string): { source: "IMDb" | "MAL"; value: string } | null {
  if (isCine(id)) {
    const r = api.cine.peek(id)?.imdbRating;
    return r ? { source: "IMDb", value: r } : null;
  }
  const mean = api.mal.peek(title)?.mean;
  return mean ? { source: "MAL", value: mean.toFixed(2) } : null;
}

/** Fetches ratings for a screen of cards a few at a time, behind everything else, so hovers find them ready. */
const ratingQueue: { id: string; title: string }[] = [];
let ratingRunning = 0;
export function warmRatings(items: { id: string; title: string }[]) {
  for (const it of items.slice(0, 30)) {
    const known = isCine(it.id) ? api.cine.peek(it.id) : api.mal.peek(it.title);
    if (known === undefined && !ratingQueue.some((q) => q.id === it.id)) ratingQueue.push(it);
  }
  pumpRatings();
}
function pumpRatings() {
  while (ratingRunning < 2 && ratingQueue.length) {
    const it = ratingQueue.shift()!;
    ratingRunning++;
    (isCine(it.id) ? api.cine(it.id) : api.mal(it.title))
      .catch(() => {})
      .finally(() => {
        ratingRunning--;
        pumpRatings();
      });
  }
}

/** Warm the cache for a title before it is opened (on hover or selection), so Details paints at once. */
const warmed = new Set<string>();
export function prefetch(id: string, title: string) {
  if (warmed.has(id)) return;
  warmed.add(id);
  const quiet = (p: Promise<unknown>) => p.catch(() => {});
  if (isCine(id)) quiet(api.cine(id));
  else {
    quiet(api.info(title));
    quiet(api.mal(title));
  }
  if (!isMovie(id)) quiet(api.episodes(id));
}

export interface PlayOptions {
  audio?: "sub" | "dub";
  quality?: string;
}

function playArgs(id: string, title: string, o: PlayOptions): string[] {
  const s = loadSettings();
  const args = ["--id", id, "--title", title, (o.audio ?? s.audio) === "dub" ? "--dub" : "--sub"];
  const q = o.quality ?? s.quality;
  if (q && q !== "best") args.push("-q", q);
  return args;
}

/** Starts playback in the background; returns the status file to watch. No episode: ani picks the next one. */
export function play(id: string, title: string, episode?: string, o: PlayOptions = {}): Promise<string> {
  const args = playArgs(id, title, o);
  if (episode) args.push("-e", episode);
  return invoke<string>("ani_spawn", { args, opts: opts() });
}

/** episodes: "5", "5 -1" (from 5 to the last), "1,2,3" or "all" */
export function download(id: string, title: string, episodes: string, o: PlayOptions = {}): Promise<string> {
  return invoke<string>("ani_spawn", { args: [...playArgs(id, title, o), "-e", episodes, "-d"], opts: opts() });
}

export const readStatus = (path: string) => invoke<string[]>("read_status", { path });

// ---------------------------------------------------------------- helpers
export const isCine = (id: string) => /^(mv|tv)-tt\d+$/.test(id);
export const isMovie = (id: string) => id.startsWith("mv-tt");

export function kindOf(r: { id: string; kind?: Kind }): Kind {
  if (r.kind) return r.kind;
  if (r.id.startsWith("mv-tt")) return "movie";
  if (r.id.startsWith("tv-tt")) return "series";
  return "anime";
}

/** A wide picture for cards: Cinemeta has backgrounds for movies and series; anime falls back to the poster. */
export function backdropOf(id: string, poster: string): string {
  const tt = id.match(/^(?:mv|tv)-(tt\d+)$/)?.[1];
  return tt ? `https://images.metahub.space/background/medium/${tt}/img` : poster;
}

export const stars = (r?: number | null) => (r ? "★".repeat(Math.floor(r)) + (r % 1 >= 0.5 ? "½" : "") : "");

export function cleanHtml(s?: string | null): string {
  return (s ?? "")
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<[^>]*>/g, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
