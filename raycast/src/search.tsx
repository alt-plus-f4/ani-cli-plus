import {
  Action,
  ActionPanel,
  Icon,
  Grid,
  Image,
  LaunchProps,
  List,
} from "@raycast/api";
import { useLocalStorage, usePromise } from "@raycast/utils";
import { ReactNode, useState } from "react";
import { Card, useCardImage, useCards } from "./cards";
import { RateAction } from "./review";
import { EpisodeList } from "./episodes";
import {
  Info,
  MalInfo,
  Result,
  aniJson,
  cleanHtml,
  compact,
  mocha,
} from "./lib";
import { MalStatusActions } from "./mal-actions";
import { CineActions, CineItem } from "./movies";
import {
  DownloadActions,
  PlayAsActions,
  startPlayback,
  usePlayback,
} from "./options";

/** an anime's actions, shared by the list and the poster grid */
function AnimeActions({
  r,
  pb,
  mal,
  onMalChange,
  children,
}: {
  r: Result;
  pb: ReturnType<typeof usePlayback>;
  mal?: MalInfo | null;
  onMalChange: () => void;
  children?: ReactNode;
}) {
  return (
    <ActionPanel>
      <Action.Push
        title="Choose Episode"
        icon={Icon.List}
        target={<EpisodeList id={r.id} title={r.title} />}
      />
      <Action
        title="Play Next or First Episode"
        icon={Icon.Play}
        shortcut={{ modifiers: ["cmd"], key: "p" }}
        onAction={() =>
          startPlayback(r.id, r.title, undefined, {
            audio: pb.audio,
            quality: pb.quality,
          })
        }
      />
      <PlayAsActions id={r.id} title={r.title} />
      <DownloadActions
        id={r.id}
        title={r.title}
        opts={{ audio: pb.audio, quality: pb.quality }}
      />
      <ActionPanel.Section>
        <RateAction
          target={{
            id: r.id,
            title: r.title,
            mal: mal?.id ? String(mal.id) : undefined,
          }}
        />
      </ActionPanel.Section>
      <MalStatusActions
        malId={mal?.id}
        title={r.title}
        status={mal?.my?.status}
        onDone={onMalChange}
      />
      {children}
    </ActionPanel>
  );
}

type View = "list" | "grid";

/** ⌘⇧L: the list with its details pane (the default) or the poster grid */
function ViewActions({
  view,
  setView,
}: {
  view: View;
  setView: (v: View) => void;
}) {
  return (
    <ActionPanel.Section title="View">
      <Action
        title={view === "list" ? "Show as Poster Grid" : "Show as List"}
        icon={
          view === "list" ? Icon.AppWindowGrid3x3 : Icon.AppWindowSidebarLeft
        }
        shortcut={{ modifiers: ["cmd", "shift"], key: "l" }}
        onAction={() => setView(view === "list" ? "grid" : "list")}
      />
    </ActionPanel.Section>
  );
}

/** a poster in the grid: badges baked in, and the hover overlay while it is selected */
function PosterItem({
  r,
  selected,
  card,
  pb,
  children,
}: {
  r: Result;
  selected: boolean;
  card?: Card;
  pb: ReturnType<typeof usePlayback>;
  children?: ReactNode;
}) {
  const cine = r.kind === "movie" || r.kind === "series";
  const { data: mal, revalidate } = usePromise(
    (t: string) => aniJson<MalInfo | null>(["--fresh", "--mal-json", t]),
    [r.title],
    { execute: selected && !cine },
  );
  const image = useCardImage(card, selected);
  const subtitle = [card?.year, card?.rating ? `★ ${card.rating}` : ""]
    .filter(Boolean)
    .join(" · ");
  return (
    <Grid.Item
      id={r.id}
      title={r.title}
      subtitle={subtitle || r.hint?.replace(/^(anime|movie|series)( · )?/, "")}
      keywords={[r.id]}
      content={
        image
          ? { source: image }
          : r.poster
            ? { source: r.poster }
            : cine
              ? Icon.FilmStrip
              : Icon.Video
      }
      actions={
        cine ? (
          <CineActions r={r} quality={pb.quality}>
            {children}
          </CineActions>
        ) : (
          <AnimeActions r={r} pb={pb} mal={mal} onMalChange={revalidate}>
            {children}
          </AnimeActions>
        )
      }
    />
  );
}

