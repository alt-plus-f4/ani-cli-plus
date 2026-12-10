#!/bin/sh
# ani-cli-plus installer (macOS, Linux)
#
#   curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/alt-plus-f4/ani-cli-plus/main/install.sh | sh -s -- --raycast
#   ./install.sh [options]            (from a clone)
#
# options:
#   --raycast     also build the Raycast extension and add it to Raycast (macOS, needs Node.js)
#   --link        build this clone with cargo and link ~/.local/bin/ani to it (for working on it)
#   --no-deps     don't install mpv
#   --uninstall   remove what this installer put in place (your history and settings stay)
#
# environment:
#   ANI_CLI_PLUS_HOME   where the files go (default ~/.local/share/ani-cli-plus)
#   ANI_CLI_BIN_DIR     where the `ani` command goes (default ~/.local/bin)
#   ANI_CLI_PLUS_VERSION  a release tag to install (default: the latest release)

set -eu

repo="alt-plus-f4/ani-cli-plus"
prefix="${ANI_CLI_PLUS_HOME:-$HOME/.local/share/ani-cli-plus}"
bin_dir="${ANI_CLI_BIN_DIR:-$HOME/.local/bin}"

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
    if [ -f "$prefix/ani.lua" ]; then
        rm -rf "$prefix"
        say "Removed $prefix"
    fi
    if [ -d "$HOME/.config/raycast/extensions/ani" ]; then
        say "The Raycast extension is still in Raycast: remove it there (Settings → Extensions → Ani → Uninstall)."
    fi
    say "Your history, progress and logins are kept in ~/.local/state/ani-cli (delete it yourself if you want)."
    exit 0
fi

os="$(uname -s)"
arch="$(uname -m)"
case "$os/$arch" in
    Darwin/arm64) target=aarch64-apple-darwin ;;
    Darwin/x86_64) target=x86_64-apple-darwin ;;
    Linux/x86_64 | Linux/amd64) target=x86_64-unknown-linux-musl ;;
    Linux/aarch64 | Linux/arm64) target=aarch64-unknown-linux-musl ;;
    *) die "No ready-made build for $os/$arch: build from source with cargo (see the README)" ;;
esac

# ---------------------------------------------------------------------------
# mpv
# ---------------------------------------------------------------------------
if [ "$deps" = 1 ]; then
    if [ "$os" = Darwin ] && ! have brew; then
        for p in /opt/homebrew/bin/brew /usr/local/bin/brew; do
            [ -x "$p" ] && eval "$("$p" shellenv)" && break
        done
    fi
    if have mpv || [ -x /Applications/mpv.app/Contents/MacOS/mpv ]; then
        say "mpv is already installed"
    elif [ "$os" = Darwin ] && have brew; then
        say "Installing mpv with Homebrew"
        brew install mpv || warn "brew install mpv failed"
    elif [ "$os" = Darwin ]; then
        warn "mpv is missing. Get Homebrew from https://brew.sh, then: brew install mpv"
    else
        warn "mpv is missing: install it with your package manager (apt install mpv, dnf install mpv, pacman -S mpv, …)"
    fi
    if [ "$os" = Darwin ] && have brew; then
        for d in fzf terminal-notifier; do have "$d" || brew install "$d" >/dev/null 2>&1 || true; done
        # auto sync (subtitles timed to the audio) runs alass
        have alass-cli || have alass || { say "Installing alass with Homebrew"; brew install alass >/dev/null 2>&1 || warn "brew install alass failed: subtitle auto sync needs it"; }
    else
        have fzf || warn "fzf is missing (optional, for the pickers): install it with your package manager"
        have alass-cli || have alass || warn "alass is missing (for subtitle auto sync): cargo install alass-cli, or your package manager"
    fi
fi

mkdir -p "$bin_dir"

