import { useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, cleanHtml, errorText, isCine, isMovie, kindOf, loadSettings, stars, type CineInfo, type EpisodeData, type Info, type MalInfo } from "../api";
import { label as keyLabel, useKeys } from "../keys";
import { Ambient, Art, Empty, Icon, KIND_COLOR, KIND_LABEL, PlayGlyph, useApp, useAsync } from "../ui";

/** One title: artwork, ratings, play controls and every episode as a tile. */
export default function Details({ id, title, poster }: { id: string; title: string; poster?: string }) {
  const { back, play, download, toast } = useApp();
  const cine = isCine(id);
  const kind = kindOf({ id });
  const [audio, setAudio] = useState(loadSettings().audio);
  const [quality, setQuality] = useState(loadSettings().quality);

  const cineInfo = useAsync(() => api.cine(id), [id], cine, api.cine.peek(id));
  const aniInfo = useAsync(() => api.info(title), [title], !cine, api.info.peek(title));
  const mal = useAsync(() => api.mal(title), [title], !cine, api.mal.peek(title));
  const eps = useAsync(() => api.episodes(id), [id], !isMovie(id), api.episodes.peek(id));

  const c = cineInfo.data;
  const a = aniInfo.data;
  const art = c?.poster || poster;
  const desc = cine ? c?.description : cleanHtml(a?.description);
  const year = cine ? c?.year : a?.seasonYear;
  const genres = (cine ? c?.genres : a?.genres) ?? [];
  const next = useMemo(() => nextEpisode(eps.data), [eps.data]);
  const o = { audio, quality };

  const playNext = () => play(id, title, isMovie(id) ? undefined : next, art ?? undefined, o);
  const downloadNext = () => {
    download(id, title, isMovie(id) ? "1" : next ?? "1", art ?? undefined, o);
    toast("Download started");
  };
  const QUALITIES = ["best", "1080", "720", "480"] as const;
  useKeys({
    p: playNext,
    space: playNext,
    s: () => (cine ? false : setAudio((a) => (a === "sub" ? "dub" : "sub"))),
    q: () => setQuality((q) => QUALITIES[(QUALITIES.indexOf(q) + 1) % QUALITIES.length]),
    d: downloadNext,
  });

  return (
    <>
      <Ambient
        art={c?.background || art}
        blobs={[
          { color: "#FAB387", x: "-8%", y: "-12%", size: 620, opacity: 0.2 },
          { color: "#CBA6F7", x: "66%", y: "-6%", size: 560, opacity: 0.18 },
        ]}
      />
      <div className="screen" style={{ gap: 32 }}>
        <div>
          <button className="btn small g" onClick={back}>
            <Icon name="back" size={16} /> Back
          </button>
        </div>

        <div className="details-top">
          <div className="details-poster">
            <Art src={art} alt={title} />
          </div>
          <div className="details-info">
            <span className="eyebrow" style={{ color: KIND_COLOR[kind] }}>
              {KIND_LABEL[kind]}
              {!cine && a?.format ? ` · ${a.format.replace(/_/g, " ")}` : ""}
              {year ? ` · ${year}` : ""}
              {cine && c?.runtime ? ` · ${c.runtime}` : ""}
            </span>
            <h1>{c?.name || title}</h1>
            <Ratings cine={cine} c={c} a={a} m={mal.data} />
            {genres.length > 0 && <div className="hint">{genres.slice(0, 5).join(" · ")}</div>}
            {desc && <p className="desc">{desc.length > 600 ? desc.slice(0, 600).trimEnd() + "…" : desc}</p>}
            <div className="row" style={{ marginTop: 6 }}>
              <button className="btn primary" onClick={playNext}>
                <PlayGlyph color="var(--crust)" /> {isMovie(id) ? "Play" : next ? `Play EP ${label(eps.data, next)}` : "Play"} <span className="key-hint">{keyLabel("p")}</span>
              </button>
              {!cine && (
                <div className="seg g" role="group" aria-label="Audio" title="Switch with S">
                  {(["sub", "dub"] as const).map((m) => (
                    <button key={m} aria-pressed={audio === m} onClick={() => setAudio(m)}>
                      {m === "sub" ? "Sub" : "Dub"}
                    </button>
                  ))}
                </div>
              )}
              <label className="sr" htmlFor="q">
                Quality
              </label>
              <select id="q" title="Next quality: Q" className="field g" value={quality} onChange={(e) => setQuality(e.target.value as typeof quality)} style={{ minHeight: 48 }}>
                <option value="best">Best quality</option>
                <option value="1080">1080p</option>
                <option value="720">720p</option>
                <option value="480">480p</option>
              </select>
              <button
                className="circle g"
                aria-label="Download"
                title={`${isMovie(id) ? "Download" : `Download EP ${next ?? 1}`} (D)`}
                onClick={downloadNext}
              >
                <Icon name="download" size={20} />
              </button>
              {c?.letterboxd?.url && (
                <button className="circle g" aria-label="Open on Letterboxd" title="Open on Letterboxd" onClick={() => openUrl(c.letterboxd!.url!)}>
                  <Icon name="external" size={19} />
                </button>
              )}
            </div>
          </div>
        </div>

        {!isMovie(id) && <Episodes id={id} title={title} poster={art ?? undefined} state={eps} next={next} o={o} />}
      </div>
    </>
  );
}

