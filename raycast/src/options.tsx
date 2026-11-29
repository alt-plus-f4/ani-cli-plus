import {
  Action,
  ActionPanel,
  Grid,
  Icon,
  List,
  Toast,
  closeMainWindow,
  showHUD,
  showInFinder,
  showToast,
} from "@raycast/api";
import { mkdirSync } from "node:fs";
import { useLocalStorage } from "@raycast/utils";
import {
  PlayOptions,
  download,
  downloadDir,
  isCine,
  mocha,
  play,
  preferences,
  readStatus,
} from "./lib";

export const QUALITIES = ["best", "1080", "720", "480", "360"];
type Audio = "sub" | "dub";

const qualityName = (q: string) => (q === "best" ? "Best quality" : `${q}p`);

/** Audio + quality choice shared by every view, remembered between launches. */
export function usePlayback() {
  const { value, setValue } = useLocalStorage<string>(
    "playback",
    `${preferences().audio ?? "sub"}|best`,
  );
  const [audio, quality] = (
    value ?? `${preferences().audio ?? "sub"}|best`
  ).split("|") as [Audio, string];
  return { audio, quality: quality ?? "best", setValue };
}

/** Search bar dropdown that sets the default audio track and quality. grid = for a Grid's search bar. */
export function PlaybackDropdown(
  pb: ReturnType<typeof usePlayback> & { grid?: boolean },
) {
  const D = pb.grid ? Grid.Dropdown : List.Dropdown;
  return (
    <D
      tooltip="Audio & quality"
      value={`${pb.audio}|${pb.quality}`}
      onChange={(v) => void pb.setValue(v)}
    >
      {(["sub", "dub"] as Audio[]).map((a) => (
        <D.Section key={a} title={a === "sub" ? "Subbed" : "Dubbed"}>
          {QUALITIES.map((q) => (
            <D.Item
              key={`${a}|${q}`}
              value={`${a}|${q}`}
              title={`${a === "sub" ? "Sub" : "Dub"} · ${qualityName(q)}`}
            />
          ))}
        </D.Section>
      ))}
    </D>
  );
}

const STEPS: Record<string, string> = {
  "loading the episode list": "Loading the episode list…",
  "finding a stream": "Finding a stream…",
  "starting the player": "Starting the player…",
};

/**
 * Starts playback and keeps an animated toast up while ani loads the episode, so it is obvious something is happening.
 * The window closes once the player has been launched; failures stay on screen.
 */
export async function startPlayback(
  id: string,
  title: string,
  episode: string | undefined,
  opts: PlayOptions,
  label?: string,
) {
  const statusFile = play(id, title, episode, opts);
  const what = label ?? `${title}${episode ? ` · episode ${episode}` : ""}`;
  const toast = await showToast({
    style: Toast.Style.Animated,
    title: "Starting…",
    message: what,
  });
  const started = Date.now();
  let seen = "";
  let changed = started;
  while (Date.now() - started < 90_000) {
    await new Promise((r) => setTimeout(r, 250));
    const last = readStatus(statusFile).pop();
    if (!last) continue;
    if (last !== seen) {
      seen = last;
      changed = Date.now();
    }
    // ani logs retries as errors too, so an error only counts once nothing new has followed it for a few seconds
    if (last.startsWith("error:")) {
      toast.title = "Retrying…";
      if (Date.now() - changed < 5000) continue;
      toast.style = Toast.Style.Failure;
      toast.title = "Could not start the episode";
      toast.message = last.replace(/^error:\s*/, "");
      return;
    }
    if (last === "playing") {
      const how = isCine(id)
        ? qualityName(opts.quality ?? "best")
        : `${opts.audio === "dub" ? "dub" : "sub"} · ${qualityName(opts.quality ?? "best")}`;
      toast.style = Toast.Style.Success;
      toast.title = "Playing";
      await showHUD(`▶ ${what} (${how})`);
      await closeMainWindow();
      return;
    }
    toast.title = STEPS[last] ?? last;
  }
  toast.style = Toast.Style.Failure;
  toast.title = "Still loading after 90 seconds";
  toast.message =
    "The stream may be slow or unavailable. Try another quality or sub/dub.";
}

/** "Play in <quality>" for movies & series (they have no sub/dub choice). label = what the toast calls it. */
export function PlayQualityActions({
  id,
  title,
  episode,
  label,
}: {
  id: string;
  title: string;
  episode?: string;
  label?: string;
}) {
  return (
    <ActionPanel.Submenu
      title="Play in…"
      icon={{ source: Icon.Video, tintColor: mocha.blue }}
      shortcut={{ modifiers: ["cmd"], key: "s" }}
    >
      {QUALITIES.map((q) => (
        <Action
          key={q}
          title={qualityName(q)}
          onAction={() =>
            startPlayback(id, title, episode, { quality: q }, label)
          }
        />
      ))}
    </ActionPanel.Submenu>
  );
}