# ---------------------------------------------------------------------------
# install: a clone built with cargo (--link), or the release for this system
# ---------------------------------------------------------------------------
src=""
case "$0" in
    */install.sh | install.sh)
        _d="$(cd "$(dirname "$0")" && pwd)"
        [ -f "$_d/Cargo.toml" ] && [ -f "$_d/ani.lua" ] && src="$_d"
        ;;
esac

if [ "$link" = 1 ]; then
    [ -n "$src" ] || die "--link only works when running ./install.sh from a clone"
    have cargo || die "--link needs Rust (https://rustup.rs)"
    say "Building $src"
    (cd "$src" && cargo build --release --locked 2>&1 | tail -n 2)
    target_bin="$src/target/release/ani"
    app_dir="$src"
else
    have curl || die "curl is needed"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    if [ -n "${ANI_CLI_PLUS_VERSION:-}" ]; then
        url="https://github.com/$repo/releases/download/$ANI_CLI_PLUS_VERSION/ani-cli-plus-$target.tar.gz"
    else
        url="https://github.com/$repo/releases/latest/download/ani-cli-plus-$target.tar.gz"
    fi
    say "Downloading ani-cli-plus for $target"
    curl -fsSL "$url" | tar -xz -C "$tmp" || die "Download failed: $url"
    pkg="$tmp/ani-cli-plus-$target"
    [ -x "$pkg/ani" ] || die "The download does not contain the ani binary"
    say "Installing to $prefix"
    mkdir -p "$(dirname "$prefix")"
    # keep an earlier Raycast build so updating doesn't need a fresh npm install
    [ -d "$prefix/raycast/node_modules" ] && mv "$prefix/raycast/node_modules" "$pkg/raycast/" 2>/dev/null || true
    rm -rf "$prefix.old"
    [ -d "$prefix" ] && mv "$prefix" "$prefix.old"
    mv "$pkg" "$prefix"
    rm -rf "$prefix.old"
    # macOS marks downloaded binaries; this one is unsigned, so the mark would make Gatekeeper refuse it
    [ "$os" = Darwin ] && xattr -dr com.apple.quarantine "$prefix" 2>/dev/null || true
    target_bin="$prefix/ani"
    app_dir="$prefix"
fi

if [ -L "$bin_dir/ani" ]; then
    _old="$(readlink "$bin_dir/ani")"
    [ "$_old" != "$target_bin" ] && warn "Replacing $bin_dir/ani (it linked to $_old)"
elif [ -e "$bin_dir/ani" ]; then
    mv "$bin_dir/ani" "$bin_dir/ani.bak"
    warn "Moved the old $bin_dir/ani to ani.bak"
fi
ln -sf "$target_bin" "$bin_dir/ani"
say "Linked $bin_dir/ani -> $target_bin ($("$target_bin" --version))"

# an hourly new-episode check set up earlier points at the old program: point it at this one
_plist="$HOME/Library/LaunchAgents/com.ani-cli-plus.notify.plist"
if [ -f "$_plist" ] && ! grep -qF "<string>$target_bin</string>" "$_plist"; then
    "$target_bin" --notify-install >/dev/null 2>&1 && say "Updated the hourly new-episode check to use this install"
fi

# ---------------------------------------------------------------------------
# Raycast extension (optional)
# ---------------------------------------------------------------------------
if [ "$raycast" = 1 ]; then
    rc_dir="$app_dir/raycast"
    if [ "$os" != Darwin ]; then
        warn "Raycast is macOS only"
    elif ! have npm; then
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
        case "${SHELL:-}" in */bash) _rc="$HOME/.bashrc" ;; esac
        [ "$os" = Darwin ] && case "${SHELL:-}" in */bash) _rc="$HOME/.bash_profile" ;; esac
        warn "$bin_dir is not on your PATH. Add it with:"
        printf "    echo 'export PATH=\"%s:\$PATH\"' >> %s && exec \$SHELL -l\n" "$bin_dir" "$_rc" >&2
        ;;
esac
say "Done. Run: ani <name> (search), ani -c (continue watching), ani --doctor (check the setup)"
