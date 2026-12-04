import {
  Action,
  ActionPanel,
  Form,
  Icon,
  Image,
  LaunchProps,
  List,
  Toast,
  closeMainWindow,
  showHUD,
  showToast,
  useNavigation,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { HistoryItem, aniJson, mocha } from "./lib";

/** what the form is about; also the launch context ani sends when a movie or a show has just ended */
export interface ReviewTarget {
  id: string;
  title: string;
  mal?: string;
}

interface ReviewInfo {
  kind: "movie" | "series" | "anime";
  url?: string;
  imdb?: string;
  /** movies: signed in to the Letterboxd API (can save from here) */
  api?: boolean;
  /** anime */
  mal?: string;
  malLoggedIn?: boolean;
  anilist?: boolean;
  score?: number | null;
  notes?: string | null;
}

const MAL_SCORES = [
  "Appalling",
  "Horrible",
  "Very Bad",
  "Bad",
  "Average",
  "Fine",
  "Good",
  "Very Good",
  "Great",
  "Masterpiece",
];

const starText = (r: number) =>
  `${"★".repeat(Math.floor(r))}${r % 1 ? "½" : ""}`;

/**
 * Rate & Review: Letterboxd for movies (rating, like, review), MAL / AniList for anime (score, notes), IMDb for
 * series. Opens by itself when a movie or the last episode ends (ani's review prompt), or from ⌘⇧R in the lists.
 */
export function ReviewForm({
  target,
  fromPrompt,
}: {
  target: ReviewTarget;
  /** opened by ani after playback: close Raycast when done instead of going back */
  fromPrompt?: boolean;
}) {
  const { pop } = useNavigation();
  const { data, isLoading } = usePromise(
    (t: ReviewTarget) =>
      aniJson<ReviewInfo>([
        "--review-json",
        JSON.stringify({ id: t.id, title: t.title, mal: t.mal ?? "" }),
      ]),
    [target],
  );

  async function save(v: Form.Values) {
    const toast = await showToast({
      style: Toast.Style.Animated,
      title: "Saving…",
    });
    try {
      const r = await aniJson<{ message: string }>([
        "--review-set",
        JSON.stringify({
          id: target.id,
          title: target.title,
          mal: data?.mal ?? target.mal ?? "",
          rating: v.rating ? Number(v.rating) : 0,
          text: v.text ?? "",
          like: !!v.like,
          spoilers: !!v.spoilers,
        }),
      ]);
      if (fromPrompt) {
        await showHUD(`${target.title}: ${r.message}`);
        await closeMainWindow();
      } else {
        toast.style = Toast.Style.Success;
        toast.title = r.message;
        pop();
      }
    } catch (e) {
      toast.style = Toast.Style.Failure;
      toast.title = "Could not save";
      toast.message = e instanceof Error ? e.message : String(e);
    }
  }

  if (!data)
    return <Form isLoading={isLoading} navigationTitle={target.title} />;

  // can't be saved from here: the page to rate it on
  const canSave =
    data.kind === "movie"
      ? !!data.api
      : data.kind === "anime"
        ? !!data.mal && (!!data.malLoggedIn || !!data.anilist)
        : false;
  const site =
    data.kind === "movie"
      ? "Letterboxd"
      : data.kind === "anime"
        ? "MyAnimeList"
        : "IMDb";
  const page = data.kind === "series" ? data.imdb : data.url;
  const openPage = page ? (
    <Action.OpenInBrowser
      title={`Open on ${site}`}
      url={page}
      shortcut={canSave ? { modifiers: ["cmd"], key: "o" } : undefined}
    />
  ) : null;

  return (
    <Form
      navigationTitle={`Rate ${target.title}`}
      actions={
        <ActionPanel>
          {canSave ? (
            <Action.SubmitForm
              title={`Save on ${site}`}
              icon={Icon.Star}
              onSubmit={save}
            />
          ) : null}
          {openPage}
        </ActionPanel>
      }
    >
      <Form.Description title="" text={target.title} />
      {!canSave ? (
        <Form.Description
          title={site}
          text={
            data.kind === "series"
              ? "Letterboxd and MAL don't do TV series: ↵ opens it on IMDb to rate it there."
              : data.kind === "movie"
                ? "Saving a rating from here needs the Letterboxd API (ani --letterboxd-login). ↵ opens the film on Letterboxd to log it there."
                : data.mal
                  ? "Sign in to MyAnimeList (ani --mal-login) to rate from here. ↵ opens it on MAL."
                  : "Could not find this anime on MyAnimeList."
          }
        />
      ) : data.kind === "movie" ? (
        <>
          <Form.Dropdown id="rating" title="Rating" defaultValue="">
            <Form.Dropdown.Item value="" title="No rating" />
            {Array.from({ length: 10 }, (_, i) => (10 - i) / 2).map((r) => (
              <Form.Dropdown.Item
                key={r}
                value={String(r)}
                title={`${starText(r)}  ${r}`}
              />
            ))}
          </Form.Dropdown>
          <Form.Checkbox id="like" label="Liked it ♥" defaultValue={false} />
          <Form.TextArea
            id="text"
            title="Review"
            placeholder="Optional"
            enableMarkdown={false}
          />
          <Form.Checkbox
            id="spoilers"
            label="Contains spoilers"
            defaultValue={false}
          />
        </>
      ) : (
        <>
          <Form.Dropdown
            id="rating"
            title="Score"
            defaultValue={data.score ? String(data.score) : ""}
          >
            <Form.Dropdown.Item value="" title="No score" />
            {Array.from({ length: 10 }, (_, i) => 10 - i).map((s) => (
              <Form.Dropdown.Item
                key={s}
                value={String(s)}
                title={`${s} · ${MAL_SCORES[s - 1]}`}
              />
            ))}
          </Form.Dropdown>
          <Form.TextArea
            id="text"
            title="Notes"
            placeholder="Your notes on the list entry (optional)"
            defaultValue={data.notes ?? ""}
            enableMarkdown={false}
          />
          <Form.Description
            title=""
            text={`Saved to ${[data.malLoggedIn ? "MyAnimeList" : "", data.anilist ? "AniList" : ""].filter(Boolean).join(" and ")}.`}
          />
        </>
      )}
    </Form>
  );
}

/** ⌘⇧R in the lists */
export function RateAction({ target }: { target: ReviewTarget }) {
  return (
    <Action.Push
      title="Rate & Review"
      icon={{ source: Icon.Star, tintColor: mocha.yellow }}
      shortcut={{ modifiers: ["cmd", "shift"], key: "r" }}
      target={<ReviewForm target={target} />}
    />
  );
}

/** the command: straight to the form when ani opened it, otherwise pick from what you watched */
export default function Command(
  props: LaunchProps<{ launchContext?: ReviewTarget }>,
) {
  const ctx = props.launchContext;
  const { data, isLoading } = usePromise(
    () => aniJson<HistoryItem[]>(["--history-json"]),
    [],
    { execute: !ctx?.id },
  );
  if (ctx?.id) return <ReviewForm target={ctx} fromPrompt />;
  return (
    <List
      isLoading={isLoading}
      searchBarPlaceholder="Rate something you watched"
    >
      {(data ?? []).map((h) => (
        <List.Item
          key={h.id}
          title={h.title}
          subtitle={h.label ?? h.hint}
          icon={
            h.poster
              ? { source: h.poster, mask: Image.Mask.RoundedRectangle }
              : Icon.Video
          }
          actions={
            <ActionPanel>
              <Action.Push
                title="Rate & Review"
                icon={Icon.Star}
                target={<ReviewForm target={{ id: h.id, title: h.title }} />}
              />
            </ActionPanel>
          }
        />
      ))}
    </List>
  );
}
