import { createContext, useContext, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { errorText, type Kind, type PlayOptions } from "./api";

// ---------------------------------------------------------------- app context (navigation, playback, toasts)
export type Filter = "all" | Kind;
export type Route =
  | { name: "home" }
  | { name: "browse"; kind: Filter; q?: string }
  | { name: "details"; id: string; title: string; poster?: string }
  | { name: "lists" }
  | { name: "settings" };

export interface AppCtx {
  route: Route;
  go: (r: Route) => void;
  back: () => void;
  play: (id: string, title: string, episode?: string, poster?: string, o?: PlayOptions) => void;
  download: (id: string, title: string, episodes: string, poster?: string, o?: PlayOptions) => void;
  toast: (message: string, tone?: "ok" | "bad") => void;
  openSearch: () => void;
  openHelp: () => void;
  stopPlayer: () => void;
}

export const Ctx = createContext<AppCtx | null>(null);
export const useApp = () => useContext(Ctx)!;

// ---------------------------------------------------------------- data loading
/** Runs fn when deps change. `initial` (usually a cached answer) shows at once while fn refreshes it. */
export function useAsync<T>(fn: () => Promise<T>, deps: unknown[], enabled = true, initial?: T) {
  const [state, setState] = useState<{ data?: T; error?: string; loading: boolean }>(() => ({ data: initial, loading: enabled }));
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!enabled) {
      setState((s) => ({ data: s.data, loading: false }));
      return;
    }
    let alive = true;
    setState((s) => ({ data: initial ?? s.data, loading: true }));
    fn().then(
      (data) => alive && setState({ data, loading: false }),
      // keep showing what we had if a refresh fails; only show the error when there is nothing
      (e) => alive && setState((s) => (s.data !== undefined && s.data !== null ? { data: s.data, loading: false } : { error: errorText(e), loading: false })),
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, tick, enabled]);
  return { ...state, reload: () => setTick((t) => t + 1) };
}

export function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}

// ---------------------------------------------------------------- the logo: two feathered wings around a play button
const FEATHERS = [
  "M28 31.5 C 32.5 29, 37 26.8, 42.5 26 C 39.5 30, 34.5 32.6, 29.5 33.4 Z",
  "M27 29.5 C 31.5 24, 37.5 19.5, 45 16.8 C 42 22.6, 36 27.4, 29 31.4 Z",
  "M25.8 27.6 C 29.5 19, 36.5 11.8, 44.5 7.8 C 42.6 15, 36.6 23, 28.4 29.8 Z",
];
export function Logo({ size = 40 }: { size?: number }) {
  return (
    <svg width={size * 1.5} height={size} viewBox="3 8 42 28" aria-hidden="true">
      <g transform="translate(0 1)">
        {FEATHERS.map((d, i) => (
          <path key={i} d={d} fill={["#89DCEB", "#74C7EC", "#89B4FA"][i]} />
        ))}
        <g transform="translate(48 0) scale(-1 1)">
          {FEATHERS.map((d, i) => (
            <path key={i} d={d} fill={["#F2CDCD", "#F5C2E7", "#CBA6F7"][i]} />
          ))}
        </g>
        <path
          d="M20 21.2 Q 20 19.4 21.6 20.3 L 30.2 25.4 Q 31.7 26.3 30.2 27.2 L 21.6 32.3 Q 20 33.2 20 31.4 Z"
          fill="#CDD6F4"
          stroke="#11111B"
          strokeWidth="1.6"
          strokeLinejoin="round"
          paintOrder="stroke"
        />
      </g>
    </svg>
  );
}

// ---------------------------------------------------------------- icons (stroke, currentColor)
const PATHS: Record<string, string> = {
  home: "M3 11l9-8 9 8M5 10v10h14V10",
  anime: "M12 3l2.6 5.6 6 .7-4.5 4.1 1.2 6L12 16.4 6.7 19.4l1.2-6L3.4 9.3l6-.7z",
  movie: "M4 4h16v16H4zM8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4",
  series: "M3 7h18v12H3zM8 3l4 4 4-4",
  list: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
  settings: "M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4",
  plus: "M12 5v14M5 12h14",
  info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5v.01",
  download: "M12 3v12M7 10l5 5 5-5M5 21h14",
  back: "M15 6l-6 6 6 6",
  close: "M6 6l12 12M18 6L6 18",
  stop: "M7 7h10v10H7z",
  next: "M6 5l9 7-9 7zM18 5v14",
  check: "M5 12l5 5 9-10",
  refresh: "M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7",
  external: "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
};
export function Icon({ name, size = 18, stroke = 2.2, style }: { name: keyof typeof PATHS | string; size?: number; stroke?: number; style?: CSSProperties }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" style={style}>
      <path d={PATHS[name] ?? ""} />
    </svg>
  );
}
export function PlayGlyph({ size = 16, color = "currentColor" }: { size?: number; color?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M7 4l13 8-13 8z" fill={color} />
    </svg>
  );
}

// ---------------------------------------------------------------- artwork with a fallback when the picture fails
export function Art({ src, alt, fallback }: { src?: string | null; alt: string; fallback?: string }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);
  if (!src || failed) return <div className="fallback-art">{fallback ?? alt}</div>;
  return <img src={src} alt={alt} loading="lazy" decoding="async" onError={() => setFailed(true)} />;
}

/** Soft coloured light behind a screen, or the title's own artwork blurred (the window takes its colour). */
export function Ambient({ blobs = [], art }: { blobs?: { color: string; x: string; y: string; size: number; opacity: number }[]; art?: string | null }) {
  return (
    <div className="ambient" aria-hidden="true">
      {art && <div className="art" style={{ backgroundImage: `url("${art}")` }} />}
      {blobs.map((b, i) => (
        <div key={i} className="blob" style={{ left: b.x, top: b.y, width: b.size, height: b.size, background: b.color, opacity: b.opacity }} />
      ))}
      {art && <div className="shade" />}
    </div>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="empty g">{children}</div>;
}

export function SkeletonGrid({ count = 10, wide = false }: { count?: number; wide?: boolean }) {
  return (
    <div className={wide ? "grid-wide" : "grid-posters"} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="card">
          <div className={`art ${wide ? "wide" : "poster"} skeleton`} />
          <div className="skeleton" style={{ height: 14, width: "70%", borderRadius: 7 }} />
        </div>
      ))}
    </div>
  );
}

/** Redraws when new answers land in the cache (a rating arriving for a card on screen). */
export function useCacheTick() {
  const [, setTick] = useState(0);
  useEffect(() => {
    let t: number | undefined;
    const on = () => {
      window.clearTimeout(t);
      t = window.setTimeout(() => setTick((n) => n + 1), 60);
    };
    window.addEventListener("ani:cache", on);
    return () => {
      window.removeEventListener("ani:cache", on);
      window.clearTimeout(t);
    };
  }, []);
}

export const KIND_LABEL: Record<Kind, string> = { anime: "Anime", movie: "Movie", series: "Series" };
export const KIND_COLOR: Record<Kind, string> = { anime: "var(--mauve)", movie: "var(--peach)", series: "var(--blue)" };
export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.userAgent);