function ResultItem({
  r,
  selected,
  pb,
  children,
}: {
  r: Result;
  selected: boolean;
  pb: ReturnType<typeof usePlayback>;
  children?: ReactNode;
}) {
  // AniList details are only fetched for the highlighted result
  const { data: info } = usePromise(
    (t: string) => aniJson<Info>(["--info-json", t]),
    [r.title],
    { execute: selected },
  );
  // MAL rating, plus your own list entry and comments when you are logged in (ani --mal-login)
  const { data: mal, revalidate: revalidateMal } = usePromise(
    (t: string) => aniJson<MalInfo | null>(["--fresh", "--mal-json", t]),
    [r.title],
    { execute: selected },
  );
  const synopsis = cleanHtml(info?.description) || r.desc;
  const note = mal?.my?.comments?.trim();
  const markdown = `${r.poster ? `![](${r.poster})\n\n` : ""}## ${r.title}\n\n${synopsis}${
    note
      ? `\n\n---\n**Your comment**\n\n${note
          .split("\n")
          .map((l) => `> ${l}`)
          .join("\n")}`
      : ""
  }`;
  const hasInfo = info && Object.keys(info).length > 0;

  return (
    <List.Item
      id={r.id}
      title={r.title}
      icon={
        r.poster
          ? { source: r.poster, mask: Image.Mask.RoundedRectangle }
          : Icon.Video
      }
      keywords={[r.id]}
      accessories={[{ tag: { value: "anime", color: mocha.mauve } }]}
      detail={
        <List.Item.Detail
          markdown={markdown}
          metadata={
            <List.Item.Detail.Metadata>
              {hasInfo && info.averageScore != null ? (
                <List.Item.Detail.Metadata.Label
                  title="Score"
                  text={`★ ${info.averageScore}`}
                  icon={{ source: Icon.Star, tintColor: mocha.yellow }}
                />
              ) : null}
              {mal && mal.mean != null ? (
                <List.Item.Detail.Metadata.Label
                  title="MAL"
                  text={`★ ${mal.mean}${mal.rank ? ` · #${mal.rank}` : ""}${mal.scored_by ? ` · ${compact(mal.scored_by)} ratings` : ""}`}
                  icon={{ source: Icon.Star, tintColor: mocha.blue }}
                />
              ) : null}
              {mal?.my ? (
                <List.Item.Detail.Metadata.Label
                  title="Your rating"
                  text={mal.my.score ? `★ ${mal.my.score}/10` : "not rated"}
                  icon={{ source: Icon.Star, tintColor: mocha.peach }}
                />
              ) : null}
              {mal?.my ? (
                <List.Item.Detail.Metadata.Label
                  title="Your list"
                  text={`${(mal.my.status ?? "").replace(/_/g, " ")} · ${mal.my.num_episodes_watched ?? 0}/${mal.episodes || "?"} eps`}
                  icon={{ source: Icon.Person, tintColor: mocha.peach }}
                />
              ) : null}
              {hasInfo && info.format ? (
                <List.Item.Detail.Metadata.Label
                  title="Format"
                  text={`${info.format}${info.episodes ? ` · ${info.episodes} eps` : ""}`}
                />
              ) : null}
              {hasInfo && info.status ? (
                <List.Item.Detail.Metadata.Label
                  title="Status"
                  text={info.status.replace(/_/g, " ")}
                />
              ) : null}
              {hasInfo && info.season ? (
                <List.Item.Detail.Metadata.Label
                  title="Season"
                  text={`${info.season} ${info.seasonYear ?? ""}`.trim()}
                />
              ) : null}
              {hasInfo && info.studios?.nodes?.[0] ? (
                <List.Item.Detail.Metadata.Label
                  title="Studio"
                  text={info.studios.nodes[0].name}
                />
              ) : null}
              {hasInfo && info.nextAiringEpisode ? (
                <List.Item.Detail.Metadata.Label
                  title="Next episode"
                  text={`#${info.nextAiringEpisode.episode} in ${Math.floor(info.nextAiringEpisode.timeUntilAiring / 3600)}h`}
                  icon={{ source: Icon.Clock, tintColor: mocha.peach }}
                />
              ) : null}
              {hasInfo && info.genres?.length ? (
                <List.Item.Detail.Metadata.TagList title="Genres">
                  {info.genres.map((g) => (
                    <List.Item.Detail.Metadata.TagList.Item
                      key={g}
                      text={g}
                      color={mocha.mauve}
                    />
                  ))}
                </List.Item.Detail.Metadata.TagList>
              ) : null}
              <List.Item.Detail.Metadata.Separator />
              <List.Item.Detail.Metadata.TagList title="Available">
                {r.sub ? (
                  <List.Item.Detail.Metadata.TagList.Item
                    text={`SUB ${r.sub}`}
                    color={mocha.blue}
                  />
                ) : null}
                {r.dub ? (
                  <List.Item.Detail.Metadata.TagList.Item
                    text={`DUB ${r.dub}`}
                    color={mocha.green}
                  />
                ) : null}
              </List.Item.Detail.Metadata.TagList>
            </List.Item.Detail.Metadata>
          }
        />
      }
      actions={
        <AnimeActions r={r} pb={pb} mal={mal} onMalChange={revalidateMal}>
          {children}
        </AnimeActions>
      }
    />
  );
}

export type Filter = "all" | "anime" | "cine" | "movie" | "series";

const FILTERS: { value: Filter; title: string; icon: Icon }[] = [
  { value: "all", title: "All", icon: Icon.MagnifyingGlass },
  { value: "anime", title: "Anime", icon: Icon.Stars },
  { value: "cine", title: "Movies & Series", icon: Icon.FilmStrip },
  { value: "movie", title: "Movies", icon: Icon.FilmStrip },
  { value: "series", title: "Series", icon: Icon.Monitor },
];

const keep = (f: Filter, r: Result) =>
  f === "all" ||
  (f === "cine" ? r.kind === "movie" || r.kind === "series" : r.kind === f);

/**
 * One search over anime, movies and series (ani --media all), filtered by the dropdown without searching again.
 * storeKey keeps each command's last filter apart.
 */
export function SearchView({
  initialQuery,
  initialFilter,
  storeKey,
}: {
  initialQuery: string;
  initialFilter: Filter;
  storeKey: string;
}) {
  const [text, setText] = useState(initialQuery);
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>(initialFilter);
  const pb = usePlayback();
  const query = text.trim();
  const { data, isLoading, error } = usePromise(
    (q: string) => aniJson<Result[]>(["--media", "all", "--search-json", q]),
    [query],
    {
      execute: query.length >= 2,
    },
  );
  // before you type: what is popular now and this year's releases (movies and series), streams for many of them
  // already found ahead of time by `ani --prewarm`
  const browsing = query.length < 2 && filter !== "anime";
  const { data: top, isLoading: topLoading } = usePromise(
    (f: string) =>
      aniJson<Result[]>([
        "--top-json",
        f === "movie" ? "movies" : f === "series" ? "series" : "all",
      ]),
    [filter],
    { execute: browsing },
  );
  const all = query.length >= 2 ? (data ?? []) : browsing ? (top ?? []) : [];
  const results = all.filter((r) => keep(filter, r));
  const what =
    FILTERS.find((f) => f.value === filter)?.title.toLowerCase() ?? "anything";
  // one setting for both search commands; the list (with its details pane) until you switch
  const { value: stored, setValue: setView } = useLocalStorage<View>(
    "searchView",
    "list",
  );
  const view: View = stored ?? "list";
  const cards = useCards(results, view === "grid");
  const viewActions = (
    <ViewActions view={view} setView={(v) => void setView(v)} />
  );
  const placeholder =
    filter === "all" ? "Search anime, movies and series…" : `Search ${what}…`;
  const emptyText = error
    ? {
        icon: Icon.ExclamationMark,
        title: "Search failed",
        description: error.message,
      }
    : query.length < 2 && results.length === 0 && !topLoading
      ? {
          icon: Icon.Video,
          title: "Search anime, movies & series",
          description:
            "Type at least two letters. The dropdown filters by kind, ⌘⇧L switches list and posters.",
        }
      : !isLoading && results.length === 0
        ? {
            icon: Icon.MagnifyingGlass,
            title: "No results",
            description: all.length
              ? `Nothing in ${what} for “${query}” (${all.length} in other kinds).`
              : `Nothing found for “${query}”.`,
          }
        : null;

  if (view === "grid") {
    // sections by kind, in the order they first come up in the results
    const KIND = { anime: "Anime", movie: "Movies", series: "Series" } as const;
    const kinds = [...new Set(results.map((r) => r.kind ?? "anime"))];
    return (
      <Grid
        isLoading={isLoading || (browsing && topLoading)}
        throttle
        filtering={false}
        columns={5}
        aspectRatio="2/3"
        fit={Grid.Fit.Fill}
        inset={Grid.Inset.Zero}
        searchText={text}
        onSearchTextChange={setText}
        onSelectionChange={setSelected}
        searchBarPlaceholder={placeholder}
        searchBarAccessory={
          <Grid.Dropdown
            tooltip="Show"
            storeValue
            id={storeKey}
            defaultValue={initialFilter}
            onChange={(v) => setFilter(v as Filter)}
          >
            {FILTERS.map((f) => (
              <Grid.Dropdown.Item
                key={f.value}
                value={f.value}
                title={f.title}
                icon={f.icon}
              />
            ))}
          </Grid.Dropdown>
        }
      >
        {emptyText ? (
          <Grid.EmptyView
            {...emptyText}
            actions={<ActionPanel>{viewActions}</ActionPanel>}
          />
        ) : null}
        {kinds.map((k) => (
          <Grid.Section key={k} title={KIND[k]}>
            {results
              .filter((r) => (r.kind ?? "anime") === k)
              .map((r) => (
                <PosterItem
                  key={r.id}
                  r={r}
                  selected={selected === r.id}
                  card={cards.get(r.id)}
                  pb={pb}
                >
                  {viewActions}
                </PosterItem>
              ))}
          </Grid.Section>
        ))}
      </Grid>
    );
  }

  return (
    <List
      isLoading={isLoading || (browsing && topLoading)}
      isShowingDetail={results.length > 0}
      throttle
      filtering={false}
      searchText={text}
      onSearchTextChange={setText}
      onSelectionChange={setSelected}
      searchBarPlaceholder={placeholder}
      searchBarAccessory={
        <List.Dropdown
          tooltip="Show"
          storeValue
          id={storeKey}
          defaultValue={initialFilter}
          onChange={(v) => setFilter(v as Filter)}
        >
          {FILTERS.map((f) => (
            <List.Dropdown.Item
              key={f.value}
              value={f.value}
              title={f.title}
              icon={f.icon}
            />
          ))}
        </List.Dropdown>
      }
    >
      {emptyText ? (
        <List.EmptyView
          {...emptyText}
          actions={<ActionPanel>{viewActions}</ActionPanel>}
        />
      ) : null}
      {results.map((r) =>
        r.kind === "movie" || r.kind === "series" ? (
          <CineItem
            key={r.id}
            r={r}
            selected={selected === r.id}
            quality={pb.quality}
          >
            {viewActions}
          </CineItem>
        ) : (
          <ResultItem key={r.id} r={r} selected={selected === r.id} pb={pb}>
            {viewActions}
          </ResultItem>
        ),
      )}
    </List>
  );
}

export default function Command(
  props: LaunchProps<{ arguments: { query?: string } }>,
) {
  // `ani -R <query>` opens this command with the query prefilled
  return (
    <SearchView
      initialQuery={props.arguments?.query ?? props.fallbackText ?? ""}
      initialFilter="all"
      storeKey="searchFilter"
    />
  );
}
