import { Action, ActionPanel, Color, Icon, Image, LaunchType, List, Toast, launchCommand, showToast } from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { useState } from "react";
import { MalEntry, aniJson, mocha } from "./lib";
import { MalStatusActions } from "./mal-actions";

const STATUS: Record<string, { label: string; color: string }> = {
  watching: { label: "Watching", color: mocha.blue },
  completed: { label: "Completed", color: mocha.green },
  on_hold: { label: "On hold", color: mocha.yellow },
  dropped: { label: "Dropped", color: mocha.red },
  plan_to_watch: { label: "Plan to watch", color: mocha.overlay },
};

const VIEWS: { value: string; title: string }[] = [
  { value: "rating|all", title: "All · by my rating" },
  { value: "rating|completed", title: "Completed · by my rating" },
  { value: "rating|watching", title: "Watching · by my rating" },
  { value: "rating|on_hold", title: "On hold · by my rating" },
  { value: "rating|dropped", title: "Dropped · by my rating" },
  { value: "rating|plan_to_watch", title: "Plan to watch" },
  { value: "updated|all", title: "Recently updated" },
];

export default function Command() {
  const [view, setView] = useState("rating|all");
  const [showDetail, setShowDetail] = useState(false);
  const [mode, status] = view.split("|");
  const { data, isLoading, error, revalidate } = usePromise((s: string) => aniJson<MalEntry[]>(["--fresh", "--mal-list-json", s]), [status]);

  const entries = [...(data ?? [])].sort((a, b) =>
    mode === "rating" ? b.score - a.score || a.title.localeCompare(b.title) : (b.updated ?? "").localeCompare(a.updated ?? ""),
  );

  // group by rating (10 … 1, unrated) or show one flat list when sorted by update
  const groups: { title: string; items: MalEntry[] }[] = [];
  if (mode === "rating") {
    for (const e of entries) {
      const title = e.score ? `★ ${e.score}` : "Unrated";
      const g = groups[groups.length - 1];
      if (g && g.title === title) g.items.push(e);
      else groups.push({ title, items: [e] });
    }
  } else if (entries.length) {
    groups.push({ title: "Recently updated", items: entries });
  }

  const rate = async (e: MalEntry, score: number) => {
    const toast = await showToast({ style: Toast.Style.Animated, title: "Updating…" });
    try {
      await aniJson<unknown>(["--mal-rate", String(e.id), String(score)]);
      toast.style = Toast.Style.Success;
      toast.title = score ? `Rated ${e.title} ${score}/10` : "Rating removed";
      revalidate();
    } catch (err) {
      toast.style = Toast.Style.Failure;
      toast.title = "Could not rate";
      toast.message = err instanceof Error ? err.message : String(err);
    }
  };

  return (
    <List
      isLoading={isLoading}
      isShowingDetail={showDetail}
      searchBarPlaceholder="Filter your list…"
      searchBarAccessory={
        <List.Dropdown tooltip="View" value={view} onChange={setView}>
          {VIEWS.map((v) => (
            <List.Dropdown.Item key={v.value} value={v.value} title={v.title} />
          ))}
        </List.Dropdown>
      }
    >
      {error ? (
        <List.EmptyView icon={Icon.ExclamationMark} title="Could not load your MAL list" description={`${error.message}\nLog in with: ani --mal-login`} />
      ) : !isLoading && entries.length === 0 ? (
        <List.EmptyView icon={Icon.Video} title="Nothing here" description="No entries with this status." />
      ) : null}
      {groups.map((g) => (
        <List.Section key={g.title} title={g.title} subtitle={`${g.items.length}`}>
          {g.items.map((e) => {
            const st = STATUS[e.status] ?? { label: e.status, color: mocha.overlay };
            return (
              <List.Item
                key={e.id}
                title={e.title}
                subtitle={showDetail ? undefined : `${e.watched}/${e.episodes || "?"} eps`}
                keywords={[e.status, st.label, e.score ? `${e.score}` : "unrated"]}
                icon={e.poster ? { source: e.poster, mask: Image.Mask.RoundedRectangle } : Icon.Video}
                accessories={[
                  e.mean != null ? { text: { value: `MAL ${e.mean}`, color: Color.SecondaryText } } : {},
                  { tag: { value: st.label, color: st.color } },
                  e.score ? { tag: { value: `★ ${e.score}`, color: mocha.peach } } : { tag: { value: "unrated", color: mocha.overlay } },
                ]}
                detail={
                  <List.Item.Detail
                    markdown={`${e.poster ? `![](${e.poster})\n\n` : ""}## ${e.title}${
                      e.comments ? `\n\n**Your comment**\n\n${e.comments.split("\n").map((l) => `> ${l}`).join("\n")}` : ""
                    }`}
                    metadata={
                      <List.Item.Detail.Metadata>
                        <List.Item.Detail.Metadata.Label
                          title="Your rating"
                          text={e.score ? `★ ${e.score}/10` : "not rated"}
                          icon={{ source: Icon.Star, tintColor: mocha.peach }}
                        />
                        <List.Item.Detail.Metadata.TagList title="Status">
                          <List.Item.Detail.Metadata.TagList.Item text={st.label} color={st.color} />
                        </List.Item.Detail.Metadata.TagList>
                        <List.Item.Detail.Metadata.Label title="Progress" text={`${e.watched}/${e.episodes || "?"} episodes`} />
                        {e.mean != null ? <List.Item.Detail.Metadata.Label title="MAL score" text={`★ ${e.mean}`} icon={{ source: Icon.Star, tintColor: mocha.blue }} /> : null}
                        {e.updated ? <List.Item.Detail.Metadata.Label title="Updated" text={new Date(e.updated).toLocaleDateString()} /> : null}
                      </List.Item.Detail.Metadata>
                    }
                  />
                }
                actions={
                  <ActionPanel>
                    <Action
                      title="Choose Episode"
                      icon={Icon.List}
                      onAction={() =>
                        launchCommand({ name: "search", type: LaunchType.UserInitiated, arguments: { query: e.title } })
                      }
                    />
                    <Action title={showDetail ? "Hide Details" : "Show Details"} icon={Icon.Sidebar} shortcut={{ modifiers: ["cmd"], key: "i" }} onAction={() => setShowDetail((v) => !v)} />
                    <MalStatusActions malId={e.id} title={e.title} status={e.status} onDone={revalidate} />
                    <ActionPanel.Submenu title="Rate on MAL…" icon={{ source: Icon.Star, tintColor: mocha.yellow }} shortcut={{ modifiers: ["cmd"], key: "r" }}>
                      {[10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map((n) => (
                        <Action key={n} title={`${n} / 10`} onAction={() => rate(e, n)} />
                      ))}
                      <Action title="Remove Rating" icon={Icon.XMarkCircle} onAction={() => rate(e, 0)} />
                    </ActionPanel.Submenu>
                    <Action.OpenInBrowser title="Open on MyAnimeList" url={`https://myanimelist.net/anime/${e.id}`} shortcut={{ modifiers: ["cmd"], key: "o" }} />
                    <Action title="Refresh" icon={Icon.ArrowClockwise} shortcut={{ modifiers: ["cmd"], key: "u" }} onAction={revalidate} />
                  </ActionPanel>
                }
              />
            );
          })}
        </List.Section>
      ))}
    </List>
  );
}
