import { Action, ActionPanel, Icon, Toast, showToast } from "@raycast/api";
import { aniJson, mocha } from "./lib";

export const MAL_STATUSES: { value: string; title: string; icon: Icon; color: string }[] = [
  { value: "plan_to_watch", title: "Plan to Watch", icon: Icon.Bookmark, color: mocha.overlay },
  { value: "watching", title: "Watching", icon: Icon.Play, color: mocha.blue },
  { value: "completed", title: "Completed", icon: Icon.CheckCircle, color: mocha.green },
  { value: "on_hold", title: "On Hold", icon: Icon.Pause, color: mocha.yellow },
  { value: "dropped", title: "Dropped", icon: Icon.XMarkCircle, color: mocha.red },
];

export async function setMalStatus(malId: number, title: string, status: string, onDone?: () => void) {
  const label = MAL_STATUSES.find((s) => s.value === status)?.title ?? status;
  const toast = await showToast({ style: Toast.Style.Animated, title: "Updating MAL…" });
  try {
    await aniJson<unknown>(["--mal-status", String(malId), status]);
    toast.style = Toast.Style.Success;
    toast.title = `${title}: ${label}`;
    onDone?.();
  } catch (e) {
    toast.style = Toast.Style.Failure;
    toast.title = "Could not update MAL";
    toast.message = e instanceof Error ? e.message : String(e);
  }
}

/** "Add to Plan to Watch" (when not on the list) and a "Set MAL status…" menu. Needs the MAL id of the anime. */
export function MalStatusActions({
  malId,
  title,
  status,
  onDone,
}: {
  malId?: number;
  title: string;
  status?: string;
  onDone?: () => void;
}) {
  if (!malId) return null;
  return (
    <ActionPanel.Section title="MyAnimeList">
      {!status ? (
        <Action
          title="Add to Plan to Watch"
          icon={{ source: Icon.Bookmark, tintColor: mocha.mauve }}
          shortcut={{ modifiers: ["cmd"], key: "l" }}
          onAction={() => setMalStatus(malId, title, "plan_to_watch", onDone)}
        />
      ) : null}
      <ActionPanel.Submenu title="Set MAL Status…" icon={Icon.Tag} shortcut={{ modifiers: ["cmd", "shift"], key: "s" }}>
        {MAL_STATUSES.map((s) => (
          <Action
            key={s.value}
            title={s.title}
            icon={{ source: s.icon, tintColor: s.color }}
            onAction={() => setMalStatus(malId, title, s.value, onDone)}
          />
        ))}
      </ActionPanel.Submenu>
    </ActionPanel.Section>
  );
}
