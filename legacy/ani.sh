#!/bin/sh
# ani-cli-plus: a fork of pystardust/ani-cli 5.1.6 (GPLv3, see the license notice at the bottom)
#
# Added on top of upstream: poster/info previews, rofi icons and other launchers, a native
# ani-skip, resume position, MyAnimeList + AniList tracking, new-episode notifications,
# sub/dub toggling, caching and a nicer fzf UI.

version_number="5.1.6-plus.1"

# ---------------------------------------------------------------------------
# paths + globals (defined first, the preview/notify entrypoints need them)
# ---------------------------------------------------------------------------

# resolve symlinks so we can find ani.lua next to the real script
self_path="$0"
while [ -L "$self_path" ]; do
    _d="$(cd "$(dirname "$self_path")" && pwd)"
    self_path="$(readlink "$self_path")"
    case "$self_path" in /*) ;; *) self_path="$_d/$self_path" ;; esac
done
app_dir="$(cd "$(dirname "$self_path")" && pwd)"
self_path="$app_dir/$(basename "$self_path")"

conf_file="${ANI_CLI_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/ani-cli/config}"
# shellcheck disable=SC1090
[ -f "$conf_file" ] && . "$conf_file"

cache="${ANI_CLI_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/ani-cli}"
hist_dir="${ANI_CLI_HIST_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/ani-cli}"
histfile="$hist_dir/ani-hsts"
progressfile="$hist_dir/progress"
watchedfile="$hist_dir/watched"
notifiedfile="$hist_dir/notified"
mal_file="$hist_dir/mal.json"
al_file="$hist_dir/anilist.token"
track_log_file="$hist_dir/track.log"

mal_api="https://api.myanimelist.net/v2"
mal_client_id="${ANI_CLI_MAL_CLIENT_ID:-}"
mal_client_secret="${ANI_CLI_MAL_CLIENT_SECRET:-}"
mal_redirect="${ANI_CLI_MAL_REDIRECT:-}"
anilist_api="https://graphql.anilist.co"
aniskip_api="https://api.aniskip.com/v2/skip-times"

base_api="https://hianime.at"
search_api="${base_api}/search?keyword=%s"
episodes_api="${base_api}/api/theme/episode/list/%s"
servers_api="${base_api}/api/theme/episode/servers?episodeId=%s"
ciphers='ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES256-GCM-SHA384:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-CHACHA20-POLY1305:ECDHE-RSA-CHACHA20-POLY1305'
tls13_ciphers='TLS_AES_128_GCM_SHA256:TLS_AES_256_GCM_SHA384:TLS_CHACHA20_POLY1305_SHA256'
agent="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"

provider="${ANI_CLI_PROVIDER:-miruro}" # miruro (default) or hianime, --provider overrides
miruro_base="${ANI_CLI_MIRURO_URL:-https://barelystarted.miruro.tv}"
extra_hdr="" # extra HTTP header some stream hosts want next to the referer (set per episode)
mode="${ANI_CLI_MODE:-sub}"
media="${ANI_CLI_MEDIA:-all}" # what a search looks for: all, anime, cine (movies + series), movies or series
download_dir="${ANI_CLI_DOWNLOAD_DIR:-.}"
log_episode="${ANI_CLI_LOG:-1}"
quality="${ANI_CLI_QUALITY:-best}"
exact_match="${ANI_CLI_EXACT:-0}"
player_extra_flags="${ANI_CLI_PLAYER_FLAGS:-""}"
load_file="" # set while mpv is already open and waiting for its stream link (see early_mpv)
status_file="${ANI_CLI_STATUS_FILE:-}" # frontends poll this file to show what is happening while an episode loads
pick_expect=""
no_detach="${ANI_CLI_NO_DETACH:-0}"
exit_after_play="${ANI_CLI_EXIT_AFTER_PLAY:-0}"
skip_intro="${ANI_CLI_SKIP_INTRO:-1}" # native ani-skip, on by default (mpv + jq only)
skip_explicit=0
skip_types="${ANI_CLI_SKIP_TYPES:-op,ed,recap,mixed-op,mixed-ed}"
resume="${ANI_CLI_RESUME:-1}"
complete_pct="${ANI_CLI_COMPLETE_PCT:-80}" # % watched before an episode counts as seen
preview="${ANI_CLI_PREVIEW:-1}"
preview_mode="${ANI_CLI_PREVIEW_MODE:-auto}" # auto|kitty|iterm|sixel|symbols|none
menu_program="${ANI_CLI_MENU:-fzf}"
ep_view="${ANI_CLI_EP_VIEW:-grid}" # episode picker: grid (pages of numbered cells, like the sites) or list
menu_extra_flags="${ANI_CLI_MENU_FLAGS:-""}"
# Catppuccin Mocha
fzf_theme="${ANI_CLI_FZF_THEME:---color=bg+:#313244,bg:#1E1E2E,spinner:#F5E0DC,hl:#F38BA8,fg:#CDD6F4,header:#F38BA8,info:#CBA6F7,pointer:#F5E0DC,marker:#B4BEFE,fg+:#CDD6F4,prompt:#CBA6F7,hl+:#F38BA8,selected-bg:#45475A,border:#6C7086,label:#CDD6F4,query:#CDD6F4}"
# colour depth for poster previews: 256 works in every terminal (cool-retro-term has no truecolor), full = 24 bit
preview_colors="${ANI_CLI_PREVIEW_COLORS:-256}"
ui_base="--info=inline-right --pointer=▶ --marker=✓ $fzf_theme"
source="${ANI_CLI_DEFAULT_SOURCE:-search}"
menu_header=""
mal_title=""

curl_exe=""

# ---------------------------------------------------------------------------
# UI
# ---------------------------------------------------------------------------

# terminal control that does nothing when there is no terminal (window manager launches)
tp() { [ -t 1 ] && tput "$@"; }

have() { command -v "$1" >/dev/null 2>&1; }

# $1 = title, $2 = body
notify_user() {
    if [ "${ANI_CLI_NOTIFY_DRYRUN:-0}" = 1 ]; then
        printf "[notify] %s | %s%s\n" "$1" "$2" "${3:+ | $3}"
        return 0
    fi
    case "$(uname -s)" in
        Darwin*)
            if have terminal-notifier; then
                terminal-notifier -title "$1" -message "$2" -group ani-cli ${3:+-open "$3"} >/dev/null 2>&1
            else
                osascript -e 'on run argv' -e 'display notification (item 1 of argv) with title (item 2 of argv)' -e 'end run' -- "$2" "$1" >/dev/null 2>&1
            fi
            ;;
        *) have notify-send && notify-send -a ani-cli "$1" "$2" ;;
    esac
}

# $1 = prompt, $2 = multi select flag (for fzf/rofi), $3 = extra flags by user
# shellcheck disable=SC2086
menu() {
    case "$menu_program" in
        fzf)
            if [ -n "$menu_header" ]; then
                fzf --reverse --cycle --prompt "$1" --header "$menu_header" --height='~60%' --min-height=10 $ui_base $2 $3
            else
                fzf --reverse --cycle --prompt "$1" --height='~60%' --min-height=10 $ui_base $2 $3
            fi
            ;;
        rofi)
            if [ -n "$menu_header" ]; then
                rofi -sort -dmenu -i -p "$1" -mesg "$menu_header" $2 $3
            else
                rofi -sort -dmenu -i -p "$1" $2 $3
            fi
            ;;
        dmenu) dmenu -l 20 -p "$1" $3 ;;
        fuzzel) fuzzel --dmenu -p "$1" $3 ;;
        wofi) wofi --dmenu -i -p "$1" $3 ;;
        bemenu) bemenu -i -p "$1" $3 ;;
        choose) choose -p "$1" $3 ;;
        *) "$menu_program" $3 "$1" ;;
    esac
}

# provide menu. input format is either (ep_list) or (number \t anime_id \t anime_name)
nth() {
    _stdin=$(cat -)
    [ -z "$_stdin" ] && return 1
    _line_count="$(printf "%s\n" "$_stdin" | wc -l | tr -d "[:space:]")"
    [ "$_line_count" -eq 1 ] && printf "%s" "$_stdin" | cut -f 2,3 && return 0
    _prompt="$1"
    [ $# -ne 1 ] && _multi_flag="$2"
    _line=$(printf "%s" "$_stdin" | cut -f 1,3 | tr '\t' ' ' | menu "$_prompt" "$_multi_flag" "$menu_extra_flags" | cut -d " " -f 1)
    _line_start=$(printf "%s" "$_line" | head -n 1)
    _line_end=$(printf "%s" "$_line" | tail -n 1)
    [ -n "$_line" ] || return 1
    if [ "$_line_start" = "$_line_end" ]; then
        printf "%s" "$_stdin" | grep -E '^'"${_line}"'($|[[:space:]])' | cut -f 2,3 || return 1
    else
        printf "%s" "$_stdin" | sed -n '/^'"${_line_start}"'$/,/^'"${_line_end}$"'/p' || return 1
    fi
}

status() { [ -n "$status_file" ] && printf "%s\n" "$*" >>"$status_file"; return 0; }

die() {
    status "error: $*"
    # an early-opened player is waiting for a link: tell it to close with the reason
    [ -n "$load_file" ] && [ ! -e "$load_file" ] && printf "fail=%s\n" "$*" >"$load_file"
    printf "\33[2K\r\033[1;31m%s\033[0m\n" "$*" >&2
    [ -t 1 ] || [ "$ANI_CLI_QUIET" = 1 ] || notify_user "ani-cli" "$*"
    exit 1
}

info() {
    printf "\33[2K\r\033[1;34m%s\033[0m\n" "$*"
}

help_info() {
    printf "
    Usage:
    %s [options] [query]
    %s [query] [options]
    %s [options] [query] [options]

    Options:
      --media all|anime|cine|movies|series
        What a search looks for (default all; ANI_CLI_MEDIA sets the default). In the results tab cycles the filter
        all / anime / movies / series without searching again
      --kill-player
        Force-close a stuck (black, frozen) player started by ani
      --letterboxd [diary|watchlist]
        Pick from your Letterboxd diary / watchlist and play it (ANI_CLI_LETTERBOXD_USER=your public username)
      -m, --cine
        Movies and series only.  --movies, --series, --anime, --all: the other filters
      -c, --continue
        Continue watching from history (anime, movies and series together)
      -R, --raycast
        Open the Raycast extension (search with your query prefilled, or -c for continue watching)
      -M, --mal
        Pick from your MyAnimeList \"watching\" list
      --mal-list [status]
        Browse your whole MAL list sorted by your rating (status: watching, completed, on_hold, dropped, plan_to_watch)
      -d, --download
        Download the video instead of playing it
      -D, --delete
        Delete history
      -l, --logview
        Show logs
      -s, --syncplay
        Use Syncplay to watch with friends
      -S, --select-nth
        Select nth entry
      -q, --quality
        Specify the video quality
      -p, --player NAME
        Play with mpv, iina, vlc, syncplay or any command (env: ANI_CLI_PLAYER)
      -v, --vlc
        Use VLC to play the video
      -V, --version
        Show the version of the script
      -h, --help
        Show this help message and exit
      -e, --episode, -r, --range
        Specify the number of episodes to watch
      --provider NAME
        Where anime comes from: miruro (default) or hianime (env: ANI_CLI_PROVIDER)
      --dub / --sub
        Play dubbed / subbed version (can also be toggled while watching)
      --rofi, --dmenu
        Use rofi / dmenu instead of fzf (rofi shows poster icons)
      --menu NAME
        Use another launcher: fuzzel, wofi, bemenu, choose, ...
      --skip / --no-skip
        Skip openings/endings/recaps with the built-in AniSkip support (mpv only, default on)
      --skip-filler [on|off]
        Pass over filler episodes for next / previous / auto-next / continue (no argument: toggle). Remembered, the
        same switch as the dropdown next to Auto skip in mpv. ANI_CLI_SKIP_FILLER=1/0 overrides it for one run
      --no-resume
        Do not resume from the last watched position
      --no-preview
        Disable the poster/info preview in fzf
      --no-detach
        Don't detach the player (useful for in-terminal playback, mpv only)
      --exit-after-play
        Exit the player, and return the player exit code (useful for non interactive scenarios)
      -N, --nextep-countdown
        Display a countdown to the next episode
      -n, --notify
        Check your history for new episodes and send desktop notifications
      --notify-install, --notify-uninstall
        Run --notify periodically (launchd on macOS, instructions elsewhere)
      --mal-login, --anilist-login
        Connect a MyAnimeList / AniList account for progress tracking
      --doctor
        Check dependencies, config and logins
      --clear-cache
        Delete cached search results, posters and metadata
    Some example usages:
      %s -q 720p banana fish
      %s -S 2 one piece
      %s -d -e 2 cyberpunk edgerunners
      %s --vlc cyberpunk edgerunners -q 1080p -e 4
      %s blue lock -e 5-6
      %s -e \"5 6\" blue lock
    \n" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}" "${0##*/}"
    exit 0
}

version_info() {
    printf "%s\n" "$version_number"
    exit 0
}

# checks if dependencies are present
dep_ch() {
    command -v "$1" >/dev/null || die "Program $1 not found. Please install it."
}

# checks for deps in order and returns the first available. format is "prog_a,prog_b,prog_c"
dep_ch_failover() {
    [ -z "$1" ] && return 1
    prog=$(printf "%s" "$1" | cut -d "," -f 1)
    rest=$(printf "%s" "$1" | cut -s -d "," -f 2-)
    command -v "$prog" >/dev/null 2>&1 && printf "%s" "$prog" && return 0
    [ -e "$prog" ] && printf "%s" "$prog" && return 0
    dep_ch_failover "$rest"
}

# maps a friendly player name (mpv, iina, vlc, syncplay) to the command to run; anything else is used as given
resolve_player() {
    case "$1" in
        iina) dep_ch_failover "iina-cli,/Applications/IINA.app/Contents/MacOS/iina-cli,iina" || die "IINA not found (brew install --cask iina)" ;;
        mpv) dep_ch_failover "mpv,/Applications/mpv.app/Contents/MacOS/mpv,$HOME/.local/share/flatpak/app/io.mpv.Mpv/,/var/lib/flatpak/app/io.mpv.Mpv/" || die "mpv not found" ;;
        vlc) dep_ch_failover "vlc,/Applications/VLC.app/Contents/MacOS/VLC" || die "VLC not found" ;;
        syncplay) dep_ch_failover "syncplay,/Applications/Syncplay.app/Contents/MacOS/syncplay" || die "Syncplay not found" ;;
        "") die "--player needs a name: mpv, iina, vlc, syncplay or a command" ;;
        *) printf "%s" "$1" ;;
    esac
}

cleanup() {
    [ "$player_function" = "android_mpv" ] && : >"/storage/emulated/0/mpv/mpv.config.mp4" 2>/dev/null
    tp sgr0                 # clears colors
    rm -f "${histfile}.new" # remove temp logfile
}

# true when the cache file $1 exists and is younger than $2 minutes
fresh() {
    [ -s "$1" ] && [ -n "$(find "$1" -mmin "-$2" 2>/dev/null)" ]
}

hash_of() { printf "%s" "$1" | cksum | cut -d " " -f 1; }

# ---------------------------------------------------------------------------
# SCRAPING (hianime)
# ---------------------------------------------------------------------------

#shellcheck disable=SC2086
hianime_curl() {
    _curl_status=0
    _response="$($curl_exe -sL -A "$agent" --compressed --max-time "${hianime_timeout:-10}" $cipher_flag \
        -w ' %{http_code}' "$@")" || _curl_status=$?

    _http_code=${_response##* }
    _response=${_response% *}

    if [ "$_curl_status" -ne 0 ]; then
        case "$_http_code" in
            [1-5][0-9][0-9]) _detail="HTTP $_http_code" ;;
            *) _detail="no HTTP response" ;;
        esac
        die "Connection error: could not fetch $1 ($_detail; curl exit $_curl_status)"
    fi

    case "$_http_code" in
        2??) ;;
        *) printf "%s" "$_response" | grep -qi "Just a moment" ||
            die "Request failed: HTTP $_http_code from $1" ;;
    esac

    printf "%s" "$_response"
}

# GNU, BSD and openssl spell base64 decoding differently
b64_decode() {
    printf "%s\n" "$1" | base64 -d 2>/dev/null || printf "%s\n" "$1" | base64 -D 2>/dev/null || printf "%s\n" "$1" | openssl base64 -d -A 2>/dev/null
}

# the embed page ships its config as base64(json XOR "otaku-embed-v1"), this prints the json.
# runs in a subshell so the key bytes can live in the positional parameters and rotate with shift.
deobfuscate_blob() (
    _bytes="$(b64_decode "$1" | od -v -An -tu1)"
    set -- 111 116 97 107 117 45 101 109 98 101 100 45 118 49
    _output=""
    for _byte in $_bytes; do
        _char=$((_byte ^ $1))
        _output="${_output}\\0$((_char / 64))$(((_char / 8) % 8))$((_char % 8))"
        set -- "$@" "$1"
        shift
    done
    printf "%b" "$_output"
)

# one search result per line: id, title, poster, sub count, dub count, episode count, description
# (tab separated, empty fields stay empty)
parse_results_awk='
function after(s, m,   i) { i = index(s, m); return i ? substr(s, i + length(m)) : "" }
function upto(s, m,   i) { i = index(s, m); return i ? substr(s, 1, i - 1) : s }
function between(s, a, b,   t) { t = after(s, a); return t == "" ? "" : upto(t, b) }
function trim(s) { gsub(/^[ \t]+|[ \t]+$/, "", s); return s }
{
    id = between($0, "/watch/", "\"")
    if (id == "") next
    poster = between($0, "<img src=\"", "\"")
    nsub = trim(between(after($0, "tick-sub"), "</i>", "</div>"))
    ndub = trim(between(after($0, "tick-dub"), "</i>", "</div>"))
    neps = trim(between($0, "tick-eps\">", "</div>"))
    title = trim(between(after($0, "film-name"), "title=\"", "\""))
    desc = between($0, "class=\"description\">", "</div>")
    gsub(/<[^>]*>/, "", desc)
    desc = trim(desc)
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n", id, title, poster, nsub, ndub, neps, desc
}'

# search the query and give results (cached for an hour)
hianime_search() {
    _sf="$cache/search/$(hash_of "$1").tsv"
    if fresh "$_sf" 60; then
        cat "$_sf"
        return 0
    fi
    #shellcheck disable=SC2059
    _page="$(hianime_curl "$(printf "$search_api" "$1")")" || return 1
    if printf "%s" "$_page" | grep -qi "<title>Just a moment"; then
        [ "$curl_exe" = "curl" ] && die "Blocked by cloudflare. Try installing curl-impersonate"
        die "Blocked by cloudflare."
    fi
    # the top 10 sidebar repeats the result markup, cut it off before flattening the page.
    # every result starts at its poster block, which also carries the image and sub/dub counts.
    _res="$(printf "%s" "$_page" | sed '/id="main-sidebar"/,$d' | tr '\n' ' ' | sed 's|<div class="film-poster">|\
<div class="film-poster">|g' | sed '1d' | awk "$parse_results_awk" |
        sed -e "s|&#039;|'|g" -e 's|&quot;|"|g' -e 's|&lt;|<|g' -e 's|&gt;|>|g' -e "s|&amp;|\&|g")"
    if [ -n "$_res" ]; then
        mkdir -p "$cache/search"
        printf "%s\n" "$_res" >"$_sf"
    fi
    printf "%s\n" "$_res"
}

# get the episodes list of the selected anime. format is (id \t ep_no). $2 = fresh skips the cache
hianime_episodes() {
    _ef="$cache/eps/$1"
    if [ "$2" != fresh ] && fresh "$_ef" 10 && [ -f "$_ef.meta" ]; then
        cat "$_ef"
        return 0
    fi
    #shellcheck disable=SC2059
    _page="$(hianime_curl "$(printf "$episodes_api" "${1##*-}")")" || return 1
    _items="$(printf "%s" "$_page" | sed 's|\\||g; s|ep-item|\
ep-item|g')"
    # ids from the v5.0 provider have the same shape, so check the slug in the episode links too
    _eps="$(printf "%s\n" "$_items" |
        sed -nE "s|.*data-number=\"([^\"]*)\".*data-id=\"([0-9]+)\".*/watch/${1}[?]ep=.*|\\2\\t\\1|p")"
    if [ -n "$_eps" ]; then
        mkdir -p "$cache/eps"
        printf "%s\n" "$_eps" >"$_ef"
        # filler episodes carry the ssl-item-filler class. hianime has no real titles ("Episode n"), so none are kept
        printf "%s\n" "$_items" | awk -v want="/watch/$1?ep=" 'index($0, want) && match($0, /data-number="[^"]*"/) {
            print substr($0, RSTART + 13, RLENGTH - 14) "\t" (index($0, "ssl-item-filler") ? 1 : 0) "\t" }' >"$_ef.meta"
    fi
    printf "%s\n" "$_eps"
}

# ---------------------------------------------------------------------------
# SCRAPING (miruro)
# The site's SvelteKit data endpoints (<page>/__data.json) answer with the "devalue" format: one flat array where
# every value is an index into it. miruro_dv is the jq function that turns it back into plain json.
# ---------------------------------------------------------------------------

miruro_map="$cache/miruro-map"   # anilist id, miruro show id, slug, mal id (tab separated): remembered so playing needs no search
miruro_dead="$cache/miruro-dead" # "epoch host" per line: stream hosts that failed lately are tried last
miruro_dv='def dv: . as $a | def r($i): if ($i|type) != "number" then $i elif $i < 0 then null else $a[$i] as $v | if ($v|type) == "object" then ($v | map_values(r(.))) elif ($v|type) == "array" then (if ($v|length) > 0 and ($v[0]|type) == "string" and ($v[0]|IN("Date","Set","Map","RegExp","BigInt","Object","null","Reduced","Symbol","Error","URL","URLSearchParams")) then $v else ($v | map(r(.))) end) else $v end end; r(0);'

# GET with retries (the host now and then answers with an empty page)
miruro_get() {
    _mg_try=0
    while [ "$_mg_try" -lt 3 ]; do
        #shellcheck disable=SC2086
        _mg_body="$($curl_exe -sL --compressed -A "$agent" --connect-timeout 8 --max-time 30 $cipher_flag "$@" 2>/dev/null)" &&
            [ -n "$_mg_body" ] && {
            printf "%s" "$_mg_body"
            return 0
        }
        _mg_try=$((_mg_try + 1))
        [ "$_mg_try" -lt 3 ] && sleep 1
    done
    return 1
}

# stdin: anilist id, miruro id, slug, mal id (tab separated). Merges into the map, a known slug survives an empty one
miruro_map_add() {
    mkdir -p "$cache"
    _ma_new="$(cat)"
    [ -n "$_ma_new" ] || return 0
    { cat "$miruro_map" 2>/dev/null; printf "%s\n" "$_ma_new"; } | awk -F'\t' -v OFS='\t' '
        NF < 2 { next }
        { k = $1
          if (!(k in seen)) { order[++n] = k; seen[k] = 1 }
          if ($3 == "" && (k in slug) && show[k] == $2) $3 = slug[k]
          show[k] = $2; slug[k] = $3; if ($4 != "") mal[k] = $4 }
        END { for (i = 1; i <= n; i++) { k = order[i]; print k, show[k], slug[k], mal[k] } }' | tail -n 3000 >"$miruro_map.$$" &&
        mv "$miruro_map.$$" "$miruro_map"
}

miruro_map_row() { awk -F'\t' -v k="$1" '$1 == k { print; exit }' "$miruro_map" 2>/dev/null; }