/** "Play as sub/dub in <quality>" submenus for one anime (and optionally one episode). */
export function PlayAsActions({
  id,
  title,
  episode,
}: {
  id: string;
  title: string;
  episode?: string;
}) {
  return (
    <>
      {(["sub", "dub"] as Audio[]).map((a) => (
        <ActionPanel.Submenu
          key={a}
          title={`Play ${a === "sub" ? "Subbed" : "Dubbed"} in…`}
          icon={{
            source: a === "sub" ? Icon.Text : Icon.Microphone,
            tintColor: a === "sub" ? mocha.blue : mocha.green,
          }}
          shortcut={{ modifiers: ["cmd"], key: a === "sub" ? "s" : "d" }}
        >
          {QUALITIES.map((q) => (
            <Action
              key={q}
              title={qualityName(q)}
              onAction={() =>
                startPlayback(id, title, episode, { audio: a, quality: q })
              }
            />
          ))}
        </ActionPanel.Submenu>
      ))}
    </>
  );
}

/**
 * Starts a download and follows it until the stream is found. The download itself runs on in the background (Raycast
 * can close) and ani sends a notification when it is done; failures before that stay on screen.
 */
export async function startDownload(
  id: string,
  title: string,
  episodes: string,
  opts: PlayOptions,
  label: string,
) {
  const statusFile = download(id, title, episodes, opts);
  const toast = await showToast({
    style: Toast.Style.Animated,
    title: "Preparing download…",
    message: label,
  });
  const started = Date.now();
  let seen = "";
  let changed = started;
  while (Date.now() - started < 90_000) {
    await new Promise((r) => setTimeout(r, 250));
    const last = readStatus(statusFile).pop();
    if (!last) continue;
    if (last !== seen) {
      seen = last;
      changed = Date.now();
    }
    if (last.startsWith("error:")) {
      if (Date.now() - changed < 5000) continue;
      toast.style = Toast.Style.Failure;
      toast.title = "Download failed";
      toast.message = last.replace(/^error:\s*/, "");
      return;
    }
    if (last.startsWith("downloaded")) {
      toast.style = Toast.Style.Success;
      toast.title = "Downloaded";
      toast.message = last.replace(/^downloaded\s*/, "");
      return;
    }
    if (last.startsWith("downloading") || last.startsWith("progress")) {
      toast.style = Toast.Style.Success;
      toast.title = "Downloading in the background";
      toast.message = `${label} · you'll get a notification when it's done`;
      toast.primaryAction = {
        title: "Show in Finder",
        onAction: () => openDownloads(),
      };
      return;
    }
    toast.title = STEPS[last] ?? last;
  }
  toast.style = Toast.Style.Failure;
  toast.title = "No stream after 90 seconds";
  toast.message = "Try another quality or sub/dub.";
}

export async function openDownloads() {
  const dir = downloadDir();
  mkdirSync(dir, { recursive: true });
  await showInFinder(dir);
}

/**
 * The download actions for one title. episode = the selected episode (or "1" for a movie); season = the episodes of
 * its season, for series. Anime and series also get "from here to the end" and "all episodes".
 */
export function DownloadActions({
  id,
  title,
  episode,
  episodeLabel,
  season,
  opts,
  movie,
}: {
  id: string;
  title: string;
  episode?: string;
  episodeLabel?: string;
  season?: { name: string; episodes: string[] };
  opts: PlayOptions;
  movie?: boolean;
}) {
  const dl = (eps: string, label: string) =>
    startDownload(id, title, eps, opts, label);
  if (movie)
    return (
      <ActionPanel.Section title="Download">
        <Action
          title="Download Movie"
          icon={{ source: Icon.Download, tintColor: mocha.teal }}
          shortcut={{ modifiers: ["cmd", "opt"], key: "d" }}
          onAction={() => dl("1", title)}
        />
        <Action
          title="Show Downloads in Finder"
          icon={Icon.Finder}
          onAction={openDownloads}
        />
      </ActionPanel.Section>
    );
  return (
    <ActionPanel.Section title="Download">
      {episode ? (
        <Action
          title={`Download ${episodeLabel ?? `Episode ${episode}`}`}
          icon={{ source: Icon.Download, tintColor: mocha.teal }}
          shortcut={{ modifiers: ["cmd", "opt"], key: "d" }}
          onAction={() =>
            dl(episode, `${title} · ${episodeLabel ?? `episode ${episode}`}`)
          }
        />
      ) : null}
      <ActionPanel.Submenu
        title="Download Several…"
        icon={{ source: Icon.Layers, tintColor: mocha.teal }}
        shortcut={{ modifiers: ["cmd", "opt", "shift"], key: "d" }}
      >
        {episode ? (
          <Action
            title={`From ${episodeLabel ?? `Episode ${episode}`} to the Last`}
            onAction={() =>
              dl(
                `${episode} -1`,
                `${title} · from ${episodeLabel ?? `episode ${episode}`}`,
              )
            }
          />
        ) : null}
        {season && season.episodes.length > 1 ? (
          <Action
            title={`All of ${season.name}`}
            onAction={() =>
              dl(season.episodes.join(","), `${title} · ${season.name}`)
            }
          />
        ) : null}
        <Action
          title="All Episodes"
          onAction={() => dl("all", `${title} · all episodes`)}
        />
      </ActionPanel.Submenu>
      <Action
        title="Show Downloads in Finder"
        icon={Icon.Finder}
        onAction={openDownloads}
      />
    </ActionPanel.Section>
  );
}
