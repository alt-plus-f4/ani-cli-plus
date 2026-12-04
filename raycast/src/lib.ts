import { getPreferenceValues } from "@raycast/api";
import { execFile, spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

// Catppuccin Mocha
export const mocha = {
  rosewater: "#F5E0DC",
  mauve: "#CBA6F7",
  red: "#F38BA8",
  peach: "#FAB387",
  yellow: "#F9E2AF",
  green: "#A6E3A1",
  teal: "#94E2D5",
  blue: "#89B4FA",
  lavender: "#B4BEFE",
  subtext: "#A6ADC8",
  overlay: "#6C7086",
};

export interface Result {
  id: string;
  title: string;
  poster: string;
  sub: string;
  dub: string;
  eps: string;
  desc: string;
  hint?: string; // "anime · SUB 12 · DUB 3", "movie · 2021", "series · 2008–2013"
  kind?: "anime" | "movie" | "series";
}

/** Movies & series ids: "mv-tt…" (a movie) and "tv-tt…" (a series, episodes numbered straight through the seasons). */
export const isCine = (id: string) => /^(mv|tv)-tt\d+$/.test(id);
export const isMovie = (id: string) => id.startsWith("mv-tt");

/** ani --cine-json: Cinemeta details + the Letterboxd rating (movies only). */
export interface CineInfo {
  type?: "movie" | "series";
  name?: string;
  year?: string | null;
  imdbRating?: string | null;
  runtime?: string | null;
  genres?: string[] | null;
  director?: string[] | null;
  writer?: string[] | null;
  cast?: string[];
  country?: string | null;
  awards?: string | null;
  description?: string | null;
  poster?: string | null;
  background?: string | null;
  status?: string | null;
  seasons?: number;
  episodes?: number;
  letterboxd?: {
    rating?: number | null;
    count?: number | null;
    url?: string;
    me?: LetterboxdMe | null;
  } | null;
}

/** You and one movie on Letterboxd (from your public diary RSS + watchlist) */
export interface LetterboxdMe {
  user: string;
  watchlist: boolean;
  rating?: number | null;
  watched?: string;
  rewatch?: boolean;
  liked?: boolean;
}

export interface DiaryEntry {
  tmdb: string;
  slug: string;
  title: string;
  year: string;
  rating: number | null;
  watched: string;
  rewatch: boolean;
  liked: boolean;
  poster: string;
}

export interface LetterboxdLists {
  user: string;
  diary?: DiaryEntry[];
  watchlist?: { slug: string; title: string; year: string }[];
}

/** "★★★★½" for a Letterboxd rating out of 5 */
export const stars = (r?: number | null) =>
  r ? "★".repeat(Math.floor(r)) + (r % 1 >= 0.5 ? "½" : "") : "";

export interface HistoryItem {
  id: string;
  title: string;
  poster: string;
  hint: string;
  next: string;
  watched?: string | null;
  label?: string; // what comes next in words: "64 · filler", "S2E3", "movie · resume at 42:10"
}

export interface EpisodeData {
  watched: string; // last episode played (history)
  seen: string[]; // episodes actually watched
  episodes: string[];
  filler?: string[]; // filler episode numbers
  titles?: Record<string, string>; // episode titles (miruro has them, hianime does not)
  skipFiller?: boolean; // next / continue / auto-next pass over filler (ani --skip-filler)
  se?: Record<string, { s: number; e: number }> | null; // series: season + episode of every number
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
  nextAiringEpisode?: { episode: number; timeUntilAiring: number };
  description?: string;
}

export interface MalInfo {
  id: number;
  mean?: number | null;
  rank?: number | null;
  popularity?: number | null;
  scored_by?: number | null;
  episodes?: number | null;
  my?: {
    status?: string;
    score?: number;
    num_episodes_watched?: number;
    is_rewatching?: boolean;
    comments?: string;
    tags?: string[];
  } | null;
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
  comments: string;
}

export const compact = (n?: number | null) =>
  n == null
    ? ""
    : n >= 1_000_000
      ? `${(n / 1_000_000).toFixed(1)}M`
      : n >= 1000
        ? `${Math.round(n / 1000)}k`
        : `${n}`;

interface Preferences {
  aniPath?: string;
  audio?: "sub" | "dub";
  player?: "default" | "mpv" | "iina" | "vlc";
  provider?: "default" | "miruro" | "hianime";
  letterboxdUser?: string;
  downloadDir?: string;
}

export const preferences = () => getPreferenceValues<Preferences>();

const env = {
  ...process.env,
  PATH: `/opt/homebrew/bin:/usr/local/bin:${homedir()}/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin`,
  ANI_CLI_QUIET: "1",
};

/** ani's environment, plus your Letterboxd username when it is set in the preferences */
function aniEnv(extra: Record<string, string> = {}) {
  const lb = preferences().letterboxdUser?.trim();
  return { ...env, ...(lb ? { ANI_CLI_LETTERBOXD_USER: lb } : {}), ...extra };
}

function bin(): string {
  const set = preferences().aniPath?.trim();
  const p = set || "~/.local/bin/ani";
  const path = p.startsWith("~") ? p.replace("~", homedir()) : p;
  // left at the default and not there: installed with Homebrew instead of install.sh
  if (!set || set === "~/.local/bin/ani") {
    if (!existsSync(path)) {
      const brew = ["/opt/homebrew/bin/ani", "/usr/local/bin/ani"].find((b) =>
        existsSync(b),
      );
      if (brew) return brew;
    }
  }
  return path;
}

/** --provider has to come first: the --*-json modes run while the flags are still being read. */
function providerArgs(): string[] {
  const provider = preferences().provider;
  return provider && provider !== "default" ? ["--provider", provider] : [];
}

/**
 * Runs one of ani's --*-json modes and parses the result. `input` goes to its stdin (passwords and sign-in codes,
 * which must not show up in the process list).
 */
export function aniJson<T>(args: string[], input?: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const child = execFile(
      bin(),
      [...providerArgs(), ...args],
      { env: aniEnv(), maxBuffer: 16 * 1024 * 1024, timeout: 60_000 },
      (err, stdout, stderr) => {
        if (err)
          return reject(
            new Error(stderr.trim().split("\n").pop() || err.message),
          );
        try {
          resolve(JSON.parse(stdout || "null") as T);
        } catch {
          reject(new Error("Unexpected output from ani"));
        }
      },
    );
    child.stdin?.end(input ? `${input}\n` : "");
  });
}

