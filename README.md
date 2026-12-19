# ani-cli-plus

Anime, movies and series from the command line: one search, mpv with a custom UI, continue watching with exact
resume, AniSkip, MyAnimeList / AniList tracking, Letterboxd, and a Raycast extension.

Version 6 is a rewrite in Rust: a single binary for macOS, Linux and Windows. It started as a fork of
[pystardust/ani-cli](https://github.com/pystardust/ani-cli) 5.1.6 (GPLv3); the shell version is kept as
[`legacy/ani.sh`](legacy/ani.sh) and the [v5.1.6-plus.1 release](https://github.com/alt-plus-f4/ani-cli-plus/releases/tag/v5.1.6-plus.1).
Same history, progress and cache files as the shell version (and upstream ani-cli), so `-c` carries over.

## Install

**macOS / Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh
```

Downloads the release for your system into `~/.local/share/ani-cli-plus`, links `~/.local/bin/ani` to it and installs
mpv and fzf when they are missing (Homebrew on macOS; on Linux install `mpv` with your package manager). Run it again to update.

- With the Raycast extension (macOS, needs Node.js): `curl -fsSL …/install.sh | sh -s -- --raycast`
- From a clone: `./install.sh --link` builds with cargo and links `ani` to the clone (for working on it)
- Remove: `~/.local/share/ani-cli-plus/install.sh --uninstall` (history and logins in `~/.local/state/ani-cli` stay)

**Homebrew** (macOS / Linux):

```sh
brew install alt-plus-f4/tap/ani-cli-plus
```

Installs the release with mpv, fzf and ffmpeg; `brew upgrade` updates it. The Raycast extension finds this `ani` by itself
(`brew info ani-cli-plus` shows how to add the extension). New releases reach the tap with
the release workflow (`HOMEBREW_TAP_KEY`: a deploy key with write access to the tap), or by hand with
`packaging/homebrew/update-formula.sh vX.Y.Z <tap clone>`.

**Windows from source**

On a fresh clone, install Rust with the Windows C++ build tools, then run
`powershell -NoProfile -ExecutionPolicy Bypass -File .\build-windows.ps1 -WithMpv`.
The script tests and builds the CLI and puts the portable files in `target\windows`.
Double-click `ani-cli-plus.cmd` to search, or run `.\ani-cli-plus.cmd --movies "Arrival"` in PowerShell.
Use `.\ani-cli-plus.cmd -c` to continue watching and `.\ani-cli-plus.cmd --doctor` to check the setup.
Run `powershell -NoProfile -ExecutionPolicy Bypass -File .\test-windows.ps1` for an offline playback test after building with `-WithMpv`.
The optional mpv download is pinned to the x64 Windows build and checked against its SHA-256 digest.
Without it, the CLI looks for mpv or VLC on PATH and in standard installation folders.
Optional tools on PATH include ffmpeg for subtitle sync and downloads, and fzf for interactive selection.
Configuration lives in `%APPDATA%\ani-cli\config`. Set `ANI_CLI_LOG=0` to disable the local playback log.

**Windows release**: download `ani-cli-plus-x86_64-pc-windows-msvc.zip` from the
[latest release](https://github.com/alt-plus-f4/ani-cli-plus/releases/latest), unzip it somewhere (keep `ani.exe`,
`ani.lua` and `mpv-ui` together), add that folder to your PATH and install mpv (`winget install mpv` or `scoop install mpv`).

**From source**: `cargo build --release` (the binary finds `ani.lua` and `mpv-ui/` next to itself or up to three
folders above it, or wherever `ANI_CLI_PLUS_HOME` points).

`ani --doctor` checks the setup.

## Use

Results, continue watching and episodes open in **fzf** (Catppuccin Mocha) with a preview: AniList / MAL scores and
synopsis for anime, IMDb / Letterboxd ratings, cast and plot for movies and series. In the results **tab** / shift-tab
cycles All → Anime → Movies → Series; in the episode list ✓ = watched, ▶ = up next, FILLER is tagged and tab selects
several. Without fzf (or a terminal) you get numbered lists instead; `-S` / `-e` skip the questions,
`--no-preview` hides the preview, `ANI_CLI_MENU=plain` turns fzf off.

```sh
ani frieren                   # search anime, movies and series; pick a number, then an episode
ani -S 1 -e 5 frieren         # the same without questions
ani -e 3-6 blue lock          # a range (the player opens them one after another); -e -1 = the latest
ani -c                        # continue watching (resumes where you stopped)
ani -m dune                   # movies & series only (--anime, --movies, --series)
ani --id tv-tt0903747 -e 9    # a known id
ani --dub · -q 720 · -p iina  # audio, quality, player
ani -d -e 2 cyberpunk         # download one episode (or a movie) to ~/Downloads/ani
ani -d -e all frieren         # download every episode (also 3-8, 5 -1, 1,4,7)
ani -M                        # your MyAnimeList watching list
ani --letterboxd watchlist    # your Letterboxd watchlist / diary
ani --kill-player             # force-close a stuck player
ani -h                        # everything else
```

- **One search** for anime, movies and series, exact title matches first, every row tagged anime / movie / series.
  `--media all|anime|cine|movies|series` or `ANI_CLI_MEDIA` sets what is searched.
- **Continue watching**: most recent first with the next episode, and **resumes at the position** you stopped (mpv).
  An episode counts as watched when you reach its ending or the end of the file, or pass 80 % (`ANI_CLI_COMPLETE_PCT`).
- **The player opens instantly** with a loading spinner; the stream is handed over as soon as it is found and the
  subtitles follow on the side. `ANI_CLI_EARLY_PLAYER=0` resolves first, then opens.
- **AniSkip** built in (`--no-skip`, `ANI_CLI_SKIP_TYPES=op,ed`), **filler skip** (`--skip-filler on|off`, the ▾ next to
  Auto skip in mpv, ⌘⇧F in Raycast), **auto-next**, and **n / b** in mpv for the next / previous episode.
- **Tracking**: MyAnimeList and AniList get your progress when an episode is finished.
- **Rate when it ends**: after a movie, or the last episode of an anime or series, ani asks for a rating right away.
  With the Raycast extension its **Rate & Review** form opens (movies: Letterboxd rating, like, review and spoilers,
  saved to the diary entry of that watch; anime: MAL score and notes, AniList too when connected; series: IMDb, as
  Letterboxd and MAL have no TV). Without Raycast on macOS a native list of ratings pops up; elsewhere a
  notification opens the page. Anime you rated already are not asked again. `ANI_CLI_REVIEW=ask|notify|off`.
- **New episodes**: `ani --notify` checks your history and sends a desktop notification; `ani --notify-install` runs it
  every hour (launchd on macOS, a systemd user timer on Linux, Task Scheduler on Windows).
- **Fast**: search results (1 h), episode lists (10 min) and details are cached; history, searches and stream probes
  run in parallel. Cached commands answer in about 10 ms.

## One-time setup

**In Raycast: Ani Setup** does all of this in one screen (keys, sign-ins, MAL syncing, the rating prompt); it saves
to `~/.config/ani-cli/config` (mode 600), which the terminal reads too. A variable exported in your shell still wins
over the file, and the screen says when one does.

### MyAnimeList
1. Create an app at <https://myanimelist.net/apiconfig> (type *other*, redirect URL `http://localhost/callback`).
2. `export ANI_CLI_MAL_CLIENT_ID=...` in your shell rc (or `~/.config/ani-cli/config`).
3. `ani --mal-login`: opens the browser, you paste back the address of the page you land on. Tokens are stored in
   `~/.local/state/ani-cli/mal.json` (mode 600) and refresh themselves.
4. `ANI_CLI_MAL_TRACK=1` turns syncing on.

### AniList (optional)
Create a client at <https://anilist.co/settings/developer> (redirect `https://anilist.co/api/v2/oauth/pin`), export
`ANI_CLI_ANILIST_CLIENT_ID`, then `ani --anilist-login`.

### Letterboxd
`ANI_CLI_LETTERBOXD_USER=you` (or the Raycast preference): your diary and watchlist are read from your public
profile, no password. Without an API key, finishing a movie sends a notification that opens its Letterboxd page.

**With a Letterboxd API key** (the API is invite-only: <https://letterboxd.com/api-beta/>) finished movies are logged
to your diary by themselves (a film already in your diary counts as a rewatch):
1. Put the key and secret in `~/.config/ani-cli/config` (this file is read by `ani` itself, so it also works when
   Raycast starts playback; a shell rc only reaches the terminal):
   ```sh
   ANI_CLI_LETTERBOXD_USER=you
   ANI_CLI_LETTERBOXD_API_KEY=your-api-key
   ANI_CLI_LETTERBOXD_API_SECRET=your-api-secret
   ```
2. `ani --letterboxd-login` once: asks for your password (not stored; only the refreshing token is kept in
   `~/.local/state/ani-cli/letterboxd.json`, mode 600).
3. `ani --doctor` shows "Letterboxd API signed in". `ani --letterboxd-log mv-tt1130884 [4.5]` logs one by hand.

## Raycast extension (`raycast/`)
**Search** (anime, movies and series, with a kind filter), **Search Movies & Series** (IMDb + Letterboxd ratings,
seasons), **Continue Watching**, **My MAL List**, **My Letterboxd**, **Rate & Review** (also ⌘⇧R on any result),
**Ani Setup** and **Close Stuck Player**. Playback starts
`ani --id …` detached, so mpv keeps running after Raycast closes, with the same history, resume, skip and tracking as
the terminal. **Downloads**: ⌘⌥D downloads the movie or the selected episode, ⌘⌥⇧D opens *Download Several…* (from
here to the last, the whole season, all episodes). They run on in the background after Raycast closes and a
notification opens the folder when done. Preferences: path to `ani` (default `~/.local/bin/ani`), player, provider,
sub/dub, Letterboxd username, download folder.
**Poster grid**: ⌘⇧L switches Search between the list with a details pane (the default) and a grid of posters
grouped into Anime / Movies / Series, remembered between launches. Each poster carries its kind and rating; the
selected one shows a cinejoy-style overlay (darkened, play button, title, year and rating). The cards are drawn by
`ani --card-json` and cached in `~/.cache/ani-cli/cards`.
It talks to the binary through the JSON commands below, unchanged from the shell version.

Install: `install.sh --raycast`, or `cd raycast && npm install && npm run dev`, wait for the build, then Ctrl-C.

## Movies & series
- Search, details and episode lists come from [Cinemeta](https://v3-cinemeta.strem.io) (Stremio's public catalog, no
  API key). Ids look like `mv-tt1160419` (movie) and `tv-tt0903747` (series). Series episodes are numbered straight
  through the seasons, so next / previous, auto-next, continue, resume and `--notify` work as for anime.
- Streams: several resolvers are asked at once, every stream they return is probed in parallel and the best-ranked
  one that answers plays: **vidly** ([vidly.pro](https://vidly.pro), often 1080p with several audio
  languages, English picked; 480p-only titles are skipped), **vix** ([vixsrc](https://vixsrc.to), 720p, English audio
  picked), **rive** (rivestream's scraper api, from lobster's v5 branch: its sub-providers electra, fortress, citadel,
  primevids, astron, kismet, lumen and arcturus are sources of their own, `rive/electra` and so on; its relay is over
  quota most of the day, so the real hosts are asked with the headers the api names), **cno**, **Solis**, then
  **111477** (raw remux files, last resort). `ANI_CLI_CINE_RESOLVERS="vix rive"` picks the sources;
  `vidrift` and `bingr` still exist but are off by default (both sit behind Cloudflare's bot check now). Hosts that
  failed lately are held back, but only until 2.5 s have passed with nothing working (a host that failed once is
  often fine again); a source that just doesn't have a title doesn't count as failed.
- Each stream is probed as soon as its resolver answers, so a slow or hung resolver doesn't hold up the rest; a
  working stream waits at most 1.5 s for a better-ranked one still being probed.
- **Subtitles**: [subs2.wing.st](https://subs2.wing.st) (OpenSubtitles and ShowBox, by TMDB id, ~50 languages) is
  asked alongside the stream search, after the winning source's own subtitles. `ANI_CLI_SUB_LANGS="en,bg"` picks the
  languages: the first is shown at start, the others are extra tracks to switch to in the player (default `en`).
  Downloads save them next to the video (`<name>.srt`, `<name>.bg.srt`). `ANI_CLI_WING_SUBS=0` turns wing.st off.
- **K-dramas** (and other Asian series) are regular series here: `ani --series "queen of tears"`. They play with
  their original audio, and wing.st usually has English subtitles for them.
- The probe follows the stream down to real video bytes (master playlist → variant → first segment), so a dead video
  server is skipped before the player opens.
- **Fallback in the player**: the other working sources go to mpv too. When a stream errors out, breaks off mid-film
  or shows no picture within 20 s (`ANI_CLI_SOURCE_TIMEOUT`), the next source takes over at the same position.
- When nothing plays, the error says why per source, e.g. `cno: doesn't have it · solis: over its daily quota`.
- Which hosts to use was taken from [Dhairya3391/kari](https://github.com/Dhairya3391/kari); vixsrc's flow from
  [Inside4ndroid/TMDB-Embed-API](https://github.com/Inside4ndroid/TMDB-Embed-API).

## Fastest source
- Every stream search records, per source, how long it took to a working stream, whether it had the title, and
  failures. The next search asks the sources fastest-reliable first (a copy below 1080p and the remux hosts carry a
  handicap), so the quickest good source wins close calls. Anime: Miruro's servers and ZokoAnime are ranked the same
  way. `ANI_CLI_SOURCE_ORDER=fixed` keeps your own order.
- A title remembers what worked: its streams for 6 hours (`ANI_CLI_SOURCE_CACHE_TTL`, minutes) and the winning source
  for 30 days. The next play probes those first and starts as soon as they still answer.
- `ani --sources` shows the ranking; `ani --sources test` measures every movie source on a few top titles first.
- `ani --prewarm [movies|series|all] [N]` finds and remembers working streams ahead of time for the top N popular and
  newest titles (Cinemeta's top and this-year lists; a series gets its first and newest episode). Set
  `ANI_CLI_PREWARM=1` (and optionally `ANI_CLI_PREWARM_COUNT`, `ANI_CLI_PREWARM_KIND`) in the config file to run it
  with the hourly `--notify` job. Raycast shows that list (Popular & New) before you type.
- Streams whose video is hidden inside image files (a PNG/WebP header in front of the video) are skipped: mpv can't
  play them.

## Providers
`--provider miruro|hianime` (or `ANI_CLI_PROVIDER`, or the Raycast preference) picks where anime comes from; **miruro**
is the default. Every id remembers its provider (`miruro-<anilist id>` or the old HiAnime slug), so history keeps
working whichever is active; old entries move to the active provider when the show has the very same title there.
Miruro's servers are all probed at once and the best that answers plays; the others go to mpv as fallbacks and can be
picked by hand there. `ANI_CLI_MIRURO_URL` overrides the address (default `https://miruro.cx`; `miruro.to` and
`miruro.tv` are mirrors). **ZokoAnime** (the player behind hianime, asked straight by MAL id, 1080p, soft subtitles and
dub) is raced alongside, and plays on its own when Miruro is down; `ANI_CLI_ZOKO=0` turns it off. HiAnime moved to
hianime.fm.

## Downloads
`-d` saves instead of playing, at the chosen quality and sub/dub: movies as `~/Downloads/ani/Movie (Year).mp4`, episodes
in a folder per show (`Show - Episode 05.mp4`, `Show - S01E02 - Name.mp4`), with the subtitles beside them as `.srt`
or `.vtt` (players load them by themselves). `ANI_CLI_DOWNLOAD_DIR` (or the Raycast preference) changes the folder.
- yt-dlp downloads 8 fragments at once with retries; ffmpeg is the fallback (and handles a separate audio track).
  yt-dlp's file is checked with ffprobe: hosts that dress their segments up as images give a broken join there, and
  ffmpeg redoes those. A download with no progress for 90 s (`ANI_CLI_DOWNLOAD_STALL`) moves on to the next source.
  Movies with several audio languages keep the English one.
- A source that fails moves on to the next one, like the player does; when all fail their servers are set aside and the
  stream is looked up again.
- Bulk (`-e all`, a range or a list): one episode after another; one that can't be found is skipped and listed at the
  end. Episodes already downloaded are skipped, so running it again picks up what's missing.
- A notification says when it's done (bulk, or started from Raycast); the progress shows in the terminal.

## Players
`-p mpv|iina|vlc|syncplay|any-command` (or `ANI_CLI_PLAYER`). mpv is the default because only it supports skipping,
exact resume and finish detection; with IINA / VLC an episode counts as watched when it starts.

## Premium mpv UI
`mpv-ui/scripts/glass.lua` draws a music-app-style player UI (Catppuccin Mocha, mauve accent): a floating, fully rounded semi-transparent dark dock (Nunito Regular/SemiBold, bundled in `mpv-ui/fonts`, SIL Open Font License in `mpv-ui/Nunito-OFL.txt`) with
the title and episode on the left, -10s / +10s buttons around a glowing play button, a progress bar with times and a hover
tooltip (AniSkip ranges are marked), and volume on the right. Subtitles (`CC`), speed and fullscreen sit bottom right next to
volume; macOS traffic lights sit top left. Icons are real SVGs (Material Icons, `mpv-ui/icons/`) converted to mpv drawings by
`mpv-ui/icons/build.py`. On mouse move the dock rises with a small spring while its content fades in a beat later, and it sinks away when idle, and scales with the
window.
- **Keys** (mpv with `ani`): **n** next episode, **b** previous episode, **o** skip the opening/recap (+85 s when AniSkip
  knows none), **e** skip the ending (finishes the episode), **shift+→ / shift+←** ±85 s, **a** auto-skip on/off,
  **shift+N** auto-next on/off, **shift+F** filler skip on/off, **c** subtitle settings, **S** next source. **Auto skip** and **Auto next**
  are also buttons in the dock (right of the volume slider). Auto skip is a split button: its label toggles
  openings/endings, its **▾** opens a dropdown with both skip switches (the ▾ is lit while filler skip is on). The
  speed button (**1x**) opens **Settings**: tiles for the source, quality, subtitles and speed (click it to change the
  speed), all three switches, and links to the subtitle style and the keyboard shortcuts. **?** (or **h**) opens the
  shortcuts straight away. The switches are remembered between episodes. Filler episodes get a FILLER badge under the title. With auto-next on, the next episode opens by itself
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
- **Menus**: styled like cinejoy's in Catppuccin Mocha: a Mantle panel with 12 px corners, a header over a divider,
  40 px rows that light up under the mouse, a green check on the chosen one. Sub-pages have a back arrow.
- **Subtitles**: `CC` (or the `c` key) opens one panel. **Track** on the left: Off, then the tracks in your subtitle
  languages (`ANI_CLI_SUB_LANGS`, English by default), a language chip each; a search field shows up with more than six
  and the wheel scrolls a long list. Movies and series get up to three downloaded versions at first; **Load more
  versions (N)** adds three more each click (up to twelve, different timings and SDH ones). On the right, **Timing**:
  the **Auto sync to speech** switch and the delay (−/+ 0.1 s a click; the value resets it); **Look**: size, position,
  caption colour (7 Catppuccin colours) and a background box. Everything but the delay persists in
  `~/.local/state/ani-cli/mpv-subs.conf`.
- **Auto sync to speech** lines the subtitle track up with what is said, once per track, without extra tools beyond
  ffmpeg: it compares the speech loudness with the subtitle lines over every shift within ±90 s and takes the shift
  that stands out clearly (else it leaves the timing alone and says so). On streamed playlists ffmpeg fetches only the
  audio (3 minutes a round, usually settled in 2–4 s); on a single big file (the 1080p remuxes) mpv's own playback is
  listened to instead, a minute a round, so nothing is downloaded twice. Picture subtitles (PGS / DVD) can't be synced,
  and a track built into the video file is already in time.
- **Quality**: under the title, a chip shows what is really playing: resolution and video bitrate (peach for a poor copy
  under 600 kbps). When the first sources only have a poor copy, ani waits up to 3 s for a better one (the 1080p
  remuxes) before settling.
- Double-clicking the controls or a popover never toggles fullscreen (quick clicks on buttons used to); double-clicking
  the video still does.
- **Source**: when there is more than one stream, a button left of `CC` lists them (the playing one ticked). Picking
  one, or **S** for the next, switches at the same position, keeps pause, subtitles and audio, and goes back to the
  previous source if the new one doesn't load.
- `mpv-ui/mpv.conf` uses mpv's `high-quality` profile and opens at native video size.
- Loaded with `--config-dir`, so `~/.config/mpv` is untouched; skip/resume/tracking keep working. `ANI_CLI_MPV_UI=0` turns it off.

## JSON commands (Raycast and scripts)
`--sources-json` · `--top-json [movies|series|all]` · `--search-json Q` · `--episodes-json ID` · `--history-json` · `--info-json TITLE` · `--mal-json TITLE [--fresh]` ·
`--cine-json ID` · `--letterboxd-json [diary|watchlist]` · `--letterboxd-resolve SLUG` · `--mal-list-json [status]` ·
`--mark ID -e EP [--upto] [--unmark] [--mal-id N]` · `--mal-rate ID SCORE` · `--mal-status ID STATUS` ·
`--skip-filler [on|off]` · `--kill-player` · `--review-json` / `--review-set` · `--setup-json` / `--setup-set` ·
`--mal-login-url` / `--mal-login-code` · `--anilist-token` · `--letterboxd-signin` (stdin) · `--sign-out SERVICE` · `--card-json {title,poster,kind,rating,year}`. `ANI_CLI_STATUS_FILE=<file>` makes playback append its progress there
("finding a stream", "starting the player", "playing", "error: …").

## Config
Optional `~/.config/ani-cli/config` (`KEY=value` lines, read first; the environment wins). Variables:
`ANI_CLI_PLAYER`, `ANI_CLI_PLAYER_FLAGS`, `ANI_CLI_MODE` (sub/dub), `ANI_CLI_QUALITY`, `ANI_CLI_MEDIA`, `ANI_CLI_PROVIDER`,
`ANI_CLI_SKIP_INTRO`, `ANI_CLI_SKIP_TYPES`, `ANI_CLI_SKIP_FILLER`, `ANI_CLI_RESUME`, `ANI_CLI_COMPLETE_PCT`,
`ANI_CLI_EARLY_PLAYER`, `ANI_CLI_MPV_UI`, `ANI_CLI_PAUSE_QUIT`, `ANI_CLI_DOWNLOAD_DIR`, `ANI_CLI_EXACT`,
`ANI_CLI_CACHE_DIR`, `ANI_CLI_HIST_DIR`, `ANI_CLI_PLUS_HOME`, `ANI_CLI_MAL_*`, `ANI_CLI_ANILIST_*`,
`ANI_CLI_LETTERBOXD_USER`, `ANI_CLI_LETTERBOXD_API_KEY`, `ANI_CLI_LETTERBOXD_API_SECRET`, `ANI_CLI_MENU`, `ANI_CLI_PREVIEW`, `ANI_CLI_FZF_THEME`, `ANI_CLI_NOTIFY_INTERVAL`, `ANI_CLI_MIRURO_URL`, `ANI_CLI_CINE_RESOLVERS`, `ANI_CLI_SUB_LANGS`, `ANI_CLI_SOURCE_ORDER`, `ANI_CLI_SOURCE_CACHE_TTL`,
`ANI_CLI_PREWARM`, `ANI_CLI_PREWARM_COUNT`, `ANI_CLI_PREWARM_KIND`, `ANI_CLI_ZOKO`, `ANI_CLI_NO_STATS`.

## Files
- `src/` the Rust code · `ani.lua` the mpv script (skipping, position reporting, the stream hand-off) ·
  `mpv-ui/` the player UI · `raycast/` the extension · `legacy/ani.sh` the shell version.
- State: `~/.local/state/ani-cli` (Windows: `%LOCALAPPDATA%\ani-cli\state`), cache: `~/.cache/ani-cli`
  (Windows: `%LOCALAPPDATA%\ani-cli\cache`).

## Known limits
- Both anime providers and the movie hosts scrape public websites, so they can break when the sites change.
- Posters are not drawn in the terminal preview (text only); the planned app will have them (see [TODO.md](TODO.md)).
- The Letterboxd API part could only be checked up to the sign-in (with a fake key the API answers "Signature invalid").
- Windows playback uses mpv for the full interface. VLC supports basic playback only.