function Ratings({ cine, c, a, m }: { cine: boolean; c?: CineInfo; a?: Info | null; m?: MalInfo | null }) {
  const chips: [string, string, string?][] = [];
  if (cine) {
    if (c?.imdbRating) chips.push(["IMDb", c.imdbRating, "var(--yellow)"]);
    if (c?.letterboxd?.rating) chips.push(["Letterboxd", `${c.letterboxd.rating.toFixed(1)} ${stars(c.letterboxd.rating)}`, "var(--green)"]);
    if (c?.seasons) chips.push(["Seasons", String(c.seasons)]);
  } else {
    if (m?.mean) chips.push(["MAL", m.mean.toFixed(2), "var(--blue)"]);
    if (a?.averageScore) chips.push(["AniList", `${a.averageScore}%`, "var(--sky)"]);
    if (m?.rank) chips.push(["Rank", `#${m.rank}`]);
    const total = a?.episodes ?? m?.episodes;
    if (total) chips.push(["Episodes", String(total)]);
    if (m?.my?.status) chips.push(["My list", m.my.status.replace(/_/g, " ") + (m.my.score ? ` · ${m.my.score}/10` : ""), "var(--mauve)"]);
    if (a?.nextAiringEpisode) chips.push(["Next", `EP ${a.nextAiringEpisode.episode} in ${Math.ceil(a.nextAiringEpisode.timeUntilAiring / 86400)}d`, "var(--green)"]);
  }
  if (!chips.length) return null;
  return (
    <div className="row" style={{ gap: 10 }}>
      {chips.map(([k, v, color]) => (
        <span key={k} className="chip">
          <span className="k">{k}</span>
          <span className="v" style={color ? { color } : undefined}>
            {v}
          </span>
        </span>
      ))}
    </div>
  );
}

/** ani's own rule: the episode after the last watched one, past filler when skip filler is on. */
function nextEpisode(d?: EpisodeData): string | undefined {
  if (!d?.episodes.length) return undefined;
  const filler = new Set(d.skipFiller ? d.filler ?? [] : []);
  const at = d.episodes.indexOf(d.watched);
  const rest = d.episodes.slice(at + 1).filter((e) => !filler.has(e));
  return rest[0] ?? (at < 0 ? d.episodes.find((e) => !filler.has(e)) : undefined);
}

function label(d: EpisodeData | undefined, ep: string) {
  const se = d?.se?.[ep];
  return se ? `S${se.s}E${se.e}` : ep;
}

type O = { audio: "sub" | "dub"; quality: string };

