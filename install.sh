#!/usr/bin/env bash
# Install Foredge for this user: ~/.local/share/foredge, the foredge command and an app entry.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
data=${XDG_DATA_HOME:-$HOME/.local/share}
app=$data/foredge
link=$HOME/.local/bin/foredge
entry=$data/applications/foredge.desktop
icon=$data/icons/hicolor/scalable/apps/foredge.svg

if [ -e "$app" ] && [ ! -f "$app/ui/library.js" ]; then
    printf '%s exists and is not Foredge. Nothing was changed.\n' "$app" >&2; exit 1
fi
if [ -e "$link" ] && [ ! -L "$link" ]; then
    printf '%s exists and is not a link. Nothing was changed.\n' "$link" >&2; exit 1
fi

case "${1:-}" in
    '') ;;
    --uninstall)
        rm -rf -- "$app"; rm -f -- "$link" "$entry" "$icon"
        printf 'Removed. Your wallpapers, settings and favourites are still there.\n'; exit 0 ;;
    *) printf 'Usage: %s [--uninstall]\n' "$0" >&2; exit 2 ;;
esac

missing=()
for tool in awww cargo; do command -v "$tool" >/dev/null 2>&1 || missing+=("$tool"); done
[ "${#missing[@]}" -eq 0 ] || { printf 'Install these first: %s\n' "${missing[*]}" >&2; exit 1; }
if ! command -v quickshell >/dev/null 2>&1; then
    printf 'Quickshell is missing: the picker needs it, the other commands do not.\n' >&2
else
    have=$(quickshell --version 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)+' | head -n 1) || have=""
    if [ -n "$have" ] && [ "$(printf '%s\n' 0.3 "$have" | sort -V | head -n 1)" != 0.3 ]; then
        printf 'Quickshell %s is too old for the picker: it needs 0.3 or newer.\n' "$have" >&2
    fi
fi

cargo build --release --quiet --locked --manifest-path "$root/Cargo.toml" --target-dir "$root/target"

mkdir -p -- "$data/applications" "${link%/*}" "${icon%/*}"
new=$(mktemp -d "$data/.foredge.XXXXXX")
trap 'rm -rf -- "$new"' EXIT
cp -R -- "$root/foredge" "$root/lib" "$root/ui" "$root/LICENSE" "$new/"
install -D -- "$root/target/release/foredge" "$new/bin/foredge"
chmod 755 "$new"
# Swapped in whole, so an open picker or a login restore never meets half of it.
if [ -e "$app" ]; then mv -- "$app" "$new.old"; fi
mv -- "$new" "$app"
rm -rf -- "$new.old"
ln -sfn -- "$app/foredge" "$link"
install -m 644 -- "$root/share/foredge.svg" "$icon"
sed "s|@BIN@|$link|" "$root/share/foredge.desktop" >"$entry"
case ":$PATH:" in *":${link%/*}:"*) run=foredge ;; *) run=$link ;; esac
printf 'Installed. Run %s, or bind a key to %s\n' "$run" "$link"
printf 'Pictures come from %s; WALLPAPER_DIR in ~/.config/foredge/env changes that.\n' "${WALLPAPER_DIR:-$HOME/Pictures/wallpaper}"
printf 'Nothing brings the wallpaper back after a restart until "foredge restore" runs at login; the README has the lines.\n'
