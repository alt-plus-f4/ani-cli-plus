import {
  Action,
  ActionPanel,
  Color,
  Form,
  Icon,
  List,
  Toast,
  open,
  showToast,
  useNavigation,
} from "@raycast/api";
import { usePromise } from "@raycast/utils";
import { useRef } from "react";
import { aniJson } from "./lib";

interface KeyState {
  set: boolean;
  /** "config" (saved here), "shell" (exported in your shell: wins over the config file), "" */
  source: string;
  /** missing for secrets */
  value?: string;
}

interface SetupState {
  configFile: string;
  keys: Record<string, KeyState>;
  letterboxd: { signedIn: boolean; configured: boolean };
  mal: { signedIn: boolean };
  anilist: { signedIn: boolean; loginUrl?: string | null };
}

const status = () => aniJson<SetupState>(["--setup-json"]);

/** saves keys to ani's config file; secrets left empty keep what is saved */
async function saveKeys(keys: Record<string, string | undefined>) {
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(keys)) if (v !== undefined) out[k] = v;
  await aniJson(["--setup-set", JSON.stringify(out)]);
}

async function run(
  title: string,
  f: () => Promise<string | void>,
  done?: () => void,
) {
  const toast = await showToast({ style: Toast.Style.Animated, title });
  try {
    const msg = await f();
    toast.style = Toast.Style.Success;
    toast.title = msg || "Saved";
    done?.();
  } catch (e) {
    toast.style = Toast.Style.Failure;
    toast.title = "Didn't work";
    toast.message = e instanceof Error ? e.message : String(e);
  }
}

const secretPlaceholder = (k?: KeyState) =>
  k?.set ? "Saved (leave empty to keep it)" : "";

function ShellNote({ s, keys }: { s: SetupState; keys: string[] }) {
  const shell = keys.filter((k) => s.keys[k]?.source === "shell");
  return shell.length ? (
    <Form.Description
      title="Note"
      text={`${shell.join(", ")} ${shell.length > 1 ? "are" : "is"} also set in your shell (e.g. ~/.zshrc), which wins over what you save here in the terminal. Remove it there to use this.`}
    />
  ) : null;
}

function LetterboxdForm({ s, onDone }: { s: SetupState; onDone: () => void }) {
  const { pop } = useNavigation();
  const k = s.keys;
  return (
    <Form
      navigationTitle="Letterboxd"
      actions={
        <ActionPanel>
          <Action.SubmitForm
            title={s.letterboxd.signedIn ? "Save" : "Save and Sign In"}
            icon={Icon.Check}
            onSubmit={(v: Form.Values) =>
              run(
                "Saving…",
                async () => {
                  await saveKeys({
                    ANI_CLI_LETTERBOXD_USER: v.user,
                    ANI_CLI_LETTERBOXD_API_KEY: v.key || undefined,
                    ANI_CLI_LETTERBOXD_API_SECRET: v.secret || undefined,
                  });
                  if (!v.password) return;
                  const r = await aniJson<{ username: string }>(
                    ["--letterboxd-signin"],
                    v.password,
                  );
                  return `Signed in to Letterboxd as ${r.username}`;
                },
                () => {
                  onDone();
                  pop();
                },
              )
            }
          />
          <Action.OpenInBrowser
            title="Request Letterboxd API Access"
            url="https://letterboxd.com/api-beta/"
            shortcut={{ modifiers: ["cmd"], key: "o" }}
          />
          {s.letterboxd.signedIn ? (
            <Action
              title="Sign Out"
              icon={Icon.Logout}
              style={Action.Style.Destructive}
              onAction={() =>
                run(
                  "Signing out…",
                  async () => {
                    await aniJson(["--sign-out", "letterboxd"]);
                    return "Signed out of Letterboxd";
                  },
                  onDone,
                )
              }
            />
          ) : null}
        </ActionPanel>
      }
    >
      <Form.Description
        title="What for"
        text="Finished movies go to your diary, and the rating prompt saves your rating, like and review to your account. Letterboxd hands out API keys on request: ⌘O opens the request page."
      />
      <Form.TextField
        id="user"
        title="Username"
        defaultValue={k.ANI_CLI_LETTERBOXD_USER?.value ?? ""}
      />
      <Form.PasswordField
        id="key"
        title="API key"
        placeholder={secretPlaceholder(k.ANI_CLI_LETTERBOXD_API_KEY)}
      />
      <Form.PasswordField
        id="secret"
        title="API secret"
        placeholder={secretPlaceholder(k.ANI_CLI_LETTERBOXD_API_SECRET)}
      />
      <Form.Separator />
      <Form.PasswordField
        id="password"
        title="Password"
        placeholder={
          s.letterboxd.signedIn
            ? "Signed in (only to sign in again)"
            : "Only used to sign in, never saved"
        }
        info="Sent once to Letterboxd for a token; ani keeps the token, not the password."
      />
      <ShellNote
        s={s}
        keys={[
          "ANI_CLI_LETTERBOXD_USER",
          "ANI_CLI_LETTERBOXD_API_KEY",
          "ANI_CLI_LETTERBOXD_API_SECRET",
        ]}
      />
    </Form>
  );
}

