import {
  Action,
  ActionPanel,
  Grid,
  Icon,
  List,
  Toast,
  environment,
  showToast,
} from "@raycast/api";
import { useLocalStorage, usePromise } from "@raycast/utils";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { EpisodeData, MalInfo, aniJson, compact, isCine, mocha } from "./lib";
import {
  PlayAsActions,
  PlayQualityActions,
  DownloadActions,
  PlaybackDropdown,
  startPlayback,
  usePlayback,
} from "./options";

const PAGE = 100; // episodes per section, like the "EP 001-100" ranges on the sites

type Kind = "canon" | "filler" | "seen" | "seen-filler" | "next";

// numbered tiles for the grid, drawn once as SVG files in the extension's support folder
const TILE: Record<Kind, { bg: string; fg: string; ring?: string }> = {
  canon: { bg: "#313244", fg: "#CDD6F4" },
  filler: { bg: "#FAB387", fg: "#1E1E2E" },
  seen: { bg: "#1E1E2E", fg: "#6C7086", ring: "#313244" },
  "seen-filler": { bg: "#3A2E2A", fg: "#C9926E", ring: "#5A4436" },
  next: { bg: "#CBA6F7", fg: "#1E1E2E" },
};

function tile(label: string, kind: Kind): string {
  const dir = join(environment.supportPath, "tiles-v1");
  const file = join(dir, `${kind}-${label}.svg`);
  if (!existsSync(file)) {
    mkdirSync(dir, { recursive: true });
    const t = TILE[kind];
    const size = label.length > 3 ? 38 : 46;
    const check = kind.startsWith("seen")
      ? `<path d="M128 18 l6 6 l12 -12" fill="none" stroke="${t.fg}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>`
      : "";
    writeFileSync(
      file,
      `<svg xmlns="http://www.w3.org/2000/svg" width="160" height="106" viewBox="0 0 160 106">` +
        `<rect x="2" y="2" width="156" height="102" rx="18" fill="${t.bg}"${t.ring ? ` stroke="${t.ring}" stroke-width="3"` : ""}/>` +
        check +
        `<text x="80" y="55" text-anchor="middle" dominant-baseline="central" font-family="SF Pro Rounded, -apple-system, Helvetica" ` +
        `font-size="${size}" font-weight="600" fill="${t.fg}">${label}</text></svg>`,
    );
  }
  return file;
}

const pad = (n: string, w: number) =>
  /^\d+$/.test(n) ? n.padStart(w, "0") : n;