# search results (cached for an hour), the same columns as hianime_search:
# id, title, poster, sub count, dub count, episode count, description. ids are "miruro-<anilist id>"
miruro_search() {
    _ms_f="$cache/search/m-$(hash_of "$1").tsv"
    if fresh "$_ms_f" 60; then
        cat "$_ms_f"
        return 0
    fi
    have jq || die "The miruro provider needs jq (brew install jq). Or use --provider hianime."
    # the whole query url-encoded ("+" is how callers pass spaces); curly quotes and other non-ascii letters too, which
    # curl refuses raw
    _ms_q="$(jq -rn --arg q "$(printf "%s" "$1" | tr '+' ' ')" '$q | @uri')"
    _ms_page="$(miruro_get "$miruro_base/search/__data.json?q=$_ms_q")" || die "Connection error: could not reach miruro ($miruro_base)"
    _ms_rows="$(printf "%s\n" "$_ms_page" | head -n 1 | jq -r "$miruro_dv"' .nodes[1].data | dv | (.items // [])[]
        | select((.external_ids.anilist[0] // "") != "")
        | [("miruro-" + .external_ids.anilist[0]), (.title.english // .title.romaji // .title.native // ""), (.cover_url // ""),
           (.episode_counts.sub // .episode_count // ""), (.episode_counts.dub // ""), (.episode_count // ""),
           ((.description // "") | gsub("<[^>]*>"; "") | gsub("[\t\n\r]"; " ")), .id, (.external_ids.mal[0] // "")]
        | map(tostring) | @tsv' 2>/dev/null)"
    [ -n "$_ms_rows" ] || return 0
    # remember which miruro show every anilist id is
    printf "%s\n" "$_ms_rows" | awk -F'\t' -v OFS='\t' '{ sub(/^miruro-/, "", $1); print $1, $8, "", $9 }' | miruro_map_add
    _ms_rows="$(printf "%s\n" "$_ms_rows" | cut -f 1-7)"
    mkdir -p "$cache/search"
    printf "%s\n" "$_ms_rows" >"$_ms_f"
    printf "%s\n" "$_ms_rows"
}

# the english and romaji title of an anilist id, one per line
miruro_al_titles() {
    curl -s --max-time 10 -H "Content-Type: application/json" -d "{\"query\":\"{Media(id:$1,type:ANIME){title{english romaji}}}\"}" "$anilist_api" 2>/dev/null |
        jq -r '.data.Media.title | (.english, .romaji) | select(. != null)' 2>/dev/null
}

# sets miruro_show, miruro_slug and miruro_mal for anilist id $1 ($2 = a title to look it up with)
miruro_resolve() {
    miruro_show=""
    miruro_slug=""
    miruro_mal=""
    _mr_row="$(miruro_map_row "$1")"
    if [ -z "$(printf "%s" "$_mr_row" | cut -f 2)" ]; then
        # not seen yet: search by title until a result carries this anilist id
        _mr_titles="$(
            printf "%s\n" "$2"
            miruro_al_titles "$1"
        )"
        printf "%s\n" "$_mr_titles" | while IFS= read -r _mr_t; do
            [ -n "$_mr_t" ] || continue
            # its own subshell: a title whose search fails must not end the loop (the next title may well work)
            (miruro_search "$(printf "%s" "$_mr_t" | sed 's| |+|g')") >/dev/null 2>&1
            [ -n "$(miruro_map_row "$1" | cut -f 2)" ] && break
        done
        _mr_row="$(miruro_map_row "$1")"
    fi
    miruro_show="$(printf "%s" "$_mr_row" | cut -f 2)"
    miruro_slug="$(printf "%s" "$_mr_row" | cut -f 3)"
    miruro_mal="$(printf "%s" "$_mr_row" | cut -f 4)"
    [ -n "$miruro_show" ] || return 1
    if [ -z "$miruro_slug" ]; then
        # the site redirects an unknown slug to the real one
        _mr_body="$(miruro_get "$miruro_base/watch/$miruro_show/x/__data.json?ep=1")" || return 1
        miruro_slug="$(printf "%s" "$_mr_body" | sed -nE 's|.*"location":"/watch/[^/]*/([^/?"]*).*|\1|p' | head -n 1)"
        [ -n "$miruro_slug" ] || miruro_slug="x"
        printf "%s\t%s\t%s\t%s\n" "$1" "$miruro_show" "$miruro_slug" "$miruro_mal" | miruro_map_add
    fi
    return 0
}

# fetches the watch payload of episode $2 of anilist id $1 ($3 = title hint) into $miruro_watch_file.
# one payload carries the whole episode roster and the stream list of that episode, it is kept for a few minutes
miruro_watch() {
    miruro_resolve "$1" "$3" || return 1
    mkdir -p "$cache/miruro"
    miruro_watch_file="$cache/miruro/watch-$1-$2.json"
    fresh "$miruro_watch_file" 3 && return 0
    _mw_try=0
    while [ "$_mw_try" -lt 3 ]; do
        _mw_try=$((_mw_try + 1))
        _mw_body="$(miruro_get "$miruro_base/watch/$miruro_show/$miruro_slug/__data.json?ep=$2")" || return 1
        case "$_mw_body" in
            '{"type":"redirect"'*)
                # the slug changed: follow it and remember it
                miruro_slug="$(printf "%s" "$_mw_body" | sed -nE 's|.*"location":"/watch/[^/]*/([^/?"]*).*|\1|p' | head -n 1)"
                [ -n "$miruro_slug" ] || return 1
                printf "%s\t%s\t%s\t%s\n" "$1" "$miruro_show" "$miruro_slug" "$miruro_mal" | miruro_map_add
                continue
                ;;
        esac
        # the host sometimes serves a 200 page without data chunks, or one cut off before the episode roster: ask again
        case "$_mw_body" in *'"episodeNumber"'*) ;; *)
            sleep 1
            continue
            ;;
        esac
        case "$_mw_body" in *'data":[{"episodes":'*) ;; *)
            sleep 1
            continue
            ;;
        esac
        # atomic: another ani running at the same time (Raycast + terminal) never reads a half-written file
        printf "%s\n" "$_mw_body" >"$miruro_watch_file.$$" && mv "$miruro_watch_file.$$" "$miruro_watch_file"
        return 0
    done
    return 1
}

# the episode list (cached for 10 minutes), the same format as hianime_episodes: key <tab> number. $2 = fresh skips the cache
miruro_episodes() {
    _me_f="$cache/eps/$1"
    if [ "$2" != fresh ] && fresh "$_me_f" 10 && [ -f "$_me_f.meta" ]; then
        cat "$_me_f"
        return 0
    fi
    have jq || die "The miruro provider needs jq (brew install jq). Or use --provider hianime."
    # number, filler flag and title of every episode, kept next to the list (see ep_meta_file). A cached payload that
    # holds no roster (a cut-off reply) is thrown away and fetched once more
    for _me_try in 1 2; do
        miruro_watch "${1#miruro-}" 1 "${anime_title:-}" || die "Connection error: could not load the episode list from miruro"
        _me_rows="$(grep -m 1 '^{"type":"chunk","id":[0-9]*,"data":\[{"episodes":' "$miruro_watch_file" |
            jq -r "$miruro_dv"' .data | dv | .episodes[] | select(.number != null)
                | "\(.number)\t\(if .filler == true then 1 else 0 end)\t\((.title // "") | gsub("[\t\r\n]+"; " "))"' 2>/dev/null)"
        [ -n "$_me_rows" ] && break
        rm -f "$miruro_watch_file"
    done
    _me_eps="$(printf "%s\n" "$_me_rows" | awk -F'\t' 'NF { print $1 "\t" $1 }')"
    if [ -n "$_me_eps" ]; then
        mkdir -p "$cache/eps"
        printf "%s\n" "$_me_rows" >"$_me_f.meta.$$" && mv "$_me_f.meta.$$" "$_me_f.meta"
        printf "%s\n" "$_me_eps" >"$_me_f.$$" && mv "$_me_f.$$" "$_me_f"
    fi
    printf "%s\n" "$_me_eps"
}

# a stream host is skipped when it failed in the last 30 minutes
miruro_host_dead() {
    [ -f "$miruro_dead" ] || return 1
    _hd_now="$(date +%s)"
    awk -v now="$_hd_now" -v h="$1" '$2 == h && now - $1 < 1800 { f = 1 } END { exit !f }' "$miruro_dead"
}

# checks one candidate: $1 = work file, $2 = origin, $3 = referer, rest = "quality url" pairs.
# writes "$1.ok" (the master/media playlist) when the first url answers with a playlist, "$1.no" otherwise
miruro_try() {
    _mt_out="$1"
    _mt_origin="$2"
    _mt_ref="$3"
    _mt_url="$5"
    #shellcheck disable=SC2086
    _mt_body="$($curl_exe -sL --compressed -A "$agent" --connect-timeout 5 --max-time 9 $cipher_flag ${_mt_origin:+-H "Origin: $_mt_origin"} ${_mt_ref:+-e "$_mt_ref"} -r 0-98303 -w ' %{http_code}' "$_mt_url" 2>/dev/null)"
    _mt_code=${_mt_body##* }
    case "$_mt_code" in 2??) ;; *)
        : >"$_mt_out.no"
        return 0
        ;;
    esac
    _mt_body=${_mt_body% *}
    case "$_mt_body" in
        '#EXTM3U'*) printf "%s\n" "$_mt_body" >"$_mt_out.ok" ;;
        *) : >"$_mt_out.no" ;;
    esac
}

# resolves episode $1 in mode $2 (sub/dub) like hianime_m3u8: sets links, audio_link, sub_link, refr, extra_hdr, mal_id and prov_note.
# Every server of every provider is tried at the same time, the best one that answers with a playlist wins
miruro_m3u8() {
    links=""
    audio_link=""
    sub_link=""
    sub_cands=""
    refr=""
    extra_hdr=""
    prov_note=""
    have jq || die "The miruro provider needs jq (brew install jq). Or use --provider hianime."
    miruro_watch "${anime_id#miruro-}" "$1" "${anime_title:-}" || return 1
    mal_id="$miruro_mal"
    _mm_all="$(grep -m 1 '^{"type":"chunk","id":[0-9]*,"data":\[{"episodeNumber":' "$miruro_watch_file" |
        jq -r --arg m "$2" "$miruro_dv"'
        def pick_sub: [ (.subtitles // [])[] | select(((.file // "") != "") and ((.file // "") | test("\\.(m3u8|mpd|mp4|m4s|webm|mkv)([?#]|$)"; "i") | not)) ] as $l
            | (($l | map(select(.default == true and ((.language // "") | startswith("en")))) | .[0])
               // ($l | map(select((.language // "") | startswith("en"))) | .[0])
               // ($l | map(select(.default == true)) | .[0]) // $l[0] // {}) | .file // "";
        .data | dv | (if $m == "dub" then ["dub"] else ["ssub", "sub"] end) as $want
        | [ .tracks[] | select(.track as $t | $want | index($t)) ] | sort_by(.track as $t | $want | index($t)) | .[]
        | .track as $t | .providers[] | . as $p | ($p | pick_sub) as $sub | .servers[]
        | [(.streams // [])[] | select(.format == "hls" or ((.url // "") | test("m3u8")))] as $st | select(($st | length) > 0)
        | [$t, $p.provider, .server, (.headers.Origin // "-"), (.headers.Referer // "-"), (if $sub == "" then "-" else $sub end),
           ($st | map("\(.quality // "-") \(.url)") | join(" "))] | @tsv' 2>/dev/null)"
    [ -n "$_mm_all" ] || return 1

    _mm_dir="$(mktemp -d "${TMPDIR:-/tmp}/ani-miruro-XXXXXX")" || return 1
    for _mm_pass in 1 2; do
        # pass 1 leaves out hosts that failed lately, pass 2 tries everything
        _mm_n=0
        _mm_pids=""
        rm -f "$_mm_dir"/* 2>/dev/null
        _mm_tab="$(printf '\t')"
        printf "%s\n" "$_mm_all" >"$_mm_dir/list"
        while IFS="$_mm_tab" read -r _mm_t _mm_p _mm_s _mm_o _mm_r _mm_sub _mm_st; do
            #shellcheck disable=SC2086
            set -- $_mm_st
            _mm_h="${2#*://}"
            _mm_h="${_mm_h%%/*}"
            [ "$_mm_pass" = 1 ] && miruro_host_dead "$_mm_h" && continue
            _mm_n=$((_mm_n + 1))
            printf "%s\t%s\t%s\t%s\t%s\t%s\n" "$_mm_t" "$_mm_p" "$_mm_s" "$_mm_o" "$_mm_r" "$_mm_sub" >"$_mm_dir/$_mm_n.meta"
            printf "%s\n" "$_mm_st" >"$_mm_dir/$_mm_n.streams"
            printf "%s\n" "$_mm_h" >"$_mm_dir/$_mm_n.host"
            # at most 12 probes at once, the rest is only needed when these fail
            [ "$_mm_n" -le 12 ] || continue
            [ "$_mm_o" = - ] && _mm_o=""
            [ "$_mm_r" = - ] && _mm_r=""
            miruro_try "$_mm_dir/$_mm_n" "$_mm_o" "$_mm_r" $_mm_st &
            _mm_pids="$_mm_pids $!"
        done <"$_mm_dir/list"
        [ "$_mm_n" -gt 0 ] || continue
        _mm_win=""
        _mm_i=1
        _mm_waited=0
        # take the first candidate in preference order that answers; later ones are only looked at when earlier ones failed
        while [ "$_mm_i" -le "$_mm_n" ] && [ "$_mm_i" -le 12 ]; do
            if [ -f "$_mm_dir/$_mm_i.ok" ]; then
                _mm_win="$_mm_i"
                break
            elif [ -f "$_mm_dir/$_mm_i.no" ]; then
                miruro_dead_note "$(cat "$_mm_dir/$_mm_i.host")"
                _mm_i=$((_mm_i + 1))
                _mm_waited=0
            else
                sleep 0.1
                _mm_waited=$((_mm_waited + 1))
                [ "$_mm_waited" -gt 120 ] && _mm_i=$((_mm_i + 1)) && _mm_waited=0
            fi
        done
        # stop whatever is still running
        #shellcheck disable=SC2086
        [ -n "$_mm_pids" ] && kill $_mm_pids 2>/dev/null
        #shellcheck disable=SC2086
        [ -n "$_mm_pids" ] && wait $_mm_pids 2>/dev/null
        [ -n "$_mm_win" ] && break
    done
    if [ -z "$_mm_win" ]; then
        rm -rf "$_mm_dir"
        return 1
    fi

    IFS="$_mm_tab" read -r _mm_t _mm_p _mm_s _mm_o _mm_r _mm_sub <"$_mm_dir/$_mm_win.meta"
    _mm_playlist="$(cat "$_mm_dir/$_mm_win.ok")"
    #shellcheck disable=SC2046,SC2086
    set -- $(cat "$_mm_dir/$_mm_win.streams")
    _mm_master="$2"
    rm -rf "$_mm_dir"
    [ "$_mm_o" = - ] && _mm_o=""
    [ "$_mm_r" = - ] && _mm_r=""
    [ "$_mm_sub" = - ] && _mm_sub=""
    refr="${_mm_r:-$miruro_base/}"
    [ -n "$_mm_o" ] && extra_hdr="Origin: $_mm_o"
    sub_link="$_mm_sub"
    # every English subtitle of every provider (winner's own first), with the headers its host wants: some hosts are
    # unreachable from some networks, so the player tries them all and takes the first that answers
    sub_cands="$(grep -m 1 '^{"type":"chunk","id":[0-9]*,"data":\[{"episodeNumber":' "$miruro_watch_file" |
        jq -r --arg m "$2" "$miruro_dv"'
        .data | dv | (if $m == "dub" then ["dub"] else ["ssub", "sub"] end) as $want
        | [ .tracks[] | select(.track as $t | $want | index($t)) ] | sort_by(.track as $t | $want | index($t)) | .[]
        | .providers[] | . as $p | (.servers[0].headers // {}) as $h
        | [(.subtitles // [])[] | select((.file // "") != "" and ((.language // "") | startswith("en")))] | sort_by(.default != true) | .[]
        | [$p.provider, ($h.Origin // "-"), ($h.Referer // "-"), .file] | @tsv' 2>/dev/null |
        awk -F'\t' -v p="$_mm_p" '{ r[NR] = $0; w[NR] = ($1 == p) } END { for (i = 1; i <= NR; i++) if (w[i]) print r[i]; for (i = 1; i <= NR; i++) if (!w[i]) print r[i] }' |
        awk -F'\t' '!seen[$4]++')"
    case "$_mm_playlist" in
        *'#EXT-X-STREAM-INF'*) parse_master "$_mm_playlist" "$_mm_master" ;;
        *)
            # media playlists, one url per quality
            links=""
            while [ $# -ge 2 ]; do
                _mm_q="${1%p}"
                case "$_mm_q" in '' | - | *[!0-9]*) _mm_q="1080" ;; esac
                links="${links}${_mm_q}p >$2
"
                shift 2
            done
            links="$(printf "%s" "$links" | sort -g -r -s)"
            ;;
    esac
    prov_note="miruro: $_mm_p/$_mm_s ($_mm_t)"
    [ -n "$links" ]
}

# remember a stream host that did not answer
miruro_dead_note() {
    [ -n "$1" ] || return 0
    mkdir -p "$cache"
    printf "%s %s\n" "$(date +%s)" "$1" >>"$miruro_dead" 2>/dev/null
    # keep the file small
    [ "$(wc -l <"$miruro_dead" 2>/dev/null)" -gt 200 ] && tail -n 100 "$miruro_dead" >"$miruro_dead.$$" && mv "$miruro_dead.$$" "$miruro_dead"
    return 0
}

# ---------------------------------------------------------------------------
# MOVIES + SERIES (--movies). Cinemeta (Stremio's public catalog, no key needed) does search, details and episode
# lists, stream resolvers keyed by TMDB id find the streams, Letterboxd adds movie ratings. The idea of which hosts
# to use comes from Dhairya3391/kari (MIT).
# ids carry the kind and the IMDb id: "mv-tt…" (a movie, one episode "1") and "tv-tt…" (a series, its episodes
# numbered 1..N straight through the seasons, so next / continue / resume / the grid work as for anime; the
# season and episode of every number are kept in $cache/eps/<id>.se)
# ---------------------------------------------------------------------------

cine_api="${ANI_CLI_CINEMETA_URL:-https://v3-cinemeta.strem.io}"
solis_api="${ANI_CLI_SOLIS_URL:-https://solis-api.vercel.app}"
cine_agent="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
cine_ua=""   # user agent the stream host wants (set per episode)
cine_opts="" # extra mpv options the stream needs, "prop=value|prop=value" (set per episode)

is_cine() {
    case "$1" in mv-tt[0-9]* | tv-tt[0-9]*) return 0 ;; esac
    return 1
}

# search results (cached for an hour), the usual columns: id, title, poster, -, -, episode count, description, hint.
# movies and series are asked at the same time; exact title matches go first, then both lists take turns
cine_search() {
    _cs_f="$cache/search/c-$(hash_of "$1").tsv"
    if fresh "$_cs_f" 60; then
        cat "$_cs_f"
        return 0
    fi
    have jq || die "Movies and series need jq (brew install jq)."
    _cs_txt="$(printf "%s" "$1" | tr '+' ' ')"
    _cs_q="$(jq -rn --arg q "$_cs_txt" '$q | @uri')"
    _cs_d="$(mktemp -d "${TMPDIR:-/tmp}/ani-cine.XXXXXX")" || return 1
    for _cs_t in movie series; do
        curl -s --compressed --max-time 15 "$cine_api/catalog/$_cs_t/top/search=$_cs_q.json" -o "$_cs_d/$_cs_t" 2>/dev/null &
    done
    wait
    [ -s "$_cs_d/movie" ] || [ -s "$_cs_d/series" ] || {
        rm -rf "$_cs_d"
        die "Connection error: could not reach Cinemeta ($cine_api)"
    }
    _cs_rows="$(for _cs_t in movie series; do
        jq -r --arg t "$_cs_t" '(.metas // [])[] | select((.id // "") | startswith("tt"))
            | [((if $t == "movie" then "mv-" else "tv-" end) + .id), (.name // "" | gsub("[\t\n\r]"; " ")),
               ((.poster // "") | sub("/poster/small/"; "/poster/medium/")), "", "", (if $t == "movie" then "1" else "" end),
               ((.description // "") | gsub("[\t\n\r]"; " ")),
               ((if $t == "movie" then "movie" else "series" end) + (if (.releaseInfo // "") != "" then " · " + .releaseInfo else "" end))]
            | @tsv' "$_cs_d/$_cs_t" 2>/dev/null | awk -v k="$_cs_t" '{ print k "\t" NR "\t" $0 }'
    done | awk -F'\t' -v OFS='\t' -v q="$(printf "%s" "$_cs_txt" | tr '[:upper:]' '[:lower:]')" '
        function norm(s) { s = tolower(s); gsub(/[^a-z0-9]/, "", s); return s }
        { line = $0; sub(/^[^\t]*\t[^\t]*\t/, "", line)
          print ((norm($4) == norm(q)) ? 0 : 1), $2, ($1 == "movie" ? 0 : 1), line }' |
        sort -t "$(printf '\t')" -k1,1n -k2,2n -k3,3n | cut -f 4-)"
    rm -rf "$_cs_d"
    [ -n "$_cs_rows" ] || return 0
    mkdir -p "$cache/search"
    printf "%s\n" "$_cs_rows" >"$_cs_f"
    printf "%s\n" "$_cs_rows"
}

# the Cinemeta details of id $1 as json ({} when unknown). $2 = minutes to keep it (a day by default, 0 = fresh)
cine_meta() {
    _cm_f="$cache/cine/$1.json"
    if [ "${2:-1440}" -gt 0 ] && fresh "$_cm_f" "${2:-1440}"; then
        cat "$_cm_f"
        return 0
    fi
    _cm_t=movie
    case "$1" in tv-*) _cm_t=series ;; esac
    mkdir -p "$cache/cine"
    curl -s --compressed --max-time 15 "$cine_api/meta/$_cm_t/${1#*-}.json" 2>/dev/null |
        jq -c '.meta // empty' >"$_cm_f.tmp" 2>/dev/null && [ -s "$_cm_f.tmp" ] && mv "$_cm_f.tmp" "$_cm_f"
    rm -f "$_cm_f.tmp"
    if [ -s "$_cm_f" ]; then cat "$_cm_f"; else printf "{}"; fi
}

# the episode list (cached for 10 minutes), key <tab> number like the other providers. $2 = fresh skips the cache.
# only episodes that are out are listed, so new episodes show up in "continue" and in --notify
cine_episodes() {
    _ce_f="$cache/eps/$1"
    if [ "$2" != fresh ] && fresh "$_ce_f" 10 && [ -f "$_ce_f.meta" ]; then
        cat "$_ce_f"
        return 0
    fi
    have jq || die "Movies and series need jq (brew install jq)."
    _ce_ttl=60
    [ "$2" = fresh ] && _ce_ttl=0
    _ce_m="$(cine_meta "$1" "$_ce_ttl")"
    [ "$_ce_m" = "{}" ] && die "Connection error: could not load '$1' from Cinemeta"
    mkdir -p "$cache/eps"
    case "$1" in
        mv-*)
            printf "1\t1\n" >"$_ce_f"
            printf "%s" "$_ce_m" | jq -r '"1\t0\t\(.name // "")\(if (.year // "") != "" then " (\(.year))" else "" end)"' >"$_ce_f.meta"
            printf "1\t1\t1\n" >"$_ce_f.se"
            ;;
        *)
            # number, season, episode, title of every released episode (specials, season 0, are left out)
            _ce_rows="$(printf "%s" "$_ce_m" | jq -r '[(.videos // [])[]
                    | select((.season // 0) > 0 and ((.episode // .number // 0) > 0))
                    | select(((.released // .firstAired // "") | .[0:19]) as $r | $r == "" or (($r + "Z") | fromdateiso8601) <= now)]
                | unique_by([.season, (.episode // .number)]) | to_entries[]
                | "\(.key + 1)\t\(.value.season)\t\(.value.episode // .value.number)\t\((.value.name // .value.title // "") | gsub("[\t\r\n]+"; " "))"' 2>/dev/null)"
            [ -n "$_ce_rows" ] || return 0
            printf "%s\n" "$_ce_rows" | awk -F'\t' '{ print $1 "\t" $1 }' >"$_ce_f"
            printf "%s\n" "$_ce_rows" | awk -F'\t' '{ t = "S" $2 "E" $3; if ($4 != "" && $4 !~ /^Episode [0-9]+$/) t = t " · " $4; print $1 "\t0\t" t }' >"$_ce_f.meta"
            printf "%s\n" "$_ce_rows" | cut -f 1-3 >"$_ce_f.se"
            ;;
    esac
    cat "$_ce_f"
}

# "S1E2" for episode number $2 of series $1, nothing for movies
cine_se_label() {
    awk -F'\t' -v e="$2" '$1 == e { print "S" $2 "E" $3; exit }' "$cache/eps/$1.se" 2>/dev/null
}

# the TMDB id of $1 (the resolvers want it): Cinemeta knows it, the TMDB title index is the fallback
cine_tmdb() {
    _ct="$(cine_meta "$1" | jq -r '.moviedb_id // empty' 2>/dev/null)"
    if [ -z "$_ct" ]; then
        _ct_m="$(cine_meta "$1")"
        _ct_name="$(printf "%s" "$_ct_m" | jq -r '.name // empty')"
        _ct_year="$(printf "%s" "$_ct_m" | jq -r '(.year // .releaseInfo // "") | tostring | .[0:4]')"
        _ct_kind=movies
        case "$1" in tv-*) _ct_kind=tv ;; esac
        [ -n "$_ct_name" ] && _ct="$(curl -s --max-time 10 -A "$cine_agent" -G "https://noobsearch.broggl.farm/$_ct_kind" \
            --data-urlencode "q=$_ct_name" --data-urlencode "limit=10" 2>/dev/null |
            jq -r --arg n "$_ct_name" --arg y "$_ct_year" '(.results // []) | (map(select((.year | tostring) == $y and (.title | ascii_downcase) == ($n | ascii_downcase))) + map(select((.year | tostring) == $y)) + .)[0].tmdb_id // empty' 2>/dev/null)"
    fi
    [ -n "$_ct" ] && printf "%s" "$_ct"
}

# resolver: Solis (one hosted api that asks several stream hosts). $1 = work dir, $2 = tmdb id, $3 = movie|tv,
# $4 = season, $5 = episode. writes $1/solis.c (name, quality, url, referer, user agent, mpv options per line)
# and $1/solis.s (language, subtitle url)
cine_res_solis() {
    _rs_q="id=$2&type=$3"
    [ "$3" = tv ] && _rs_q="$_rs_q&season=$4&episode=$5"
    _rs_j="$(curl -s --compressed --max-time 30 -A "$cine_agent" -H 'Accept: application/json' "$solis_api/api/resolve?$_rs_q" 2>/dev/null)"
    [ -n "$_rs_j" ] || return 0
    printf "%s" "$_rs_j" | jq -r '(.sources // [])[] | select((.url // "") | startswith("http"))
        | (.quality // "" | capture("^(?<q>[0-9]+p|4[Kk])( \\((?<b>[^)]*)\\))?$") // {q: "1080p", b: ""}) as $p
        | [("solis/" + ((.backend // .source // $p.b // "") | if . == "" then "?" else . end)), ($p.q | ascii_downcase | sub("4k"; "2160p")),
           .url, (.referer // "-"), (.userAgent // "-"),
           (if (.type // "hls") == "hls" then "demuxer-lavf-o=extension_picky=0" else "-" end)] | @tsv' \
        >"$1/solis.c" 2>/dev/null
    printf "%s" "$_rs_j" | jq -r '[(.subtitles // [])[], ((.sources // [])[] | (.subtitles // [])[])] | unique_by(.url)[]
        | select((.url // "") != "") | [(.language // "und"), (.url | gsub(" "; "%20"))] | @tsv' >"$1/solis.s" 2>/dev/null
}

# resolver: cno.to. its api answers with the HLS master itself, so the api url is the stream
cine_res_cno() {
    _rc_p="movie/$2"
    [ "$3" = tv ] && _rc_p="tv/$2/$4/$5"
    printf "cno\t1080p\thttps://cno.to/api/s/21/%s?v=3\thttps://cno.to/\t-\t-\n" "$_rc_p" >"$1/cno.c"
    curl -s --max-time 10 -A "$cine_agent" -e "https://cno.to/" "https://cno.to/api/subs/list/$_rc_p" 2>/dev/null |
        jq -r --arg p "$_rc_p" '(.files // [])[] | select((.id // "") != "") | [(.lang // "und"), "https://cno.to/api/subs/file/\($p)/\(.id).vtt"] | @tsv' >"$1/cno.s" 2>/dev/null
}

# resolver: vidrift. the embed page carries the stream urls (HLS masters) and subtitles in a json blob
cine_res_vidrift() {
    _rv_p="movie/$2"
    [ "$3" = tv ] && _rv_p="tv/$2/$4/$5"
    _rv_j="$(curl -s --compressed --max-time 12 -A "$cine_agent" -e "https://vidrift.net/" "https://embed.vidrift.net/embed/$_rv_p" 2>/dev/null |
        grep -o 'var embedMeta = {[^<]*' | head -n 1 | sed 's/^var embedMeta = //' | jq -c -n 'input' 2>/dev/null)"
    [ -n "$_rv_j" ] || return 0
    printf "%s" "$_rv_j" | jq -r '[["bigbang", .bigbangUrl], ["vexon", .vexonUrl], ["evion", .evionUrl]][] | select((.[1] // "") | startswith("http"))
        | ["vidrift/" + .[0], "1080p", .[1], "https://embed.vidrift.net/", "-", "-"] | @tsv' >"$1/vidrift.c" 2>/dev/null
    printf "%s" "$_rv_j" | jq -r '(.bigbangSubtitles // [])[] | select((.url // "") | startswith("http")) | [(.lang // "und"), .url] | @tsv' >"$1/vidrift.s" 2>/dev/null
}

# resolver: bingr (servers s40, s70, s62 asked at once; only the original-language tracks, the others are dubs)
cine_res_bingr() {
    _rb_m="$(cine_meta "$anime_id")"
    _rb_body="$(printf "%s" "$_rb_m" | jq -c --arg id "$2" --arg t "$3" --arg s "$4" --arg e "$5" '{t: $t, id: $id,
        query: ({title: (.name // ""), year: ((.year // .releaseInfo // "") | tostring | .[0:4])} + (if $t == "tv" then {season: $s, episode: $e} else {} end))}')"
    _rb_pids=""
    for _rb_s in s40 s70 s62; do
        printf "%s" "$_rb_body" | jq -c --arg srv "$_rb_s" '. + {srv: $srv}' |
            curl -s --max-time 15 -A "$cine_agent" -H 'Origin: https://bingr.st' -e 'https://bingr.st/' -H 'Content-Type: application/json' \
                -d @- "https://api.bingr.st/api/stream" -o "$1/bingr.$_rb_s" 2>/dev/null &
        _rb_pids="$_rb_pids $!"
    done
    #shellcheck disable=SC2086
    wait $_rb_pids
    for _rb_s in s40 s70 s62; do
        jq -r --arg srv "$_rb_s" '(.sources // [])[] | select((.url // "") | startswith("http")) | select((.label // "Original") | test("^Original"; "i"))
            | ["bingr/" + $srv, ((.quality // "1080p") | ascii_downcase), .url, "https://bingr.st/", "-", "-"] | @tsv' "$1/bingr.$_rb_s" 2>/dev/null
    done >"$1/bingr.c"
    for _rb_s in s40 s70 s62; do
        jq -r '(.subtitles // [])[] | select((.url // "") | startswith("http")) | [(.lang // "und"), .url] | @tsv' "$1/bingr.$_rb_s" 2>/dev/null
    done >"$1/bingr.s"
}

# resolver: 111477 (raw mkv/mp4 remux files, very large, no subtitles: the last resort)
cine_res_a11() {
    _ra_cfg="$(printf %s 'https://a.111477.xyz/::sort=file-desc::limit=5' | base64 | tr '+/' '-_' | tr -d '=\n')"
    _ra_p="movie/tmdb:$2"
    [ "$3" = tv ] && _ra_p="series/${anime_id#tv-}:$4:$5"
    curl -s --max-time 12 -A "$cine_agent" "https://st.111477.xyz/config/$_ra_cfg/stream/$_ra_p.json" 2>/dev/null |
        jq -r '(.streams // [])[] | select((.url // "") | startswith("http"))
            | ((.title // .name // "") | (capture("(?<q>2160|1080|720|480)p") | .q) // "1080") as $q
            | ["a11", "\($q)p", .url, "-", "-", "-"] | @tsv' >"$1/a11.c" 2>/dev/null
}

# resolvers in the order they are preferred (ANI_CLI_CINE_RESOLVERS to change it); each runs in the background and
# only writes its two files
cine_resolvers="${ANI_CLI_CINE_RESOLVERS:-cno vidrift solis bingr a11}"

# checks one candidate: $1 = work file, $2 = referer, $3 = user agent, $4 = url. writes $1.ok (first bytes) or $1.no
cine_try() {
    #shellcheck disable=SC2086
    _cy_body="$($curl_exe -sL --compressed -A "${3:-$cine_agent}" ${2:+-e "$2"} --connect-timeout 5 --max-time 10 -r 0-65535 -w ' %{http_code}' "$4" 2>/dev/null)"
    case "${_cy_body##* }" in 2??) ;; *)
        : >"$1.no"
        return 0
        ;;
    esac
    _cy_body="${_cy_body% *}"
    case "$_cy_body" in
        '#EXTM3U'*) printf "%s\n" "$_cy_body" >"$1.ok" ;;
        *)
            # a direct video file (mp4 / mkv / ts) is fine too, a html error page is not
            case "$(printf "%s" "$_cy_body" | head -c 400 | tr '[:upper:]' '[:lower:]')" in
                *'<html'* | *'<!doctype'* | *'error code'* | *'"error"'* | '') : >"$1.no" ;;
                *) : >"$1.ok" ;;
            esac
            ;;
    esac
}

# resolves episode $1 of movie/series $anime_id like the anime providers: sets links, refr, extra_hdr, cine_ua,
# cine_opts, sub_link, sub_cands and prov_note. all resolvers are asked at once, all their streams probed at once,
# the first one in preference order that answers wins
cine_m3u8() {
    links=""
    audio_link=""
    sub_link=""
    sub_cands=""
    refr=""
    extra_hdr=""
    cine_ua=""
    cine_opts=""
    prov_note=""
    mal_id=""
    have jq || die "Movies and series need jq (brew install jq)."
    _cx_tmdb="$(cine_tmdb "$anime_id")"
    [ -n "$_cx_tmdb" ] || return 1
    _cx_kind=movie
    _cx_s=""
    _cx_e=""
    case "$anime_id" in
        tv-*)
            _cx_kind=tv
            [ -s "$cache/eps/$anime_id.se" ] || cine_episodes "$anime_id" >/dev/null
            _cx_se="$(awk -F'\t' -v e="$1" '$1 == e { print $2 " " $3; exit }' "$cache/eps/$anime_id.se" 2>/dev/null)"
            [ -n "$_cx_se" ] || return 1
            _cx_s="${_cx_se% *}"
            _cx_e="${_cx_se#* }"
            ;;
    esac
    _cx_d="$(mktemp -d "${TMPDIR:-/tmp}/ani-cine.XXXXXX")" || return 1
    # only wait for these jobs: a bare wait would also wait for the player that is already open (early_mpv)
    _cx_rp=""
    for _cx_r in $cine_resolvers; do
        "cine_res_$_cx_r" "$_cx_d" "$_cx_tmdb" "$_cx_kind" "$_cx_s" "$_cx_e" &
        _cx_rp="$_cx_rp $!"
    done
    #shellcheck disable=SC2086
    wait $_cx_rp
    for _cx_r in $cine_resolvers; do cat "$_cx_d/$_cx_r.c" 2>/dev/null; done | awk -F'\t' 'NF >= 3 && !seen[$3]++' >"$_cx_d/list"
    if [ ! -s "$_cx_d/list" ]; then
        rm -rf "$_cx_d"
        return 1
    fi
    _cx_tab="$(printf '\t')"
    _cx_win=""
    for _cx_pass in 1 2; do
        # pass 1 leaves out hosts that failed lately, pass 2 tries everything
        _cx_n=0
        _cx_pids=""
        rm -f "$_cx_d"/[0-9]*
        while IFS="$_cx_tab" read -r _cx_name _cx_q _cx_url _cx_ref _cx_ua _cx_op; do
            _cx_h="${_cx_url#*://}"
            _cx_h="${_cx_h%%/*}"
            [ "$_cx_pass" = 1 ] && miruro_host_dead "$_cx_h" && continue
            _cx_n=$((_cx_n + 1))
            printf "%s\t%s\t%s\t%s\t%s\t%s\n" "$_cx_name" "$_cx_q" "$_cx_url" "$_cx_ref" "$_cx_ua" "$_cx_op" >"$_cx_d/$_cx_n.row"
            printf "%s\n" "$_cx_h" >"$_cx_d/$_cx_n.host"
            [ "$_cx_n" -le 12 ] || continue
            [ "$_cx_ref" = - ] && _cx_ref=""
            [ "$_cx_ua" = - ] && _cx_ua=""
            cine_try "$_cx_d/$_cx_n" "$_cx_ref" "$_cx_ua" "$_cx_url" &
            _cx_pids="$_cx_pids $!"
        done <"$_cx_d/list"
        [ "$_cx_n" -gt 0 ] || continue
        _cx_i=1
        _cx_waited=0
        while [ "$_cx_i" -le "$_cx_n" ] && [ "$_cx_i" -le 12 ]; do
            if [ -f "$_cx_d/$_cx_i.ok" ]; then
                _cx_win="$_cx_i"
                break
            elif [ -f "$_cx_d/$_cx_i.no" ]; then
                miruro_dead_note "$(cat "$_cx_d/$_cx_i.host")"
                _cx_i=$((_cx_i + 1))
                _cx_waited=0
            else
                sleep 0.1
                _cx_waited=$((_cx_waited + 1))
                [ "$_cx_waited" -gt 120 ] && _cx_i=$((_cx_i + 1)) && _cx_waited=0
            fi
        done
        #shellcheck disable=SC2086
        [ -n "$_cx_pids" ] && kill $_cx_pids 2>/dev/null
        #shellcheck disable=SC2086
        [ -n "$_cx_pids" ] && wait $_cx_pids 2>/dev/null
        [ -n "$_cx_win" ] && break
    done
    if [ -z "$_cx_win" ]; then
        rm -rf "$_cx_d"
        return 1
    fi
    IFS="$_cx_tab" read -r _cx_name _cx_q _cx_url _cx_ref _cx_ua _cx_op <"$_cx_d/$_cx_win.row"
    _cx_playlist="$(cat "$_cx_d/$_cx_win.ok")"
    # english subtitles of every resolver, the winner's first; mpv takes the first one that answers
    sub_cands="$(for _cx_r in ${_cx_name%%/*} $cine_resolvers; do
        awk -F'\t' -v r="$_cx_r" '$1 ~ /^en/ { print r "\t-\t-\t" $2 }' "$_cx_d/$_cx_r.s" 2>/dev/null
    done | awk -F'\t' '!seen[$4]++')"
    rm -rf "$_cx_d"
    [ "$_cx_ref" = - ] && _cx_ref=""
    [ "$_cx_ua" = - ] && _cx_ua=""
    [ "$_cx_op" = - ] && _cx_op=""
    refr="$_cx_ref"
    cine_ua="$_cx_ua"
    cine_opts="$_cx_op"
    # HLS from these hosts often hides its segments behind other file extensions (.png, .jpg), which ffmpeg refuses.
    # Never force demuxer-lavf-format=hls here: mpv applies it to every file, the subtitle file too, which then fails
    case "$_cx_playlist" in '#EXTM3U'*) cine_opts="demuxer-lavf-o=extension_picky=0" ;; esac
    case "$_cx_playlist" in
        *'#EXT-X-STREAM-INF'*) cine_parse_master "$_cx_playlist" "$_cx_url" ;;
        *) links="${_cx_q:-1080p} >$_cx_url" ;;
    esac
    prov_note="$_cx_name"
    [ -n "$links" ]
}

# fills links from master playlist $1 (fetched from $2). The master itself comes first (mpv picks the best variant and
# the default audio track on its own); single variants are only offered when they carry their own audio, since
# with separate audio renditions (commentary, 5.1, other languages) a lone variant would play silent
cine_parse_master() {
    _cpm_top="$(printf "%s\n" "$1" | awk -F'RESOLUTION=' '/^#EXT-X-STREAM-INF/ && NF > 1 { split($2, r, /[x,]/); if (r[2] + 0 > h) h = r[2] + 0 } END { print (h ? h : 1080) }')"
    links="${_cpm_top}p >$2"
    case "$1" in *'TYPE=AUDIO'*) return 0 ;; esac
    _cpm_vars="$(printf "%s\n" "$1" | awk -v base="$2" '
        BEGIN { root = base; sub(/^[a-z]+:\/\/[^\/]*/, "", root); host = substr(base, 1, length(base) - length(root)); dir = base; sub(/[^\/]*([?#].*)?$/, "", dir) }
        /^#EXT-X-STREAM-INF/ { h = 0; if (match($0, /RESOLUTION=[0-9]+x[0-9]+/)) { r = substr($0, RSTART + 11, RLENGTH - 11); sub(/^[0-9]+x/, "", r); h = r + 0 } want = 1; next }
        want && /^[^#]/ && NF { u = $0; if (u !~ /^https?:\/\//) u = (u ~ /^\//) ? host u : dir u; if (h) print h "p >" u; want = 0 }' | sort -t p -k1,1nr -u)"
    [ -n "$_cpm_vars" ] && links="$links
$_cpm_vars"
}

# Letterboxd rating of movie $1 as json {rating (out of 5), count, url}, cached for a day ({} when unknown)
letterboxd_info() {
    case "$1" in mv-tt*) ;; *) return 1 ;; esac
    _lb_f="$cache/letterboxd/${1#mv-}.json"
    if ! fresh "$_lb_f" 1440; then
        mkdir -p "$cache/letterboxd"
        _lb_page="$(curl -sL --compressed --max-time 10 -A "$cine_agent" -w '\n%{url_effective}' "https://letterboxd.com/imdb/${1#mv-}/" 2>/dev/null)"
        _lb_url="$(printf "%s" "$_lb_page" | tail -n 1)"
        case "$_lb_url" in
            https://letterboxd.com/film/*)
                _lb_r="$(printf "%s" "$_lb_page" | grep -o '"ratingValue":[0-9.]*' | head -n 1 | cut -d : -f 2)"
                _lb_c="$(printf "%s" "$_lb_page" | grep -o '"ratingCount":[0-9]*' | head -n 1 | cut -d : -f 2)"
                jq -nc --arg r "$_lb_r" --arg c "$_lb_c" --arg u "$_lb_url" \
                    '{rating: ($r | tonumber? // null), count: ($c | tonumber? // null), url: $u}' >"$_lb_f"
                ;;
            *) printf "{}" >"$_lb_f" ;;
        esac
    fi
    cat "$_lb_f" 2>/dev/null
}

# your Letterboxd, read from your public profile (ANI_CLI_LETTERBOXD_USER, no login: Letterboxd has no public api).
# the diary RSS (your latest 50 entries: rating, watched date, rewatch, like, TMDB id) and the watchlist pages
letterboxd_user="${ANI_CLI_LETTERBOXD_USER:-}"

# "★★★★½" for a rating out of 5
lb_stars() { awk -v r="$1" 'BEGIN { if (r == "" || r + 0 <= 0) exit; s = ""; for (i = 1; i <= int(r); i++) s = s "★"; if (r - int(r) >= 0.5) s = s "½"; print s }'; }

# your diary (cached 15 min): tmdb id, slug, title, year, rating, watched date, rewatch (1/0), liked (1/0), poster
lb_diary() {
    [ -n "$letterboxd_user" ] || return 1
    _ld_f="$cache/letterboxd/diary-$letterboxd_user.tsv"
    if ! fresh "$_ld_f" 15; then
        mkdir -p "$cache/letterboxd"
        curl -s --compressed --max-time 12 -A "$cine_agent" "https://letterboxd.com/$letterboxd_user/rss/" 2>/dev/null |
            tr '\n\t' '  ' | awk 'BEGIN { RS = "</item>" }
                function tag(t,   v) { if (match($0, "<" t ">[^<]*</" t ">")) { v = substr($0, RSTART, RLENGTH); sub("^<" t ">", "", v); sub("</" t ">$", "", v); return v } return "" }
                /<letterboxd:filmTitle>/ {
                    sub(/^.*<item>/, "") # the first record also holds the feed header and its own <link>
                    link = tag("link"); slug = link; sub(/^.*\/film\//, "", slug); sub(/\/.*$/, "", slug)
                    poster = ""; if (match($0, /<img src="[^"]*"/)) { poster = substr($0, RSTART + 10, RLENGTH - 11) }
                    t = tag("letterboxd:filmTitle"); gsub(/&amp;/, "\\&", t); gsub(/&#039;|&apos;/, "\047", t); gsub(/&quot;/, "\"", t)
                    print tag("tmdb:movieId") "\t" slug "\t" t "\t" tag("letterboxd:filmYear") "\t" tag("letterboxd:memberRating") "\t" \
                        tag("letterboxd:watchedDate") "\t" (tag("letterboxd:rewatch") == "Yes") "\t" (tag("letterboxd:memberLike") == "Yes") "\t" poster
                }' >"$_ld_f.tmp" 2>/dev/null
        [ -s "$_ld_f.tmp" ] && mv "$_ld_f.tmp" "$_ld_f"
        rm -f "$_ld_f.tmp"
    fi
    cat "$_ld_f" 2>/dev/null
}

# your watchlist (cached 6 h, up to 20 pages of 28 asked at once): slug, title, year, in the order Letterboxd shows it
lb_watchlist() {
    [ -n "$letterboxd_user" ] || return 1
    _lw_f="$cache/letterboxd/watchlist-$letterboxd_user.tsv"
    if ! fresh "$_lw_f" 360; then
        mkdir -p "$cache/letterboxd"
        _lw_d="$(mktemp -d "${TMPDIR:-/tmp}/ani-lbw.XXXXXX")" || return 1
        curl -s --compressed --max-time 12 -A "$cine_agent" "https://letterboxd.com/$letterboxd_user/watchlist/" -o "$_lw_d/1" 2>/dev/null
        _lw_n="$(grep -o 'watchlist/page/[0-9]*/' "$_lw_d/1" 2>/dev/null | sed 's|[^0-9]||g' | sort -n | tail -n 1)"
        _lw_n="${_lw_n:-1}"
        [ "$_lw_n" -gt 20 ] && _lw_n=20
        _lw_p=""
        _lw_i=2
        while [ "$_lw_i" -le "$_lw_n" ]; do
            curl -s --compressed --max-time 12 -A "$cine_agent" "https://letterboxd.com/$letterboxd_user/watchlist/page/$_lw_i/" -o "$_lw_d/$_lw_i" 2>/dev/null &
            _lw_p="$_lw_p $!"
            _lw_i=$((_lw_i + 1))
        done
        # shellcheck disable=SC2086
        [ -n "$_lw_p" ] && wait $_lw_p
        _lw_i=1
        while [ "$_lw_i" -le "$_lw_n" ]; do
            tr '\n' ' ' <"$_lw_d/$_lw_i" 2>/dev/null | grep -o 'data-item-name="[^"]*" data-item-slug="[^"]*"'
            _lw_i=$((_lw_i + 1))
        done | sed -E 's|data-item-name="(.*)" data-item-slug="(.*)"|\2\t\1|; s|&amp;|\&|g; s|&#039;|'"'"'|g; s|&quot;|"|g' |
            awk -F'\t' -v OFS='\t' '{ y = ""; t = $2; if (match(t, / \([0-9]{4}\)$/)) { y = substr(t, RSTART + 2, 4); t = substr(t, 1, RSTART - 1) } if (!seen[$1]++) print $1, t, y }' >"$_lw_f.tmp"
        rm -rf "$_lw_d"
        [ -s "$_lw_f.tmp" ] && mv "$_lw_f.tmp" "$_lw_f"
        rm -f "$_lw_f.tmp"
    fi
    cat "$_lw_f" 2>/dev/null
}

# you and movie $1 on Letterboxd as json: {rating, watched, rewatch, liked, watchlist} (null without a username)
lb_me() {
    [ -n "$letterboxd_user" ] || {
        printf "null"
        return 0
    }
    _lm_tmdb="$(cine_meta "$1" | jq -r '.moviedb_id // empty' 2>/dev/null)"
    _lm_slug="$(letterboxd_info "$1" | jq -r '.url // "" | sub("^.*/film/"; "") | sub("/.*$"; "")' 2>/dev/null)"
    _lm_row="$(lb_diary | awk -F'\t' -v t="$_lm_tmdb" -v s="$_lm_slug" '(t != "" && $1 == t) || (s != "" && $2 == s) { print; exit }')"
    _lm_wl=false
    [ -n "$_lm_slug" ] && lb_watchlist | cut -f 1 | grep -qx "$_lm_slug" && _lm_wl=true
    printf "%s" "$_lm_row" | jq -R -s -c --argjson wl "$_lm_wl" --arg u "$letterboxd_user" '
        (split("\t") | if length >= 8 then . else null end) as $r
        | {user: $u, watchlist: $wl} + (if $r then {rating: ($r[4] | tonumber? // null), watched: $r[5], rewatch: ($r[6] == "1"), liked: ($r[7] == "1")} else {} end)'
}

# the IMDb id of a Letterboxd film slug (its page links to IMDb), remembered for good. prints "mv-tt…"
lb_resolve() {
    _lr_map="$cache/letterboxd/imdb-map"
    _lr="$(awk -F'\t' -v s="$1" '$1 == s { print $2; exit }' "$_lr_map" 2>/dev/null)"
    if [ -z "$_lr" ]; then
        _lr="$(curl -s --compressed --max-time 12 -A "$cine_agent" "https://letterboxd.com/film/$1/" 2>/dev/null |
            grep -o 'imdb\.com/title/tt[0-9]*' | head -n 1 | sed 's|.*/||')"
        [ -n "$_lr" ] || return 1
        mkdir -p "$cache/letterboxd"
        printf "%s\t%s\n" "$1" "$_lr" >>"$_lr_map"
    fi
    printf "mv-%s" "$_lr"
}

# --letterboxd-json [diary|watchlist]: both lists for Raycast
lb_json() {
    dep_ch jq
    [ -n "$letterboxd_user" ] || die "Set your Letterboxd username: export ANI_CLI_LETTERBOXD_USER=you (or the Raycast preference)"
    _lj_d="$(lb_diary | jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t")
        | {tmdb: .[0], slug: .[1], title: .[2], year: .[3], rating: (.[4] | tonumber? // null), watched: .[5], rewatch: (.[6] == "1"), liked: (.[7] == "1"), poster: .[8]})')"
    _lj_w="$(lb_watchlist | jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t") | {slug: .[0], title: .[1], year: .[2]})')"
    jq -nc --arg u "$letterboxd_user" --argjson d "${_lj_d:-[]}" --argjson w "${_lj_w:-[]}" --arg only "${1:-}" \
        '{user: $u} + (if $only == "watchlist" then {} else {diary: $d} end) + (if $only == "diary" then {} else {watchlist: $w} end)'
    exit 0
}

# rows for the terminal picker: diary and/or watchlist as search results ("lbx-<slug>" ids, resolved when picked)
lb_rows() {
    case "${1:-all}" in
        diary | all) lb_diary | awk -F'\t' '{ s = ""; r = $5 + 0; for (i = 1; i <= int(r); i++) s = s "★"; if (r - int(r) >= 0.5) s = s "½"
            print "lbx-" $2 "\t" $3 "\t" $9 "\t\t\t1\t\tdiary · " ($4 != "" ? $4 " · " : "") (s != "" ? s " · " : "") "watched " $6 ($7 == 1 ? " (rewatch)" : "") }' ;;
    esac
    case "${1:-all}" in
        watchlist | all) lb_watchlist | awk -F'\t' '{ print "lbx-" $1 "\t" $2 "\t\t\t\t1\t\twatchlist" ($3 != "" ? " · " $3 : "") }' ;;
    esac
}

# details of a movie/series for previews and Raycast: Cinemeta fields + seasons/episodes + the Letterboxd rating
cine_info() {
    _ci_lb="$(letterboxd_info "$1")"
    _ci_me=null
    case "$1" in mv-*) _ci_me="$(lb_me "$1")" ;; esac
    cine_meta "$1" | jq -c --argjson lb "${_ci_lb:-null}" --argjson me "${_ci_me:-null}" '{
        type, name, year: (.year // .releaseInfo // null), releaseInfo, imdbRating, runtime, genres, director, writer,
        cast: ((.cast // [])[:6]), country, awards, description, poster, background, logo, status,
        seasons: ([(.videos // [])[] | .season // 0 | select(. > 0)] | unique | length),
        episodes: ([(.videos // [])[] | select((.season // 0) > 0)] | length),
        letterboxd: (if ($lb // {}) == {} then null else $lb + {me: $me} end)}' 2>/dev/null
}

# the preview pane for a movie/series ($1 = id, poster + title already drawn by preview_main)
cine_preview() {
    _cp_i="$(cine_info "$1")"
    [ -n "$_cp_i" ] || return 0
    printf "%s" "$_cp_i" | jq -r '
        def k: if . >= 1000000 then "\((. / 100000 | round) / 10)M" elif . >= 1000 then "\(. / 1000 | round)k" else tostring end;
        ([(if .imdbRating then "IMDb ★ \(.imdbRating)" else empty end),
          (if .letterboxd.rating then "Letterboxd ★ \(.letterboxd.rating)/5" + (if .letterboxd.count then " (\(.letterboxd.count | k))" else "" end) else empty end)] | join("  ·  ")),
        ([(.year // empty | tostring), (.runtime // empty), (if .type == "series" and .seasons > 0 then "\(.seasons) season\(if .seasons > 1 then "s" else "" end) · \(.episodes) eps" else empty end), (.status // empty)] | join("  ·  ")),
        ((.genres // []) | join(" · ")),
        (if (.director // []) | length > 0 then "Dir. " + (.director | join(", ")) else "" end),
        (if (.cast // []) | length > 0 then (.cast[:4] | join(", ")) else "" end)' 2>/dev/null |
        awk 'BEGIN { c[1] = 111; c[2] = 146; c[3] = 151; c[4] = 216; c[5] = 146 } { n++; if ($0 != "") printf "\033[38;5;%dm%s\033[0m\n", c[n], $0 }'
    # you on Letterboxd: your rating + when you watched it, or that it is on your watchlist
    _cp_me="$(printf "%s" "$_cp_i" | jq -r '
        def stars: ([range(0; floor)] | map("★") | join("")) + (if . - floor >= 0.5 then "½" else "" end);
        .letterboxd.me // empty | [
        (if .watched then "You: " + (if .rating then (.rating | stars) + " · " else "" end) + "watched " + .watched
            + (if .rewatch then " (rewatch)" else "" end) + (if .liked then " ♥" else "" end) else empty end),
        (if .watchlist then "On your watchlist" else empty end)] | join("  ·  ")' 2>/dev/null)"
    [ -n "$_cp_me" ] && printf "\033[1;38;5;114m%s\033[0m\n" "$_cp_me"
    cine_desc="$(printf "%s" "$_cp_i" | jq -r '.description // empty')"
}

# ---------------------------------------------------------------------------
# providers. every id carries its provider: miruro ids are "miruro-<anilist id>", movies/series "mv-tt…" / "tv-tt…",
# all others are hianime ids. the active provider ($provider) is only used for searching, playing follows the id
# ---------------------------------------------------------------------------

prov_of() {
    case "$1" in
        miruro-[0-9]*) printf "miruro" ;;
        mv-tt[0-9]* | tv-tt[0-9]*) printf "cine" ;;
        *) printf "hianime" ;;
    esac
}

anime_search() {
    case "$provider" in
        miruro) miruro_search "$@" ;;
        hianime) hianime_search "$@" ;;
        *) die "Unknown provider '$provider', use miruro or hianime" ;;
    esac
}

# the search the user sees, following $media: anime, cine (movies + series), movies, series, or all of them.
# "all" asks anime and movies/series at the same time (one failing does not stop the other); exact title matches come
# first, then the kinds take turns. anime rows get "anime · SUB n · DUB n" as their hint so every row says what it is
media_search() {
    case "$media" in
        anime) anime_search "$@" ;;
        cine) cine_search "$@" ;;
        movies) cine_search "$@" | awk -F'\t' '$1 ~ /^mv-/' ;;
        series) cine_search "$@" | awk -F'\t' '$1 ~ /^tv-/' ;;
        all)
            _msd="$(mktemp -d "${TMPDIR:-/tmp}/ani-all.XXXXXX")" || return 1
            (anime_search "$@") >"$_msd/a" 2>/dev/null &
            _msp="$!"
            (cine_search "$@") >"$_msd/c" 2>/dev/null &
            _msp="$_msp $!"
            # shellcheck disable=SC2086
            wait $_msp
            if [ ! -s "$_msd/a" ] && [ ! -s "$_msd/c" ]; then
                rm -rf "$_msd"
                return 0
            fi
            {
                awk -F'\t' -v OFS='\t' 'NF { h = "anime"; if ($4 != "") h = h " · SUB " $4; if ($5 != "") h = h " · DUB " $5
                    $8 = h; print "a", NR, $0 }' "$_msd/a"
                awk -F'\t' 'NF { print (($1 ~ /^mv-/) ? "m" : "s") "\t" (++n[$1 ~ /^mv-/]) "\t" $0 }' "$_msd/c"
            } | awk -F'\t' -v OFS='\t' -v q="$(printf "%s" "$1" | tr '+' ' ')" '
                function norm(x) { x = tolower(x); gsub(/[^a-z0-9]/, "", x); return x }
                { line = $0; sub(/^[^\t]*\t[^\t]*\t/, "", line)
                  print ((norm($4) == norm(q)) ? 0 : 1), $2, index("ams", $1), line }' |
                sort -t "$(printf '\t')" -k1,1n -k2,2n -k3,3n | cut -f 4-
            rm -rf "$_msd"
            ;;
        *) die "Unknown --media '$media': use all, anime, cine, movies or series" ;;
    esac
}

# moves every record of show id $1 over to id $2 (history, watched episodes, resume positions, notifications)
migrate_id() {
    for _mi_f in "$histfile:2" "$watchedfile:1" "$progressfile:1" "$notifiedfile:1"; do
        _mi_file="${_mi_f%:*}"
        _mi_col="${_mi_f##*:}"
        [ -s "$_mi_file" ] || continue
        awk -F'\t' -v OFS='\t' -v c="$_mi_col" -v old="$1" -v new="$2" '
            { rows[NR] = $0; if ($c == new) has = 1 }
            END { for (i = 1; i <= NR; i++) { $0 = rows[i]
                  if ($c == old) { if (has) continue; $c = new }
                  print } }' "$_mi_file" >"$_mi_file.new" && mv "$_mi_file.new" "$_mi_file"
    done
}

# an id from the other provider (older history entries): find the same show on the active provider by its exact title,
# move its records over so continue keeps working, and print the id to use. Keeps the old id when nothing matches
remap_legacy() {
    if [ "$(prov_of "$1")" = "$provider" ] || [ "$(prov_of "$1")" = cine ] || [ -z "$2" ]; then
        printf "%s" "$1"
        return 0
    fi
    _rl_new="$(anime_search "$(printf "%s" "$2" | sed 's| |+|g')" 2>/dev/null |
        awk -F'\t' -v t="$(printf "%s" "$2" | tr '[:upper:]' '[:lower:]')" 'tolower($2) == t { print $1; exit }')"
    if [ -n "$_rl_new" ]; then
        migrate_id "$1" "$_rl_new"
        printf "%s" "$_rl_new"
    else
        printf "%s" "$1"
    fi
}

# the provider's own episode list (a function of its own: macOS /bin/sh misparses a case statement inside $( ))
provider_episodes() {
    case "$(prov_of "$1")" in
        miruro) miruro_episodes "$1" "$2" ;;
        cine) cine_episodes "$1" "$2" ;;
        *) hianime_episodes "$1" "$2" ;;
    esac
}

anime_episodes() {
    _ae_f="$cache/eps/$1"
    # "stale": continue watching only needs the next episode number, a list up to 6 hours old does (fast, no network)
    if [ "$2" = stale ] && fresh "$_ae_f" 360 && [ -f "$_ae_f.meta" ]; then
        cat "$_ae_f"
        return 0
    fi
    _ae_mode="$2"
    [ "$_ae_mode" = stale ] && _ae_mode=""
    _ae_out="$(provider_episodes "$1" "$_ae_mode")"
    # a refresh that failed or came back empty never wipes out a list we already had
    if [ -z "$(printf "%s" "$_ae_out" | tr -d '[:space:]')" ]; then
        [ -s "$_ae_f" ] || return 1
        cat "$_ae_f"
        return 0
    fi
    printf "%s\n" "$_ae_out"
}

# episode details of show $1, written by anime_episodes: number <tab> filler (1/0) <tab> title, one row per episode
ep_meta_file() { printf "%s/eps/%s.meta" "$cache" "$1"; }

# succeeds when episode $2 of show $1 is a filler
is_filler() {
    awk -F'\t' -v e="$2" '$1 == e { f = ($2 == 1); exit } END { exit !f }' "$(ep_meta_file "$1")" 2>/dev/null
}

# " · filler" after an episode number in messages and titles ($1 = show, $2 = episode), nothing for canon
filler_note() { is_filler "$1" "$2" && printf " · filler"; return 0; }

# filler skip: one switch shared with mpv (ani.lua keeps auto_skip / auto_next / skip_filler in this file).
# ANI_CLI_SKIP_FILLER=1/0 overrides it for one run
auto_state_file="$hist_dir/mpv-auto.conf"
skip_filler_on() {
    case "${ANI_CLI_SKIP_FILLER:-}" in 1) return 0 ;; 0) return 1 ;; esac
    grep -q '^skip_filler=1' "$auto_state_file" 2>/dev/null
}
# $1 = 1 / 0, the other switches in the file stay as they are
skip_filler_set() {
    mkdir -p "$hist_dir"
    { grep -v '^skip_filler=' "$auto_state_file" 2>/dev/null; printf "skip_filler=%s\n" "$1"; } >"$auto_state_file.tmp" &&
        mv "$auto_state_file.tmp" "$auto_state_file"
}

# the episode after (or with $3 = prev, before) episode $2 of show $1. stdin: the episode list.
# with filler skip on, filler episodes are passed over. prints nothing at the end of the list
ep_neighbour() {
    _en_sf=0
    skip_filler_on && _en_sf=1
    awk -v e="$2" -v w="${3:-next}" -v sf="$_en_sf" -v meta="$(ep_meta_file "$1")" '
        BEGIN { if (sf) while ((getline l < meta) > 0) { split(l, m, "\t"); if (m[2] == 1) fl[m[1]] = 1 } }
        NF { n++; ep[n] = $1; if ($1 == e) at = n }
        END {
            # "0" without an episode 0 = nothing watched yet (a movie that was opened but not finished)
            if (!at && e == "0" && w == "next") { for (i = 1; i <= n; i++) if (!(ep[i] in fl)) { print ep[i]; exit } exit }
            if (!at) exit
            d = (w == "prev") ? -1 : 1
            for (i = at + d; i >= 1 && i <= n; i += d) if (!(ep[i] in fl)) { print ep[i]; exit }
        }'
}

anime_m3u8() {
    case "$(prov_of "$anime_id")" in
        miruro) miruro_m3u8 "$@" ;;
        cine) cine_m3u8 "$@" ;;
        *) hianime_m3u8 "$@" ;;
    esac
}

# resolves episode $1 in mode $2 (sub/dub): sets links (quality >url per line), sub_link, mal_id and refr
hianime_m3u8() {
    extra_hdr=""
    prov_note="hianime.at"
    _ep_id=$(printf "%s" "$episode_maps" | sed -nE "s|^([0-9]+)\t${1}$|\1|p")
    #shellcheck disable=SC2059
    _servers="$(hianime_curl "$(printf "$servers_api" "$_ep_id")" | sed 's|\\"|"|g; s|server-item|\
server-item|g')"
    # only the zokoanime embed is understood by deobfuscate_blob, the other servers use different players
    _hash="$(printf "%s\n" "$_servers" | sed -nE 's|.*data-type="'"$2"'".*data-server-name="ZokoAnime".*data-hash="([^"]*)".*|\1|p' | head -n 1)"
    _embed="$(b64_decode "$_hash")"
    [ -z "$_embed" ] && return 1
    # the stream host wants the embed site as referer, and the embed url carries the mal id for ani-skip
    refr="$(printf "%s" "$_embed" | sed -E 's|^(https?://[^/]*).*|\1/|')"
    mal_id="$(printf "%s" "$_embed" | sed -nE 's|.*/mal/([0-9]+)/.*|\1|p')"
    _blob="$(hianime_curl "$_embed" | sed -nE 's|.*window\.__P="([^"]*)".*|\1|p')"
    [ -z "$_blob" ] && return 1
    _json="$(deobfuscate_blob "$_blob")"
    _m3u8_master="$(printf "%s" "$_json" | sed -nE 's|.*"src":"([^"]*\.m3u8[^"]*)".*|\1|p')"
    [ -z "$_m3u8_master" ] && return 1
    sub_link="$(printf "%s" "$_json" | sed 's|.*"subtitles":\[||; s|}\].*||; s|},{|}\
{|g' | grep -m 1 '"default":true' | sed -nE 's|.*"src":"([^"]*)".*|\1|p')"
    _playlist="$(hianime_curl "$_m3u8_master" -e "$refr")"
    parse_master "$_playlist" "$_m3u8_master"
    [ -n "$links" ]
}

# fills links (quality >url per line, best first) and audio_link from the master playlist text $1 fetched from $2.
# quality variants are relative to the master playlist
parse_master() {
    links="$(printf "%s\n" "$1" | sed 's|^#EXT-X-STREAM.*x||g; s|,.*|p|g; /^#/d; $!N; s|\n| >|;/EXT-X-I-FRAME/d' | sed "\|>https*://|!s|>|>${2%/*}/|" | sort -g -r -s)"
    audio_link="$(printf "%s\n" "$1" | sed -nE '/^#EXT-X-MEDIA:TYPE=AUDIO,.*DEFAULT=YES/{s|.*URI="([^"]*)".*|\1|p;q;}' | sed "\|^https*://|!s|^|${2%/*}/|")"
}

# select the quality according to the setting
select_quality() {
    case "$1" in
        best) _result=$(printf "%s" "$links" | head -n 1) ;;
        worst) _result=$(printf "%s" "$links" | grep -E '^[0-9]{3,4}' | tail -n 1) ;;
        *)
            # accept 720, 720p and the "720 " the quality menu hands back
            _wanted="$(printf "%s" "${1%p}" | tr -d ' ')"
            _result=$(printf "%s" "$links" | grep -m 1 "^${_wanted}p\? ") ;;
    esac
    [ -z "$_result" ] && printf "\33[2K\r\033[1;33m%s\033[0m\n" "$1 not found, defaulting to best" >&2 && _result=$(printf "%s" "$links" | head -n 1)

    video_link=$(printf "%s" "$_result" | cut -d ">" -f 2)
}

# gets embed url, collects direct links and selects one with desired quality into $episode.
# retries once, and falls back to the other audio track when the chosen one has no sources
get_video_link() {
    status "finding a stream"
    if is_cine "$anime_id"; then
        anime_m3u8 "$ep_no" || anime_m3u8 "$ep_no" || die "No stream found for $(media_label) (the stream hosts did not answer, try again later)"
        info "$prov_note links fetched"
        select_quality "$quality"
        [ -z "$video_link" ] && die "No valid stream for $(media_label)"
        return 0
    fi
    anime_m3u8 "$ep_no" "$mode" || anime_m3u8 "$ep_no" "$mode" || {
        _other=dub
        [ "$mode" = dub ] && _other=sub
        printf "\33[2K\r\033[1;33m%s\033[0m\n" "No $mode sources for episode $ep_no, trying $_other" >&2
        anime_m3u8 "$ep_no" "$_other" || die "No sources found for $mode!"
        mode="$_other"
    }
    info "$prov_note links fetched ($mode)"
    select_quality "$quality"
    # should never trigger but just in case
    if printf "%s" "$ep_list" | grep -q "^$ep_no$"; then
        [ -z "$video_link" ] && die "Episode is released, but no valid sources!"
    else
        [ -z "$video_link" ] && die "Episode not released!"
    fi
}

# provide countdown for the next episode release both sub and dub
time_until_next_ep() {
    animeschedule="https://animeschedule.net"
    _query="$(printf "%s" "$*" | tr ' ' '+')"
    $curl_exe -s -G "$animeschedule/api/v3/anime" --data "q=${_query}" | sed 's|},{"id"|\
|g' | while read -r _entry; do
        _route=$(printf "%s" "$_entry" | sed -nE 's|.*"route":"([^"]*)",.*|\1|p')
        _eng_title=$(printf '%s' "$_entry" | sed -nE 's|.*"english":"([^"]*)".*|\1|p')
        [ -z "$_eng_title" ] && _eng_title=$(printf '%s' "$_entry" | sed -nE 's|.*,"title":"([^"]*)".*|\1|p')
        [ -z "$_eng_title" ] && _eng_title="N/A"
        _jpn_title=$(printf '%s' "$_entry" | sed -nE 's|.*"romaji":"([^"]*)".*|\1|p')
        [ -z "$_jpn_title" ] && _jpn_title="N/A"
        _status=$(printf '%s' "$_entry" | sed -nE 's|.*"status":"([^"]*)".*|\1|p')
        [ -z "$_status" ] && _status="Unknown"

        case "$_status" in
            Ongoing) _color="33" ;;
            Finished) _color="32" ;;
            *) _color="36" ;;
        esac

        printf "Eng: %s\n" "$_eng_title"
        printf "Jpn: %s\n" "$_jpn_title"
        printf "Status: \033[1;%sm%s\033[0m\n" "$_color" "$_status"

        if [ "$_status" != "Finished" ]; then
            _page="$($curl_exe -s "$animeschedule/anime/$_route")"
            _sub_ep=$(printf "%s" "$_page" | sed -nE 's|.*release-time-type-subs"[^>]*><span class="release-time-episode-number">Episode ([0-9]+)</span>.*|\1|p' | head -n 1)
            _dub_ep=$(printf "%s" "$_page" | sed -nE 's|.*release-time-type-dub"[^>]*><span class="release-time-episode-number">Episode ([0-9]+)</span>.*|\1|p' | head -n 1)
            _sub_countdown=$(printf "%s" "$_page" | sed -nE 's|.*class="countdown-time" datetime="([^"]*)".*|\1|p' | head -n 1)
            _dub_countdown=$(printf "%s" "$_page" | sed -nE 's|.*class="countdown-time countdown-time-dub" datetime="([^"]*)".*|\1|p' | head -n 1)

            [ -n "$_sub_ep" ] && [ -n "$_sub_countdown" ] &&
                printf "Next Sub: Episode %s in \033[1;%sm%s\033[0m\n" "$_sub_ep" "$_color" "$_sub_countdown" || printf "Next Sub: N/A\n"
            [ -n "$_dub_ep" ] && [ -n "$_dub_countdown" ] &&
                printf "Next Dub: Episode %s in \033[1;%sm%s\033[0m\n" "$_dub_ep" "$_color" "$_dub_countdown" || printf "Next Dub: N/A\n"
        fi
        printf "\n"
    done
    exit 0
}

# ---------------------------------------------------------------------------
# METADATA + PREVIEW (AniList, posters)
# ---------------------------------------------------------------------------

anilist_search_q='query($s:String){Page(perPage:8){media(search:$s,type:ANIME,sort:SEARCH_MATCH){id idMal title{romaji english} format status episodes season seasonYear averageScore genres studios(isMain:true){nodes{name}} nextAiringEpisode{episode timeUntilAiring} description(asHtml:false) coverImage{large}}}}'

# prints the cached AniList Media json for a title ({} when unknown), refreshed daily
anilist_info() {
    _af="$cache/anilist/$(hash_of "$1").json"
    if ! fresh "$_af" 1440; then
        mkdir -p "$cache/anilist"
        jq -n --arg q "$anilist_search_q" --arg s "$1" '{query:$q,variables:{s:$s}}' |
            curl -s --max-time 8 -H 'Content-Type: application/json' -d @- "$anilist_api" |
            jq -c --arg t "$1" '
                def norm: ascii_downcase | gsub("[^a-z0-9]"; "");
                (.data.Page.media // []) as $m
                | ([$m[] | select(((.title.english // "") | norm) == ($t | norm) or ((.title.romaji // "") | norm) == ($t | norm))] + $m)[0] // {}' >"$_af.tmp" 2>/dev/null && [ -s "$_af.tmp" ] && mv "$_af.tmp" "$_af"
        rm -f "$_af.tmp"
    fi
    cat "$_af" 2>/dev/null
}

# MAL rating (+ your list entry and comments when you are logged in) for a title, as json. --fresh skips the cache.
# the MAL id comes from the AniList lookup. logged in -> MAL api with your token, client id only -> public
# MAL api, nothing -> Jikan (public, ratings only). cached 2 min when logged in, a day otherwise.
mal_info() {
    have jq || return 1
    _mid="$(anilist_info "$1" | jq -r '.idMal // empty')"
    [ -z "$_mid" ] && return 1
    _tok="$(mal_token 2>/dev/null)"
    _mf="$cache/mal/$_mid.pub.json"
    _ttl=1440
    if [ -n "$_tok" ]; then
        _mf="$cache/mal/$_mid.me.json"
        _ttl=2
    fi
    if [ "$mal_fresh" = 1 ] || ! fresh "$_mf" "$_ttl"; then
        mkdir -p "$cache/mal"
        _fields="mean,rank,popularity,num_scoring_users,num_episodes,my_list_status{status,score,num_episodes_watched,is_rewatching,comments,tags}"
        if [ -n "$_tok" ]; then
            curl -sg --max-time 8 -H "Authorization: Bearer $_tok" "$mal_api/anime/$_mid?fields=$_fields"
        elif [ -n "$mal_client_id" ]; then
            curl -sg --max-time 8 -H "X-MAL-CLIENT-ID: $mal_client_id" "$mal_api/anime/$_mid?fields=$_fields"
        else
            curl -s --max-time 8 "https://api.jikan.moe/v4/anime/$_mid" |
                jq '.data | {id: .mal_id, mean: .score, rank: .rank, popularity: .popularity, num_scoring_users: .scored_by, num_episodes: .episodes}'
        fi | jq -c '{id, mean, rank, popularity, scored_by: .num_scoring_users, episodes: .num_episodes, my: (.my_list_status // null)} | select(.id != null)' >"$_mf.tmp" 2>/dev/null
        [ -s "$_mf.tmp" ] && mv "$_mf.tmp" "$_mf"
        rm -f "$_mf.tmp"
    fi
    cat "$_mf" 2>/dev/null
}

# stdin: "id \t poster url" lines. downloads the missing posters in parallel and waits for them
prefetch_posters() {
    mkdir -p "$cache/poster"
    while IFS="	" read -r _pid _purl; do
        [ -n "$_purl" ] && [ ! -s "$cache/poster/$_pid.jpg" ] &&
            curl -sL --max-time 10 -o "$cache/poster/$_pid.jpg" "$_purl" 2>/dev/null &
    done
    wait
}

# writes one file per result so the (separate process) preview can look it up by id
store_items() {
    mkdir -p "$cache/items"
    printf "%s\n" "$1" | awk -F'\t' -v d="$cache/items" '$1 != "" { f = d "/" $1 ".tsv"; print > f; close(f) }'
}

# chafa format flag for the configured/detected preview mode, empty output = no images
preview_format() {
    _pm="$preview_mode"
    if [ "$_pm" = auto ]; then
        case "${TERM_PROGRAM:-}$TERM" in
            *ghostty* | *kitty* | *WezTerm*) _pm=kitty ;;
            *iTerm*) _pm=iterm ;;
            *) _pm=symbols ;;
        esac
    fi
    # graphics protocols only reach the terminal through tmux when passthrough is on
    if [ -n "$TMUX" ] && { [ "$_pm" = kitty ] || [ "$_pm" = iterm ]; }; then
        [ "$(tmux show -gv allow-passthrough 2>/dev/null)" = off ] && _pm=symbols
        [ -z "$(tmux show -gv allow-passthrough 2>/dev/null)" ] && _pm=symbols
    fi
    case "$_pm" in
        none) return 1 ;;
        sixel) printf "sixels" ;;
        *) printf "%s" "$_pm" ;;
    esac
}

# fzf --preview entrypoint: $1 = result id
preview_main() {
    _item="$cache/items/$1.tsv"
    [ -f "$_item" ] || exit 0
    _title="$(cut -f 2 "$_item")"
    _poster_url="$(cut -f 3 "$_item")"
    _eps_sub="$(cut -f 4 "$_item")"
    _eps_dub="$(cut -f 5 "$_item")"
    _desc="$(cut -f 7 "$_item")"
    _cols="${FZF_PREVIEW_COLUMNS:-60}"
    _lines="${FZF_PREVIEW_LINES:-30}"

    _meta=""
    is_cine "$1" || { have jq && _meta="$(anilist_info "$_title")"; }
    [ -z "$_poster_url" ] && [ -n "$_meta" ] && _poster_url="$(printf "%s" "$_meta" | jq -r '.coverImage.large // empty')"

    _img="$cache/poster/$1.jpg"
    if [ ! -s "$_img" ] && [ -n "$_poster_url" ]; then
        mkdir -p "$cache/poster"
        curl -sL --max-time 8 -o "$_img" "$_poster_url" 2>/dev/null
    fi
    if [ -s "$_img" ] && have chafa && _fmt="$(preview_format)"; then
        chafa -f "$_fmt" --symbols=block+border+space-wide --colors="$preview_colors" --animate=off --size="${_cols}x$((_lines * 6 / 10))" "$_img" 2>/dev/null
        printf "\n"
    fi

    printf "\033[1;38;5;183m%s\033[0m\n" "$_title"
    if is_cine "$1"; then
        cine_desc=""
        have jq && cine_preview "$1"
        [ -n "$cine_desc" ] && _desc="$cine_desc"
        if [ -n "$_desc" ]; then
            printf "\n\033[38;5;146m"
            printf "%s\n" "$_desc" | fold -s -w "$_cols"
            printf "\033[0m"
        fi
        exit 0
    fi
    [ -n "$_eps_sub$_eps_dub" ] && printf "\033[38;5;103mSUB %s · DUB %s\033[0m\n" "${_eps_sub:--}" "${_eps_dub:--}"
    awk -F'\t' 'NF { n++ } $2 == 1 { f++ } END { if (f) printf "\033[38;5;173mFiller: %d of %d episodes\033[0m\n", f, n }' "$(ep_meta_file "$1")" 2>/dev/null
    if [ -n "$_meta" ] && [ "$_meta" != "{}" ]; then
        printf "%s" "$_meta" | jq -r '
            "★ \(.averageScore // "?")  ·  \(.format // "?")  ·  \(.episodes // "?") eps  ·  \(.status // "?")",
            ([(.season // ""), (.seasonYear // "" | tostring), (.studios.nodes[0].name // "")] | map(select(. != "")) | join("  ·  ")),
            ((.genres // []) | join(" · ")),
            (if .nextAiringEpisode then "Next: episode \(.nextAiringEpisode.episode) in \((.nextAiringEpisode.timeUntilAiring / 3600 | floor))h" else "" end)' 2>/dev/null |
            awk 'BEGIN { c[1] = 111; c[2] = 146; c[3] = 151; c[4] = 216 } { n++; if ($0 != "") printf "\033[38;5;%dm%s\033[0m\n", c[n], $0 }'
        _long="$(printf "%s" "$_meta" | jq -r '.description // empty' | sed 's|<br */\?>| |g; s|<[^>]*>||g')"
        [ -n "$_long" ] && _desc="$_long"
    fi
    if have jq; then
        _mal="$(mal_info "$_title")"
        if [ -n "$_mal" ]; then
            printf "%s" "$_mal" | jq -r '
                "MAL ★ \(.mean // "?")" + (if .rank then "  ·  #\(.rank)" else "" end) + (if .scored_by then "  ·  " + (if .scored_by >= 1000000 then "\((.scored_by / 100000 | round) / 10)M" elif .scored_by >= 1000 then "\((.scored_by / 1000 | round))k" else "\(.scored_by)" end) + " ratings" else "" end)' |
                awk '{ printf "\033[38;5;111m%s\033[0m\n", $0 }'
            printf "%s" "$_mal" | jq -r 'select(.my != null) | "You: \(.my.status // "?" | gsub("_"; " "))" + (if (.my.score // 0) > 0 then "  ·  scored \(.my.score)/10" else "" end) + "  ·  \(.my.num_episodes_watched // 0)/\(if (.episodes // 0) > 0 then .episodes else "?" end) eps"' |
                awk '{ printf "\033[1;38;5;216m%s\033[0m\n", $0 }'
            _note="$(printf "%s" "$_mal" | jq -r '.my.comments // empty')"
            [ -n "$_note" ] && printf "\033[3;38;5;216m\"%s\"\033[0m\n" "$(printf "%s" "$_note" | fold -s -w "$_cols")"
        fi
    fi
    if [ -n "$_desc" ]; then
        printf "\n\033[38;5;146m"
        printf "%s\n" "$_desc" | fold -s -w "$_cols"
        printf "\033[0m"
    fi
    exit 0
}

# episode rows for the pickers, in ep_list order: number <tab> filler (1/0) <tab> state <tab> title
# state: w = watched, n = the next one to watch (first unwatched after the last in history, not a filler while filler
# skip is on), - = neither
episode_rows() {
    _er_last="$(awk -F'\t' -v id="$anime_id" '$2 == id { print $1 }' "$histfile" | tail -n 1)"
    _er_sf=0
    skip_filler_on && _er_sf=1
    printf "%s\n" "$ep_list" | awk -F'\t' -v meta="$(ep_meta_file "$anime_id")" -v sf="$_er_sf" \
        -v seen="$(watched_list "$anime_id" | tr '\n' ' ')" -v last="$_er_last" '
        BEGIN {
            n = split(seen, a, " "); for (i = 1; i <= n; i++) s[a[i]] = 1
            while ((getline l < meta) > 0) { split(l, m, "\t"); fl[m[1]] = m[2]; ti[m[1]] = m[3] }
        }
        NF {
            st = "-"
            if ($1 in s) st = "w"
            else if (!nx && (last == "" || $1 + 0 > last + 0) && !(sf && fl[$1] == 1)) { st = "n"; nx = 1 }
            print $1 "\t" (fl[$1] == 1 ? 1 : 0) "\t" st "\t" ti[$1]
        }'
}

# draws one frame of the episode grid. stdin: episode_rows. vars: cur (row of the cursor), sel (row where a range
# starts), buf + bad (typed episode number, bad = no such episode), msg, title, size ("lines cols"), cols, ps (page size),
# hasmeta (filler data is known), sf (filler skip is on)
episode_grid_awk='
function rep(s, k,   o) { o = ""; while (k-- > 0) o = o s; return o }
function lpad(s, w) { return rep(" ", w - length(s)) s }
function zpad(s, w) { return (s ~ /^[0-9]+$/) ? rep("0", w - length(s)) s : s }
function ln(s) { out = out s E "0m" E "K\n" }
BEGIN { E = "\033["; split(size, sz, " "); H = sz[1] }
{ num[NR] = $1; fil[NR] = $2; st[NR] = $3; tit[NR] = $4; if ($2 == 1) nf++; if (length($1) > nw) nw = length($1) }
END {
    n = NR
    if (n == 0) exit
    base = int((cur - 1) / ps) * ps; plen = n - base; if (plen > ps) plen = ps
    pages = int((n + ps - 1) / ps); pg = base / ps + 1
    out = E "H"
    ln(" " E "1;38;5;183m" title E "0;38;5;245m  ·  " n " episodes" (nf ? "  ·  " E "38;5;173m" nf " filler" (sf ? " (skipped)" : "") : ""))
    # the range switcher ("EP 001-100") and the episode number box, as on the sites
    s = " " E (pg > 1 ? "38;5;183m" : "38;5;238m") "◀ " E "0;1;38;5;255m" "EP " zpad(num[base + 1], nw) "-" zpad(num[base + plen], nw)
    s = s E "0;" (pg < pages ? "38;5;183m" : "38;5;238m") " ▶"
    if (pages > 1) s = s E "0;38;5;245m  page " pg "/" pages
    s = s E "0;38;5;245m      Number of Ep: " (buf != "" ? E "1;38;5;" (bad ? "210m" : "255m") buf : E "38;5;240m—")
    ln(s)
    ln("")
    rows = int((plen + cols - 1) / cols)
    gh = H - 8; if (gh < 1) gh = 1
    top = 0
    if (rows > gh) {
        top = int((cur - 1 - base) / cols) - int(gh / 2)
        if (top > rows - gh) top = rows - gh
        if (top < 0) top = 0
    }
    lo = hi = 0
    if (sel != "") { lo = (sel < cur ? sel : cur); hi = (sel < cur ? cur : sel) }
    for (r = top; r < rows && r < top + gh; r++) {
        s = ""
        for (c = 0; c < cols; c++) {
            i = base + r * cols + c + 1
            if (i > base + plen) break
            if (i == cur) sty = "1;38;5;232;48;5;183"
            else if (i >= lo && i <= hi) sty = "38;5;255;48;5;61"
            else if (fil[i] == 1) sty = (st[i] == "w" ? "38;5;180;48;5;94" : "38;5;232;48;5;173")
            else sty = (st[i] == "w" ? "38;5;242;48;5;235" : "38;5;252;48;5;237")
            if (st[i] == "n" && i != cur) sty = sty ";1;4"
            s = s " " E sty "m " lpad(num[i], nw) " " E "0m"
        }
        ln(s)
    }
    ln(rows > gh ? E "38;5;240m  " (top > 0 ? "↑ more above   " : "") (top + gh < rows ? "↓ more below" : "") : "")
    # the episode under the cursor
    s = " " E "1;38;5;255mEpisode " num[cur] E "0m"
    if (fil[cur] == 1) s = s "  " E "1;38;5;232;48;5;173m FILLER " E "0m"
    else if (hasmeta) s = s "  " E "38;5;151mcanon" E "0m"
    if (st[cur] == "w") s = s "  " E "38;5;114m✓ watched" E "0m"
    else if (st[cur] == "n") s = s "  " E "38;5;117m▶ up next" E "0m"
    if (tit[cur] != "" && tit[cur] != "Episode " num[cur]) s = s "  " E "38;5;146m" tit[cur]
    ln(s)
    ln(msg != "" ? " " E "38;5;216m" msg : "")
    ln(" " E "48;5;237m   " E "0m canon  " E "48;5;173m   " E "0m filler  " E "38;5;242;48;5;235m ✓ " E "0m watched  " \
        E "1;4;48;5;237m 7 " E "0m up next  " E "48;5;183m   " E "0m cursor" (sel != "" ? "  " E "48;5;61m   " E "0m range" : ""))
    ln(E "38;5;240m ←↑↓→ move · [ ] page · type a number to jump · enter play · space range · w/u/a mark · n next · f filler skip · tab list · q quit")
    printf "%s%sJ", out, E
}'

# the episode grid (the panel next to the player on streaming sites): pages of 100 episodes, filler in orange.
# draws on the terminal itself; prints "<action> <tab> <episode>": action is play (one line per episode, several
# for a range), list (switch to the list view), filler (toggle filler skip) or mark-w / mark-u / mark-a. $1 = episode to start on.
# fails with 1 when cancelled and with 2 when there is no terminal to draw on.
episode_grid() {
    _eg_tty=/dev/tty
    _eg_saved="$(stty -g <"$_eg_tty" 2>/dev/null)" || return 2
    _eg_rows="$(episode_rows)"
    _eg_n="$(printf "%s\n" "$_eg_rows" | awk 'NF { n++ } END { print n + 0 }')"
    [ "$_eg_n" -gt 0 ] || return 2
    _eg_nw="$(printf "%s\n" "$_eg_rows" | awk -F'\t' 'length($1) > w { w = length($1) } END { print w + 0 }')"
    _eg_next="$(printf "%s\n" "$_eg_rows" | awk -F'\t' '$3 == "n" { print NR; exit }')"
    _eg_i="$(printf "%s\n" "$_eg_rows" | awk -F'\t' -v e="$1" '$1 == e { print NR; exit }')"
    [ -z "$_eg_i" ] && _eg_i="${_eg_next:-1}"
    _eg_meta=0
    [ -s "$(ep_meta_file "$anime_id")" ] && _eg_meta=1
    _eg_sf=0
    skip_filler_on && _eg_sf=1
    _eg_ps=100
    _eg_sel=""
    _eg_buf=""
    _eg_bad=0
    _eg_msg=""
    _eg_out=""
    _eg_esc="$(printf '\033')"
    _eg_nl="
"
    _eg_cr="$(printf '\r')"
    _eg_tab="$(printf '\t')"
    _eg_del="$(printf '\177')"
    _eg_bsp="$(printf '\010')"
    _eg_cc="$(printf '\003')"
    _eg_cw="$(printf '\027')"
    _eg_cu="$(printf '\025')"
    _eg_ca="$(printf '\001')"
    trap 'stty "$_eg_saved" <"$_eg_tty"; printf "\033[?7h\033[?25h\033[?1049l" >"$_eg_tty"; exit 1' HUP TERM
    # raw keys (ctrl-c arrives as a key too), alternate screen, hidden cursor, no line wrapping
    stty -icanon -echo -isig min 1 time 0 <"$_eg_tty"
    printf "\033[?1049h\033[?25l\033[?7l" >"$_eg_tty"
    while :; do
        _eg_size="$(stty size <"$_eg_tty")"
        _eg_cols=$(((${_eg_size#* } - 1) / (_eg_nw + 3)))
        [ "$_eg_cols" -gt 10 ] && _eg_cols=10
        [ "$_eg_cols" -lt 1 ] && _eg_cols=1
        printf "%s\n" "$_eg_rows" | awk -F'\t' -v cur="$_eg_i" -v sel="$_eg_sel" -v buf="$_eg_buf" -v bad="$_eg_bad" \
            -v msg="$_eg_msg" -v title="$anime_title" -v size="$_eg_size" -v cols="$_eg_cols" -v ps="$_eg_ps" \
            -v hasmeta="$_eg_meta" -v sf="$_eg_sf" "$episode_grid_awk" >"$_eg_tty"
        # one key; the x keeps a typed newline (enter) from being eaten by the command substitution
        _eg_k="$(dd bs=1 count=1 2>/dev/null <"$_eg_tty"; printf x)"
        _eg_k="${_eg_k%x}"
        if [ "$_eg_k" = "$_eg_esc" ]; then
            # the rest of an escape sequence follows at once, a lone esc does not. read it byte by byte up to its
            # final letter (or ~): a held arrow key queues several sequences and a bigger read would swallow the next
            stty min 0 time 1 <"$_eg_tty"
            _eg_c="$(dd bs=1 count=1 2>/dev/null <"$_eg_tty")"
            _eg_k="esc$_eg_c"
            case "$_eg_c" in
                '[' | O)
                    while _eg_c="$(dd bs=1 count=1 2>/dev/null <"$_eg_tty")" && [ -n "$_eg_c" ]; do
                        _eg_k="$_eg_k$_eg_c"
                        case "$_eg_c" in [@A-Za-z~]) break ;; esac
                    done
                    ;;
            esac
            stty min 1 time 0 <"$_eg_tty"
        fi
        _eg_base=$(((_eg_i - 1) / _eg_ps * _eg_ps))
        _eg_pos=$((_eg_i - 1 - _eg_base))
        _eg_plen=$((_eg_n - _eg_base))
        [ "$_eg_plen" -gt "$_eg_ps" ] && _eg_plen=$_eg_ps
        _eg_col=$((_eg_pos % _eg_cols))
        _eg_ep="$(printf "%s\n" "$_eg_rows" | sed -n "${_eg_i}p" | cut -f 1)"
        _eg_msg=""
        _eg_keep=0
        case "$_eg_k" in
            [0-9.] | "$_eg_del" | "$_eg_bsp")
                case "$_eg_k" in
                    [0-9.]) [ "${#_eg_buf}" -lt 6 ] && _eg_buf="$_eg_buf$_eg_k" ;;
                    *) _eg_buf="${_eg_buf%?}" ;;
                esac
                _eg_keep=1
                _eg_bad=0
                if [ -n "$_eg_buf" ]; then
                    _eg_j="$(printf "%s\n" "$_eg_rows" | awk -F'\t' -v e="$_eg_buf" '$1 + 0 == e + 0 { print NR; exit }')"
                    if [ -n "$_eg_j" ]; then _eg_i=$_eg_j; else _eg_bad=1; fi
                fi
                ;;
            'esc[D' | 'escOD' | h) [ "$_eg_i" -gt 1 ] && _eg_i=$((_eg_i - 1)) ;;
            'esc[C' | 'escOC' | l) [ "$_eg_i" -lt "$_eg_n" ] && _eg_i=$((_eg_i + 1)) ;;
            'esc[B' | 'escOB' | j)
                if [ $((_eg_pos + _eg_cols)) -lt "$_eg_plen" ]; then
                    _eg_i=$((_eg_i + _eg_cols))
                elif [ $((_eg_base + _eg_ps)) -lt "$_eg_n" ]; then
                    # off the bottom of a page: the same column on the first row of the next one
                    _eg_i=$((_eg_base + _eg_ps + _eg_col + 1))
                    [ "$_eg_i" -gt "$_eg_n" ] && _eg_i=$_eg_n
                fi
                ;;
            'esc[A' | 'escOA' | k)
                if [ "$_eg_pos" -ge "$_eg_cols" ]; then
                    _eg_i=$((_eg_i - _eg_cols))
                elif [ "$_eg_base" -gt 0 ]; then
                    # off the top: the same column on the last row of the previous (always full) page
                    _eg_i=$((_eg_base - _eg_ps + (_eg_ps - 1) / _eg_cols * _eg_cols + _eg_col + 1))
                    [ "$_eg_i" -gt "$_eg_base" ] && _eg_i=$((_eg_i - _eg_cols))
                fi
                ;;
            'esc[5~' | '[') [ "$_eg_base" -gt 0 ] && _eg_i=$((_eg_i - _eg_ps)) ;;
            'esc[6~' | ']')
                if [ $((_eg_base + _eg_ps)) -lt "$_eg_n" ]; then
                    _eg_i=$((_eg_i + _eg_ps))
                    [ "$_eg_i" -gt "$_eg_n" ] && _eg_i=$_eg_n
                fi
                ;;
            'esc[H' | 'escOH' | 'esc[1~' | g) _eg_i=1 ;;
            'esc[F' | 'escOF' | 'esc[4~' | G) _eg_i=$_eg_n ;;
            n)
                if [ -n "$_eg_next" ]; then _eg_i=$_eg_next; else _eg_msg="Nothing left to watch"; fi
                ;;
            ' ')
                if [ -z "$_eg_sel" ]; then
                    _eg_sel=$_eg_i
                    _eg_msg="Range from episode $_eg_ep: move to the last one and press enter (space or esc cancels)"
                else
                    _eg_sel=""
                fi
                ;;
            "$_eg_nl" | "$_eg_cr")
                if [ "$_eg_bad" = 1 ]; then
                    _eg_msg="There is no episode $_eg_buf"
                elif [ -n "$_eg_sel" ]; then
                    _eg_out="$(printf "%s\n" "$_eg_rows" | awk -F'\t' -v a="$_eg_sel" -v b="$_eg_i" \
                        'BEGIN { if (a + 0 > b + 0) { t = a; a = b; b = t } } NR >= a + 0 && NR <= b + 0 { print "play\t" $1 }')"
                    break
                else
                    _eg_out="$(printf "play\t%s" "$_eg_ep")"
                    break
                fi
                ;;
            w | "$_eg_cw") _eg_out="$(printf "mark-w\t%s" "$_eg_ep")" && break ;;
            u | "$_eg_cu") _eg_out="$(printf "mark-u\t%s" "$_eg_ep")" && break ;;
            a | "$_eg_ca") _eg_out="$(printf "mark-a\t%s" "$_eg_ep")" && break ;;
            "$_eg_tab" | 'esc[Z') _eg_out="$(printf "list\t%s" "$_eg_ep")" && break ;;
            f) _eg_out="$(printf "filler\t%s" "$_eg_ep")" && break ;;
            esc)
                # esc steps back: typed number, then range, then the picker itself
                if [ -n "$_eg_buf" ]; then
                    :
                elif [ -n "$_eg_sel" ]; then
                    _eg_sel=""
                else
                    break
                fi
                ;;
            q | "$_eg_cc") break ;;
        esac
        [ "$_eg_keep" = 1 ] || {
            _eg_buf=""
            _eg_bad=0
        }
    done
    stty "$_eg_saved" <"$_eg_tty"
    printf "\033[?7h\033[?25h\033[?1049l" >"$_eg_tty"
    trap - HUP TERM
    [ -n "$_eg_out" ] || return 1
    printf "%s\n" "$_eg_out"
}