function MalForm({ s, onDone }: { s: SetupState; onDone: () => void }) {
  const { pop } = useNavigation();
  const k = s.keys;
  const keys = (v: Form.Values) => ({
    ANI_CLI_MAL_CLIENT_ID: v.client,
    ANI_CLI_MAL_CLIENT_SECRET: v.secret || undefined,
    ANI_CLI_MAL_TRACK: v.track ? "1" : "",
  });
  // ⌘O saves the client id first: what is typed so far, kept here (actions don't get the form's values)
  const current = useRef<Form.Values>({
    client: k.ANI_CLI_MAL_CLIENT_ID?.value ?? "",
    track: k.ANI_CLI_MAL_TRACK?.value === "1",
  });
  return (
    <Form
      navigationTitle="MyAnimeList"
      actions={
        <ActionPanel>
          <Action.SubmitForm
            title="Save"
            icon={Icon.Check}
            onSubmit={(v: Form.Values) =>
              run(
                "Saving…",
                async () => {
                  await saveKeys(keys(v));
                  if (!v.code) return;
                  const r = await aniJson<{ name: string }>(
                    ["--mal-login-code"],
                    v.code,
                  );
                  return `Signed in to MyAnimeList${r.name ? ` as ${r.name}` : ""}`;
                },
                () => {
                  onDone();
                  pop();
                },
              )
            }
          />
          <Action
            title="Open MAL Sign-In Page"
            icon={Icon.Globe}
            shortcut={{ modifiers: ["cmd"], key: "o" }}
            onAction={() =>
              run("Opening MyAnimeList…", async () => {
                await saveKeys(keys(current.current));
                const r = await aniJson<{ url: string }>(["--mal-login-url"]);
                await open(r.url);
                return "Approve, then paste the address you land on";
              })
            }
          />
          <Action.OpenInBrowser
            title="Create a MAL App"
            url="https://myanimelist.net/apiconfig"
            shortcut={{ modifiers: ["cmd", "shift"], key: "o" }}
          />
          {s.mal.signedIn ? (
            <Action
              title="Sign Out"
              icon={Icon.Logout}
              style={Action.Style.Destructive}
              onAction={() =>
                run(
                  "Signing out…",
                  async () => {
                    await aniJson(["--sign-out", "mal"]);
                    return "Signed out of MyAnimeList";
                  },
                  onDone,
                )
              }
            />
          ) : null}
        </ActionPanel>
      }
    >
      <Form.Description
        title="What for"
        text="Watched episodes sync to your list, and the rating prompt saves your score and notes. Create an app at myanimelist.net/apiconfig (⇧⌘O): type other, redirect url http://localhost/callback."
      />
      <Form.TextField
        id="client"
        title="Client ID"
        defaultValue={current.current.client}
        onChange={(v) => (current.current = { ...current.current, client: v })}
      />
      <Form.PasswordField
        id="secret"
        title="Client secret"
        placeholder={
          secretPlaceholder(k.ANI_CLI_MAL_CLIENT_SECRET) || "Optional"
        }
      />
      <Form.Checkbox
        id="track"
        label="Sync watched episodes to MAL"
        defaultValue={current.current.track as boolean}
        onChange={(v) => (current.current = { ...current.current, track: v })}
      />
      <Form.Separator />
      <Form.Description
        title="Sign in"
        text={
          s.mal.signedIn
            ? "Signed in. To sign in again: ⌘O, approve, paste the address below."
            : "⌘O opens MyAnimeList: approve, then paste the address of the page you land on (an error page is fine)."
        }
      />
      <Form.TextField
        id="code"
        title="Address you landed on"
        placeholder="http://localhost/callback?code=…"
      />
      <ShellNote
        s={s}
        keys={[
          "ANI_CLI_MAL_CLIENT_ID",
          "ANI_CLI_MAL_CLIENT_SECRET",
          "ANI_CLI_MAL_TRACK",
        ]}
      />
    </Form>
  );
}

