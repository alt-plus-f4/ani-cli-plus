import { useEffect, useState, type CSSProperties } from "react";
import { api, backdropOf, kindOf, prefetch, ratingOf, warmRatings, type HistoryItem, type Result } from "../api";
import { label, useKeys } from "../keys";
import { Ambient, Art, Empty, Icon, KIND_COLOR, KIND_LABEL, PlayGlyph, SkeletonGrid, useApp, useAsync, useCacheTick } from "../ui";

type TopFilter = "all" | "movies" | "series";

/**
 * The banner always shows Frieren. The anime entry comes from ani's own search (so Play and Details use the
 * real source, with its sub and dub), with a wide backdrop instead of the portrait cover anime results carry.
 */
const FEATURED = {
  query: "Frieren: Beyond Journey's End",
  match: /^frieren[:\s]+beyond journey.s end$/i,
  backdrop: "https://images.metahub.space/background/large/tt22248376/img",
  fallback: {
    id: "miruro-154587",
    title: "Frieren: Beyond Journey’s End",
    poster: "https://s4.anilist.co/file/anilistcdn/media/anime/cover/large/bx154587-qQTzQnEJJ3oB.jpg",
    sub: "",
    dub: "",
    eps: "",
    desc: "The adventure is over but life goes on for an elf mage just beginning to learn what living is all about.",
    hint: "anime",
    kind: "anime",
  } as Result,
};
const pickFeatured = (rs?: Result[]) => rs?.find((r) => kindOf(r) === "anime" && FEATURED.match.test(r.title.trim()));

export default function Home() {
  const { go, play } = useApp();
  const history = useAsync(() => api.history(), [], true, api.history.peek());
  const [filter, setFilter] = useState<TopFilter>("all");
  const top = useAsync(() => api.top(filter), [filter], true, api.top.peek(filter));
  const found = useAsync(() => api.search(FEATURED.query), [], true, api.search.peek(FEATURED.query));
  const hero = pickFeatured(found.data) ?? FEATURED.fallback;
  const last = history.data?.[0];
  const historyIds = (history.data ?? []).slice(0, 8).map((h) => h.id).join();
  useEffect(() => warmRatings((history.data ?? []).slice(0, 8)), [historyIds]); // eslint-disable-line react-hooks/exhaustive-deps
  useKeys({
    p: () => (hero ? play(hero.id, hero.title, undefined, hero.poster) : false),
    space: () => (hero ? play(hero.id, hero.title, undefined, hero.poster) : false),
    i: () => (hero ? go({ name: "details", id: hero.id, title: hero.title, poster: hero.poster }) : false),
    r: () => (last ? play(last.id, last.title, undefined, last.poster) : false),
  });

  return (
    <>
      <Ambient
        blobs={[
          { color: "#CBA6F7", x: "-12%", y: "55%", size: 620, opacity: 0.16 },
          { color: "#89B4FA", x: "70%", y: "75%", size: 680, opacity: 0.14 },
        ]}
      />
      <Hero item={hero} backdrop={FEATURED.backdrop} />

      <div className="screen" style={{ marginTop: -40 }}>
        <section className="section">
          <div className="section-head">
            <h2>Continue watching</h2>
            <button className="btn small" onClick={() => go({ name: "lists" })}>
              My List
            </button>
          </div>
          {history.loading && !history.data ? (
            <SkeletonGrid count={4} wide />
          ) : history.error ? (
            <Empty>{history.error}</Empty>
          ) : !history.data?.length ? (
            <Empty>Nothing yet. Find something with Quick search, and it shows up here.</Empty>
          ) : (
            <div className="grid-wide" data-grid>
              {history.data.slice(0, 8).map((h) => (
                <ResumeCard key={h.id} h={h} onOpen={() => go({ name: "details", id: h.id, title: h.title, poster: h.poster })} onPlay={() => play(h.id, h.title, undefined, h.poster)} />
              ))}
            </div>
          )}
        </section>

        <section className="section">
          <div className="section-head">
            <h2>Trending now</h2>
            <div className="seg g" role="group" aria-label="Filter by kind">
              {(["all", "movies", "series"] as TopFilter[]).map((f) => (
                <button key={f} aria-pressed={filter === f} onClick={() => setFilter(f)}>
                  {f === "all" ? "All" : f === "movies" ? "Movies" : "Series"}
                </button>
              ))}
            </div>
          </div>
          {top.loading && !top.data ? <SkeletonGrid /> : top.error ? <Empty>{top.error}</Empty> : <PosterGrid items={(top.data ?? []).slice(0, 24)} />}
        </section>
      </div>
    </>
  );
}