function Episodes({ id, title, poster, state, next, o }: { id: string; title: string; poster?: string; state: ReturnType<typeof useAsync<EpisodeData>>; next?: string; o: O }) {
  const { play, toast } = useApp();
  const d = state.data;
  const [hideFiller, setHideFiller] = useState<boolean | null>(null);
  const hide = hideFiller ?? !!d?.skipFiller;
  const seasons = useMemo(() => {
    if (!d?.se) return null;
    const by = new Map<number, string[]>();
    for (const ep of d.episodes) {
      const s = d.se[ep]?.s ?? 1;
      by.set(s, [...(by.get(s) ?? []), ep]);
    }
    return [...by.entries()].map(([s, list]) => ({ label: `Season ${s}`, list }));
  }, [d]);
  const ranges = useMemo(() => {
    if (!d || seasons) return seasons;
    const out: { label: string; list: string[] }[] = [];
    for (let i = 0; i < d.episodes.length; i += 100) {
      const list = d.episodes.slice(i, i + 100);
      out.push({ label: `${list[0]}–${list[list.length - 1]}`, list });
    }
    return out;
  }, [d, seasons]);
  const defaultTab = useMemo(() => Math.max(0, ranges?.findIndex((r) => next && r.list.includes(next)) ?? 0), [ranges, next]);
  const [tab, setTab] = useState<number | null>(null);
  const current = ranges?.[tab ?? defaultTab];

  const toggleSkip = async (on: boolean) => {
    setHideFiller(on);
    try {
      await api.skipFiller(on);
      state.reload();
    } catch (e) {
      toast(errorText(e), "bad");
    }
  };

  const step = (by: number) => {
    if (!ranges || ranges.length < 2) return false;
    setTab((t) => Math.min(ranges.length - 1, Math.max(0, (t ?? defaultTab) + by)));
  };
  useKeys({
    f: () => (d?.filler?.length ? void toggleSkip(!hide) : false),
    "[": () => step(-1),
    "]": () => step(1),
  });

  if (state.loading && !d) return <div className="panel g skeleton" style={{ height: 300 }} />;
  if (state.error) return <Empty>{state.error}</Empty>;
  if (!d || !ranges || !current) return null;

  const filler = new Set(d.filler ?? []);
  const seen = new Set(d.seen);
  const shown = current.list.filter((e) => !(hide && filler.has(e)));

  return (
    <section className="panel g" aria-label="Episodes">
      <div className="section-head">
        <h2>
          Episodes <span className="muted" style={{ fontWeight: 700, fontSize: 16 }}>{d.episodes.length}</span>
        </h2>
        <div className="row">
          {filler.size > 0 && (
            <label className="row" style={{ gap: 10, fontWeight: 800, fontSize: 14 }}>
              <input type="checkbox" className="check" checked={hide} onChange={(e) => toggleSkip(e.target.checked)} />
              Skip filler <span className="key-hint">F</span>
            </label>
          )}
        </div>
      </div>
      {ranges.length > 1 && (
        <div className="seg plate-seg" role="tablist" aria-label="Range" style={{ alignSelf: "flex-start" }}>
          {ranges.map((r, i) => (
            <button key={r.label} role="tab" aria-selected={i === (tab ?? defaultTab)} aria-pressed={i === (tab ?? defaultTab)} onClick={() => setTab(i)}>
              {r.label}
            </button>
          ))}
        </div>
      )}
      <div className="legend">
        <span><i style={{ background: "rgb(69 71 90)" }} /> Canon</span>
        {filler.size > 0 && <span><i style={{ background: "var(--peach)" }} /> Filler</span>}
        <span><i style={{ border: "1px solid rgb(205 214 244 / .3)" }} /> Watched</span>
        <span><i style={{ background: "var(--mauve)", boxShadow: "0 0 10px var(--mauve)" }} /> Up next</span>
      </div>
      <div className="tiles" data-grid>
        {shown.map((ep) => {
          const cls = ["tile", ep === next ? "next" : seen.has(ep) ? "seen" : "canon", filler.has(ep) ? "filler" : ""].join(" ");
          const t = d.titles?.[ep];
          return (
            <button key={ep} data-cell className={cls} title={t ?? `Episode ${ep}`} onClick={() => play(id, title, ep, poster, o)}>
              {d.se?.[ep] ? `E${d.se[ep].e}` : ep}
              {seen.has(ep) && ep !== next && (
                <span className="tick">
                  <Icon name="check" size={10} stroke={3} />
                </span>
              )}
            </button>
          );
        })}
      </div>
    </section>
  );
}