# episode picker: the grid above in a terminal, a list (fzf or the menu program) otherwise; tab / ctrl-g switch.
#   enter plays, a range plays several (grid: space then enter, list: tab to select), w / ctrl-w marks one watched
#   (you saw it elsewhere, "continue" jumps ahead), u / ctrl-u unmarks (it says watched but you never did),
#   a / ctrl-a marks everything up to here. Filler episodes are tagged in both views. Prints the episode(s), one per line.
choose_episode() {
    if [ "$(printf "%s\n" "$ep_list" | awk 'NF { n++ } END { print n + 0 }')" -le 1 ]; then
        printf "%s\n" "$ep_list" | awk 'NF'
        return 0
    fi
    _ce_view="$ep_view"
    [ "$menu_program" = fzf ] || _ce_view=list
    _ce_at=""
    _ce_mal=""
    while :; do
        _ce_key=""
        _ce_ep=""
        if [ "$_ce_view" = grid ]; then
            _ce_out="$(episode_grid "$_ce_at")"
            case $? in
                0) ;;
                2)
                    _ce_view=list
                    continue
                    ;;
                *) return 1 ;;
            esac
            _ce_key="$(printf "%s\n" "$_ce_out" | head -n 1 | cut -f 1)"
            _ce_ep="$(printf "%s\n" "$_ce_out" | cut -f 2)"
        elif [ "$menu_program" = fzf ]; then
            _ce_rows="$(episode_rows | awk -F'\t' '{
                m = ($3 == "w") ? "\033[38;5;114m✓\033[0m" : ($3 == "n") ? "\033[38;5;117m▶\033[0m" : " "
                f = ($2 == 1) ? "\033[1;38;5;232;48;5;173m FILLER \033[0m" : "        "
                t = ($4 != "" && $4 != "Episode " $1) ? "\033[38;5;146m" $4 "\033[0m" : ""
                printf "%s\t%s %5s  %s  %s\n", $1, m, $1, f, t }')"
            _ce_pos="$(episode_rows | awk -F'\t' -v e="$_ce_at" '$1 == e { print NR; f = 1; exit } $3 == "n" && !nx { nx = NR } END { if (!f && nx) print nx }')"
            set -- --ansi --reverse --cycle --delimiter "$(printf '\t')" --with-nth 2 --prompt "Episode: " --height=85% \
                --pointer=▶ --marker=✓ --info=inline-right "$fzf_theme" -m \
                --header "${menu_header:+$menu_header
}enter play · tab select a range · ctrl-w watched · ctrl-u not watched · ctrl-a all up to here · ctrl-g grid" \
                --expect ctrl-w,ctrl-u,ctrl-a,ctrl-g
            [ -n "$_ce_pos" ] && set -- "$@" --bind "load:pos($_ce_pos)"
            # shellcheck disable=SC2086
            _ce_out="$(printf "%s\n" "$_ce_rows" | fzf "$@" $menu_extra_flags)" || return 1
            case "$(printf "%s\n" "$_ce_out" | sed -n 1p)" in
                ctrl-w) _ce_key=mark-w ;;
                ctrl-u) _ce_key=mark-u ;;
                ctrl-a) _ce_key=mark-a ;;
                ctrl-g) _ce_key=grid ;;
                *) _ce_key=play ;;
            esac
            _ce_ep="$(printf "%s\n" "$_ce_out" | sed 1d | cut -f 1)"
        else
            _ce_ep="$(episode_rows | awk -F'\t' '{
                    m = ($3 == "w") ? "✓" : ($3 == "n") ? "▶" : " "
                    printf "%s %5s  %s  %s\n", m, $1, ($2 == 1 ? "[filler]" : "        "), ($4 == "Episode " $1 ? "" : $4) }' |
                menu "Episode: " "$menu_multi_flag" "$menu_extra_flags" |
                awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+(\.[0-9]+)?$/) { print $i; next } }')"
            _ce_key=play
        fi
        [ -z "$_ce_ep" ] && return 1
        _ce_one="$(printf "%s\n" "$_ce_ep" | head -n 1)"
        case "$_ce_key" in
            list | grid)
                _ce_view="$_ce_key"
                _ce_at="$_ce_one"
                continue
                ;;
            filler)
                if skip_filler_on; then skip_filler_set 0; else skip_filler_set 1; fi
                _ce_at="$_ce_one"
                continue
                ;;
            mark-w | mark-u | mark-a)
                if [ -z "$_ce_mal" ] && { [ "$mal_on" = 1 ] || [ "$al_on" = 1 ]; } && have jq; then
                    _ce_mal="$("$self_path" --fresh --mal-json "$anime_title" 2>/dev/null | jq -r '.id // empty')"
                fi
                case "$_ce_key" in
                    mark-u) "$self_path" --mark "$anime_id" -e "$_ce_one" --unmark ${_ce_mal:+--mal-id "$_ce_mal"} >/dev/null 2>&1 ;;
                    mark-a) "$self_path" --mark "$anime_id" -e "$_ce_one" --upto ${_ce_mal:+--mal-id "$_ce_mal"} >/dev/null 2>&1 ;;
                    *) "$self_path" --mark "$anime_id" -e "$_ce_one" ${_ce_mal:+--mal-id "$_ce_mal"} >/dev/null 2>&1 ;;
                esac
                _ce_at="$_ce_one"
                continue
                ;;
        esac
        printf "%s\n" "$_ce_ep"
        return 0
    done
}