export interface PlayOptions {
  audio?: "sub" | "dub";
  quality?: string; // best, 1080, 720, 480, 360
}

/** Starts playback detached, so mpv outlives Raycast. Without an episode ani picks the next one (or the first). */
export function play(
  id: string,
  title: string,
  episode?: string,
  opts: PlayOptions = {},
): string {
  const audio = opts.audio ?? preferences().audio ?? "sub";
  const args = [
    ...providerArgs(),
    "--id",
    id,
    "--title",
    title,
    audio === "dub" ? "--dub" : "--sub",
  ];
  if (opts.quality && opts.quality !== "best") args.push("-q", opts.quality);
  if (episode) args.push("-e", episode);
  const player = preferences().player;
  if (player && player !== "default") args.push("--player", player);
  // ani appends what it is doing to this file, so the UI can show progress while the episode loads
  const statusFile = join(tmpdir(), `ani-status-${process.pid}-${Date.now()}`);
  spawn(bin(), args, {
    env: aniEnv({ ANI_CLI_STATUS_FILE: statusFile }),
    detached: true,
    stdio: "ignore",
  }).unref();
  return statusFile;
}

/** Where downloads go (the "Download folder" preference), ~ expanded. */
export function downloadDir(): string {
  const d = preferences().downloadDir?.trim() || "~/Downloads/ani";
  return d.startsWith("~") ? d.replace("~", homedir()) : d;
}

/**
 * Starts a download detached, so it carries on after Raycast closes; ani sends a notification when it is done.
 * episodes: "5", "5 -1" (from 5 to the last), "1,2,3" or "all".
 */
export function download(
  id: string,
  title: string,
  episodes: string,
  opts: PlayOptions = {},
): string {
  const audio = opts.audio ?? preferences().audio ?? "sub";
  const args = [
    ...providerArgs(),
    "--id",
    id,
    "--title",
    title,
    audio === "dub" ? "--dub" : "--sub",
    "-e",
    episodes,
    "-d",
  ];
  if (opts.quality && opts.quality !== "best") args.push("-q", opts.quality);
  const statusFile = join(tmpdir(), `ani-dl-${process.pid}-${Date.now()}`);
  spawn(bin(), args, {
    env: aniEnv({
      ANI_CLI_STATUS_FILE: statusFile,
      ANI_CLI_DOWNLOAD_DIR: downloadDir(),
    }),
    detached: true,
    stdio: "ignore",
  }).unref();
  return statusFile;
}

export function readStatus(file: string): string[] {
  try {
    return readFileSync(file, "utf8").split("\n").filter(Boolean);
  } catch {
    return [];
  }
}

export function cleanHtml(s?: string): string {
  return (s ?? "")
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<[^>]*>/g, "")
    .trim();
}

/** Runs ani and returns its trimmed text output (for the modes that print a plain value). */
export function aniText(args: string[]): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile(
      bin(),
      [...providerArgs(), ...args],
      { env: aniEnv(), timeout: 60_000 },
      (err, stdout, stderr) => {
        if (err)
          return reject(
            new Error(stderr.trim().split("\n").pop() || err.message),
          );
        resolve(stdout.trim());
      },
    );
  });
}