function AniListForm({ s, onDone }: { s: SetupState; onDone: () => void }) {
  const { pop } = useNavigation();
  const client = useRef(s.keys.ANI_CLI_ANILIST_CLIENT_ID?.value ?? "");
  return (
    <Form
      navigationTitle="AniList"
      actions={
        <ActionPanel>
          <Action.SubmitForm
            title="Save"
            icon={Icon.Check}
            onSubmit={(v: Form.Values) =>
              run(
                "Saving…",
                async () => {
                  await saveKeys({ ANI_CLI_ANILIST_CLIENT_ID: v.client });
                  if (!v.token) return;
                  await aniJson(["--anilist-token"], v.token);
                  return "Signed in to AniList";
                },
                () => {
                  onDone();
                  pop();
                },
              )
            }
          />
          <Action
            title="Open AniList Token Page"
            icon={Icon.Globe}
            shortcut={{ modifiers: ["cmd"], key: "o" }}
            onAction={() =>
              run("Opening AniList…", async () => {
                if (!client.current)
                  throw new Error("Enter the client id first");
                await saveKeys({ ANI_CLI_ANILIST_CLIENT_ID: client.current });
                await open(
                  `https://anilist.co/api/v2/oauth/authorize?client_id=${encodeURIComponent(client.current)}&response_type=token`,
                );
                return "Approve, then paste the token";
              })
            }
          />
          <Action.OpenInBrowser
            title="Create an AniList Client"
            url="https://anilist.co/settings/developer"
            shortcut={{ modifiers: ["cmd", "shift"], key: "o" }}
          />
          {s.anilist.signedIn ? (
            <Action
              title="Sign Out"
              icon={Icon.Logout}
              style={Action.Style.Destructive}
              onAction={() =>
                run(
                  "Signing out…",
                  async () => {
                    await aniJson(["--sign-out", "anilist"]);
                    return "Signed out of AniList";
                  },
                  onDone,
                )
              }
            />
          ) : null}
        </ActionPanel>
      }
    >
      <Form.Description
        title="What for"
        text="Optional, next to MAL: progress and the rating prompt's score go to AniList too. Create a client (⇧⌘O) with redirect url https://anilist.co/api/v2/oauth/pin, then ⌘O and paste the token."
      />
      <Form.TextField
        id="client"
        title="Client ID"
        defaultValue={client.current}
        onChange={(v) => (client.current = v)}
      />
      <Form.PasswordField
        id="token"
        title="Token"
        placeholder={
          s.anilist.signedIn ? "Signed in (paste a new one to replace it)" : ""
        }
      />
      <ShellNote s={s} keys={["ANI_CLI_ANILIST_CLIENT_ID"]} />
    </Form>
  );
}

const REVIEW = [
  {
    value: "ask",
    title: "Ask Right Away",
    text: "the Rate & Review form opens",
  },
  {
    value: "notify",
    title: "Notification Only",
    text: "a notification to click",
  },
  { value: "off", title: "Off", text: "never" },
];