# stdin: results (tsv, see parse_results_awk, optional col 8 = hint, col 9 = next episode)
# prints the chosen line. single results are chosen automatically.
pick_anime() {
    _prompt="$1"
    _all="$(cat -)"
    [ -z "$_all" ] && return 1
    if [ "$(printf "%s\n" "$_all" | wc -l | tr -d "[:space:]")" -eq 1 ] && { [ -z "$pick_expect" ] || [ "$menu_program" != fzf ]; }; then
        printf "%s\n" "$_all"
        return 0
    fi
    store_items "$_all"
    case "$menu_program" in
        fzf)
            [ "$preview" = 1 ] && have chafa && printf "%s\n" "$_all" | cut -f 1,3 | prefetch_posters >/dev/null 2>&1 &
            set -- --ansi --reverse --cycle --delimiter '	' --with-nth 2 --prompt "$_prompt" --height=85% \
                --info=inline-right --pointer=▶ --marker=✓ "$fzf_theme"
            [ -n "$menu_header" ] && set -- "$@" --header "$menu_header"
            [ -n "$pick_expect" ] && set -- "$@" --expect "$pick_expect"
            [ "$preview" = 1 ] && set -- "$@" --preview "'$self_path' --_preview {1}" --preview-window "right,48%,border-left"
            # every row: title, a coloured kind tag when the list mixes kinds (anime mauve, movie peach, series blue), details
            _pk_dir="$(mktemp -d "${TMPDIR:-/tmp}/ani-pick.XXXXXX")" || return 1
            printf "%s\n" "$_all" | awk -F'\t' '
                function kind(id) { return (id ~ /^mv-tt/) ? "movie" : (id ~ /^tv-tt/) ? "series" : "anime" }
                { k[NR] = kind($1); seen[k[NR]] = 1; row[NR] = $0 }
                END {
                    mixed = (length(seen) > 1)
                    col["anime"] = "38;5;183"; col["movie"] = "38;5;216"; col["series"] = "38;5;111"
                    for (i = 1; i <= NR; i++) {
                        split(row[i], f, "\t")
                        d = f[8]
                        sub("^" k[i] "( · )?", "", d)
                        if (d == "" && (f[4] != "" || f[5] != "")) {
                            if (f[4] != "") d = "SUB " f[4]
                            if (f[4] != "" && f[5] != "") d = d " · "
                            if (f[5] != "") d = d "DUB " f[5]
                        }
                        b = ""
                        if (mixed || k[i] != "anime") b = "  \033[" col[k[i]] "m" k[i] "\033[0m"
                        if (d != "") b = b "  \033[2m" d "\033[0m"
                        print f[1] "\t" f[2] b
                    }
                }' >"$_pk_dir/rows"
            # tab / shift-tab cycle what is shown: all, anime, movies, series (only when the list mixes kinds)
            if [ "$(cut -f 1 "$_pk_dir/rows" | awk '{ k = ($0 ~ /^mv-tt/) ? "m" : ($0 ~ /^tv-tt/) ? "s" : "a"; s[k] = 1 } END { print length(s) }')" -gt 1 ]; then
                awk -F'\t' '$1 !~ /^(mv|tv)-tt/' "$_pk_dir/rows" >"$_pk_dir/Anime"
                awk -F'\t' '$1 ~ /^mv-tt/' "$_pk_dir/rows" >"$_pk_dir/Movies"
                awk -F'\t' '$1 ~ /^tv-tt/' "$_pk_dir/rows" >"$_pk_dir/Series"
                cp "$_pk_dir/rows" "$_pk_dir/All" # (macOS file names ignore case: "rows", not "all")
                # prints the fzf actions for the next ($1 = 1) or previous ($1 = -1) filter. The filter is remembered in a
                # file and shown in the list label, so the prompt and header stay what the caller set (ctrl-e hints etc.)
                printf "All\n" >"$_pk_dir/state"
                cat >"$_pk_dir/cycle" <<'EOF_CYCLE'
