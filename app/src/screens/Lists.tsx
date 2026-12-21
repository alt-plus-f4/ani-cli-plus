import { useState } from "react";
import { api, errorText, stars } from "../api";
import { Ambient, Art, Empty, PlayGlyph, SkeletonGrid, useApp, useAsync } from "../ui";

const STATUSES = [
  ["watching", "Watching"],
  ["completed", "Completed"],
  ["on_hold", "On hold"],
  ["plan_to_watch", "Plan to watch"],
  ["dropped", "Dropped"],
] as const;

/** MyAnimeList on top, Letterboxd films below: both come from the accounts ani is signed in to. */
export default function Lists() {
  const { go, toast, play } = useApp();
  const [status, setStatus] = useState<string>("watching");
  const [lbWhich, setLbWhich] = useState<"diary" | "watchlist">("diary");
  const mal = useAsync(() => api.malList(status), [status], true, api.malList.peek(status));
  const lb = useAsync(() => api.letterboxd(lbWhich), [lbWhich], true, api.letterboxd.peek(lbWhich));

  const openFilm = async (slug: string, title: string, poster?: string) => {
    try {
      const id = await api.resolveFilm(slug);
      if (!id) throw new Error(`Could not find ${title}`);
      play(id, title, "1", poster);
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  const films = lbWhich === "diary" ? lb.data?.diary ?? [] : lb.data?.watchlist ?? [];

  return (
    <>
      <Ambient
        blobs={[
          { color: "#89B4FA", x: "-10%", y: "-10%", size: 680, opacity: 0.2 },
          { color: "#A6E3A1", x: "70%", y: "55%", size: 560, opacity: 0.12 },
        ]}
      />
      <div className="screen">
        <h1 style={{ fontSize: 40 }}>My List</h1>

        <section className="section">
          <div className="section-head">
            <h2>MyAnimeList</h2>
            <div className="seg g" role="group" aria-label="Status">
              {STATUSES.map(([v, l]) => (
                <button key={v} aria-pressed={status === v} onClick={() => setStatus(v)}>
                  {l}
                </button>
              ))}
            </div>
          </div>
          {mal.loading && !mal.data ? (
            <div className="table-wrap g skeleton" style={{ height: 260 }} />
          ) : mal.error ? (
            <Empty>
              {mal.error}
              <button className="btn small" onClick={() => go({ name: "settings" })}>
                Open Settings
              </button>
            </Empty>
          ) : !mal.data?.length ? (
            <Empty>Nothing in this list.</Empty>
          ) : (
            <div className="table-wrap g">
              <div className="table-scroll">
                <table className="t">
                  <thead>
                    <tr>
                      <th>Title</th>
                      <th>Progress</th>
                      <th>Score</th>
                      <th>MAL</th>
                      <th>
                        <span className="sr">Actions</span>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {mal.data.map((m) => {
                      const pct = m.episodes ? Math.min(100, (m.watched / m.episodes) * 100) : 0;
                      return (
                        <tr key={m.id}>
                          <td>
                            <div className="row" style={{ flexWrap: "nowrap", gap: 14 }}>
                              <img className="thumb" src={m.poster} alt="" loading="lazy" />
                              <span style={{ fontWeight: 800, color: "#fff" }}>{m.title}</span>
                            </div>
                          </td>
                          <td style={{ minWidth: 170 }}>
                            <div className="hint" style={{ marginBottom: 6 }}>
                              {m.watched} / {m.episodes || "?"}
                            </div>
                            <div className="progress">
                              <div style={{ width: `${pct}%` }} />
                            </div>
                          </td>
                          <td style={{ fontWeight: 900, color: m.score ? "var(--yellow)" : "var(--sub0)" }}>{m.score || "–"}</td>
                          <td className="sub">{m.mean?.toFixed(2) ?? "–"}</td>
                          <td style={{ textAlign: "right" }}>
                            <MalPlay title={m.title} poster={m.poster} />
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </section>

        <section className="section">
          <div className="section-head">
            <h2>Letterboxd{lb.data?.user ? <span className="muted" style={{ fontWeight: 700 }}> · {lb.data.user}</span> : null}</h2>
            <div className="seg g" role="group" aria-label="Letterboxd list">
              <button aria-pressed={lbWhich === "diary"} onClick={() => setLbWhich("diary")}>
                Diary
              </button>
              <button aria-pressed={lbWhich === "watchlist"} onClick={() => setLbWhich("watchlist")}>
                Watchlist
              </button>
            </div>
          </div>
          {lb.loading && !lb.data ? (
            <SkeletonGrid count={8} />
          ) : lb.error ? (
            <Empty>
              {/username/i.test(lb.error) ? "Add your Letterboxd username in Settings to see your films here." : lb.error}
              <button className="btn small" onClick={() => go({ name: "settings" })}>
                Open Settings
              </button>
            </Empty>
          ) : !films.length ? (
            <Empty>No films here yet.</Empty>
          ) : (
            <div className="grid-posters" data-grid>
              {films.map((f) => {
                const rating = "rating" in f ? (f.rating as number | null) : null;
                const when = "watched" in f ? String(f.watched) : "";
                return (
                  <button key={f.slug + when} data-cell className="card" onClick={() => openFilm(f.slug, f.title, f.poster)} title={`Play ${f.title}`}>
                    <div className="art poster">
                      <Art src={f.poster} alt={f.title} />
                    </div>
                    <span className="title">{f.title}</span>
                    <span className="meta">
                      {f.year}
                      {rating ? <span style={{ color: "var(--green)", marginLeft: 8 }}>{stars(rating)}</span> : null}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </>
  );
}

/** MAL ids are not ani ids: search by title and play the best match. */
function MalPlay({ title, poster }: { title: string; poster: string }) {
  const { play, go, toast } = useApp();
  const [busy, setBusy] = useState(false);
  const find = async (andPlay: boolean) => {
    setBusy(true);
    try {
      const hit = (await api.search(title)).find((r) => !r.id.startsWith("mv-") && !r.id.startsWith("tv-"));
      if (!hit) throw new Error(`Could not find ${title}`);
      if (andPlay) play(hit.id, hit.title, undefined, hit.poster || poster);
      else go({ name: "details", id: hit.id, title: hit.title, poster: hit.poster || poster });
    } catch (e) {
      toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="row" style={{ justifyContent: "flex-end", flexWrap: "nowrap", gap: 8 }}>
      <button className="btn small" disabled={busy} onClick={() => find(false)}>
        Episodes
      </button>
      <button className="btn small" disabled={busy} onClick={() => find(true)} aria-label={`Play next episode of ${title}`}>
        <PlayGlyph size={12} /> Next
      </button>
    </div>
  );
}
