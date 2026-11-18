import {
  Action,
  ActionPanel,
  Grid,
  Icon,
  List,
  Toast,
  closeMainWindow,
  showHUD,
  showToast,
} from "@raycast/api";
import { useLocalStorage } from "@raycast/utils";
import {
  PlayOptions,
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
