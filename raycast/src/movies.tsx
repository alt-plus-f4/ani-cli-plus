import {
  Action,
  ActionPanel,
  Icon,
  Image,
  LaunchProps,
  List,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { ReactNode } from "react";
import { EpisodeList } from "./episodes";
import {
  CineInfo,
  Result,
  aniJson,
  compact,
  isMovie,
  mocha,
  stars,
} from "./lib";
import { DownloadActions, PlayQualityActions, startPlayback } from "./options";
import { RateAction } from "./review";
import { SearchView } from "./search";

export function CineItem({
  r,
  selected,
  quality,
  children,
}: {
  r: Result;
  selected: boolean;
  quality: string;
  /** extra actions at the end (the search view's list/grid switch) */
  children?: ReactNode;
}) {
  // details + Letterboxd rating, only for the highlighted result (cached by ani for a day)
  const { data: info } = usePromise(
    (id: string) => aniJson<CineInfo>(["--cine-json", id]),
    [r.id],
    { execute: selected },
  );
  const movie = isMovie(r.id);
  const lb = info?.letterboxd;
  const imdb = r.id.replace(/^(mv|tv)-/, "");
  const markdown = `${r.poster ? `![](${r.poster}?raycast-height=320)\n\n` : ""}## ${r.title}${info?.year ? ` (${info.year})` : ""}\n\n${info?.description ?? r.desc ?? ""}`;

  return (
    <List.Item
      id={r.id}
      title={r.title}
      subtitle={r.hint?.replace(/^(movie|series)( · )?/, "")}
      icon={
        r.poster
          ? { source: r.poster, mask: Image.Mask.RoundedRectangle }
          : movie
            ? Icon.FilmStrip
            : Icon.Monitor
      }
      accessories={[
        {
          tag: {
            value: movie ? "movie" : "series",
            color: movie ? mocha.peach : mocha.blue,
          },
        },
      ]}
      detail={
        <List.Item.Detail
          markdown={markdown}
          metadata={
            <List.Item.Detail.Metadata>
              {lb?.rating != null ? (
                <List.Item.Detail.Metadata.Link
                  title="Letterboxd"
                  text={`★ ${lb.rating.toFixed(1)} / 5${lb.count ? ` · ${compact(lb.count)} ratings` : ""}`}
                  target={lb.url ?? `https://letterboxd.com/imdb/${imdb}/`}
                />
              ) : null}
              {lb?.me?.watched ? (
                <List.Item.Detail.Metadata.Label
                  title="You"
                  text={`${lb.me.rating ? `${stars(lb.me.rating)} · ` : ""}watched ${lb.me.watched}${lb.me.rewatch ? " (rewatch)" : ""}${lb.me.liked ? " ♥" : ""}`}
                  icon={{ source: Icon.Person, tintColor: mocha.green }}
                />
              ) : null}
              {lb?.me?.watchlist ? (
                <List.Item.Detail.Metadata.Label
                  title="Watchlist"
                  text="On your Letterboxd watchlist"
                  icon={{ source: Icon.Bookmark, tintColor: mocha.green }}
                />
              ) : null}
              {info?.imdbRating ? (
                <List.Item.Detail.Metadata.Label
                  title="IMDb"
                  text={`★ ${info.imdbRating} / 10`}
                  icon={{ source: Icon.Star, tintColor: mocha.yellow }}
                />
              ) : null}
              {info?.year ? (
                <List.Item.Detail.Metadata.Label
                  title="Year"
                  text={String(info.year)}
                />
              ) : null}
              {info?.runtime ? (
                <List.Item.Detail.Metadata.Label
                  title="Runtime"
                  text={info.runtime}
                />
              ) : null}
              {!movie && info?.seasons ? (
                <List.Item.Detail.Metadata.Label
                  title="Seasons"
                  text={`${info.seasons} · ${info.episodes ?? "?"} episodes`}
                />
              ) : null}
              {info?.genres?.length ? (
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
              {info?.director?.length ? (
                <List.Item.Detail.Metadata.Label
                  title="Director"
                  text={info.director.join(", ")}
                />
              ) : null}
              {info?.cast?.length ? (
                <List.Item.Detail.Metadata.Label
                  title="Cast"
                  text={info.cast.slice(0, 4).join(", ")}
                />
              ) : null}
              {info?.awards ? (
                <List.Item.Detail.Metadata.Label
                  title="Awards"
                  text={info.awards}
                />
              ) : null}
            </List.Item.Detail.Metadata>
          }
        />
      }
      actions={
        <CineActions r={r} quality={quality} lbUrl={lb?.url}>
          {children}
        </CineActions>
      }
    />
  );
}

/** a movie's or series' actions, shared by the list and the poster grid */
export function CineActions({
  r,
  quality,
  lbUrl,
  children,
}: {
  r: Result;
  quality: string;
  lbUrl?: string;
  children?: ReactNode;
}) {
  const movie = isMovie(r.id);
  const imdb = r.id.replace(/^(mv|tv)-/, "");
  return (
    <ActionPanel>
      {movie ? (
        <>
          <Action
            title="Play Movie"
            icon={Icon.Play}
            onAction={() =>
              startPlayback(r.id, r.title, "1", { quality }, r.title)
            }
          />
          <PlayQualityActions
            id={r.id}
            title={r.title}
            episode="1"
            label={r.title}
          />
        </>
      ) : (
        <>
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
              startPlayback(r.id, r.title, undefined, { quality }, r.title)
            }
          />
        </>
      )}
      <DownloadActions
        id={r.id}
        title={r.title}
        movie={movie}
        opts={{ quality }}
      />
      <ActionPanel.Section>
        <RateAction target={{ id: r.id, title: r.title }} />
        {movie ? (
          <Action.OpenInBrowser
            title="Open on Letterboxd"
            url={lbUrl ?? `https://letterboxd.com/imdb/${imdb}/`}
            shortcut={{ modifiers: ["cmd"], key: "l" }}
          />
        ) : null}
        <Action.OpenInBrowser
          title="Open on IMDb"
          url={`https://www.imdb.com/title/${imdb}/`}
          shortcut={{ modifiers: ["cmd"], key: "i" }}
        />
      </ActionPanel.Section>
      {children}
    </ActionPanel>
  );
}

export default function Command(
  props: LaunchProps<{ arguments: { query?: string } }>,
) {
  return (
    <SearchView
      initialQuery={props.arguments?.query ?? props.fallbackText ?? ""}
      initialFilter="cine"
      storeKey="moviesFilter"
    />
  );
}
