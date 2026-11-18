# ani-cli-plus

A fork of [pystardust/ani-cli](https://github.com/pystardust/ani-cli) 5.1.6 (GPLv3). Installed as `ani`;
upstream stays available as `ani-cli`. Same history file as upstream, so `-c` carries over.

## Install (macOS)

```sh
curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh
```

This installs mpv, fzf, jq, chafa and terminal-notifier with [Homebrew](https://brew.sh) (when missing), copies the
files to `~/.local/share/ani-cli-plus` and links `~/.local/bin/ani` to it. Run the same line again to update.

- With the Raycast extension (needs Node.js and Raycast): `curl -fsSL …/install.sh | sh -s -- --raycast`
- From a clone: `./install.sh` (copies) or `./install.sh --link` (links `ani` to the clone, for editing it)
- Remove: `~/.local/share/ani-cli-plus/install.sh --uninstall` (history, progress and logins in
  `~/.local/state/ani-cli` are kept)
- Then: `ani --doctor` checks the setup.

| shell | what |
|---|---|
| `a` | `ani` |
| `ac` | `ani -c` continue watching |
| `ad` | `ani --dub` |
| `am` | `ani -M` pick from your MAL "watching" list |
| | `ani -m` movies & series only (`--anime`, `--movies`, `--series` for the others) |

## What's new

- **One search for anime, movies and series**: `ani death note` lists all three, exact title matches first, each row
  tagged **anime** / **movie** / **series**. In the results **tab** (shift-tab back) cycles the filter All → Anime →
  Movies → Series without searching again. Limit a search up front with `--media anime|cine|movies|series` (or
  `--anime`, `-m` for movies & series, `--movies`, `--series`); `ANI_CLI_MEDIA` sets the default (`all`). The preview shows the poster, **IMDb** rating, **Letterboxd** rating for movies
  (`★ 3.9/5 (4.6M)`), year, runtime, seasons, genres, director, cast and plot. Series episodes are numbered straight
  through the seasons, so the episode grid, next / previous, auto-next, continue, resume, watched marks and `--notify`
  all work as for anime; titles read `S2E3 · Name` (also in the mpv dock). A movie you stopped half-way shows up in
  `ani -c` as "resume at 42:10". See [Movies & series](#movies--series).
- **Providers**: anime now comes from [Miruro](https://www.miruro.tv) by default, with HiAnime still available. Switch with
  `--provider hianime` or `ANI_CLI_PROVIDER=hianime`. See [Providers](#providers).
- **Previews**: fzf shows poster, AniList score/genres/studio/next-airing and synopsis next to the results. Posters
  are prefetched in parallel. rofi shows posters as icons.
- **Continue watching**: most recent first, shows the next episode, and **resumes at the position** you stopped
  (mpv). An episode only counts as watched when you get to its ending (outro) or the end of the file, or pass 80 %
  (`ANI_CLI_COMPLETE_PCT`). Opening it and closing it early does not: "continue" offers the same episode again at
  the position you left. (IINA/VLC cannot report back, so they still count it when it starts.)
- **AniSkip, built in** (no `ani-skip` install): openings, endings, recaps are skipped in mpv. `--no-skip` to disable,
  `ANI_CLI_SKIP_TYPES=op,ed` to narrow it.
- **MyAnimeList + AniList tracking**: progress is pushed when an episode is finished (forward only, `completed`
  on the last episode). `ani -M` continues from your MAL watching list. Log in below.
- **MAL ratings and your comments**: previews (fzf and Raycast) show the MAL score, rank and rating count. When you are
  logged in (`--mal-login`) they also show your list status, progress, your score and the comment you wrote on MAL.
  Not logged in: Jikan supplies the ratings; with only `ANI_CLI_MAL_CLIENT_ID` set, MAL's public API does.
  `ani --mal-json "<title>"` prints the raw data. The MAL id comes from the AniList match for the title.
- **Your MAL list**: `ani --mal-list [status]` (terminal) and the Raycast command **My MAL List** show everything on
  your list grouped by your rating (★10 … unrated), filterable by status, with progress, MAL score and your comments.
  In Raycast: Enter opens the episode picker, ⌘R re-rates, ⌘O opens MAL, ⌘I toggles the details pane.
- **Episode grid**: picking an episode opens a grid like the panel next to the player on streaming sites: pages of 100
  (`[` `]` or PgUp/PgDn switch the "EP 001-100" range), type a number to jump to it, arrows / hjkl move, enter plays,
  space then enter plays a range, **n** jumps to the next unwatched one. Filler cells are orange, watched ones dimmed, the
  next one underlined; the line under the grid shows the episode's title and FILLER / canon. **tab** switches to the list
  (titles + FILLER tags, **ctrl-g** goes back). `ANI_CLI_EP_VIEW=list` makes the list the default; rofi and other menus
  always get the list. Raycast has the same grid (sections of 100, peach filler tiles, tooltips with the title); ⌘L
  switches it to the list.
- **Filler everywhere**: filler episodes (from the provider's episode list, both Miruro and HiAnime) are tagged in the
  grid and the list, the "continue" hints (`next: ep 64 · filler`), the after-play menu, the mpv/IINA/VLC window title,
  new-episode notifications and the preview pane (`Filler: 163 of 366 episodes`).
- **Skip filler**: one switch, remembered, shared by everything: the **▾** half of the **Auto skip** button in mpv
  (a dropdown with "Openings & endings" and "Filler episodes"), **F** in mpv, **f** in the episode grid, "skip filler"
  in the after-play menu, ⌘⇧F in Raycast, or `ani --skip-filler [on|off]`. While on, next / previous (n / b in mpv),
  auto-next, "continue" and the "up next" marker jump over filler episodes; picking one by hand still plays it.
- **Continue, choose the episode**: in `ani -c` press **ctrl-e** on a show to open the episode picker with ✓ for episodes you
  watched and ▶ for the next one. enter plays, **ctrl-w** marks one watched (you saw it elsewhere; "continue" jumps ahead),
  **ctrl-u** marks it not watched (it said watched but you never did; "continue" steps back to it), **ctrl-a** marks
  everything up to there (in the grid also plain **w** / **u** / **a**). MAL/AniList follow when you are logged in. Raycast **Continue Watching** has the same through
  ⌘E (choose), ⌘W (watched elsewhere) and ⌘⇧W (last one was not actually watched).
- **Player opens instantly**: with mpv the window appears at once with a loading spinner ("Finding a stream…") and the
  stream is handed over as soon as it is found, so you never stare at a terminal while it resolves. Subtitles are
  fetched on the side and added when they arrive, so a slow subtitle host no longer holds the video back; every provider's
  English subtitles are tried at once, so one unreachable subtitle host does not leave you without. If no stream
  is found the window closes with the reason. `ANI_CLI_EARLY_PLAYER=0` brings back "resolve first, then open".
- **Loading feedback**: Raycast keeps an animated toast up ("Finding a stream…", "Starting the player…") until mpv is
  launched, and shows failures; frontends can read the same progress from `ANI_CLI_STATUS_FILE`. Inside mpv a spinner
  with "Loading episode…" / "Buffering…" shows until the first frame and during network stalls.
- **Notifications**: `ani --notify` compares your history with the latest released episodes and sends a desktop
  notification (macOS `osascript`/terminal-notifier, Linux `notify-send`).
- **Sub/dub**: `--sub` / `--dub`, a "switch to dub/sub" entry in the playback menu, and automatic fallback to the
  other track when the chosen one has no sources. Sub/dub episode counts show in the results.
- **Window manager mode**: with no terminal attached (keybind, launcher) it picks fuzzel/wofi/bemenu/dmenu/rofi
  by itself and reports errors as notifications. `--menu NAME` selects any launcher.
- **Faster**: search results (1 h) and episode lists (10 min) are cached, history is fetched in parallel,
  one stream request retry instead of failing.
- `ani --doctor` shows what is installed/configured, `ani --clear-cache` resets caches.

## One-time setup

### MyAnimeList
1. Create an app at <https://myanimelist.net/apiconfig> (type *other*, redirect URL `http://localhost/callback`).
2. Put the Client ID in `~/.zshrc.local` (not in git): `export ANI_CLI_MAL_CLIENT_ID=...`
3. `ani --mal-login`: opens the browser, you paste back the address of the page you land on (it can be an error page,
   the code is in the URL). Tokens are stored in `~/.local/state/ani-cli/mal.json` (mode 600) and refresh themselves.
4. `ANI_CLI_MAL_TRACK=1` (already in your `.zshrc`) turns syncing on.

### AniList (optional)
Create a client at <https://anilist.co/settings/developer> (redirect `https://anilist.co/api/v2/oauth/pin`), export
`ANI_CLI_ANILIST_CLIENT_ID`, then `ani --anilist-login`.

### New-episode notifications
`ani --notify-install` runs the check every hour via launchd (`ANI_CLI_NOTIFY_INTERVAL` seconds to change it),
`ani --notify-uninstall` removes it. The first run only stores a baseline, so you are only told about episodes
released afterwards. Sync/notification problems end up in `~/.local/state/ani-cli/track.log`.

### Poster previews inside tmux
Graphics protocols only reach the terminal when tmux allows it, otherwise previews fall back to block characters:
`set -g allow-passthrough on` in `.tmux.conf` (Ghostty then gets real images). `ANI_CLI_PREVIEW_MODE` accepts
`auto|kitty|iterm|sixel|symbols|none`.

### Window manager keybinds
macOS ([AeroSpace](https://github.com/nikitabobko/AeroSpace), `~/.aerospace.toml`):
```toml
[mode.main.binding]
alt-a = 'exec-and-forget /Users/you/.local/bin/ani --rofi'
alt-shift-a = 'exec-and-forget /Users/you/.local/bin/ani --rofi -c'
```
skhd: `alt - a : ~/.local/bin/ani --rofi` . sway/i3/Hyprland: `bindsym $mod+a exec ani --menu fuzzel`
(or `bind = SUPER, A, exec, ani --menu wofi`).

## Raycast extension (`raycast/`)
**Search** looks through anime, movies and series at once; the dropdown next to the search bar filters by kind (All,
Anime, Movies & Series, Movies, Series) and is remembered. **Search Movies & Series** is the same view starting on movies &
series (poster, IMDb + Letterboxd ratings, year, runtime, genres, director, cast; ⏎ plays a movie or
opens a series' episodes grouped by season, ⌘L opens Letterboxd, ⌘I IMDb). **Continue Watching** lists movies and series
next to anime. Besides that: **Search Anime** (posters, AniList score/genres/synopsis in a detail pane, ⏎ plays the next or first
episode, ⌘E picks an episode, ⌘D plays the other audio track) and **Continue Watching** (⏎ plays your next episode).
Playback starts `ani --id ... ` detached, so mpv keeps running after Raycast closes, and uses the same history,
resume, skip and MAL/AniList tracking as the terminal. Preferences: path to `ani` and default sub/dub.

Install (once): `cd raycast && npm install && npm run dev`, leave it for a few seconds, then Ctrl-C. The extension
stays in Raycast. Re-run `npm run dev` after changing the code. Set a hotkey/alias for the commands in Raycast.

## Movies & series
- Search, details and episode lists come from [Cinemeta](https://v3-cinemeta.strem.io) (Stremio's public catalog, no API
  key). Ids look like `mv-tt1160419` (movie) and `tv-tt0903747` (series), so `ani --id tv-tt0903747 -e 9` works too.
- Streams: several resolvers are asked at once, every stream they return is probed in parallel, and the first that answers
  (in preference order) plays: **cno**, **vidrift**, **Solis**, **bingr**, then **111477** (raw remux files, last resort).
  Change the order or leave some out with `ANI_CLI_CINE_RESOLVERS="vidrift cno"`. Hosts that failed lately are tried last.
  English subtitles from all of them are fetched on the side, like for anime.
- Ratings: IMDb from Cinemeta, Letterboxd (movies) from the film's Letterboxd page, cached for a day.
- **Your Letterboxd**: `export ANI_CLI_LETTERBOXD_USER=you` (or the Raycast preference "Letterboxd username"; your profile
  is read publicly, no password). Previews and Raycast then show **You: ★★★★½ · watched 2026-11-15** or **On your
  watchlist**. `ani --letterboxd [diary|watchlist]` (Raycast: **My Letterboxd**) lists your latest diary entries with
  your ratings and your whole watchlist, and plays what you pick. Letterboxd has no public API for writing, so logging
  can't happen by itself: when you finish a movie a notification opens its Letterboxd page, ready to log
  (clickable with `brew install terminal-notifier`).
  `ani --cine-json mv-tt1160419` prints everything as JSON.
- Not here (yet): sub/dub (these streams carry their own audio tracks; mpv picks the default one), AniSkip-style intro
  skipping, MAL/AniList tracking (anime only).
- Which hosts to use was taken from [Dhairya3391/kari](https://github.com/Dhairya3391/kari).

## Providers
`ani --provider miruro|hianime` (or `ANI_CLI_PROVIDER` in your shell rc / `~/.config/ani-cli/config`, or the **Provider**
preference in Raycast) picks where searches and episodes come from. **miruro** is the default.

- Every show id remembers its provider (`miruro-<anilist id>` or the old HiAnime slug), so playing, history and resume
  keep working whichever provider is active. Older history entries are moved to the active provider the first time you
  continue them, when the show has the very same title there; otherwise they simply keep using their old provider.
- Miruro lists several stream servers per episode. `ani` probes them all at the same time and plays the best one that
  answers, so one dead host no longer breaks an episode. Soft subtitles are preferred (so the subtitle settings of the mpv
  UI work), then hard-subbed streams; `--dub` picks dubs. Hosts that failed recently are tried last.
- Needs `jq`. `ANI_CLI_MIRURO_URL` overrides the Miruro address.
- Adapted from the approach of [Dhairya3391/ani-cli](https://github.com/Dhairya3391/ani-cli) (GPLv3).

## Players
`ani -p iina` (or `--player mpv|iina|vlc|syncplay|any-command`) picks the player for one run. To make it permanent put
`export ANI_CLI_PLAYER=iina` in your shell rc (or `~/.config/ani-cli/config`). In Raycast use the **Player**
preference. mpv is the default because only it supports auto-skip, exact resume and finish detection; with IINA/VLC an
episode counts as watched when it starts (IINA still resumes at your saved position).

## Premium mpv UI
`mpv-ui/scripts/glass.lua` draws a music-app-style player UI (Catppuccin Mocha, mauve accent): a floating, fully rounded semi-transparent dark dock (Nunito Regular/SemiBold, bundled in `mpv-ui/fonts`, SIL Open Font License in `mpv-ui/Nunito-OFL.txt`) with
the title and episode on the left, -10s / +10s buttons around a glowing play button, a progress bar with times and a hover
tooltip (AniSkip ranges are marked), and volume on the right. Subtitles (`CC`), speed and fullscreen sit bottom right next to
volume; macOS traffic lights sit top left. Icons are real SVGs (Material Icons, `mpv-ui/icons/`) converted to mpv drawings by
`mpv-ui/icons/build.py`. On mouse move the dock rises with a small spring while its content fades in a beat later, and it sinks away when idle, and scales with the
window.
- **Keys** (mpv with `ani`): **n** next episode, **b** previous episode, **o** skip the opening/recap (+85 s when AniSkip
  knows none), **e** skip the ending (finishes the episode), **shift+→ / shift+←** ±85 s, **a** auto-skip on/off,
  **shift+N** auto-next on/off, **shift+F** filler skip on/off, **c** subtitle settings. **Auto skip** and **Auto next**
  are also buttons in the dock (right of the volume slider). Auto skip is a split button: its label toggles
  openings/endings, its **▾** opens a dropdown with both skip switches (the ▾ is lit while filler skip is on). A **?**
  button opens a Settings popover with all three switches and a cheat-sheet of all keys; **h** opens it too; the
  switches are remembered between episodes. Filler episodes get a FILLER badge under the title. With auto-next on, the next episode opens by itself
  when one ends (or when its ending is skipped to the end); it stays quiet after the last episode. n/b close the player and open that episode; the one you left only counts as watched if you
  reached its ending.
- **Layout (D · Combined)**: three floating pills along the bottom: playback (previous episode, -10s, play, +10s, next
  episode), the progress bar with times and the AniSkip ranges marked in mauve, and settings (volume, Auto skip ▾,
  Auto next, ?, CC, speed, fullscreen). The title sits small in a pill at the top. While the playhead is inside an
  opening, recap or ending and auto skip is off, a **Skip intro / Skip recap / Skip ending** button shows bottom right,
  also when the controls are hidden.
- **Stuck player**: mpv on macOS can freeze for good (a black window that won't quit) when the display sleeps under
  it. So the display stays awake while a player is open, and a player left paused for 30 minutes closes itself, saving
  the position (`ANI_CLI_PAUSE_QUIT=<minutes>`, 0 = never). If one still hangs: `ani --kill-player` or the Raycast
  command **Close Stuck Player**.
- **Auto-hide**: the dock and the cursor hide 2.4 s after the mouse stops, also when it rests on the dock or a screen
  edge; on a button they stay 6 s, while paused 5 s.
- **Subtitle settings**: `CC` (or the `c` key) opens a popover with track list, size, delay, position, caption colour (7 Catppuccin colours)
  and a background-box switch. Size, position, colour and background persist in `~/.local/state/ani-cli/mpv-subs.conf`.
- `mpv-ui/mpv.conf` uses mpv's `high-quality` profile and opens at native video size.
- Loaded with `--config-dir`, so `~/.config/mpv` is untouched; skip/resume/tracking keep working. `ANI_CLI_MPV_UI=0` turns it off.

## Theme
fzf uses Catppuccin Mocha (override with `ANI_CLI_FZF_THEME`); preview text and Raycast tags use the Mocha palette.
Raycast's own window colors come from its theme setting, so pick a Catppuccin Mocha theme there.

## Preview colours
Posters are drawn with 256 colours because many terminals (cool-retro-term, older tmux setups) cannot show
24-bit colour and render truecolor as blank blocks. `ANI_CLI_PREVIEW_COLORS=full` switches to truecolor.

## Config
Optional `~/.config/ani-cli/config` (plain shell, sourced first) and all upstream `ANI_CLI_*` variables work.
New ones: `ANI_CLI_PREVIEW`, `ANI_CLI_PREVIEW_MODE`, `ANI_CLI_SKIP_INTRO`, `ANI_CLI_SKIP_TYPES`, `ANI_CLI_RESUME`,
`ANI_CLI_COMPLETE_PCT`, `ANI_CLI_PREVIEW_COLORS`, `ANI_CLI_FZF_THEME`, `ANI_CLI_CACHE_DIR`, `ANI_CLI_MAL_*`, `ANI_CLI_ANILIST_*`,
`ANI_CLI_NOTIFY_INTERVAL`, `ANI_CLI_PROVIDER`, `ANI_CLI_MIRURO_URL`, `ANI_CLI_EARLY_PLAYER`, `ANI_CLI_EP_VIEW` (`grid` or `list`), `ANI_CLI_SKIP_FILLER` (`1`/`0`, overrides the saved switch for one run).

## Files
- `ani` the script (POSIX sh) · `ani.lua` mpv script for skipping and position reporting.
- Needs `curl`, `fzf` (or rofi/…), a player; `jq` for info/skip/tracking; `chafa` for posters.

## Known limits
- Providers: miruro (default) and hianime. AniList/MAL/AniSkip/AnimeSchedule are metadata and tracking. Both providers scrape
  public websites, so they can break when the sites change; switch with `--provider` when one does.
- Resume (exact), skip and finish-detection need mpv, which is now preferred over IINA on macOS (`ANI_CLI_PLAYER` overrides). IINA/vlc/others have no skip or resume and count an episode as watched when it starts.
- MAL/AniList calls use your own API credentials and could only be exercised against a mock here, not live accounts.
