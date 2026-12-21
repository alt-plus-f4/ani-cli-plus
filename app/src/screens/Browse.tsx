import { useEffect, useRef, useState } from "react";
import { api, kindOf, type Result } from "../api";
import { useKeys } from "../keys";
import { Ambient, Empty, Icon, SkeletonGrid, useApp, useAsync, useDebounced, type Filter } from "../ui";
import { PosterGrid } from "./Home";

const TITLES: Record<Filter, string> = { all: "Everything", anime: "Anime", movie: "Movies", series: "Series" };
const GLOW: Record<Filter, string> = { all: "#CBA6F7", anime: "#CBA6F7", movie: "#FAB387", series: "#89B4FA" };

/** One search for anime, movies and series; before you type, what is popular now. */
export default function Browse({ kind, initialQuery = "" }: { kind: Filter; initialQuery?: string }) {
  const { go } = useApp();
  const [text, setText] = useState(initialQuery);
  const query = useDebounced(text.trim(), 200);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  useKeys({ "/": () => input.current?.focus() });

  const searching = query.length >= 2;
  const results = useAsync(() => api.search(query), [query], searching, api.search.peek(query));
  const top = useAsync(() => api.top(kind === "movie" ? "movies" : kind === "series" ? "series" : "all"), [kind], !searching && kind !== "anime", api.top.peek(kind === "movie" ? "movies" : kind === "series" ? "series" : "all"));
  const history = useAsync(() => api.history(), [], !searching && kind === "anime", api.history.peek());

  const keep = (r: Result) => kind === "all" || kindOf(r) === kind;
  let items: Result[] = [];
  if (searching) items = (results.data ?? []).filter(keep);
  else if (kind === "anime")
    items = (history.data ?? [])
      .filter((h) => kindOf(h) === "anime")
      .map((h) => ({ id: h.id, title: h.title, poster: h.poster, sub: "", dub: "", eps: "", desc: "", hint: `anime · ${h.label ? `next ${h.label}` : h.hint}`, kind: "anime" }));
  else items = (top.data ?? []).filter(keep);
  const state = searching ? results : kind === "anime" ? history : top;

  return (
    <>
      <Ambient
        blobs={[
          { color: GLOW[kind], x: "-10%", y: "-10%", size: 700, opacity: 0.22 },
          { color: "#89B4FA", x: "72%", y: "30%", size: 560, opacity: 0.14 },
        ]}
      />
      <div className="screen">
        <div className="section-head">
          <h1 style={{ fontSize: 40 }}>{TITLES[kind]}</h1>
          <div className="seg g" role="group" aria-label="Kind">
            {(["all", "anime", "movie", "series"] as Filter[]).map((k) => (
              <button key={k} aria-pressed={kind === k} onClick={() => go({ name: "browse", kind: k, q: text })}>
                {k === "all" ? "All" : k === "anime" ? "Anime" : k === "movie" ? "Movies" : "Series"}
              </button>
            ))}
          </div>
        </div>
        <label className="g" style={{ display: "flex", alignItems: "center", gap: 14, padding: "0 22px", height: 60, borderRadius: 999 }}>
          <Icon name="search" size={22} />
          <span className="sr">Search</span>
          <input
            ref={input}
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder={`Search ${kind === "all" ? "anime, movies & series" : TITLES[kind].toLowerCase()}`}
            style={{ flex: 1, minWidth: 0, border: 0, background: "transparent", color: "#fff", fontSize: 18, fontWeight: 800, outline: "none" }}
          />
          {results.loading && searching && <span className="hint">Searching…</span>}
        </label>
        <section className="section">
          <h2>{searching ? `Results for “${query}”` : kind === "anime" ? "Your anime" : "Trending now"}</h2>
          {state.loading && !items.length ? (
            <SkeletonGrid />
          ) : state.error ? (
            <Empty>{state.error}</Empty>
          ) : !items.length ? (
            <Empty>{searching ? "Nothing found. Try another spelling, or All." : kind === "anime" ? "Type a title above to find anime." : "Nothing here yet."}</Empty>
          ) : (
            <PosterGrid items={items} />
          )}
        </section>
      </div>
    </>
  );
}