#!/bin/sh
d="$(dirname "$0")"; cur="$(cat "$d/state" 2>/dev/null)"; i=0; n=0
for k in All Anime Movies Series; do n=$((n + 1)); [ "$k" = "$cur" ] && i=$n; done
[ "$i" = 0 ] && i=1
i=$(( (i - 1 + $1 + 4) % 4 + 1 ))
set -- All Anime Movies Series
eval "k=\${$i}"
printf "%s\n" "$k" >"$d/state"
printf 'change-list-label( %s · tab: all / anime / movies / series )+reload(cat "%s/%s")+first' "$k" "$d" "$k"
EOF_CYCLE
                chmod +x "$_pk_dir/cycle"
                set -- "$@" --list-label " All · tab: all / anime / movies / series " \
                    --bind "tab:transform:'$_pk_dir/cycle' 1" --bind "shift-tab:transform:'$_pk_dir/cycle' -1"
            fi
            _id="$(fzf "$@" $menu_extra_flags <"$_pk_dir/rows" | cut -f 1)"
            rm -rf "$_pk_dir"
            _key=""
            if [ -n "$pick_expect" ]; then
                _key="$(printf "%s\n" "$_id" | sed -n 1p)"
                _id="$(printf "%s\n" "$_id" | sed -n 2p)"
            fi
            [ -z "$_id" ] && return 1
            [ -n "$pick_expect" ] && printf "%s\n" "$_key"
            printf "%s\n" "$_all" | awk -F'\t' -v id="$_id" '$1 == id { print; exit }'
            ;;
        rofi)
            printf "%s\n" "$_all" | cut -f 1,3 | prefetch_posters
            _idx="$(printf "%s\n" "$_all" | while IFS="	" read -r _rid _rtitle _rest; do
                printf '%s\0icon\037%s/poster/%s.jpg\n' "$_rtitle" "$cache" "$_rid"
            done | rofi -dmenu -i -show-icons -format i -p "$_prompt" $menu_extra_flags)"
            [ -z "$_idx" ] && return 1
            printf "%s\n" "$_all" | sed -n "$((_idx + 1))p"
            ;;
        *)
            _sel="$(printf "%s\n" "$_all" | awk -F'\t' '{ printf "%d\t%s\t%s\n", NR, $1, $2 }' | nth "$_prompt")" || return 1
            _id="$(printf "%s" "$_sel" | cut -f 1)"
            printf "%s\n" "$_all" | awk -F'\t' -v id="$_id" '$1 == id { print; exit }'
            ;;
    esac
}

