import {
  Action,
  ActionPanel,
  Icon,
  Image,
  LaunchProps,
  List,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { useState } from "react";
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
import { CineItem } from "./movies";
import {
  DownloadActions,
  PlayAsActions,
  startPlayback,
  usePlayback,
} from "./options";

function ResultItem({
  r,
  selected,
  pb,
}: {
  r: Result;
  selected: boolean;
  pb: ReturnType<typeof usePlayback>;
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
          <MalStatusActions
            malId={mal?.id}
            title={r.title}
            status={mal?.my?.status}
            onDone={revalidateMal}
          />
        </ActionPanel>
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
  const all = query.length >= 2 ? (data ?? []) : [];
  const results = all.filter((r) => keep(filter, r));
  const what =
    FILTERS.find((f) => f.value === filter)?.title.toLowerCase() ?? "anything";

  return (
    <List
      isLoading={isLoading}
      isShowingDetail={results.length > 0}
      throttle
      filtering={false}
      searchText={text}
      onSearchTextChange={setText}
      onSelectionChange={setSelected}
      searchBarPlaceholder={
        filter === "all"
          ? "Search anime, movies and series…"
          : `Search ${what}…`
      }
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
      {error ? (
        <List.EmptyView
          icon={Icon.ExclamationMark}
          title="Search failed"
          description={error.message}
        />
      ) : query.length < 2 ? (
        <List.EmptyView
          icon={Icon.Video}
          title="Search anime, movies & series"
          description="Type at least two letters. The dropdown filters by kind."
        />
      ) : !isLoading && results.length === 0 ? (
        <List.EmptyView
          icon={Icon.MagnifyingGlass}
          title="No results"
          description={
            all.length
              ? `Nothing in ${what} for “${query}” (${all.length} in other kinds).`
              : `Nothing found for “${query}”.`
          }
        />
      ) : null}
      {results.map((r) =>
        r.kind === "movie" || r.kind === "series" ? (
          <CineItem
            key={r.id}
            r={r}
            selected={selected === r.id}
            quality={pb.quality}
          />
        ) : (
          <ResultItem key={r.id} r={r} selected={selected === r.id} pb={pb} />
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
