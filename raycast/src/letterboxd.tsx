import {
  Action,
  ActionPanel,
  Icon,
  Image,
  List,
  Toast,
  openExtensionPreferences,
  showToast,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { useState } from "react";
import {
  LetterboxdLists,
  aniJson,
  aniText,
  mocha,
  preferences,
  stars,
} from "./lib";
import { startPlayback, usePlayback } from "./options";

type Show = "all" | "diary" | "watchlist";

/** Finds the film's IMDb id through its Letterboxd page, then plays it like any movie. */
async function playFilm(slug: string, title: string, quality: string) {
  const toast = await showToast({
    style: Toast.Style.Animated,
    title: "Finding the film…",
    message: title,
  });
  try {
    const id = await aniText(["--letterboxd-resolve", slug]);
    toast.hide();
    await startPlayback(id, title, "1", { quality }, title);
  } catch (e) {
    toast.style = Toast.Style.Failure;
    toast.title = "Could not find the film";
    toast.message = e instanceof Error ? e.message : String(e);
  }
}

function FilmActions({
  slug,
  title,
  quality,
}: {
  slug: string;
  title: string;
  quality: string;
}) {
  return (
    <ActionPanel>
      <Action
        title="Play Movie"
        icon={Icon.Play}
        onAction={() => playFilm(slug, title, quality)}
      />
      <Action.OpenInBrowser
        title="Open on Letterboxd"
        url={`https://letterboxd.com/film/${slug}/`}
        shortcut={{ modifiers: ["cmd"], key: "l" }}
      />
      <Action
        title="Letterboxd Username…"
        icon={Icon.Gear}
        onAction={openExtensionPreferences}
      />
    </ActionPanel>
  );
}

export default function Command() {
  const user = preferences().letterboxdUser?.trim();
  const pb = usePlayback();
  const [show, setShow] = useState<Show>("all");
  const { data, isLoading, error } = usePromise(
    () => aniJson<LetterboxdLists>(["--letterboxd-json"]),
    [],
    { execute: !!user },
  );

  if (!user) {
    return (
      <List>
        <List.EmptyView
          icon={Icon.Person}
          title="Set your Letterboxd username"
          description="Your diary and watchlist are read from your public Letterboxd profile, no password needed."
          actions={
            <ActionPanel>
              <Action
                title="Open Preferences"
                icon={Icon.Gear}
                onAction={openExtensionPreferences}
              />
            </ActionPanel>
          }
        />
      </List>
    );
  }

  const diary = data?.diary ?? [];
  const watchlist = data?.watchlist ?? [];
  return (
    <List
      isLoading={isLoading}
      navigationTitle={`${user} on Letterboxd`}
      searchBarPlaceholder="Filter your diary and watchlist…"
      searchBarAccessory={
        <List.Dropdown
          tooltip="Show"
          storeValue
          id="letterboxdShow"
          onChange={(v) => setShow(v as Show)}
        >
          <List.Dropdown.Item
            value="all"
            title="Diary & Watchlist"
            icon={Icon.List}
          />
          <List.Dropdown.Item
            value="diary"
            title="Diary"
            icon={Icon.Calendar}
          />
          <List.Dropdown.Item
            value="watchlist"
            title="Watchlist"
            icon={Icon.Bookmark}
          />
        </List.Dropdown>
      }
    >
      {error ? (
        <List.EmptyView
          icon={Icon.ExclamationMark}
          title="Could not load Letterboxd"
          description={error.message}
        />
      ) : null}
      {show !== "watchlist" ? (
        <List.Section
          title="Diary"
          subtitle={diary.length ? `latest ${diary.length}` : undefined}
        >
          {diary.map((d, i) => (
            <List.Item
              key={`${d.slug}-${d.watched}-${i}`}
              title={d.title}
              subtitle={d.year}
              icon={
                d.poster
                  ? { source: d.poster, mask: Image.Mask.RoundedRectangle }
                  : Icon.FilmStrip
              }
              keywords={[d.year, "diary"]}
              accessories={[
                ...(d.liked
                  ? [{ icon: { source: Icon.Heart, tintColor: mocha.red } }]
                  : []),
                ...(d.rewatch
                  ? [{ tag: { value: "rewatch", color: mocha.overlay } }]
                  : []),
                ...(d.rating
                  ? [{ tag: { value: stars(d.rating), color: mocha.green } }]
                  : []),
                { date: new Date(d.watched), tooltip: `Watched ${d.watched}` },
              ]}
              actions={
                <FilmActions
                  slug={d.slug}
                  title={d.title}
                  quality={pb.quality}
                />
              }
            />
          ))}
        </List.Section>
      ) : null}
      {show !== "diary" ? (
        <List.Section
          title="Watchlist"
          subtitle={watchlist.length ? `${watchlist.length} films` : undefined}
        >
          {watchlist.map((w) => (
            <List.Item
              key={w.slug}
              title={w.title}
              subtitle={w.year}
              icon={{ source: Icon.Bookmark, tintColor: mocha.green }}
              keywords={[w.year, "watchlist"]}
              actions={
                <FilmActions
                  slug={w.slug}
                  title={w.title}
                  quality={pb.quality}
                />
              }
            />
          ))}
        </List.Section>
      ) : null}
    </List>
  );
}
