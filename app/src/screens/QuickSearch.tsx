import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import {
  api,
  cleanHtml,
  errorText,
  isCine,
  isMovie,
  kindOf,
  prefetch,
  ratingOf,
  warmRatings,
  type HistoryItem,
  type MalEntry,
  type Result,
} from "../api";
import { Art, Icon, isMac, KIND_COLOR, KIND_LABEL, Logo, useApp, useAsync, useCacheTick, useDebounced } from "../ui";

/** The same filters as the Raycast search dropdown. */
type Filter = "all" | "anime" | "cine" | "movie" | "series";
const FILTERS: { value: Filter; title: string; icon: string }[] = [
  { value: "all", title: "All", icon: "search" },
  { value: "anime", title: "Anime", icon: "anime" },
  { value: "cine", title: "Movies & Series", icon: "movie" },
  { value: "movie", title: "Movies", icon: "movie" },
  { value: "series", title: "Series", icon: "series" },
];
const keep = (f: Filter, r: Result) => {
  const k = kindOf(r);
  return f === "all" || (f === "cine" ? k === "movie" || k === "series" : k === f);
};
const MAL_STATUSES = [
  ["watching", "Watching"],
  ["plan_to_watch", "Plan to watch"],
  ["completed", "Completed"],
  ["on_hold", "On hold"],
  ["dropped", "Dropped"],
] as const;

type Row = Result & { next?: string; watched?: string | null; mal?: boolean };
type View = "list" | "grid";
const COLS = 5;

/**
 * Best matches first. ani mixes kinds, and the movie and series side (Cinemeta) adds loose matches, so a 1996
 * film that happens to share the name can come before the show you meant. Titles that match what you typed
 * come first, the shows among them before films; titles that do not match go last.
 */
const KIND_ORDER = { anime: 0, series: 1, movie: 2 } as const;
function rank(items: Result[], q: string): Result[] {
  const norm = (x: string) => x.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, " ").trim();
  const n = norm(q);
  if (!n) return items;
  const words = n.split(" ");
  const tier = (r: Result) => {
    const t = norm(r.title);
    return t.startsWith(n) ? 0 : words.every((w) => t.includes(w)) ? 1 : 2;
  };
  return items
    .map((r, i) => ({ r, i, t: tier(r), k: KIND_ORDER[kindOf(r)] }))
    .sort((a, b) => a.t - b.t || a.k - b.k || a.i - b.i)
    .map((x) => x.r);
}

/**
 * The search palette, built like the Raycast commands: inside the app (⌘K), and on its own in the floating
 * window the hotkeys open.
 * search (⌃⇧3): the list with a details pane, or posters (⌘⇧L); ⌘P picks what to show.
 * continue (⌃⇧4): what you are watching; Enter plays the next episode.
 * list (⌃⇧5): your MyAnimeList, ⌘P picks the status.
 */
