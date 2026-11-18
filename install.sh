#!/bin/sh
# ani-cli-plus installer (macOS)
#
#   curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh -s -- --raycast
#   ./install.sh [options]            (from a clone)
#
# options:
#   --raycast     also build the Raycast extension and add it to Raycast (needs Node.js)
#   --link        link ~/.local/bin/ani to this clone instead of copying it (for hacking on it)
#   --no-deps     don't install mpv / fzf / jq / chafa / terminal-notifier with Homebrew
#   --uninstall   remove what this installer put in place (your history and settings stay)
#
# environment:
#   ANI_CLI_PLUS_HOME   where the files go (default ~/.local/share/ani-cli-plus)
#   ANI_CLI_BIN_DIR     where the `ani` command goes (default ~/.local/bin)
#   ANI_CLI_PLUS_REF    branch or tag to download (default main)

set -eu

repo="alt-plus-f4/ani-cli-plus"
ref="${ANI_CLI_PLUS_REF:-main}"
prefix="${ANI_CLI_PLUS_HOME:-$HOME/.local/share/ani-cli-plus}"
bin_dir="${ANI_CLI_BIN_DIR:-$HOME/.local/bin}"
required="mpv fzf jq"
optional="chafa terminal-notifier"

say() { printf "\033[1;35m==>\033[0m %s\n" "$*"; }
warn() { printf "\033[1;33m!\033[0m %s\n" "$*" >&2; }
die() { printf "\033[1;31mx\033[0m %s\n" "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

raycast=0 link=0 deps=1 uninstall=0
for arg in "$@"; do
    case "$arg" in
        --raycast) raycast=1 ;;
        --link) link=1 ;;
        --no-deps) deps=0 ;;
        --uninstall) uninstall=1 ;;
        -h | --help) sed -n '2,18p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "Unknown option: $arg (see --help)" ;;
    esac
done

# ---------------------------------------------------------------------------
# uninstall
# ---------------------------------------------------------------------------
if [ "$uninstall" = 1 ]; then
    if [ -L "$bin_dir/ani" ]; then
        _t="$(readlink "$bin_dir/ani")"
        # the hourly new-episode check (ani --notify-install), only when it runs this copy
        _plist="$HOME/Library/LaunchAgents/com.ani-cli-plus.notify.plist"
        if [ -f "$_plist" ] && grep -qF "<string>$_t</string>" "$_plist"; then
            "$bin_dir/ani" --notify-uninstall >/dev/null 2>&1 || true
            say "Removed the hourly new-episode check"
        fi
        rm -f "$bin_dir/ani"
        say "Removed $bin_dir/ani (was a link to $_t)"
    fi
    if [ -f "$prefix/ani" ] && [ -f "$prefix/ani.lua" ]; then
        rm -rf "$prefix"
        say "Removed $prefix"
    fi
    [ -d "$HOME/.config/raycast/extensions/ani" ] &&
        say "The Raycast extension is still in Raycast: remove it there (Settings → Extensions → Ani → Uninstall)."
    say "Your history, progress and logins are kept in ~/.local/state/ani-cli (delete it yourself if you want)."
    exit 0
fi

[ "$(uname -s)" = Darwin ] || warn "This installer is made for macOS. On $(uname -s) the script may work, but install mpv, fzf and jq yourself."

# ---------------------------------------------------------------------------
# where the files come from: this clone, or a fresh download
# ---------------------------------------------------------------------------
src=""
case "$0" in
    */install.sh | install.sh)
        _d="$(cd "$(dirname "$0")" && pwd)"
        [ -f "$_d/ani" ] && [ -f "$_d/ani.lua" ] && [ -d "$_d/mpv-ui" ] && src="$_d"
        ;;
esac
tmp=""
cleanup() { if [ -n "$tmp" ]; then rm -rf "$tmp"; fi; }
trap cleanup EXIT
trap 'exit 130' INT TERM
if [ -z "$src" ]; then
    [ "$link" = 1 ] && die "--link only works when running ./install.sh from a clone"
    have curl || die "curl is needed"
    tmp="$(mktemp -d)"
    say "Downloading $repo ($ref)"
    curl -fsSL "https://codeload.github.com/$repo/tar.gz/$ref" | tar -xz -C "$tmp" ||
        die "Download failed: https://github.com/$repo"
    src="$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
    [ -f "$src/ani" ] || die "The download does not contain the ani script"
fi