# ---------------------------------------------------------------------------
# AniSkip (native, mpv only)
# ---------------------------------------------------------------------------

# prints "op:3.2:93.2|ed:1417:1507" for a mal id + episode, empty when nothing is known
aniskip_ranges() {
    _types="$(printf "%s" "$skip_types" | sed 's|,|\&types=|g; s|^|\&types=|')"
    curl -s --max-time 5 "$aniskip_api/$1/$2?episodeLength=0${_types}" 2>/dev/null |
        jq -r '[.results[]? | "\(.skipType):\(.interval.startTime):\(.interval.endTime)"] | join("|")' 2>/dev/null
}

# ---------------------------------------------------------------------------
# HISTORY + RESUME
# ---------------------------------------------------------------------------

backup_old_hist() {
    backupfile="${histfile}.v4"
    : >"${histfile}.new"
    while IFS="	" read -r ep_no anime_id anime_title; do
        case "$anime_id" in
            *-*) printf "%s\t%s\t%s\n" "$ep_no" "$anime_id" "$anime_title" >>"${histfile}.new" ;;
            *) printf "%s\t%s\t%s\n" "$ep_no" "$anime_id" "$anime_title" >>"$backupfile" ;;
        esac
    done <"$histfile"
    mv "${histfile}.new" "$histfile"
}

# history as picker rows, most recently watched first, only series with a next episode.
# columns as parse_results_awk plus 8 = hint, 9 = next episode. episode lists are fetched in parallel.
history_rows() {
    _hd="$(mktemp -d "${TMPDIR:-/tmp}/ani-hist.XXXXXX")" || return 1
    _hn=0
    while IFS="	" read -r _hep _hid _htitle; do
        [ -z "$_hid" ] && continue
        _hn=$((_hn + 1))
        (
            # old hianime entries: hianime.at no longer answers on some networks and each try costs a 10 s timeout, so
            # after one failure they are skipped for an hour (continue watching stays fast; Miruro entries are unaffected)
            if [ "$(prov_of "$_hid")" = hianime ]; then
                fresh "$cache/hianime-dead" 60 && exit 0
                hianime_timeout=4
                # straight to the provider: the cache fallback would make a dead host look alive
                _heps="$(hianime_episodes "$_hid" 2>/dev/null)"
                if [ -z "$_heps" ]; then
                    mkdir -p "$cache"
                    date +%s >"$cache/hianime-dead"
                    exit 0
                fi
            fi
            _next="$(anime_episodes "$_hid" stale 2>/dev/null | cut -f 2 | ep_neighbour "$_hid" "$_hep")"
            [ -z "$_next" ] && exit 0
            _hp="$(cut -f 3 "$cache/items/$_hid.tsv" 2>/dev/null)"
            case "$_hid" in
                mv-*)
                    _hr="$(awk -F'\t' -v id="$_hid" '$1 == id && $3 > 30 { printf "%d:%02d", $3 / 60, $3 % 60 }' "$progressfile" 2>/dev/null)"
                    if [ -n "$_hr" ]; then _hint="movie · resume at $_hr"; else _hint="movie · not finished"; fi
                    ;;
                *)
                    # the episode you were last in the middle of (progress keeps one per show) wins when it is further
                    # along than the next unfinished one: continue resumes where you really stopped
                    _hpr="$(awk -F'\t' -v id="$_hid" '$1 == id && $3 > 30 && $3 < $4 * 0.92 { printf "%s\t%d:%02d", $2, $3 / 60, $3 % 60 }' "$progressfile" 2>/dev/null)"
                    _hres=""
                    if [ -n "$_hpr" ]; then
                        _hpe="${_hpr%%	*}"
                        if [ "$_hpe" = "$_next" ] || { anime_episodes "$_hid" stale 2>/dev/null | cut -f 2 | grep -qx "$_hpe" && awk -v a="$_hpe" -v b="$_next" 'BEGIN { exit !(a + 0 > b + 0) }'; }; then
                            _next="$_hpe"
                            _hres=" · resume at ${_hpr#*	}"
                        fi
                    fi
                    case "$_hid" in
                        tv-*) _hint="next: $(cine_se_label "$_hid" "$_next")$_hres (watched $_hep)" ;;
                        *) _hint="next: ep $_next$(filler_note "$_hid" "$_next")$_hres (watched $_hep)" ;;
                    esac
                    ;;
            esac
            printf "%s\t%s\t%s\t\t\t\t\t%s\t%s\n" "$_hid" "$_htitle" "$_hp" "$_hint" "$_next" >"$_hd/$_hn"
        ) &
    done <"$histfile"
    wait
    # newest history line is the last one in the file
    _i=$_hn
    while [ "$_i" -ge 1 ]; do
        [ -f "$_hd/$_i" ] && cat "$_hd/$_i"
        _i=$((_i - 1))
    done
    rm -rf "$_hd"
}

# sets (or, with an empty episode, removes) the continue-watching entry of one show without reordering the file
history_set() {
    [ -f "$histfile" ] || return 0
    awk -F'\t' -v OFS='\t' -v id="$1" -v ep="$2" '$2 == id { if (ep == "") next; $1 = ep } { print }' "$histfile" >"${histfile}.new" && mv "${histfile}.new" "$histfile"
}

# moves the entry to the end of the file so the file stays ordered by recency
update_history() {
    grep -v "	${anime_id}	" "$histfile" >"${histfile}.new" 2>/dev/null
    printf "%s\t%s\t%s\n" "$ep_no" "$anime_id" "$anime_title" >>"${histfile}.new"
    mv "${histfile}.new" "$histfile"
}

# when an episode is opened (not yet watched): the show moves to the top of the list but keeps its last watched
# episode, so "continue" still offers this one until it is really finished. A new show is entered as
# "previous episode watched", a first episode gets its entry when it is finished.
history_touch() {
    _ht_cur="$(awk -F'\t' -v id="$anime_id" '$2 == id { print $1 }' "$histfile" | tail -n 1)"
    if [ -z "$_ht_cur" ]; then
        _ht_cur="$(printf "%s\n" "$ep_list" | awk -v e="$ep_no" '$0 == e { print p; exit } { p = $0 }')"
        # a movie that is opened for the first time: "0" = started, nothing finished, so continue can resume it
        case "$anime_id" in mv-*) [ -z "$_ht_cur" ] && _ht_cur=0 ;; esac
        [ -z "$_ht_cur" ] && return 0
    fi
    { grep -v "	${anime_id}	" "$histfile" 2>/dev/null; printf "%s\t%s\t%s\n" "$_ht_cur" "$anime_id" "$anime_title"; } >"${histfile}.new"
    mv "${histfile}.new" "$histfile"
}

# $1 = anime id, $2 = episode. prints the position (seconds) when there is something to resume
progress_get() {
    [ -s "$progressfile" ] || return 0
    awk -F'\t' -v id="$1" -v ep="$2" '$1 == id && $2 == ep && $3 > 30 && $3 < $4 * 0.92 { printf "%d", $3 }' "$progressfile"
}

# $1 = id, $2 = episode, $3 = position, $4 = duration. keeps a single row per series
progress_set() {
    { grep -v "^${1}	" "$progressfile" 2>/dev/null
        [ -n "$3" ] && printf "%s\t%s\t%s\t%s\n" "$1" "$2" "$3" "$4"
    } >"$progressfile.new"
    mv "$progressfile.new" "$progressfile"
}

# the set of episodes you actually watched (history only knows the last one): rows of "id <tab> episode"
watched_del() {
    [ -f "$watchedfile" ] || return 0
    awk -F'\t' -v id="$1" -v ep="$2" '!($1 == id && $2 == ep)' "$watchedfile" >"$watchedfile.new" && mv "$watchedfile.new" "$watchedfile"
}
watched_add() {
    watched_del "$1" "$2"
    printf "%s\t%s\n" "$1" "$2" >>"$watchedfile"
}
watched_list() { awk -F'\t' -v id="$1" '$1 == id { print $2 }' "$watchedfile" 2>/dev/null; }

# ---------------------------------------------------------------------------
# TRACKING (MyAnimeList + AniList)
# ---------------------------------------------------------------------------

track_log() { printf "%s %s\n" "$(date '+%F %T')" "$*" >>"$track_log_file"; }

mal_save_tokens() {
    printf "%s" "$1" | jq -e '.access_token' >/dev/null 2>&1 || return 1
    (
        umask 077
        printf "%s" "$1" | jq --argjson now "$(date +%s)" \
            '{access_token, refresh_token, expires_at: ($now + (.expires_in // 3600) - 60)}' >"$mal_file.new"
    ) && mv "$mal_file.new" "$mal_file"
}

# args are extra curl -d/--data-urlencode pairs
mal_token_request() {
    set -- "$@" -d "client_id=$mal_client_id"
    [ -n "$mal_client_secret" ] && set -- "$@" --data-urlencode "client_secret=$mal_client_secret"
    curl -s --max-time 15 -X POST "https://myanimelist.net/v1/oauth2/token" "$@"
}

# prints a valid access token, refreshing it when needed
mal_token() {
    [ -s "$mal_file" ] || return 1
    _exp="$(jq -r '.expires_at // 0' "$mal_file")"
    if [ "$(date +%s)" -ge "$_exp" ]; then
        [ -n "$mal_client_id" ] || return 1
        _rt="$(jq -r '.refresh_token // empty' "$mal_file")"
        [ -n "$_rt" ] || return 1
        _resp="$(mal_token_request -d grant_type=refresh_token --data-urlencode "refresh_token=$_rt")"
        mal_save_tokens "$_resp" || return 1
    fi
    jq -r '.access_token' "$mal_file"
}

mal_login() {
    dep_ch jq
    [ -n "$mal_client_id" ] || die "Set ANI_CLI_MAL_CLIENT_ID first: create an app at https://myanimelist.net/apiconfig (type: other, redirect url: http://localhost/callback) and put its Client ID in ~/.zshrc.local"
    _verifier="$(LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 96)"
    _state="$(LC_ALL=C tr -dc 'a-z0-9' </dev/urandom | head -c 12)"
    _url="https://myanimelist.net/v1/oauth2/authorize?response_type=code&client_id=${mal_client_id}&code_challenge=${_verifier}&code_challenge_method=plain&state=${_state}"
    [ -n "$mal_redirect" ] && _url="${_url}&redirect_uri=${mal_redirect}"
    info "Opening MyAnimeList in your browser. Approve the app, then copy the address of the page you land on"
    info "(it may show an error page, that is fine, the code is in the address bar)."
    printf "%s\n" "$_url"
    { open "$_url" || xdg-open "$_url"; } >/dev/null 2>&1
    printf "Paste the full redirect URL (or just the code): "
    read -r _in
    _code="$(printf "%s" "$_in" | sed -nE 's|.*[?&]code=([^&#]*).*|\1|p')"
    [ -z "$_code" ] && _code="$_in"
    [ -z "$_code" ] && die "No code given"
    set -- -d grant_type=authorization_code --data-urlencode "code=$_code" --data-urlencode "code_verifier=$_verifier"
    [ -n "$mal_redirect" ] && set -- "$@" --data-urlencode "redirect_uri=$mal_redirect"
    _resp="$(mal_token_request "$@")"
    mal_save_tokens "$_resp" || die "Login failed: $(printf "%s" "$_resp" | jq -r '.message // .error // .' 2>/dev/null)"
    _name="$(curl -s -H "Authorization: Bearer $(jq -r .access_token "$mal_file")" "$mal_api/users/@me" | jq -r '.name // empty')"
    info "Logged in to MyAnimeList${_name:+ as $_name}. Set ANI_CLI_MAL_TRACK=1 to sync watched episodes."
    exit 0
}

# $1 = mal id, $2 = episodes watched, $3 = "force" for manual edits (may lower it). otherwise forward only
mal_set_progress() {
    _tok="$(mal_token)" || {
        track_log "MAL: not logged in (run --mal-login)"
        return 1
    }
    _mi="$(curl -s --max-time 10 -H "Authorization: Bearer $_tok" "$mal_api/anime/$1?fields=num_episodes,my_list_status")"
    _total="$(printf "%s" "$_mi" | jq -r '.num_episodes // 0' 2>/dev/null)"
    _cur="$(printf "%s" "$_mi" | jq -r '.my_list_status.num_episodes_watched // 0' 2>/dev/null)"
    [ "$3" != force ] && [ "$2" -le "${_cur:-0}" ] 2>/dev/null && return 0
    _st=watching
    [ "${_total:-0}" -gt 0 ] && [ "$2" -ge "$_total" ] && _st=completed
    [ "$2" -eq 0 ] && _st=plan_to_watch
    _r="$(curl -s --max-time 10 -X PATCH -H "Authorization: Bearer $_tok" -d "status=$_st" -d "num_watched_episodes=$2" "$mal_api/anime/$1/my_list_status")"
    if printf "%s" "$_r" | jq -e '.status' >/dev/null 2>&1; then
        track_log "MAL: $1 -> episode $2 ($_st)"
    else
        track_log "MAL: update of $1 failed: $_r"
    fi
}

# your whole MAL list (or one status: watching, completed, on_hold, dropped, plan_to_watch) as a json array.
# follows the paging, cached 5 minutes, --fresh skips the cache
mal_list_all() {
    _tok="$(mal_token)" || die "Not logged in to MyAnimeList. Run: ${0##*/} --mal-login"
    _lf="$cache/mal/list.$1.json"
    if [ "$mal_fresh" != 1 ] && fresh "$_lf" 5; then
        cat "$_lf"
        return 0
    fi
    mkdir -p "$cache/mal"
    _ld="$(mktemp -d "${TMPDIR:-/tmp}/ani-mal.XXXXXX")" || return 1
    _url="$mal_api/users/@me/animelist?limit=1000&fields=list_status{status,score,num_episodes_watched,updated_at,comments},num_episodes,mean,main_picture"
    [ "$1" != all ] && _url="$_url&status=$1"
    _n=0
    while [ -n "$_url" ] && [ "$_n" -lt 20 ]; do
        _n=$((_n + 1))
        curl -sg --max-time 20 -H "Authorization: Bearer $_tok" "$_url" >"$_ld/$_n.json"
        _url="$(jq -r '.paging.next // empty' "$_ld/$_n.json" 2>/dev/null)"
    done
    jq -c -s '[.[].data[]? | {id: .node.id, title: .node.title, poster: (.node.main_picture.medium // ""), status: .list_status.status,
        score: (.list_status.score // 0), watched: (.list_status.num_episodes_watched // 0), episodes: (.node.num_episodes // 0),
        mean: .node.mean, updated: .list_status.updated_at, comments: (.list_status.comments // "")}]' "$_ld"/*.json >"$_lf.tmp" 2>/dev/null
    [ -s "$_lf.tmp" ] && mv "$_lf.tmp" "$_lf"
    rm -rf "$_ld" "$_lf.tmp"
    cat "$_lf" 2>/dev/null
}

mal_list_json() {
    dep_ch jq
    mal_list_all "${1:-all}"
    exit 0
}

# picker rows for a status, sorted by your rating or by last update. col 8 = hint, col 9 = next episode to watch
mal_list_rows() {
    mal_list_all "$1" | jq -r --arg sort "$2" '
        (if $sort == "rating" then sort_by([-.score, .title]) else sort_by(.updated) | reverse end)[]
        | [("mal-" + (.id | tostring)), .title, .poster, "", "", (.episodes | tostring), "",
           ((if .score > 0 then "★ \(.score)" else "unrated" end) + " · " + (.status | gsub("_"; " ")) + " \(.watched)/\(if .episodes == 0 then "?" else (.episodes | tostring) end)"),
           (if .status == "watching" or .status == "on_hold" then ((.watched + 1) | tostring) else "" end)] | join("\t")'
}

anilist_token() {
    if [ -n "$ANI_CLI_ANILIST_TOKEN" ]; then
        printf "%s" "$ANI_CLI_ANILIST_TOKEN"
    else
        cat "$al_file" 2>/dev/null
    fi
}

anilist_login() {
    _cid="${ANI_CLI_ANILIST_CLIENT_ID:-}"
    [ -n "$_cid" ] || die "Set ANI_CLI_ANILIST_CLIENT_ID first: create a client at https://anilist.co/settings/developer (redirect url: https://anilist.co/api/v2/oauth/pin)"
    _url="https://anilist.co/api/v2/oauth/authorize?client_id=${_cid}&response_type=token"
    info "Opening AniList in your browser. Approve the app and copy the token it shows."
    printf "%s\n" "$_url"
    { open "$_url" || xdg-open "$_url"; } >/dev/null 2>&1
    printf "Paste the token: "
    read -r _tk
    [ -z "$_tk" ] && die "No token given"
    (
        umask 077
        printf "%s" "$_tk" >"$al_file"
    )
    info "Saved. Watched episodes will be synced to AniList."
    exit 0
}

# $1 = mal id, $2 = episodes watched, $3 = "force" as for mal_set_progress
anilist_set_progress() {
    _atok="$(anilist_token)"
    [ -n "$_atok" ] || return 1
    _gq='query($m:Int){Media(idMal:$m,type:ANIME){id episodes mediaListEntry{progress}}}'
    _am="$(jq -n --arg q "$_gq" --argjson m "$1" '{query:$q,variables:{m:$m}}' |
        curl -s --max-time 10 -H 'Content-Type: application/json' -H "Authorization: Bearer $_atok" -d @- "$anilist_api")"
    _aid="$(printf "%s" "$_am" | jq -r '.data.Media.id // empty' 2>/dev/null)"
    [ -n "$_aid" ] || {
        track_log "AniList: no media for mal id $1"
        return 1
    }
    _aeps="$(printf "%s" "$_am" | jq -r '.data.Media.episodes // 0')"
    _acur="$(printf "%s" "$_am" | jq -r '.data.Media.mediaListEntry.progress // 0')"
    [ "$3" != force ] && [ "$2" -le "${_acur:-0}" ] 2>/dev/null && return 0
    _ast=CURRENT
    [ "${_aeps:-0}" -gt 0 ] && [ "$2" -ge "$_aeps" ] && _ast=COMPLETED
    [ "$2" -eq 0 ] && _ast=PLANNING
    _mq='mutation($id:Int,$p:Int,$s:MediaListStatus){SaveMediaListEntry(mediaId:$id,progress:$p,status:$s){id progress}}'
    _ar="$(jq -n --arg q "$_mq" --argjson id "$_aid" --argjson p "$2" --arg s "$_ast" '{query:$q,variables:{id:$id,p:$p,s:$s}}' |
        curl -s --max-time 10 -H 'Content-Type: application/json' -H "Authorization: Bearer $_atok" -d @- "$anilist_api")"
    if printf "%s" "$_ar" | jq -e '.data.SaveMediaListEntry.id' >/dev/null 2>&1; then
        track_log "AniList: $_aid -> episode $2 ($_ast)"
    else
        track_log "AniList: update failed: $_ar"
    fi
}

# $1 = mal id, $2 = episode. syncs to every connected tracker
track_progress() {
    case "$2" in '' | *[!0-9]*) return 0 ;; esac
    [ -z "$1" ] && {
        track_log "no mal id for '$anime_title' episode $2, nothing synced"
        return 0
    }
    [ "$mal_on" = 1 ] && mal_set_progress "$1" "$2"
    [ "$al_on" = 1 ] && anilist_set_progress "$1" "$2"
    return 0
}

# ---------------------------------------------------------------------------
# NOTIFICATIONS
# ---------------------------------------------------------------------------

# checks every history entry for episodes newer than the last one you watched
check_new() {
    [ -s "$histfile" ] || die "History is empty, watch something first."
    _first_run=0
    [ -f "$notifiedfile" ] || _first_run=1
    touch "$notifiedfile"
    _nd="$(mktemp -d "${TMPDIR:-/tmp}/ani-notify.XXXXXX")" || die "mktemp failed"
    _nn=0
    while IFS="	" read -r _nep _nid _ntitle; do
        [ -z "$_nid" ] && continue
        _nn=$((_nn + 1))
        (
            _latest="$(anime_episodes "$_nid" fresh 2>/dev/null | cut -f 2 | tail -n 1)"
            [ -n "$_latest" ] && printf "%s\t%s\t%s\t%s\t%s\n" "$_nid" "$_latest" "$_nep" "$_ntitle" "$(filler_note "$_nid" "$_latest")" >"$_nd/$_nn"
        ) &
    done <"$histfile"
    wait
    : >"$_nd/new"
    for _f in "$_nd"/[0-9]*; do
        [ -f "$_f" ] || continue
        IFS="	" read -r _nid _latest _nep _ntitle _nfill <"$_f"
        _prev="$(awk -F'\t' -v id="$_nid" '$1 == id { print $2 }' "$notifiedfile")"
        if [ -z "$_prev" ] || [ "$_prev" != "$_latest" ]; then
            if [ -n "$_prev" ] && [ "$_first_run" = 0 ] && awk -v a="$_latest" -v b="$_nep" 'BEGIN { exit !(a + 0 > b + 0) }'; then
                printf "%s\t%s\t%s\t%s\n" "$_ntitle" "$_latest" "$_nep" "$_nfill" >>"$_nd/new"
            fi
            { grep -v "^${_nid}	" "$notifiedfile"; printf "%s\t%s\n" "$_nid" "$_latest"; } >"$notifiedfile.new"
            mv "$notifiedfile.new" "$notifiedfile"
        fi
    done
    if [ ! -s "$_nd/new" ]; then
        [ "$_first_run" = 1 ] && info "Baseline stored for $_nn series, you will be notified about episodes released from now on."
        [ "$_first_run" = 1 ] || info "No new episodes."
    else
        _count="$(wc -l <"$_nd/new" | tr -d "[:space:]")"
        if [ "$_count" -gt 3 ]; then
            notify_user "ani-cli: $_count series have new episodes" "$(cut -f 1 "$_nd/new" | head -n 5 | tr '\n' ',' | sed 's|,$||')…"
        else
            while IFS="	" read -r _t _l _w _f; do
                notify_user "New episode: $_t" "Episode $_l$_f is out (you are at $_w)"
            done <"$_nd/new"
        fi
        awk -F'\t' '{ printf "%s: episode %s%s (you are at %s)\n", $1, $2, $4, $3 }' "$_nd/new"
    fi
    rm -rf "$_nd"
    exit 0
}