/** Setup: every key and sign-in in one place, saved to ani's config file */
export default function Command() {
  const { data: s, isLoading, revalidate } = usePromise(status);
  const ok = (on: boolean, text = "Signed in") =>
    on
      ? { tag: { value: text, color: Color.Green } }
      : { tag: { value: "Not set up", color: Color.SecondaryText } };
  const review = s?.keys.ANI_CLI_REVIEW?.value || "ask";

  return (
    <List isLoading={isLoading} navigationTitle="Ani Setup">
      {s ? (
        <>
          <List.Section title="Accounts">
            <List.Item
              title="Letterboxd"
              subtitle={
                s.keys.ANI_CLI_LETTERBOXD_USER?.value || "log and rate movies"
              }
              icon={{ source: Icon.FilmStrip, tintColor: Color.Orange }}
              accessories={[
                s.letterboxd.signedIn
                  ? ok(true)
                  : s.letterboxd.configured
                    ? {
                        tag: {
                          value: "Keys set, not signed in",
                          color: Color.Yellow,
                        },
                      }
                    : ok(false),
              ]}
              actions={
                <ActionPanel>
                  <Action.Push
                    title="Set Up Letterboxd"
                    icon={Icon.Gear}
                    target={<LetterboxdForm s={s} onDone={revalidate} />}
                  />
                </ActionPanel>
              }
            />
            <List.Item
              title="MyAnimeList"
              subtitle="sync episodes, rate anime"
              icon={{ source: Icon.Star, tintColor: Color.Blue }}
              accessories={[
                s.mal.signedIn
                  ? ok(
                      true,
                      s.keys.ANI_CLI_MAL_TRACK?.value === "1"
                        ? "Signed in · syncing"
                        : "Signed in · not syncing",
                    )
                  : s.keys.ANI_CLI_MAL_CLIENT_ID?.set
                    ? {
                        tag: {
                          value: "Client ID set, not signed in",
                          color: Color.Yellow,
                        },
                      }
                    : ok(false),
              ]}
              actions={
                <ActionPanel>
                  <Action.Push
                    title="Set Up MyAnimeList"
                    icon={Icon.Gear}
                    target={<MalForm s={s} onDone={revalidate} />}
                  />
                </ActionPanel>
              }
            />
            <List.Item
              title="AniList"
              subtitle="optional, next to MAL"
              icon={{ source: Icon.Circle, tintColor: Color.Purple }}
              accessories={[ok(s.anilist.signedIn)]}
              actions={
                <ActionPanel>
                  <Action.Push
                    title="Set Up AniList"
                    icon={Icon.Gear}
                    target={<AniListForm s={s} onDone={revalidate} />}
                  />
                </ActionPanel>
              }
            />
          </List.Section>
          <List.Section title="After a movie or the last episode">
            <List.Item
              title="Rating Prompt"
              subtitle={REVIEW.find((r) => r.value === review)?.text}
              icon={Icon.Bubble}
              accessories={[
                { text: REVIEW.find((r) => r.value === review)?.title },
              ]}
              actions={
                <ActionPanel>
                  {REVIEW.map((r) => (
                    <Action
                      key={r.value}
                      title={r.title}
                      icon={r.value === review ? Icon.CheckCircle : Icon.Circle}
                      onAction={() =>
                        run(
                          "Saving…",
                          async () => {
                            await saveKeys({
                              ANI_CLI_REVIEW: r.value === "ask" ? "" : r.value,
                            });
                            return `Rating prompt: ${r.title}`;
                          },
                          revalidate,
                        )
                      }
                    />
                  ))}
                </ActionPanel>
              }
            />
          </List.Section>
          <List.Section title="Saved in">
            <List.Item
              title={s.configFile.replace(/^\/Users\/[^/]+/, "~")}
              icon={Icon.Document}
              actions={
                <ActionPanel>
                  <Action.Open title="Open Config File" target={s.configFile} />
                  <Action.ShowInFinder path={s.configFile} />
                </ActionPanel>
              }
            />
          </List.Section>
        </>
      ) : null}
    </List>
  );
}