export function EpisodeList({ id, title }: { id: string; title: string }) {
  const pb = usePlayback();
  const { value: view, setValue: setView } = useLocalStorage<"grid" | "list">(
    "episodeView",
    "grid",
  );
  const { data, isLoading, error, revalidate } = usePromise(
    (i: string) => aniJson<EpisodeData>(["--episodes-json", i]),
    [id],
  );
  // movies & series: no MAL, no filler, no sub/dub; episodes are grouped by season
  const cine = isCine(id);
  const { data: mal, revalidate: revalidateMal } = usePromise(
    (t: string) => aniJson<MalInfo | null>(["--fresh", "--mal-json", t]),
    [title],
    {
      execute: !cine,
    },
  );

  const my = mal?.my;
  const episodes = data?.episodes ?? [];
  const filler = new Set(data?.filler ?? []);
  const titles = data?.titles ?? {};
  const skipFiller = data?.skipFiller ?? false;
  // watched = what you watched through ani, plus what MAL says you finished (completed means all of it)
  const malCount =
    my?.status === "completed" ? Infinity : (my?.num_episodes_watched ?? 0);
  const seen = new Set([
    ...(data?.seen ?? []),
    ...episodes.filter((e) => parseFloat(e) <= malCount),
  ]);
  const last = parseFloat(data?.watched ?? "") || 0;
  const after = Math.max(last, ...[...seen].map((e) => parseFloat(e) || 0));
  // the next one passes over filler while filler skip is on (same rule as ani's continue and auto-next)
  const next =
    episodes.find(
      (e) => parseFloat(e) > after && !(skipFiller && filler.has(e)),
    ) ??
    episodes.find((e) => parseFloat(e) > after) ??
    episodes[episodes.length - 1];

  // one line with the MAL rating and your own entry
  const summary = [
    mal?.mean != null
      ? `MAL ★ ${mal.mean}${mal.scored_by ? ` (${compact(mal.scored_by)})` : ""}`
      : "",
    my
      ? `you: ${(my.status ?? "").replace(/_/g, " ")} ${my.num_episodes_watched ?? 0}/${mal?.episodes || "?"}`
      : "",
    my ? (my.score ? `rated ${my.score}/10` : "not rated") : "",
  ]
    .filter(Boolean)
    .join("  ·  ");

  const run = async (args: string[], done: (r: unknown) => string) => {
    const toast = await showToast({
      style: Toast.Style.Animated,
      title: "Updating…",
    });
    try {
      const r = await aniJson<unknown>(args);
      toast.style = Toast.Style.Success;
      toast.title = done(r);
      revalidate();
      revalidateMal();
    } catch (e) {
      toast.style = Toast.Style.Failure;
      toast.title = "Update failed";
      toast.message = e instanceof Error ? e.message : String(e);
    }
  };

  const mark = (ep: string, o: { undo?: boolean; upto?: boolean } = {}) =>
    run(
      [
        "--mark",
        id,
        "-e",
        ep,
        ...(o.undo ? ["--unmark"] : []),
        ...(o.upto ? ["--upto"] : []),
        ...(mal?.id ? ["--mal-id", String(mal.id)] : []),
      ],
      (r) => {
        const x = r as { watched: number; total: number };
        return `${x.watched}/${x.total} watched${mal?.id ? " · MAL updated" : ""}`;
      },
    );

  const rate = (score: number) =>
    mal?.id
      ? run(["--mal-rate", String(mal.id), String(score)], () =>
          score ? `Rated ${score}/10 on MAL` : "Rating removed",
        )
      : showToast({
          style: Toast.Style.Failure,
          title: "No MAL entry found for this title",
        });

  const toggleFiller = () =>
    run(["--skip-filler", skipFiller ? "off" : "on"], (r) =>
      (r as { skipFiller: boolean }).skipFiller
        ? "Filler skip on: next and auto-next jump over filler"
        : "Filler skip off",
    );

  const se = data?.se ?? null;
  const seLabel = (ep: string) =>
    cine && se?.[ep] ? `S${se[ep].s}E${se[ep].e}` : "";
  /** "Episode 5" for anime, "S1E2" for a series */
  const epName = (ep: string) => seLabel(ep) || `Episode ${ep}`;
  const nameOf = (ep: string) => {
    const t = titles[ep];
    if (cine) return (t ?? "").replace(/^S\d+E\d+( · )?/, "");
    return t && t !== `Episode ${ep}` ? t : "";
  };

  const actions = (ep: string, isSeen: boolean) => (
    <ActionPanel>
      <ActionPanel.Section>
        <Action
          title={`Play ${epName(ep)}`}
          icon={Icon.Play}
          onAction={() =>
            startPlayback(
              id,
              title,
              ep,
              { audio: pb.audio, quality: pb.quality },
              cine ? `${title} · ${epName(ep)}` : undefined,
            )
          }
        />
        {cine ? (
          <PlayQualityActions
            id={id}
            title={title}
            episode={ep}
            label={`${title} · ${epName(ep)}`}
          />
        ) : (
          <PlayAsActions id={id} title={title} episode={ep} />
        )}
      </ActionPanel.Section>
      <DownloadActions
        id={id}
        title={title}
        episode={ep}
        episodeLabel={epName(ep)}
        season={
          cine && se?.[ep]
            ? {
                name: `Season ${se[ep].s}`,
                episodes: episodes.filter((x) => se[x]?.s === se[ep].s),
              }
            : undefined
        }
        opts={{ audio: pb.audio, quality: pb.quality }}
      />
      <ActionPanel.Section title="View">
        <Action
          title={view === "list" ? "Show as Grid" : "Show as List"}
          icon={view === "list" ? Icon.AppWindowGrid3x3 : Icon.List}
          shortcut={{ modifiers: ["cmd"], key: "l" }}
          onAction={() => void setView(view === "list" ? "grid" : "list")}
        />
        {cine ? null : (
          <Action
            title={skipFiller ? "Turn Filler Skip Off" : "Turn Filler Skip On"}
            icon={{
              source: Icon.Forward,
              tintColor: skipFiller ? mocha.peach : undefined,
            }}
            shortcut={{ modifiers: ["cmd", "shift"], key: "f" }}
            onAction={toggleFiller}
          />
        )}
      </ActionPanel.Section>
      <ActionPanel.Section title={cine ? "Watched" : "Watched & MAL"}>
        {cine ? null : (
          <Action
            title="Refresh from MAL"
            icon={Icon.ArrowClockwise}
            shortcut={{ modifiers: ["cmd"], key: "u" }}
            onAction={() => {
              revalidate();
              revalidateMal();
            }}
          />
        )}
        <Action
          title={isSeen ? "Mark as Unwatched" : "Mark as Watched"}
          icon={isSeen ? Icon.Circle : Icon.CheckCircle}
          shortcut={{ modifiers: ["cmd", "opt"], key: "w" }}
          onAction={() => mark(ep, { undo: isSeen })}
        />
        <Action
          title="Mark Up to Here as Watched"
          icon={Icon.CheckRosette}
          shortcut={{ modifiers: ["cmd", "shift"], key: "w" }}
          onAction={() => mark(ep, { upto: true })}
        />
        {cine ? null : (
          <ActionPanel.Submenu
            title="Rate on MAL…"
            icon={{ source: Icon.Star, tintColor: mocha.yellow }}
            shortcut={{ modifiers: ["cmd"], key: "r" }}
          >
            {[10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map((n) => (
              <Action key={n} title={`${n} / 10`} onAction={() => rate(n)} />
            ))}
            <Action
              title="Remove Rating"
              icon={Icon.XMarkCircle}
              onAction={() => rate(0)}
            />
          </ActionPanel.Submenu>
        )}
      </ActionPanel.Section>
    </ActionPanel>
  );

  const fillerNote = filler.size
    ? `${filler.size} filler${skipFiller ? " · skipped" : ""}`
    : "";

  if (view !== "list") {
    // the grid: sections of 100 numbered tiles. filler peach, watched dimmed with a tick, the next one mauve
    const width = String(episodes[episodes.length - 1] ?? "").length;
    const pages: string[][] = [];
    if (cine && se) {
      for (const ep of episodes) {
        const last = pages[pages.length - 1];
        if (last && se[last[0]]?.s === se[ep]?.s) last.push(ep);
        else pages.push([ep]);
      }
    } else
      for (let i = 0; i < episodes.length; i += PAGE)
        pages.push(episodes.slice(i, i + PAGE));
    return (
      <Grid
        navigationTitle={title}
        isLoading={isLoading}
        selectedItemId={next}
        columns={8}
        aspectRatio="3/2"
        fit={Grid.Fit.Fill}
        inset={Grid.Inset.Zero}
        searchBarPlaceholder="Jump to episode (number or title)"
        searchBarAccessory={<PlaybackDropdown {...pb} grid />}
      >
        {error ? (
          <Grid.EmptyView
            icon={Icon.ExclamationMark}
            title="Could not load episodes"
            description={error.message}
          />
        ) : null}
        {pages.map((page, i) => {
          const f = page.filter((e) => filler.has(e)).length;
          return (
            <Grid.Section
              key={page[0]}
              title={
                cine && se
                  ? `Season ${se[page[0]]?.s ?? "?"}`
                  : `EP ${pad(page[0], width)}-${pad(page[page.length - 1], width)}`
              }
              subtitle={[
                i === 0 ? summary : "",
                f ? `${f} filler` : "",
                i === 0 && skipFiller ? "filler skip on" : "",
              ]
                .filter(Boolean)
                .join("  ·  ")}
            >
              {page.map((ep) => {
                const isSeen = seen.has(ep);
                const isFiller = filler.has(ep);
                const isNext = ep === next && !isSeen;
                const kind: Kind = isNext
                  ? "next"
                  : isSeen
                    ? isFiller
                      ? "seen-filler"
                      : "seen"
                    : isFiller
                      ? "filler"
                      : "canon";
                const name = nameOf(ep);
                const tip = [
                  epName(ep),
                  isFiller ? "Filler" : filler.size ? "Canon" : "",
                  isSeen ? "watched" : isNext ? "up next" : "",
                  name,
                ]
                  .filter(Boolean)
                  .join(" · ");
                return (
                  <Grid.Item
                    key={ep}
                    id={ep}
                    content={{
                      value: tile(cine && se?.[ep] ? `E${se[ep].e}` : ep, kind),
                      tooltip: tip,
                    }}
                    keywords={[
                      ep,
                      `ep${ep}`,
                      ...(seLabel(ep) ? [seLabel(ep).toLowerCase()] : []),
                      ...(isFiller ? ["filler"] : []),
                      ...name.split(/\s+/),
                    ]}
                    actions={actions(ep, isSeen)}
                  />
                );
              })}
            </Grid.Section>
          );
        })}
      </Grid>
    );
  }

  return (
    <List
      navigationTitle={title}
      isLoading={isLoading}
      selectedItemId={next}
      searchBarPlaceholder="Jump to episode"
      searchBarAccessory={<PlaybackDropdown {...pb} />}
    >
      {error ? (
        <List.EmptyView
          icon={Icon.ExclamationMark}
          title="Could not load episodes"
          description={error.message}
        />
      ) : null}
      <List.Section
        title={summary || "Episodes"}
        subtitle={
          [fillerNote, my?.comments ? `“${my.comments.slice(0, 80)}”` : ""]
            .filter(Boolean)
            .join("  ·  ") || undefined
        }
      >
        {episodes.map((ep) => {
          const isSeen = seen.has(ep);
          const isNext = ep === next && !isSeen;
          const isFiller = filler.has(ep);
          return (
            <List.Item
              key={ep}
              id={ep}
              title={epName(ep)}
              subtitle={nameOf(ep)}
              keywords={isFiller ? ["filler"] : undefined}
              icon={
                isSeen
                  ? { source: Icon.CheckCircle, tintColor: mocha.green }
                  : isNext
                    ? { source: Icon.PlayFilled, tintColor: mocha.mauve }
                    : { source: Icon.Circle, tintColor: mocha.overlay }
              }
              accessories={[
                ...(isFiller
                  ? [{ tag: { value: "filler", color: mocha.peach } }]
                  : []),
                ...(isNext
                  ? [{ tag: { value: "next", color: mocha.mauve } }]
                  : []),
                {
                  tag: {
                    value: `${cine ? "" : pb.audio === "dub" ? "DUB · " : "SUB · "}${pb.quality === "best" ? "best" : pb.quality + "p"}`,
                    color: mocha.overlay,
                  },
                },
              ]}
              actions={actions(ep, isSeen)}
            />
          );
        })}
      </List.Section>
    </List>
  );
}