export default function QuickSearch({
  mode = "search",
  standalone = false,
  note,
  onClose,
}: {
  mode?: "search" | "continue" | "list";
  standalone?: boolean;
  note?: string | null;
  onClose: () => void;
}) {
  const { go, play, toast } = useApp();
  useCacheTick();
  const cont = mode === "continue";
  const malMode = mode === "list";
  const local = cont || malMode; // these filter what is already listed instead of searching
  const [status, setStatus] = useState(0);
  const [text, setText] = useState("");
  const [filter, setFilter] = useState<Filter>(() => (localStorage.getItem("ani.paletteFilter") as Filter) || "all");
  const [view, setView] = useState<View>(() => (localStorage.getItem("ani.paletteView") as View) || "list");
  const [menu, setMenu] = useState<number | null>(null); // the ⌘P dropdown, with its highlighted entry
  const [sel, setSel] = useState(0);
  const query = useDebounced(text.trim(), local ? 0 : 160);
  const searching = !local && query.length >= 2;
  const res = useAsync(() => api.search(query), [query], searching, api.search.peek(query));
  // before you type: what is popular now, like Raycast
  const topKind = filter === "movie" ? "movies" : filter === "series" ? "series" : "all";
  const browsing = !local && !searching;
  const top = useAsync(() => api.top(topKind), [topKind], browsing, api.top.peek(topKind));
  const history = useAsync(() => api.history(), [], cont, api.history.peek());
  const statusKey = MAL_STATUSES[status][0];
  const malList = useAsync(() => api.malList(statusKey), [statusKey], malMode, api.malList.peek(statusKey));
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => input.current?.focus(), []);
  useEffect(() => localStorage.setItem("ani.paletteFilter", filter), [filter]);
  useEffect(() => localStorage.setItem("ani.paletteView", view), [view]);

  const fromHistory = (h: HistoryItem): Row => ({
    id: h.id,
    title: h.title,
    poster: h.poster,
    sub: "",
    dub: "",
    eps: "",
    desc: "",
    hint: isMovie(h.id) ? h.hint.replace(/^movie · /, "") : `next: ${isCine(h.id) ? h.label ?? h.next : `ep ${h.next}`}`,
    kind: isCine(h.id) ? (isMovie(h.id) ? "movie" : "series") : "anime",
    next: h.next,
    watched: h.watched,
  });
  const fromMal = (m: MalEntry): Row => ({
    id: `mal-${m.id}`,
    title: m.title,
    poster: m.poster,
    sub: "",
    dub: "",
    eps: "",
    desc: "",
    hint: `${m.watched} / ${m.episodes || "?"}${m.score ? ` · ★ ${m.score}` : ""}`,
    kind: "anime",
    mal: true,
  });
  const needle = query.toLowerCase();
  const matches = (r: Row) => !needle || r.title.toLowerCase().includes(needle);
  const items: Row[] = useMemo(() => {
    if (malMode) return (malList.data ?? []).map(fromMal).filter(matches);
    if (cont) return (history.data ?? []).map(fromHistory).filter(matches).filter((r) => keep(filter, r));
    const pool = searching ? rank(res.data ?? [], query) : top.data ?? [];
    return pool.filter((r) => keep(filter, r));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [malMode, cont, searching, malList.data, history.data, res.data, top.data, query, filter]);

  useEffect(() => setSel(0), [query, filter, status, view]);
  const selected = items[sel];
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    if (selected && !selected.mal) prefetch(selected.id, selected.title); // ⌘E then opens a Details page that is loaded
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sel, selected?.id]);
  const ids = items.map((r) => r.id).join();
  useEffect(() => {
    if (view === "grid") warmRatings(items.slice(0, 20));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids, view]);

  const choose = async (r: Row | undefined, details: boolean) => {
    if (!r) return;
    if (r.mal) {
      // a MAL entry is not an ani id yet: find the show first (usually cached already)
      try {
        const hit = (await api.search(r.title)).find((x) => kindOf(x) === "anime");
        if (!hit) throw new Error(`Could not find ${r.title}`);
        r = { ...hit, mal: false };
      } catch (e) {
        return toast(errorText(e), "bad");
      }
    }
    onClose(); // back to what you were doing; the player opens on its own
    if (details) return go({ name: "details", id: r.id, title: r.title, poster: r.poster });
    play(r.id, r.title, r.next && !isMovie(r.id) ? r.next : undefined, r.poster);
  };

  /** "I already watched it elsewhere" / "that episode wasn't actually watched", as in Raycast. */
  const fix = async (r: Row | undefined, undo: boolean) => {
    const ep = undo ? r?.watched : r?.next;
    if (!r || !ep || (undo && ep === "0")) return;
    try {
      const mal = isCine(r.id) ? null : await api.mal(r.title).catch(() => null);
      await api.mark(r.id, ep, { upto: !undo, unmark: undo, malId: mal?.id });
      toast(undo ? `Episode ${ep} is no longer marked watched` : `Marked up to episode ${ep} as watched`);
      history.reload();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  // the ⌘P dropdown: kinds, or MAL statuses on the MAL list
  const options = malMode
    ? MAL_STATUSES.map(([, title], i) => ({ title, icon: "list", active: i === status, pick: () => setStatus(i) }))
    : FILTERS.map((f) => ({ title: f.title, icon: f.icon, active: f.value === filter, pick: () => setFilter(f.value) }));
  const current = options.find((o) => o.active)?.title ?? "All";
  const openMenu = () => setMenu(Math.max(0, options.findIndex((o) => o.active)));

  const onKey = (e: KeyboardEvent) => {
    const mod = isMac ? e.metaKey : e.ctrlKey;
    const caretFree = !text || e.target !== input.current; // left/right still move the caret while typing
    let handled = true;
    if (menu !== null) {
      if (e.key === "ArrowDown") setMenu((m) => Math.min(options.length - 1, (m ?? 0) + 1));
      else if (e.key === "ArrowUp") setMenu((m) => Math.max(0, (m ?? 0) - 1));
      else if (e.key === "Enter") {
        options[menu]?.pick();
        setMenu(null);
      } else if (e.key === "Escape" || (mod && e.code === "KeyP")) setMenu(null);
      else handled = false;
    } else if (mod && e.code === "KeyP") openMenu();
    else if (mod && e.shiftKey && e.code === "KeyL" && !malMode) setView((v) => (v === "list" ? "grid" : "list"));
    else if (e.key === "ArrowDown") setSel((s) => Math.min(items.length - 1, s + (view === "grid" ? COLS : 1)));
    else if (e.key === "ArrowUp") setSel((s) => Math.max(0, s - (view === "grid" ? COLS : 1)));
    else if (view === "grid" && e.key === "ArrowRight" && caretFree) setSel((s) => Math.min(items.length - 1, s + 1));
    else if (view === "grid" && e.key === "ArrowLeft" && caretFree) setSel((s) => Math.max(0, s - 1));
    else if (e.key === "Enter") void choose(selected, mod);
    else if (mod && e.code === "KeyE") void choose(selected, true);
    else if (mod && e.code === "KeyO") go({ name: "home" });
    else if (cont && mod && e.altKey && e.code === "KeyW") void fix(selected, false);
    else if (cont && mod && e.shiftKey && e.code === "KeyW") void fix(selected, true);
    else if (e.key === "Tab" && malMode) setStatus((s) => (s + (e.shiftKey ? MAL_STATUSES.length - 1 : 1)) % MAL_STATUSES.length);
    else if (e.key === "Tab") {
      const i = FILTERS.findIndex((f) => f.value === filter);
      setFilter(FILTERS[(i + (e.shiftKey ? FILTERS.length - 1 : 1)) % FILTERS.length].value);
    } else if (e.key === "Escape") onClose();
    else handled = false;
    if (handled) {
      e.preventDefault();
      e.stopPropagation();
    }
  };

  const active = malMode ? malList : cont ? history : searching ? res : top;
  const listError = active.error;
  const section = malMode
    ? `MyAnimeList · ${MAL_STATUSES[status][1]}`
    : cont
      ? "Continue watching"
      : searching
        ? "Results"
        : filter === "movie"
          ? "Popular movies"
          : filter === "series"
            ? "Popular series"
            : "Trending now";
  const primary = selected && cont && isMovie(selected.id) && selected.hint?.includes("resume") ? "Resume" : "Play";
  const placeholder = malMode
    ? "Filter your MAL list…"
    : cont
      ? "Filter what you are watching…"
      : filter === "all"
        ? "Search anime, movies and series…"
        : `Search ${current.toLowerCase()}…`;
  const empty =
    listError || active.loading || items.length
      ? null
      : needle && local
        ? "Nothing matches."
        : cont
          ? "Nothing to continue yet."
          : malMode
            ? "Nothing in this list."
            : searching
              ? `Nothing found for “${query}”${(res.data?.length ?? 0) > 0 ? ` in ${current.toLowerCase()}` : ""}.`
              : "Type at least two letters.";

  const k = (s: string) => <kbd>{s}</kbd>;
  const M = isMac ? "⌘" : "Ctrl";

  const box = (
    <div
      className={`palette rc${standalone ? " standalone" : " g"}`}
      role="dialog"
      aria-modal="true"
      aria-label={malMode ? "My MAL list" : cont ? "Continue watching" : "Search"}
      onKeyDown={onKey}
    >
      <div className="rc-search" data-tauri-drag-region={standalone || undefined}>
        <input
          ref={input}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={placeholder}
          role="combobox"
          aria-expanded="true"
          aria-controls="qs-list"
          aria-activedescendant={selected ? `qs-${selected.id}` : undefined}
          spellCheck={false}
        />
        <div className="rc-drop-wrap">
          <button
            className={`rc-dropdown${menu !== null ? " open" : ""}`}
            title={`Show (${M} P)`}
            onClick={() => (menu === null ? openMenu() : setMenu(null))}
          >
            {current}
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
              <path d="M2 3.5l3 3 3-3" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            </svg>
          </button>
          {menu !== null && (
            <div className="rc-menu" role="listbox" aria-label="Show">
              {options.map((o, i) => (
                <button
                  key={o.title}
                  role="option"
                  aria-selected={i === menu}
                  className="rc-menu-item"
                  onMouseMove={() => setMenu(i)}
                  onClick={() => {
                    o.pick();
                    setMenu(null);
                    input.current?.focus();
                  }}
                >
                  <Icon name={o.icon} size={15} />
                  <span>{o.title}</span>
                  {o.active && <Icon name="check" size={14} style={{ marginLeft: "auto", color: "var(--mauve)" }} />}
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
      {active.loading && <div className="rc-progress" aria-hidden="true" />}

      <div className={`rc-body ${view}`} onMouseDown={() => menu !== null && setMenu(null)}>
        <div className="rc-list" id="qs-list" role="listbox" ref={list}>
          {note && <div className="rc-note">{note}</div>}
          {items.length > 0 && <div className="rc-section">{section}</div>}
          {listError && <div className="rc-empty bad">{listError}</div>}
          {empty && <div className="rc-empty">{empty}</div>}
          {view === "grid" ? (
            <div className="rc-grid">
              {items.map((r, i) => {
                const rating = r.mal ? null : ratingOf(r.id, r.title);
                const year = r.hint?.match(/\b(19|20)\d{2}\b/)?.[0];
                const sub = [year, rating ? `★ ${rating.value}` : ""].filter(Boolean).join(" · ") || r.hint;
                return (
                  <button
                    key={r.id}
                    id={`qs-${r.id}`}
                    role="option"
                    aria-selected={i === sel}
                    className="rc-cell"
                    style={{ "--i": Math.min(i, 15) } as CSSProperties}
                    onMouseMove={() => i !== sel && setSel(i)}
                    onClick={(e) => void choose(r, isMac ? e.metaKey : e.ctrlKey)}
                  >
                    <span className="rc-poster">
                      <Art src={r.poster} alt="" />
                      {!r.mal && (
                        <span className="rc-poster-kind" style={{ color: KIND_COLOR[kindOf(r)] }}>
                          {KIND_LABEL[kindOf(r)]}
                        </span>
                      )}
                    </span>
                    <span className="rc-cell-title">{r.title}</span>
                    {sub && <span className="rc-cell-sub">{sub}</span>}
                  </button>
                );
              })}
            </div>
          ) : (
            items.map((r, i) => {
              const kd = kindOf(r);
              const rest = r.mal || cont ? r.hint : (r.hint ?? "").replace(/^(anime|movie|series)(\s*·\s*|\s*$)/i, "");
              return (
                <button
                  key={r.id}
                  id={`qs-${r.id}`}
                  className="rc-row"
                  role="option"
                  aria-selected={i === sel}
                  onMouseMove={() => i !== sel && setSel(i)}
                  onClick={(e) => void choose(r, isMac ? e.metaKey : e.ctrlKey)}
                >
                  <span className="rc-icon">
                    <Art src={r.poster} alt="" />
                  </span>
                  <span className="rc-title">{r.title}</span>
                  <span className="rc-acc">
                    {rest && <span className="rc-acc-note">{rest}</span>}
                    {!r.mal && (
                      <span className="rc-tag" style={{ color: KIND_COLOR[kd] }}>
                        {KIND_LABEL[kd]}
                      </span>
                    )}
                  </span>
                </button>
              );
            })
          )}
        </div>
        {view === "list" && selected && <DetailPane key={selected.id} r={selected} />}
      </div>

      <div className="rc-bar">
        <span className="rc-brand">
          <Logo size={14} />
          {malMode ? "My MAL list" : cont ? "Continue watching" : "Search"}
        </span>
        <span className="rc-actions">
          {selected && (
            <>
              <span className="rc-action primary">
                {primary} {k("↵")}
              </span>
              <span className="rc-sep" />
              <span className="rc-action">
                Episodes {k(M)}
                {k("E")}
              </span>
              {cont && (
                <>
                  <span className="rc-sep" />
                  <span className="rc-action" title={`Not watched: ${isMac ? "⌘⇧W" : "Ctrl Shift W"}`}>
                    Watched {k(M)}
                    {k(isMac ? "⌥" : "Alt")}
                    {k("W")}
                  </span>
                </>
              )}
              <span className="rc-sep" />
            </>
          )}
          <span className="rc-action">
            Show {k(M)}
            {k("P")}
          </span>
          {!malMode && (
            <>
              <span className="rc-sep" />
              <span className="rc-action">
                {view === "list" ? "Posters" : "List"} {k(M)}
                {k("⇧")}
                {k("L")}
              </span>
            </>
          )}
        </span>
      </div>
    </div>
  );
  // on its own window it fills the window; inside the app it floats over a dimmed screen
  if (standalone) return box;
  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      {box}
    </div>
  );
}

/** The right side of the list, as in Raycast: poster, synopsis and the facts, for the highlighted title. */
function DetailPane({ r }: { r: Row }) {
  const cine = isCine(r.id);
  // wait a moment so arrowing through the list does not fetch every title on the way
  const [ready, setReady] = useState(() => (cine ? api.cine.peek(r.id) : api.info.peek(r.title)) !== undefined);
  useEffect(() => {
    if (ready) return;
    const t = window.setTimeout(() => setReady(true), 140);
    return () => window.clearTimeout(t);
  }, [ready]);
  const ci = useAsync(() => api.cine(r.id), [r.id], cine && ready, api.cine.peek(r.id));
  const info = useAsync(() => api.info(r.title), [r.title], !cine && ready, api.info.peek(r.title));
  const mal = useAsync(() => api.mal(r.title), [r.title], !cine && ready, api.mal.peek(r.title));
  const c = ci.data;
  const a = info.data;
  const m = mal.data;
  const synopsis = cine ? c?.description || r.desc : cleanHtml(a?.description) || r.desc;
  const year = cine ? c?.year : a?.seasonYear;
  const facts: [string, string, string?][] = [];
  if (cine) {
    if (c?.imdbRating) facts.push(["IMDb", `★ ${c.imdbRating} / 10`, "var(--yellow)"]);
    if (c?.letterboxd?.rating != null) facts.push(["Letterboxd", `★ ${c.letterboxd.rating.toFixed(1)} / 5`, "var(--green)"]);
    if (c?.runtime) facts.push(["Runtime", c.runtime]);
    if (!isMovie(r.id) && c?.seasons) facts.push(["Seasons", `${c.seasons} · ${c.episodes ?? "?"} episodes`]);
  } else {
    if (a?.averageScore != null) facts.push(["Score", `★ ${a.averageScore}`, "var(--yellow)"]);
    if (m?.mean != null) facts.push(["MAL", `★ ${m.mean}${m.rank ? ` · #${m.rank}` : ""}`, "var(--blue)"]);
    if (m?.my) facts.push(["Your list", `${(m.my.status ?? "").replace(/_/g, " ")} · ${m.my.num_episodes_watched ?? 0}/${m.episodes || "?"} eps`, "var(--peach)"]);
    if (a?.format) facts.push(["Format", `${a.format}${a.episodes ? ` · ${a.episodes} eps` : ""}`]);
    if (a?.status) facts.push(["Status", a.status.replace(/_/g, " ").toLowerCase()]);
    if (a?.studios?.nodes?.[0]) facts.push(["Studio", a.studios.nodes[0].name]);
    if (a?.nextAiringEpisode) facts.push(["Next episode", `#${a.nextAiringEpisode.episode} in ${Math.floor(a.nextAiringEpisode.timeUntilAiring / 3600)}h`, "var(--peach)"]);
  }
  const genres = (cine ? c?.genres : a?.genres) ?? [];
  const waiting = !ready || ci.loading || info.loading;
  return (
    <aside className="rc-detail" aria-live="polite">
      <div className="rc-detail-art">
        <Art src={c?.poster || r.poster} alt="" />
      </div>
      <h2>
        {r.title}
        {year ? <span> ({year})</span> : null}
      </h2>
      {synopsis ? <p className="rc-synopsis">{synopsis}</p> : waiting ? <p className="rc-synopsis rc-skel" /> : null}
      {(facts.length > 0 || genres.length > 0 || r.sub || r.dub) && (
        <dl className="rc-meta">
          {facts.map(([key, v, color]) => (
            <div key={key}>
              <dt>{key}</dt>
              <dd style={color ? { color } : undefined}>{v}</dd>
            </div>
          ))}
          {genres.length > 0 && (
            <div>
              <dt>Genres</dt>
              <dd className="rc-tags">
                {genres.slice(0, 5).map((g) => (
                  <span key={g} className="rc-tag" style={{ color: "var(--mauve)" }}>
                    {g}
                  </span>
                ))}
              </dd>
            </div>
          )}
          {(r.sub || r.dub) && (
            <div>
              <dt>Available</dt>
              <dd className="rc-tags">
                {r.sub && (
                  <span className="rc-tag" style={{ color: "var(--blue)" }}>
                    SUB {r.sub}
                  </span>
                )}
                {r.dub && (
                  <span className="rc-tag" style={{ color: "var(--green)" }}>
                    DUB {r.dub}
                  </span>
                )}
              </dd>
            </div>
          )}
        </dl>
      )}
    </aside>
  );
}