function Hero({ item, backdrop }: { item: Result; backdrop?: string }) {
  const { go, play } = useApp();
  const kind = kindOf(item);
  const info = useAsync(() => api.info(item.title), [item.title], kind === "anime", api.info.peek(item.title));
  const year = info.data?.seasonYear ?? item.hint?.match(/\b(19|20)\d{2}\b/)?.[0];
  const eps = item.sub ? `SUB ${item.sub}${item.dub ? ` · DUB ${item.dub}` : ""}` : "";
  const open = () => go({ name: "details", id: item.id, title: item.title, poster: item.poster });
  return (
    <section className="hero" aria-label="Featured">
      <div key={`bg-${item.id}`} className="hero-bg" style={{ backgroundImage: `url("${backdrop ?? backdropOf(item.id, item.poster)}")` }} />
      <div key={`body-${item.id}`} className="hero-body">
        <span className="g" style={{ alignSelf: "flex-start", padding: "7px 14px", borderRadius: 999, fontSize: 13, fontWeight: 800 }}>
          <span style={{ color: "var(--yellow)" }}>★</span> Featured {kind === "movie" ? "movie" : kind === "series" ? "series" : "anime"}
        </span>
        <h1>{item.title}</h1>
        <div className="row" style={{ gap: 18, fontSize: 14, fontWeight: 800 }}>
          <span style={{ color: KIND_COLOR[kind] }}>{KIND_LABEL[kind]}</span>
          {year && <span>{year}</span>}
          {eps && <span style={{ color: "var(--sub1)" }}>{eps}</span>}
        </div>
        {item.desc && <p>{item.desc}</p>}
        <div className="row">
          <button className="btn primary" onClick={() => play(item.id, item.title, undefined, item.poster)}>
            <PlayGlyph color="var(--crust)" /> Play <span className="key-hint">{label("p")}</span>
          </button>
          <button className="circle g" aria-label="Details" title="Details (I)" onClick={open}>
            <Icon name="info" size={20} />
          </button>
        </div>
      </div>
    </section>
  );
}

/** What a card shows on hover: its rating, and a few lines about it. */
/** The Cinejoy-style hover: the poster dims, a white play button in the middle, the title and facts under it. */
function PosterHover({ title, facts, rating, onPlay }: { title: string; facts?: string; rating: ReturnType<typeof ratingOf>; onPlay: () => void }) {
  return (
    <span className="hover-cj" aria-hidden="true">
      <span
        className="hover-play"
        title="Play"
        onClick={(e) => {
          e.stopPropagation();
          onPlay();
        }}
      >
        <PlayGlyph size={22} color="#11111b" />
      </span>
      <span className="hover-title">{title}</span>
      {(facts || rating) && (
        <span className="hover-facts">
          {facts && <span>{facts}</span>}
          {rating && (
            <span>
              <b>★</b> {rating.value}
            </span>
          )}
        </span>
      )}
    </span>
  );
}

function ResumeCard({ h, onOpen, onPlay }: { h: HistoryItem; onOpen: () => void; onPlay: () => void }) {
  useCacheTick();
  const rating = ratingOf(h.id, h.title);
  const what = (h.label || h.hint).replace(/^movie\s*·\s*/, "");
  return (
    <div style={{ position: "relative" }}>
      <button data-cell className="card" onClick={onOpen} onMouseEnter={() => prefetch(h.id, h.title)} onFocus={() => prefetch(h.id, h.title)} style={{ width: "100%" }}>
        <div className="art wide">
          <Art src={backdropOf(h.id, h.poster)} alt={h.title} />
          <span className="tag" style={{ left: 12, bottom: 12, color: "#fff", textTransform: "none", letterSpacing: 0, fontSize: 12 }}>
            {/^\d+/.test(what) ? `EP ${what}` : what}
          </span>
          {rating && (
            <span className="resume-rating">
              <b>★</b> {rating.value}
            </span>
          )}
        </div>
        <span className="title">{h.title}</span>
      </button>
      <button className="circle g" aria-label={`Play ${h.title}`} onClick={onPlay} style={{ position: "absolute", right: 12, top: 12, width: 44, height: 44 }}>
        <PlayGlyph size={14} color="#fff" />
      </button>
    </div>
  );
}

export function PosterGrid({ items }: { items: Result[] }) {
  const { go, play } = useApp();
  useCacheTick();
  const ids = items.map((r) => r.id).join();
  useEffect(() => warmRatings(items), [ids]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="grid-posters" data-grid>
      {items.map((r, i) => {
        const rating = ratingOf(r.id, r.title);
        const kind = kindOf(r);
        const meta = r.hint?.split("·").slice(1).join("·").trim() || (r.eps && kind === "anime" ? `${r.eps} eps` : "");
        return (
          <button key={r.id} data-cell className="card" style={{ "--i": Math.min(i, 18) } as CSSProperties} onMouseEnter={() => prefetch(r.id, r.title)} onFocus={() => prefetch(r.id, r.title)} onClick={() => go({ name: "details", id: r.id, title: r.title, poster: r.poster })}>
            <div className="art poster">
              <Art src={r.poster} alt={r.title} />
              <span className="tag" style={{ top: 10, left: 10, color: KIND_COLOR[kind] }}>
                {KIND_LABEL[kind]}
              </span>
              <PosterHover
                title={r.title}
                facts={r.hint?.match(/\b(19|20)\d{2}\b/)?.[0] ?? (r.sub ? `SUB ${r.sub}${r.dub ? ` · DUB ${r.dub}` : ""}` : undefined)}
                rating={rating}
                onPlay={() => play(r.id, r.title, undefined, r.poster)}
              />
            </div>
            <span className="title">{r.title}</span>
            {meta && <span className="meta">{meta}</span>}
          </button>
        );
      })}
    </div>
  );
}