# opens the Raycast extension: search with the query prefilled, or the continue-watching list
raycast_open() {
    dep_ch jq
    _rq="$(printf "%s" "$query" | tr '+' ' ')"
    _rcmd=search
    [ "$source" = history ] && _rcmd="continue"
    _rargs="$(jq -rn --arg q "$_rq" '{query: $q} | @json | @uri')"
    _rtext="$(jq -rn --arg q "$_rq" '$q | @uri')"
    open "raycast://extensions/${ANI_CLI_RAYCAST_AUTHOR:-valentin}/ani/${_rcmd}?arguments=${_rargs}&fallbackText=${_rtext}" ||
        die "Could not open Raycast. Is the extension installed? (cd ${app_dir}/raycast && npm run dev)"
    exit 0
}

# --mark ID -e EP [--upto] [--unmark] [--mal-id N]: edit the watched set and sync the trackers.
# the tracker count is the number of watched episodes, 100 % watched completes the series
mark_main() {
    [ -n "$ep_no" ] || die "--mark needs -e EPISODE"
    _all="$(anime_episodes "$mark_id" | cut -f 2)"
    if [ "$mark_upto" = 1 ]; then
        _targets="$(printf "%s\n" "$_all" | awk -v e="$ep_no" '$1 + 0 <= e + 0')"
    else
        _targets="$ep_no"
    fi
    for _e in $_targets; do
        if [ "$mark_undo" = 1 ]; then watched_del "$mark_id" "$_e"; else watched_add "$mark_id" "$_e"; fi
    done
    # keep "continue watching" in line: watched elsewhere -> jump ahead, labelled watched but was not -> step back
    _hl="$(awk -F'\t' -v id="$mark_id" '$2 == id { print $1 }' "$histfile" 2>/dev/null | tail -n 1)"
    if [ -n "$_hl" ]; then
        if [ "$mark_undo" = 1 ]; then
            if [ "$(awk -v a="$_hl" -v b="$ep_no" 'BEGIN { print (a + 0 == b + 0) }')" = 1 ]; then
                history_set "$mark_id" "$(printf "%s\n" "$_all" | awk -v e="$ep_no" '$1 + 0 < e + 0 { p = $1 } END { print p }')"
            fi
        elif [ "$(awk -v a="$_hl" -v b="$ep_no" 'BEGIN { print (b + 0 > a + 0) }')" = 1 ]; then
            history_set "$mark_id" "$ep_no"
        fi
    fi
    _count="$(watched_list "$mark_id" | sort -u | wc -l | tr -d "[:space:]")"
    _total="$(printf "%s\n" "$_all" | wc -l | tr -d "[:space:]")"
    if [ -n "$mark_mal" ]; then
        anime_title="$mark_id"
        [ -s "$mal_file" ] && mal_set_progress "$mark_mal" "$_count" force
        [ -n "$(anilist_token)" ] && anilist_set_progress "$mark_mal" "$_count" force
        rm -f "$cache/mal/$mark_mal".*.json
    fi
    printf '{"watched":%s,"total":%s}\n' "$_count" "$_total"
    exit 0
}

# --mal-rate MAL_ID SCORE (0 removes the score)
mal_rate() {
    dep_ch jq
    case "$2" in [0-9] | 10) ;; *) die "score must be 0-10" ;; esac
    _tok="$(mal_token)" || die "Not logged in to MyAnimeList. Run: ${0##*/} --mal-login"
    _r="$(curl -s --max-time 10 -X PATCH -H "Authorization: Bearer $_tok" -d "score=$2" "$mal_api/anime/$1/my_list_status")"
    printf "%s" "$_r" | jq -e '.status' >/dev/null 2>&1 || die "MAL did not accept the score: $_r"
    rm -f "$cache/mal/$1".*.json "$cache/mal"/list.*.json
    printf "%s\n" "$_r"
    exit 0
}

# --mal-status MAL_ID STATUS: put an anime on your list / move it (plan_to_watch, watching, completed, on_hold, dropped)
mal_set_status() {
    dep_ch jq
    case "$2" in plan_to_watch | watching | completed | on_hold | dropped) ;; *) die "status must be plan_to_watch, watching, completed, on_hold or dropped" ;; esac
    _tok="$(mal_token)" || die "Not logged in to MyAnimeList. Run: ${0##*/} --mal-login"
    _r="$(curl -s --max-time 10 -X PATCH -H "Authorization: Bearer $_tok" -d "status=$2" "$mal_api/anime/$1/my_list_status")"
    printf "%s" "$_r" | jq -e '.status' >/dev/null 2>&1 || die "MAL did not accept the status: $_r"
    rm -f "$cache/mal/$1".*.json "$cache/mal"/list.*.json
    printf "%s\n" "$_r"
    exit 0
}

# JSON entrypoints used by the Raycast extension (and handy for scripts)
search_json() {
    dep_ch jq
    _sj="$(media_search "$(printf "%s" "$1" | sed 's| |+|g')")"
    [ -n "$_sj" ] && store_items "$_sj"
    printf "%s\n" "$_sj" | jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t")) | map({id: .[0], title: .[1], poster: .[2], sub: .[3], dub: .[4], eps: .[5], desc: .[6], hint: (.[7] // ""),
        kind: (if (.[0] | startswith("mv-tt")) then "movie" elif (.[0] | startswith("tv-tt")) then "series" else "anime" end)})'
    exit 0
}

episodes_json() {
    dep_ch jq
    _ej="$(anime_episodes "$1" | cut -f 2)"
    _ew="$(awk -F'\t' -v id="$1" '$2 == id { print $1 }' "$histfile")"
    _sf=false
    skip_filler_on && _sf=true
    # filler + titles from the details file (number <tab> filler <tab> title)
    _em="$(jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t")) | {filler: map(select(.[1] == "1") | .[0]),
        titles: (map(select((.[2] // "") != "") | {(.[0]): .[2]}) | add // {})}' "$(ep_meta_file "$1")" 2>/dev/null)"
    _ese="$(jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t")) | map({(.[0]): {s: (.[1] | tonumber), e: (.[2] | tonumber)}}) | add // null' "$cache/eps/$1.se" 2>/dev/null)"
    printf "%s\n" "$_ej" | jq -R -s -c --arg w "$_ew" --arg s "$(watched_list "$1")" --argjson m "${_em:-{\}}" --argjson sf "$_sf" --argjson se "${_ese:-null}" \
        '{watched: $w, seen: ($s | split("\n") | map(select(length > 0))), episodes: (split("\n") | map(select(length > 0))),
          filler: ($m.filler // []), titles: ($m.titles // {}), skipFiller: $sf, se: $se}'
    exit 0
}

history_json() {
    dep_ch jq
    history_rows | jq -R -s -c 'split("\n") | map(select(length > 0) | split("\t")) | map({id: .[0], title: .[1], poster: .[2], hint: .[7], next: .[8], watched: (first(.[7] | capture("watched (?<w>[^)]+)") | .w) // null), label: (.[7] | sub("^next: (ep )?"; "") | sub(" \\(watched [^)]*\\)$"; ""))})'
    exit 0
}

notify_install() {
    _every="${ANI_CLI_NOTIFY_INTERVAL:-3600}"
    case "$(uname -s)" in
        Darwin*)
            _plist="$HOME/Library/LaunchAgents/com.ani-cli-plus.notify.plist"
            mkdir -p "$HOME/Library/LaunchAgents"
            cat >"$_plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.ani-cli-plus.notify</string>
  <key>ProgramArguments</key><array><string>$self_path</string><string>--notify</string></array>
  <key>StartInterval</key><integer>$_every</integer>
  <key>RunAtLoad</key><false/>
  <key>EnvironmentVariables</key><dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
  </dict>
  <key>StandardErrorPath</key><string>$hist_dir/notify.log</string>
  <key>StandardOutPath</key><string>$hist_dir/notify.log</string>
</dict></plist>
EOF
            launchctl bootout "gui/$(id -u)/com.ani-cli-plus.notify" >/dev/null 2>&1
            launchctl bootstrap "gui/$(id -u)" "$_plist" || die "launchctl failed, plist is at $_plist"
            info "Installed: new episodes are checked every $((_every / 60)) minutes ($_plist)"
            ;;
        *)
            info "Add this to your crontab (crontab -e) to check every hour:"
            printf "0 * * * * %s --notify >/dev/null 2>&1\n" "$self_path"
            ;;
    esac
    exit 0
}

notify_uninstall() {
    case "$(uname -s)" in
        Darwin*)
            launchctl bootout "gui/$(id -u)/com.ani-cli-plus.notify" >/dev/null 2>&1
            rm -f "$HOME/Library/LaunchAgents/com.ani-cli-plus.notify.plist"
            info "Removed the periodic new-episode check."
            ;;
        *) info "Remove the --notify line from your crontab." ;;
    esac
    exit 0
}

doctor() {
    _ok() { printf "  \033[32m✓\033[0m %s\n" "$1"; }
    _no() { printf "  \033[31m✗\033[0m %s\n" "$1"; }
    _opt() { printf "  \033[33m·\033[0m %s\n" "$1"; }
    printf "ani-cli-plus %s\n\nRequired\n" "$version_number"
    for _c in curl sed grep awk; do have "$_c" && _ok "$_c" || _no "$_c missing"; done
    have fzf && _ok "fzf" || _no "fzf missing (or use --rofi)"
    { have iina || have mpv || have vlc; } && _ok "player: ${player_function:-found}" || _no "no player (mpv/iina/vlc)"
    printf "\nFeatures\n"
    printf "  · provider: %s (miruro default, hianime available; --provider or ANI_CLI_PROVIDER)\n" "$provider"
    have jq && _ok "jq (previews info, skip, tracking, the miruro provider)" || _no "jq missing: no AniList info, AniSkip or tracking"
    have chafa && _ok "chafa (poster previews)" || _opt "chafa missing: posters in fzf disabled (brew install chafa)"
    have rofi && _ok "rofi (window manager / launcher mode)" || _opt "rofi not installed"
    printf "  · preview mode: %s -> %s (%s colours)\n" "$preview_mode" "$(preview_format 2>/dev/null || echo none)" "$preview_colors"
    if [ -n "$TMUX" ]; then
        [ "$(tmux show -gv allow-passthrough 2>/dev/null)" = on ] && _ok "tmux passthrough on" ||
            _opt "tmux allow-passthrough is off: images use block characters. Enable: set -g allow-passthrough on"
    fi
    printf "\nAccounts\n"
    [ -n "$mal_client_id" ] && _ok "MAL client id set" || _opt "ANI_CLI_MAL_CLIENT_ID not set"
    [ -s "$mal_file" ] && _ok "MAL logged in" || _opt "MAL not logged in (--mal-login)"
    [ "${ANI_CLI_MAL_TRACK:-0}" = 1 ] && _ok "MAL tracking on" || _opt "ANI_CLI_MAL_TRACK is not 1"
    [ -n "$(anilist_token)" ] && _ok "AniList token present" || _opt "AniList not connected (--anilist-login)"
    printf "\nPaths\n  history  %s\n  cache    %s\n  config   %s\n" "$histfile" "$cache" "$conf_file"
    exit 0
}

# ---------------------------------------------------------------------------
# PLAYING
# ---------------------------------------------------------------------------

# shellcheck disable=SC2086
# $1 = video link, $2 = video name, $3 = extra flags
download() {
    _name="$(printf "%s" "$2" | tr '<>:"/\\|?*' '_')"
    [ -n "$sub_link" ] && $curl_exe -sL -A "$agent" -e "$refr" --max-time 10 $cipher_flag "$sub_link" -o "$download_dir/$_name.vtt"
    [ -z "$audio_link" ] && command -v "yt-dlp" >/dev/null && yt-dlp --referer "$refr" ${extra_hdr:+--add-header "$extra_hdr"} "$1" --no-skip-unavailable-fragments --fragment-retries infinite -N 16 -o "$download_dir/$_name.mp4" $3 && return 0
    ffmpeg -extension_picky 0 -referer "$refr" ${extra_hdr:+-headers "$extra_hdr"} -loglevel error -stats -i "$1" ${audio_link:+-extension_picky 0 -referer "$refr" -i "$audio_link"} -c copy "$download_dir/$_name.mp4" $3
}

# mpv-android takes no options from the intent, so they go through a file the user includes in mpv.conf
# shellcheck disable=SC2086
android_mpv() {
    _conf_dir="/storage/emulated/0/mpv"
    if [ -w "${_conf_dir%/mpv}" ]; then
        [ -d "$_conf_dir" ] || mkdir "$_conf_dir"
        printf "referrer=%s\n%s\n%s\n" "$refr" "${sub_link:+sub-file=$sub_link}" "${audio_link:+audio-file=$audio_link}" >"$_conf_dir/mpv.config.mp4"
    fi
    nohup am start --user 0 -a android.intent.action.VIEW -d "$video_link" -n is.xyz.mpv/.MPVActivity -e "title" "$media_title" $player_extra_flags >/dev/null 2>&1 &
}

# the n / b keys in mpv: start the next / previous episode of this series once the player has closed
play_neighbour() {
    # "autonext" is auto-next at the end of an episode: same as n, but silent after the last episode
    _pq=0
    [ "$1" = autonext ] && set -- next && _pq=1
    _pn="$(printf "%s\n" "$ep_list" | ep_neighbour "$anime_id" "$ep_no" "$1")"
    if [ -z "$_pn" ]; then
        [ "$_pq" = 1 ] && return 0
        [ "$1" = prev ] && _pw=previous || _pw=next
        notify_user "ani-cli" "There is no $_pw episode (this is ${ep_no})" 2>/dev/null
        return 0
    fi
    set -- --id "$anime_id" --title "$anime_title" -e "$_pn" "--$mode" --player "$player_function"
    [ -n "$quality" ] && [ "$quality" != best ] && set -- "$@" -q "$quality"
    if [ "$no_detach" = 1 ]; then
        "$app_dir/ani" "$@" --no-detach
    else
        nohup "$app_dir/ani" "$@" >/dev/null 2>&1 &
    fi
}

# runs once the player exits (inside a background subshell): saves the position, syncs trackers
# $1 = report file written by ani.lua
after_play() {
    if [ -s "$1" ]; then
        IFS="	" read -r _pos _dur _eof _act <"$1"
        rm -f "$1"
        # an early-opened player was forked before the stream was resolved: pick up what was learned since
        if [ -s "$1.meta" ]; then
            IFS="	" read -r _m_mal _m_mode <"$1.meta"
            [ "$_m_mal" != - ] && mal_id="$_m_mal"
            [ -n "$_m_mode" ] && mode="$_m_mode"
            rm -f "$1.meta"
        fi
        # the player closed before the stream ever loaded: nothing was watched, keep what is saved
        [ "$(awk -v d="$_dur" 'BEGIN { print (d > 0) ? 1 : 0 }')" = 1 ] || {
            [ -n "$_act" ] && play_neighbour "$_act"
            return 0
        }
        _pct="$(awk -v p="$_pos" -v d="$_dur" 'BEGIN { if (d > 0) printf "%d", p * 100 / d; else print 0 }')"
        # watched = reached the ending (outro) or the end of the file, or got through complete_pct of it
        if [ "$_eof" = 1 ] || [ "$_pct" -ge "$complete_pct" ]; then
            progress_set "$anime_id" "$ep_no" "" ""
            watched_add "$anime_id" "$ep_no"
            update_history
            track_progress "$mal_id" "$ep_no"
            # Letterboxd has no public api to log with, so the notification opens the film's page, ready to log
            case "$anime_id" in mv-*)
                if [ -n "$letterboxd_user" ]; then
                    _lb_url="$(letterboxd_info "$anime_id" | jq -r '.url // empty' 2>/dev/null)"
                    notify_user "Finished $anime_title" "Log it on Letterboxd" "${_lb_url:-https://letterboxd.com/imdb/${anime_id#mv-}/}"
                fi
                ;;
            esac
        else
            progress_set "$anime_id" "$ep_no" "$_pos" "$_dur"
        fi
        [ -n "$_act" ] && play_neighbour "$_act"
    fi
}

play_mpv() {
    _mpv_link="$1"
    set -- --referrer="$refr" ${extra_hdr:+--http-header-fields="$extra_hdr"} --force-media-title="$media_title" "$(mpv_log_arg)"
    [ -n "$audio_link" ] && set -- "$@" --audio-file="$audio_link"
    [ -n "$sub_link" ] && set -- "$@" --sub-file="$sub_link"
    [ -n "$start_pos" ] && set -- "$@" --start="$start_pos"
    [ -n "$cine_ua" ] && set -- "$@" --user-agent="$cine_ua"
    if [ -n "$cine_opts" ]; then
        _po_ifs="$IFS"
        IFS='|'
        for _po in $cine_opts; do set -- "$@" "--$_po"; done
        IFS="$_po_ifs"
    fi
    # IINA-style UI (glass.lua, Catppuccin) from ./mpv-ui, isolated from ~/.config/mpv; ANI_CLI_MPV_UI=0 turns it off
    [ "${ANI_CLI_MPV_UI:-1}" = 1 ] && [ -d "$app_dir/mpv-ui" ] && set -- "$@" --config-dir="$app_dir/mpv-ui"
    if [ -f "$app_dir/ani.lua" ]; then
        mkdir -p "$cache/run"
        report_file="$cache/run/$$.$(date +%s).pos"
        set -- "$@" --script="$app_dir/ani.lua" --script-opts="ani-skip=$skip_ranges,ani-report=$report_file,ani-state=$hist_dir/mpv-auto.conf"
    fi
    # shellcheck disable=SC2086
    if [ "$no_detach" = 0 ]; then
        (
            trap '' HUP
            nohup "$player_function" "$@" $player_extra_flags "$_mpv_link" >/dev/null 2>&1
            after_play "$report_file"
        ) &
    else
        "$player_function" "$@" $player_extra_flags "$_mpv_link"
        mpv_exitcode=$?
        after_play "$report_file"
        [ "$exit_after_play" = 1 ] && [ -z "$_range" ] && exit "$mpv_exitcode"
    fi
    return 0
}

# a log per player in $cache/logs (the last 5 are kept): when a player hangs, its log shows where it stopped
mpv_log_arg() {
    mkdir -p "$cache/logs"
    # shellcheck disable=SC2012
    ls -t "$cache/logs"/mpv-*.log 2>/dev/null | tail -n +5 | while IFS= read -r _ml; do rm -f "$_ml"; done
    printf -- "--log-file=%s/logs/mpv-%s-%s.log" "$cache" "$(date +%Y%m%d-%H%M%S)" "$$"
}

# opens mpv at once with a loading screen; the stream link follows through $load_file as soon as it is resolved
early_mpv() {
    mkdir -p "$cache/run"
    report_file="$cache/run/$$.$ep_no.pos"
    load_file="$cache/run/$$.$ep_no.load"
    rm -f "$report_file" "$report_file.meta" "$load_file" "$load_file.skip" "$load_file.sub" "$load_file".vtt.*
    set -- --force-media-title="$media_title" --idle=yes --force-window=immediate --autofit=70%x70% "$(mpv_log_arg)"
    [ "${ANI_CLI_MPV_UI:-1}" = 1 ] && [ -d "$app_dir/mpv-ui" ] && set -- "$@" --config-dir="$app_dir/mpv-ui"
    set -- "$@" --script="$app_dir/ani.lua" --script-opts="ani-load=$load_file,ani-report=$report_file,ani-state=$hist_dir/mpv-auto.conf"
    # shellcheck disable=SC2086
    if [ "$no_detach" = 0 ]; then
        (
            trap '' HUP
            nohup "$player_function" "$@" $player_extra_flags >/dev/null 2>&1
            _rc=$?
            after_play "$report_file"
            exit "$_rc"
        ) &
    else
        (
            "$player_function" "$@" $player_extra_flags
            _rc=$?
            after_play "$report_file"
            exit "$_rc"
        ) &
    fi
    early_pid=$!
}

# hands the resolved stream to the waiting player
early_send() {
    printf "%s\t%s\n" "${mal_id:--}" "$mode" >"$report_file.meta"
    printf "link=%s\nreferrer=%s\nhdr=%s\naudio=%s\nstart=%s\nua=%s\nopts=%s\n" "$video_link" "$refr" "$extra_hdr" "$audio_link" "$start_pos" "$cine_ua" "$cine_opts" >"$load_file.tmp" &&
        mv "$load_file.tmp" "$load_file"
}

# the subtitle host can stall for a minute, and mpv would hold the video back for it: fetch it on the side with a
# short limit and let the player add it as soon as it is there (an empty file means none)
early_sub() {
    _es=""
    _esn=0
    _es_pids=""
    _es_tab="$(printf '\t')"
    _es_list="$sub_cands"
    [ -z "$_es_list" ] && [ -n "$sub_link" ] && _es_list="$(printf '%s\t-\t-\t%s' x "$sub_link")"
    # all candidates at once (at most 6), the first one in order that answers wins
    while IFS="$_es_tab" read -r _ep _eo _er _eu; do
        [ -n "$_eu" ] || continue
        _esn=$((_esn + 1))
        [ "$_esn" -le 6 ] || break
        [ "$_eo" = - ] && _eo=""
        [ "$_er" = - ] && _er="${refr:-}"
        # shellcheck disable=SC2086
        $curl_exe -sfL -A "$agent" ${_er:+-e "$_er"} ${_eo:+-H "Origin: $_eo"} --connect-timeout 5 --max-time 8 $cipher_flag "$_eu" -o "$load_file.vtt.$_esn" 2>/dev/null &
        _es_pids="$_es_pids $!"
    done <<EOF_SUB
$_es_list
EOF_SUB
    _esi=1
    for _epid in $_es_pids; do
        if wait "$_epid" && [ -s "$load_file.vtt.$_esi" ] && grep -q -- '-->' "$load_file.vtt.$_esi"; then
            _es="$load_file.vtt.$_esi"
            break
        fi
        _esi=$((_esi + 1))
    done
    printf "%s" "$_es" >"$load_file.sub.tmp" && mv "$load_file.sub.tmp" "$load_file.sub"
}

# what the episode is called in messages: "episode 5", "S1E2" or the movie
media_label() {
    case "$anime_id" in
        mv-*) printf "%s" "$anime_title" ;;
        tv-*) printf "%s %s" "$anime_title" "$(cine_se_label "$anime_id" "$ep_no")" ;;
        *) printf "episode %s" "$ep_no" ;;
    esac
}

play_episode() {
    ep_tag="$(filler_note "$anime_id" "$ep_no")" # " · filler" in the player title
    # the player title: "Show Episode 5 · filler", "Show · S1E2 · Name" or "Movie (2021)"
    case "$anime_id" in
        mv-*) media_title="$(cut -f 3 "$(ep_meta_file "$anime_id")" 2>/dev/null | head -n 1)" ;;
        tv-*) media_title="$anime_title · $(awk -F'\t' -v e="$ep_no" '$1 == e { print $3; exit }' "$(ep_meta_file "$anime_id")" 2>/dev/null)" ;;
        *) media_title="${anime_title} Episode ${ep_no}${ep_tag}" ;;
    esac
    [ -n "$media_title" ] && [ "$media_title" != "$anime_title · " ] || media_title="${anime_title} Episode ${ep_no}${ep_tag}"
    [ "$log_episode" = 1 ] && [ "$player_function" != "debug" ] && [ "$player_function" != "download" ] && command -v logger >/dev/null && logger -t ani-cli "${anime_title} ${ep_no}"
    skip_ranges=""
    start_pos=""
    report_file=""
    early=0
    if [ "$is_mpv" = 1 ] && [ "$resume" = 1 ]; then
        start_pos="$(progress_get "$anime_id" "$ep_no")"
        [ -n "$start_pos" ] && info "Resuming at $((start_pos / 60)):$(printf "%02d" $((start_pos % 60)))"
    fi
    # plain mpv: open the window now (loading screen) and let the stream arrive while it is already up
    if [ -z "$video_link" ] && [ "$is_mpv" = 1 ] && [ "${ANI_CLI_EARLY_PLAYER:-1}" = 1 ] && [ -f "$app_dir/ani.lua" ]; then
        case "$player_function" in
            *flatpak* | debug | download | android*) ;;
            *mpv*)
                status "starting the player"
                # wait for the previous player to close (in range selection)
                wait
                early=1
                early_mpv
                ;;
        esac
    fi
    [ -z "$video_link" ] && get_video_link
    if [ "$early" = 1 ]; then
        early_send
        # shellcheck disable=SC2086
        early_sub &
    fi
    [ "$is_mpv" = 1 ] && [ "$skip_intro" = 1 ] && [ -n "$mal_id" ] && have jq && skip_ranges="$(aniskip_ranges "$mal_id" "$ep_no")"
    if [ "$early" = 1 ]; then
        printf "%s" "$skip_ranges" >"$load_file.skip.tmp" && mv "$load_file.skip.tmp" "$load_file.skip"
        _dispatch=early
    else
        status "starting the player"
        # wait for the previous player to close (in range selection)
        wait
        _dispatch="$player_function"
    fi
    # shellcheck disable=SC2086
    case "$_dispatch" in
        early)
            if [ "$no_detach" = 1 ]; then
                history_touch
                wait "$early_pid"
                mpv_exitcode=$?
                [ "$exit_after_play" = 1 ] && [ -z "$_range" ] && exit "$mpv_exitcode"
            fi
            ;;
        debug) printf "All links:\n%s\nSelected link:\n%s\nAudio:\n%s\nSubtitles:\n%s\nMAL id: %s\nSkip: %s\nResume: %s\n" "$links" "$video_link" "$audio_link" "$sub_link" "$mal_id" "$skip_ranges" "$start_pos" ;;
        android_mpv) android_mpv ;;
        android_vlc) nohup am start --user 0 -a android.intent.action.VIEW -d "$video_link" -n org.videolan.vlc/org.videolan.vlc.gui.video.VideoPlayerActivity -e "title" "$media_title" $player_extra_flags >/dev/null 2>&1 & ;;
        *flatpak*mpv*) flatpak run io.mpv.Mpv --referrer="$refr" ${extra_hdr:+--http-header-fields="$extra_hdr"} ${audio_link:+--audio-file="$audio_link"} ${sub_link:+--sub-file="$sub_link"} $player_extra_flags --force-media-title="$media_title" "$video_link" >/dev/null 2>&1 & ;;
        *mpv*) play_mpv "$video_link" ;;
        *iina*)
            # mpv splits sub-files on ':', so the url has to be escaped for iina
            _sub_iina="$(printf "%s" "$sub_link" | sed 's|:|\\:|g')"
            _audio_iina="$(printf "%s" "$audio_link" | sed 's|:|\\:|g')"
            if pgrep -f "IINA" >/dev/null 2>&1; then
                # omit --keep-running when an IINA instance exists to prevent hanging
                nohup $player_function --mpv-referrer="$refr" ${extra_hdr:+--mpv-http-header-fields="$extra_hdr"} ${_audio_iina:+--mpv-audio-files="$_audio_iina"} ${_sub_iina:+--mpv-sub-files="$_sub_iina"} ${start_pos:+--mpv-start="$start_pos"} ${cine_ua:+--mpv-user-agent="$cine_ua"} $player_extra_flags --no-stdin --mpv-force-media-title="$media_title" "$video_link" >/dev/null 2>&1 &
            else
                nohup $player_function --mpv-referrer="$refr" ${extra_hdr:+--mpv-http-header-fields="$extra_hdr"} ${_audio_iina:+--mpv-audio-files="$_audio_iina"} ${_sub_iina:+--mpv-sub-files="$_sub_iina"} ${start_pos:+--mpv-start="$start_pos"} ${cine_ua:+--mpv-user-agent="$cine_ua"} $player_extra_flags --no-stdin --keep-running --mpv-force-media-title="$media_title" "$video_link" >/dev/null 2>&1 &
            fi
            ;;
        *vlc*) nohup $player_function --http-referrer="$refr" $player_extra_flags --play-and-exit --meta-title="$media_title" "$video_link" :input-slave="${audio_link:+$audio_link#}$sub_link" >/dev/null 2>&1 & ;;
        *yncpla*) nohup $player_function $player_extra_flags "$video_link" -- --referrer="$refr" ${extra_hdr:+--http-header-fields="$extra_hdr"} ${audio_link:+--audio-file="$audio_link"} ${sub_link:+--sub-file="$sub_link"} --force-media-title="$media_title" >/dev/null 2>&1 & ;;
        download) "$player_function" "$video_link" "$media_title" $player_extra_flags ;;
        catt) nohup catt cast $player_extra_flags "$video_link" >/dev/null 2>&1 & ;;
        iSH)
            printf "\033]8;;vlc://%s\a~~~~~~~~~~~~~~~~~~~~\n~ Tap to open VLC ~\n~~~~~~~~~~~~~~~~~~~~\033]8;;\a\n" "$video_link"
            sleep 5
            ;;
        *) nohup $player_function $player_extra_flags "$video_link" >/dev/null 2>&1 & ;;
    esac
    status "playing"
    # players that cannot report back are counted as watched when they start
    if [ "$is_mpv" != 1 ] && [ "$player_function" != debug ] && [ "$player_function" != download ]; then
        watched_add "$anime_id" "$ep_no"
        { [ "$mal_on" = 1 ] || [ "$al_on" = 1 ]; } && { track_progress "$mal_id" "$ep_no" & }
    fi
    replay="$video_link"
    unset video_link
    load_file=""
    # mpv reports back when it closes, and only then does the episode count as watched
    if [ -n "$report_file" ]; then history_touch; else update_history; fi
    [ "$menu_program" != "fzf" ] && wait
}