# ---------------------------------------------------------------------------
# dependencies (Homebrew)
# ---------------------------------------------------------------------------
if [ "$deps" = 1 ]; then
    if ! have brew; then
        for p in /opt/homebrew/bin/brew /usr/local/bin/brew; do
            [ -x "$p" ] && eval "$("$p" shellenv)" && break
        done
    fi
    missing=""
    for d in $required $optional; do have "$d" || missing="$missing $d"; done
    if [ -z "$missing" ]; then
        say "mpv, fzf, jq, chafa and terminal-notifier are already installed"
    elif have brew; then
        say "Installing with Homebrew:$missing"
        # shellcheck disable=SC2086
        brew install $missing || warn "brew install failed for some of:$missing"
    else
        warn "Homebrew is not installed, so these were not installed:$missing"
        warn "Get Homebrew from https://brew.sh, then run: brew install$missing"
    fi
    for d in $required; do have "$d" || warn "$d is still missing: ani needs it"; done
fi

# ---------------------------------------------------------------------------
# install the files
# ---------------------------------------------------------------------------
mkdir -p "$bin_dir"
if [ "$link" = 1 ]; then
    target="$src/ani"
else
    say "Installing to $prefix"
    mkdir -p "$(dirname "$prefix")"
    stage="$prefix.new.$$"
    rm -rf "$stage"
    mkdir -p "$stage"
    for f in ani ani.lua install.sh README.md LICENSE mpv-ui; do
        [ -e "$src/$f" ] && cp -R "$src/$f" "$stage/"
    done
    if [ -d "$src/raycast" ]; then
        mkdir -p "$stage/raycast"
        # the source only: node_modules and builds are made on this machine
        (cd "$src/raycast" && tar -cf - --exclude node_modules --exclude dist .) | (cd "$stage/raycast" && tar -xf -)
        # keep an earlier Raycast build so updating doesn't need a fresh npm install
        [ -d "$prefix/raycast/node_modules" ] && mv "$prefix/raycast/node_modules" "$stage/raycast/"
    fi
    chmod +x "$stage/ani" "$stage/install.sh"
    rm -rf "$prefix"
    mv "$stage" "$prefix"
    target="$prefix/ani"
fi

if [ -L "$bin_dir/ani" ]; then
    _old="$(readlink "$bin_dir/ani")"
    [ "$_old" != "$target" ] && warn "Replacing $bin_dir/ani (it linked to $_old)"
elif [ -e "$bin_dir/ani" ]; then
    mv "$bin_dir/ani" "$bin_dir/ani.bak"
    warn "Moved the old $bin_dir/ani to ani.bak"
fi
ln -sf "$target" "$bin_dir/ani"
say "Linked $bin_dir/ani -> $target"

# ---------------------------------------------------------------------------
# Raycast extension (optional)
# ---------------------------------------------------------------------------
if [ "$raycast" = 1 ]; then
    rc_dir="$(dirname "$target")/raycast"
    if ! have npm; then
        warn "Raycast: npm is missing. Install Node.js (brew install node) and run the installer again with --raycast."
    elif [ ! -d "/Applications/Raycast.app" ]; then
        warn "Raycast: Raycast.app is not in /Applications (get it from https://raycast.com)."
    else
        say "Building the Raycast extension (a minute the first time)"
        (cd "$rc_dir" && npm install --no-audit --no-fund --no-update-notifier --loglevel=error) || die "npm install failed in $rc_dir"
        # `ray develop` builds the extension and adds it to Raycast, then keeps watching for changes:
        # wait for the build to land, then stop it. The extension stays in Raycast.
        ext="$HOME/.config/raycast/extensions/ani"
        stamp="$(mktemp)"
        log="$(mktemp)"
        sleep 1
        (cd "$rc_dir" && exec npx --no-install ray develop) >"$log" 2>&1 &
        dev_pid=$!
        _i=0 ok=0
        while [ "$_i" -lt 240 ]; do
            if [ -f "$ext/search.js" ] && [ "$ext/search.js" -nt "$stamp" ]; then ok=1; break; fi
            kill -0 "$dev_pid" 2>/dev/null || break
            sleep 0.5
            _i=$((_i + 1))
        done
        sleep 2
        kill "$dev_pid" 2>/dev/null || true
        wait "$dev_pid" 2>/dev/null || true
        if [ "$ok" = 1 ]; then
            say "Raycast extension added: search for \"Ani\" in Raycast"
        else
            warn "Raycast build did not finish. Output:"
            tail -20 "$log" >&2
        fi
        rm -f "$stamp" "$log"
    fi
fi

# ---------------------------------------------------------------------------
# done
# ---------------------------------------------------------------------------
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
        _rc="$HOME/.zshrc"
        case "${SHELL:-}" in */bash) _rc="$HOME/.bash_profile" ;; esac
        warn "$bin_dir is not on your PATH. Add it with:"
        printf "    echo 'export PATH=\"%s:\$PATH\"' >> %s && exec \$SHELL -l\n" "$bin_dir" "$_rc" >&2
        ;;
esac
say "Done. Run: ani (search), ani -c (continue watching), ani --doctor (check the setup)"
