import {
  Action,
  ActionPanel,
  Icon,
  Image,
  List,
  Toast,
  showToast,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { EpisodeList } from "./episodes";
import { HistoryItem, MalInfo, aniJson, isCine, isMovie, mocha } from "./lib";
import { RateAction } from "./review";
import {
  PlayAsActions,
  PlayQualityActions,
  PlaybackDropdown,
  startPlayback,
  usePlayback,
} from "./options";

export default function Command() {
  const { data, isLoading, error, revalidate } = usePromise(
    () => aniJson<HistoryItem[]>(["--history-json"]),
    [],
  );
  const pb = usePlayback();

  /** Fixes the record: watched somewhere else (skip ahead) or marked watched although you never saw it (step back). */
  const fix = async (h: HistoryItem, episode: string, undo: boolean) => {
    const toast = await showToast({
      style: Toast.Style.Animated,
      title: "Updating…",
    });
    try {
      const mal = isCine(h.id)
        ? null
        : await aniJson<MalInfo | null>([
            "--fresh",
            "--mal-json",
            h.title,
          ]).catch(() => null);
      await aniJson([
        "--mark",
        h.id,
        "-e",
        episode,
        ...(undo ? ["--unmark"] : ["--upto"]),
        ...(mal?.id ? ["--mal-id", String(mal.id)] : []),
      ]);
      toast.style = Toast.Style.Success;
      toast.title = undo
        ? `Episode ${episode} is no longer marked watched`
        : `Marked up to episode ${episode} as watched`;
      revalidate();
    } catch (e) {
      toast.style = Toast.Style.Failure;
      toast.title = "Update failed";
      toast.message = e instanceof Error ? e.message : String(e);
    }
  };

  return (
    <List
      isLoading={isLoading}
      searchBarPlaceholder="Filter what you are watching…"
      searchBarAccessory={<PlaybackDropdown {...pb} />}
    >
      {error ? (
        <List.EmptyView
          icon={Icon.ExclamationMark}
          title="Could not load history"
          description={error.message}
        />
      ) : !isLoading && (data ?? []).length === 0 ? (
        <List.EmptyView
          icon={Icon.Video}
          title="Nothing to continue"
          description="Watch something first, or you are all caught up."
        />
      ) : null}
      {(data ?? []).map((h) => {
        const movie = isMovie(h.id);
        const cine = isCine(h.id);
        // what comes next: "ep 64", "S2E3" or a movie to resume
        const resuming = h.hint.includes("resume at");
        const nextName = movie
          ? "Movie"
          : cine
            ? (h.label ?? `episode ${h.next}`).replace(/ · resume at .*$/, "")
            : `Episode ${h.next}`;
        const label = cine
          ? `${h.title}${movie ? "" : ` · ${h.label ?? ""}`}`
          : undefined;
        return (
          <List.Item
            key={h.id}
            title={h.title}
            icon={
              h.poster
                ? { source: h.poster, mask: Image.Mask.RoundedRectangle }
                : Icon.Video
            }
            accessories={
              movie
                ? [
                    { tag: { value: "movie", color: mocha.peach } },
                    { text: h.hint.replace(/^movie · /, "") },
                  ]
                : cine
                  ? [
                      {
                        tag: {
                          value: `next: ${h.label ?? h.next}`,
                          color: mocha.mauve,
                        },
                      },
                    ]
                  : [
                      {
                        tag: {
                          value: `next: ep ${h.next}`,
                          color: mocha.mauve,
                        },
                      },
                      { text: h.hint.replace(/^next: ep \S+\s*(· )?/, "") },
                    ]
            }
            actions={
              <ActionPanel>
                <Action
                  title={
                    movie
                      ? h.hint.includes("resume")
                        ? "Resume Movie"
                        : "Play Movie"
                      : `${resuming ? "Resume" : "Play"} ${nextName}`
                  }
                  icon={Icon.Play}
                  onAction={() =>
                    startPlayback(
                      h.id,
                      h.title,
                      h.next,
                      { audio: pb.audio, quality: pb.quality },
                      label,
                    )
                  }
                />
                {movie ? null : (
                  <Action.Push
                    title="Choose Episode"
                    icon={Icon.List}
                    shortcut={{ modifiers: ["cmd"], key: "e" }}
                    target={<EpisodeList id={h.id} title={h.title} />}
                  />
                )}
                <Action
                  title={
                    movie
                      ? "I Already Watched It Elsewhere"
                      : `I Already Watched ${nextName} Elsewhere`
                  }
                  icon={{ source: Icon.CheckCircle, tintColor: mocha.green }}
                  shortcut={{ modifiers: ["cmd", "opt"], key: "w" }}
                  onAction={() => fix(h, h.next, false)}
                />
                {h.watched && h.watched !== "0" && !movie ? (
                  <Action
                    title={
                      cine
                        ? "The Last Episode Was Not Actually Watched"
                        : `Episode ${h.watched} Was Not Actually Watched`
                    }
                    icon={{ source: Icon.XMarkCircle, tintColor: mocha.red }}
                    shortcut={{ modifiers: ["cmd", "shift"], key: "w" }}
                    onAction={() => fix(h, h.watched as string, true)}
                  />
                ) : null}
                <RateAction target={{ id: h.id, title: h.title }} />
                {cine ? (
                  <PlayQualityActions
                    id={h.id}
                    title={h.title}
                    episode={h.next}
                    label={label}
                  />
                ) : (
                  <PlayAsActions id={h.id} title={h.title} episode={h.next} />
                )}
              </ActionPanel>
            }
          />
        );
      })}
    </List>
  );
}