play() {
    _start=$(printf "%s" "$ep_no" | grep -Eo '^(-1|[0-9]+(\.[0-9]+)?)')
    _end=$(printf "%s" "$ep_no" | grep -Eo '(-1|[0-9]+(\.[0-9]+)?)$')
    [ "$_start" = "-1" ] && ep_no=$(printf "%s" "$ep_list" | tail -n 1) && unset _start
    [ -z "$_end" ] || [ "$_end" = "$_start" ] && unset _start _end
    [ "$_start" = "0" ] && _start=$(printf "%s" "$ep_list" | head -n 1)
    [ "$_end" = "-1" ] && _end=$(printf "%s" "$ep_list" | tail -n 1)
    _line_count=$(printf "%s\n" "$ep_no" | wc -l | tr -d "[:space:]")
    if [ "$_line_count" != 1 ] || [ -n "$_start" ]; then
        [ -z "$_start" ] && _start=$(printf "%s\n" "$ep_no" | head -n 1)
        [ -z "$_end" ] && _end=$(printf "%s\n" "$ep_no" | tail -n 1)
        _range=$(printf "%s\n" "$ep_list" | sed -nE "/^${_start}\$/,/^${_end}\$/p")
        [ -z "$_range" ] && die "Invalid range!"
        for i in $_range; do
            tp clear
            ep_no=$i
            info "Playing episode $ep_no$(filler_note "$anime_id" "$ep_no")..."
            [ "$i" = "$_end" ] && unset _range
            play_episode
        done
    else
        printf "%s" "$ep_list" | grep -q "^$ep_no$" || die "Invalid episode! (not released yet?)"
        play_episode
    fi
    # moves up to stored position and deletes to end
    [ "$player_function" != "debug" ] && [ "$player_function" != "download" ] && tp rc && tp ed
}

# ---------------------------------------------------------------------------
# MAIN
# ---------------------------------------------------------------------------

mkdir -p "$hist_dir" "$cache"
[ ! -f "$histfile" ] && : >"$histfile"

curl_exe=$(dep_ch_failover "curl_firefox135,curl_chrome136,curl_chrome116,curl_ff117,curl") || die "Program curl not found"

case "$(uname -a | cut -d " " -f 1,3-)" in
    *Darwin*)
        cipher_flag="--ciphers $ciphers --tls13-ciphers $tls13_ciphers"
        player_function="${ANI_CLI_PLAYER:-$(dep_ch_failover "mpv,iina,/Applications/IINA.app/Contents/MacOS/iina-cli,vlc")}" || die 'No player found. Looked for iina, mpv and vlc'
        ;;                                                            # mac OS (mpv first: skip/resume/tracking need it)
    *ndroid*) player_function="${ANI_CLI_PLAYER:-android_mpv}" ;;     # Android OS (termux)
    *MINGW* | *WSL2*) player_function="${ANI_CLI_PLAYER:-mpv.exe}" ;; # Windows OS
    *ish*)
        player_function="${ANI_CLI_PLAYER:-iSH}"
        curl_exe=$(dep_ch_failover "curl_safari260_ios,$curl_exe")
        ;;                                                                                                                                                                                               # iOS (iSH)
    *) player_function="${ANI_CLI_PLAYER:-$(dep_ch_failover "mpv,$HOME/.local/share/flatpak/app/io.mpv.Mpv/,/var/lib/flatpak/app/io.mpv.Mpv/,vlc")}" || die 'No player found. Looked for mpv and vlc' ;; # Linux OS
esac

# ANI_CLI_PLAYER may be a friendly name (iina) as well as a command
[ -n "${ANI_CLI_PLAYER:-}" ] && player_function="$(resolve_player "$ANI_CLI_PLAYER")"

# not opening from a terminal (window manager keybind, launcher, launchd)
if [ ! -t 0 ]; then
    for _m in fuzzel wofi bemenu dmenu rofi; do
        have "$_m" && menu_program="$_m"
    done
fi

while [ $# -gt 0 ]; do
    case "$1" in
        --_preview)
            preview_main "$2"
            ;;
        --provider | --source)
            [ $# -lt 2 ] && die "--provider needs a name: miruro or hianime"
            provider="$2"
            shift
            ;;
        -p | --player)
            [ $# -lt 2 ] && die "--player needs a name: mpv, iina, vlc, syncplay or a command"
            player_function="$(resolve_player "$2")"
            shift
            ;;
        -v | --vlc)
            case "$(uname -a | cut -d " " -f 1,3-)" in
                *ndroid*) player_function="android_vlc" ;;
                MINGW* | *WSL2*) player_function="vlc.exe" ;;
                *ish*) player_function="iSH" ;;
                *) player_function="vlc" ;;
            esac
            ;;
        -s | --syncplay)
            case "$(uname -s)" in
                Darwin*) player_function="/Applications/Syncplay.app/Contents/MacOS/syncplay" ;;
                MINGW* | *Msys)
                    export PATH="$PATH":"/c/Program Files (x86)/Syncplay/"
                    player_function="syncplay.exe"
                    ;;
                *) player_function="syncplay" ;;
            esac
            ;;
        -q | --quality)
            [ $# -lt 2 ] && die "missing argument!"
            quality="$2"
            shift
            ;;
        -S | --select-nth)
            [ $# -lt 2 ] && die "missing argument!"
            index="$2"
            shift
            ;;
        -c | --continue) source=history ;;
        -R | --raycast) use_raycast=1 ;;
        --mark)
            [ $# -lt 2 ] && die "missing argument!"
            mark_id="$2"
            shift
            ;;
        --unmark) mark_undo=1 ;;
        --upto) mark_upto=1 ;;
        --mal-id)
            [ $# -lt 2 ] && die "missing argument!"
            mark_mal="$2"
            shift
            ;;
        --mal-rate) mal_rate "$2" "$3" ;;
        --mal-status) mal_set_status "$2" "$3" ;;
        --id)
            [ $# -lt 2 ] && die "missing argument!"
            direct_id="$2"
            source=direct
            shift
            ;;
        --title)
            [ $# -lt 2 ] && die "missing argument!"
            direct_title="$2"
            shift
            ;;
        --search-json) search_json "$2" ;;
        --episodes-json) episodes_json "$2" ;;
        --skip-filler)
            case "$2" in
                on | 1) skip_filler_set 1 ;;
                off | 0) skip_filler_set 0 ;;
                *) if skip_filler_on; then skip_filler_set 0; else skip_filler_set 1; fi ;;
            esac
            if skip_filler_on; then printf '{"skipFiller":true}\n'; else printf '{"skipFiller":false}\n'; fi
            exit 0
            ;;
        --history-json) history_json ;;
        --fresh) mal_fresh=1 ;;
        --mal-json)
            have jq || die "jq missing"
            mal_info "$2"
            exit 0
            ;;
        --info-json)
            have jq || die "jq missing"
            anilist_info "$2"
            exit 0
            ;;
        -M | --mal)
            source=mal
            mal_status=watching
            mal_sort=updated
            ;;
        --mal-list)
            # optional status: ani --mal-list completed
            source=mal
            mal_sort=rating
            mal_status=all
            case "$2" in all | watching | completed | on_hold | dropped | plan_to_watch)
                mal_status="$2"
                shift
                ;;
            esac
            ;;
        --mal-list-json) mal_list_json "$2" ;;
        -d | --download)
            player_function=download
            ;;
        -D | --delete)
            : >"$histfile"
            : >"$progressfile"
            exit 0
            ;;
        -l | --logview)
            case "$(uname -s)" in
                Darwin*) log show --predicate 'process == "logger"' ;;
                Linux*) journalctl -t ani-cli ;;
                *) die "Logger not implemented for your platform" ;;
            esac
            exit 0
            ;;
        -V | --version) version_info ;;
        -h | --help) help_info ;;
        -e | --episode | -r | --range)
            [ $# -lt 2 ] && die "missing argument!"
            ep_no="$2"
            shift
            ;;
        --dub) mode="dub" ;;
        --sub) mode="sub" ;;
        --media)
            [ $# -lt 2 ] && die "--media needs all, anime, cine, movies or series"
            media="$2"
            shift
            ;;
        -m | --cine) media=cine ;;
        --movies | --movie) media=movies ;;
        --series | --tv) media=series ;;
        --anime) media=anime ;;
        --all) media=all ;;
        --letterboxd | --lb)
            source=letterboxd
            lb_which=all
            case "$2" in diary | watchlist)
                lb_which="$2"
                shift
                ;;
            esac
            ;;
        --letterboxd-json)
            case "$2" in diary | watchlist) lb_json "$2" ;; *) lb_json ;; esac
            ;;
        --letterboxd-resolve)
            lb_resolve "$2" || die "Could not find '$2' on Letterboxd"
            printf "\n"
            exit 0
            ;;
        --kill-player)
            # force-closes ani's players (a frozen, black window that won't quit). Only mpv started with this
            # install's UI or script are touched
            _kp="$(ps -axo pid=,command= | awk -v a="--config-dir=$app_dir/mpv-ui" -v b="--script=$app_dir/ani.lua" '$2 ~ /(^|\/)mpv$/ && (index($0, a) || index($0, b)) { print $1 }')"
            if [ -z "$_kp" ]; then
                printf '{"closed":0}\n'
                exit 0
            fi
            # shellcheck disable=SC2086
            kill $_kp 2>/dev/null
            sleep 2
            # shellcheck disable=SC2086
            for _p in $_kp; do kill -0 "$_p" 2>/dev/null && kill -9 "$_p" 2>/dev/null; done
            printf '{"closed":%s}\n' "$(printf "%s\n" "$_kp" | wc -l | tr -d ' ')"
            exit 0
            ;;
        --cine-json)
            have jq || die "jq missing"
            cine_info "$2"
            exit 0
            ;;
        --no-detach) no_detach=1 ;;
        --exit-after-play) exit_after_play=1 && no_detach=1 ;;
        --rofi) menu_program=rofi ;;
        --dmenu) menu_program=dmenu ;;
        --menu)
            [ $# -lt 2 ] && die "missing argument!"
            menu_program="$2"
            shift
            ;;
        --skip) skip_intro=1 && skip_explicit=1 ;;
        --no-skip) skip_intro=0 ;;
        --no-resume) resume=0 ;;
        --no-preview) preview=0 ;;
        -N | --nextep-countdown) source=nextep ;;
        -n | --notify) action=notify ;;
        --notify-install) notify_install ;;
        --notify-uninstall) notify_uninstall ;;
        --mal-login) mal_login ;;
        --anilist-login) anilist_login ;;
        --doctor) action=doctor ;;
        --clear-cache)
            rm -rf "$cache"
            info "Cache cleared."
            exit 0
            ;;
        -U | --update) die "This is a fork: update it with git pull in $app_dir (upstream updates would overwrite the changes)." ;;
        *) query="$(printf "%s" "$query $1" | sed 's|^ ||;s| |+|g')" ;;
    esac
    shift
done

[ "$action" = doctor ] && doctor
[ -n "$mark_id" ] && mark_main
[ "${use_raycast:-${ANI_CLI_RAYCAST:-0}}" = 1 ] && [ "$source" != direct ] && [ "$source" != mal ] && [ "$source" != nextep ] && raycast_open
[ "$action" = notify ] && check_new

[ "$menu_program" = "fzf" ] && menu_multi_flag="-m"
[ "$menu_program" = "rofi" ] && menu_multi_flag="-multi-select"

info "Checking dependencies..."
dep_ch "sed"
dep_ch "grep"
[ "$source" != direct ] && dep_ch "$menu_program" # TODO: use dep_ch_failover to iterate through options

case "$player_function" in
    debug) ;;
    download) dep_ch_failover "yt-dlp,ffmpeg" >/dev/null || die 'Neither yt-dlp nor ffmpeg found' ;;
    android*) printf "\33[2K\rChecking of players on Android is disabled.\nmpv needs include=\"/storage/emulated/0/mpv/mpv.config.mp4\" in its mpv.conf, see the readme.\n" ;;
    *iSH*) printf "\33[2K\rChecking of players on iOS is disabled\n" ;;
    *flatpak*mpv*) dep_ch "flatpak" ;;
    *) dep_ch "$player_function" ;;
esac

is_mpv=0
case "$player_function" in
    *flatpak*) ;;
    *mpv*) is_mpv=1 ;;
esac
# skip, resume and progress reporting rely on the mpv script, so jq is only needed for skip + tracking
if [ "$skip_intro" = 1 ] && { [ "$is_mpv" = 0 ] || ! have jq; }; then
    [ "$skip_explicit" = 1 ] && die "--skip needs mpv as the player and jq installed"
    skip_intro=0
fi

# trackers: MAL needs a login, AniList a token
mal_on=0
al_on=0
if have jq; then
    [ "${ANI_CLI_MAL_TRACK:-0}" = 1 ] && [ -s "$mal_file" ] && mal_on=1
    [ -n "$(anilist_token)" ] && al_on=1
fi
[ "${ANI_CLI_MAL_TRACK:-0}" = 1 ] && [ ! -s "$mal_file" ] && printf "\033[1;33m%s\033[0m\n" "MAL tracking is on but you are not logged in: run ${0##*/} --mal-login" >&2

# idk where to put this, so I put it here...
trap 'cleanup; exit 1' INT HUP TERM

# your Letterboxd diary / watchlist: choose a film, find its IMDb id, then play it like a direct id
if [ "$source" = letterboxd ]; then
    dep_ch jq
    [ -n "$letterboxd_user" ] || die "Set your Letterboxd username first: export ANI_CLI_LETTERBOXD_USER=you"
    _lb_row="$(lb_rows "$lb_which" | pick_anime "Letterboxd ${lb_which}: ")" || exit 1
    [ -z "$_lb_row" ] && die "Nothing in your Letterboxd $lb_which"
    direct_title="$(printf "%s" "$_lb_row" | cut -f 2)"
    direct_id="$(lb_resolve "$(printf "%s" "$_lb_row" | cut -f 1 | sed 's|^lbx-||')")" || die "Could not find '$direct_title' on IMDb through Letterboxd"
    source=direct
fi

# MyAnimeList "watching" list: choose a show, then continue like a normal search
if [ "$source" = mal ]; then
    media=anime
    dep_ch jq
    _mal_row="$(mal_list_rows "$mal_status" "$mal_sort" | pick_anime "MAL ${mal_status}: ")" || exit 1
    [ -z "$_mal_row" ] && die "Nothing in your MAL list"
    mal_title="$(printf "%s" "$_mal_row" | cut -f 2)"
    query="$(printf "%s" "$mal_title" | sed 's| |+|g')"
    [ -z "$ep_no" ] && ep_no="$(printf "%s" "$_mal_row" | cut -f 9)"
    source=search
fi

case "$media" in
    anime) search_what=anime ;;
    cine) search_what="movies & series" ;;
    movies) search_what=movies ;;
    series) search_what=series ;;
    *) search_what="anime, movies & series" ;;
esac

# searching
case "$source" in
    history)
        backup_old_hist
        anime_list="$(history_rows)"
        [ -z "$anime_list" ] && die "No unwatched series in history!"
        choose_ep=0
        if [ -z "${index##*[!0-9]*}" ]; then
            if [ "$menu_program" = fzf ]; then
                pick_expect="ctrl-e"
                _pick="$(printf "%s\n" "$anime_list" | pick_anime "Continue (enter: next, ctrl-e: choose episode): ")" || exit 1
                pick_expect=""
                [ "$(printf "%s\n" "$_pick" | sed -n 1p)" = ctrl-e ] && choose_ep=1
                result="$(printf "%s\n" "$_pick" | sed -n 2p)"
            else
                result="$(printf "%s\n" "$anime_list" | pick_anime "Continue watching: ")" || exit 1
            fi
        else
            result="$(printf "%s\n" "$anime_list" | sed -n "${index}p")"
        fi
        [ -z "$result" ] && exit 1
        anime_id="$(printf "%s" "$result" | cut -f 1)"
        anime_title="$(printf "%s" "$result" | cut -f 2)"
        anime_id="$(remap_legacy "$anime_id" "$anime_title")"
        episode_maps="$(anime_episodes "$anime_id")" || exit 1
        ep_list="$(printf "%s" "$episode_maps" | cut -f 2)"
        if [ -z "$ep_no" ]; then
            if [ "$choose_ep" = 1 ]; then
                ep_no="$(choose_episode)" || exit 1
            else
                ep_no="$(printf "%s" "$result" | cut -f 9)"
            fi
        fi
        ;;
    direct)
        # play a known id without any menu (Raycast and other frontends)
        anime_id="$direct_id"
        status "loading the episode list"
        anime_title="${direct_title:-$(cut -f 2 "$cache/items/$anime_id.tsv" 2>/dev/null)}"
        [ -z "$anime_title" ] && anime_title="$anime_id"
        anime_id="$(remap_legacy "$anime_id" "$anime_title")"
        episode_maps="$(anime_episodes "$anime_id")" || exit 1
        ep_list="$(printf "%s" "$episode_maps" | cut -f 2)"
        if [ -z "$ep_no" ]; then
            _last="$(awk -F'\t' -v id="$anime_id" '$2 == id { print $1 }' "$histfile")"
            if [ -n "$_last" ]; then
                ep_no="$(printf "%s\n" "$ep_list" | ep_neighbour "$anime_id" "$_last")"
                [ -z "$ep_no" ] && ep_no="$_last"
            else
                ep_no="$(printf "%s\n" "$ep_list" | head -n 1)"
            fi
        fi
        ;;
    *)
        if [ "$menu_program" = "fzf" ]; then
            while [ -z "$query" ]; do
                printf "\33[2K\r\033[1;36mSearch %s: \033[0m" "$search_what" && read -r query
            done
        else
            [ -z "$query" ] && query=$(: | menu "Search $search_what: " "" "$menu_extra_flags")
            [ -z "$query" ] && exit 1
        fi
        # for checking new releases by specifying anime name
        [ "$source" = "nextep" ] && time_until_next_ep "$query"

        user_query="$(printf "%s" "$query" | tr '+' ' ')"
        query=$(printf "%s" "$query" | sed 's| |+|g')

        anime_list=$(media_search "$query") || exit 1
        [ -z "$anime_list" ] && die "No results found!"
        if [ "$exact_match" = 1 ]; then
            _query_norm="$(printf "%s" "$user_query" | tr '[:upper:]' '[:lower:]' | tr -s '[:space:]' ' ' | sed 's/^ *//;s/ *$//')"
            anime_list="$(printf "%s\n" "$anime_list" | while IFS="$(printf '\t')" read -r _id _title _rest; do
                _title_norm="$(printf "%s" "$_title" | tr '[:upper:]' '[:lower:]' | tr -s '[:space:]' ' ' | sed 's/^ *//;s/ *$//')"
                [ "$_title_norm" = "$_query_norm" ] && printf "%s\t%s\n" "$_id" "$_title"
            done)"
            [ -z "$anime_list" ] && die "No exact match found for '$user_query'!"
        fi
        result=""
        [ "$index" -eq "$index" ] 2>/dev/null && result=$(printf "%s\n" "$anime_list" | sed -n "${index}p")
        # coming from the MAL list: take the result with the very same title if there is one
        if [ -z "$result" ] && [ -n "$mal_title" ]; then
            result="$(printf "%s\n" "$anime_list" | awk -F'\t' -v t="$(printf "%s" "$mal_title" | tr '[:upper:]' '[:lower:]')" 'tolower($2) == t { print; exit }')"
        fi
        [ -z "$index" ] && [ -z "$result" ] && result="$(printf "%s\n" "$anime_list" | pick_anime "Select $search_what: ")"
        [ -z "$result" ] && die "Invalid anime selection"
        anime_title="$(printf "%s" "$result" | cut -f 2)"
        anime_id="$(printf "%s" "$result" | cut -f 1)"
        episode_maps="$(anime_episodes "$anime_id")" || exit 1
        ep_list="$(printf '%s' "$episode_maps" | cut -f 2)"
        menu_header="$anime_title"
        [ -z "$ep_no" ] && ep_no="$(choose_episode)"
        [ -z "$ep_no" ] && die "Invalid episode selection"
        ;;
esac

# moves the cursor up one line and clears that line
tp cuu1 && tp el
# stores the position of cursor
tp sc

# playback & loop
play
[ "$source" = direct ] && exit 0
[ "$player_function" = "download" ] || [ "$player_function" = "debug" ] && exit 0

while :; do
    _audio_toggle="switch to dub"
    [ "$mode" = dub ] && _audio_toggle="switch to sub"
    _fn="$(filler_note "$anime_id" "$ep_no")"
    menu_header="$anime_title · episode $ep_no$_fn · $mode · $quality"
    _what="episode $ep_no$_fn of $anime_title"
    if is_cine "$anime_id"; then
        _audio_toggle=""
        menu_header="$(media_label) · $quality"
        _what="$(media_label)"
    fi
    _filler_toggle=""
    if grep -q '	1	' "$(ep_meta_file "$anime_id")" 2>/dev/null; then
        if skip_filler_on; then _filler_toggle="\nskip filler: on (turn off)"; else _filler_toggle="\nskip filler: off (turn on)"; fi
    fi
    cmd=$(printf "next\nreplay\nprevious\nselect\n%s%b\nchange_quality\nquit" "$_audio_toggle" "$_filler_toggle" | sed '/^$/d' | nth "Playing $_what... ") || break
    case "$cmd" in
        next) ep_no="$(printf "%s\n" "$ep_list" | ep_neighbour "$anime_id" "$ep_no")" ;;
        replay) video_link="$replay" ;;
        previous) ep_no="$(printf "%s\n" "$ep_list" | ep_neighbour "$anime_id" "$ep_no" prev)" ;;
        select) ep_no="$(choose_episode)" ;;
        "skip filler: "*)
            if skip_filler_on; then skip_filler_set 0; else skip_filler_set 1; fi
            continue
            ;;
        "switch to dub" | "switch to sub")
            if [ "$mode" = dub ]; then mode=sub; else mode=dub; fi
            unset video_link
            ;;
        change_quality)
            new_quality="$(printf "%s" "$links" | menu "Select Quality: " "" "$menu_extra_flags" | cut -d ">" -f 1)"
            [ -z "$new_quality" ] && die "No quality selected"
            select_quality "$new_quality"
            ;;
        *)
            cleanup
            exit 0
            ;;
    esac
    [ -z "$ep_no" ] && die "Out of range"
    play
done
cleanup

# ani-cli
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program. If not, see <http://www.gnu.org/licenses/>.
#
# Project repository: https://github.com/pystardust/ani-cli
