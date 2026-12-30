# shellcheck shell=bash
# For theme scripts to source: the preview the picker takes its palettes from, so a theme made by
# hand gets the colours the picker showed.
_foredge=$(readlink -f -- "${BASH_SOURCE[0]}")
_foredge=${_foredge%/lib/*}
# shellcheck source=settings.sh
. "$_foredge/lib/settings.sh"

# Where the preview of picture $1 is, or would be.
thumb_path() {
    local hash
    hash=$(printf '%s' "$1" | sha1sum) || return 1
    printf '%s/%s.jpg\n' "${XDG_CACHE_HOME:-$HOME/.cache}/$FOREDGE_NAME/thumbs" "${hash%% *}"
}

# True when $2 was made from picture $1 as it is now: a cache file carries its source's time.
thumb_is_fresh() { [ -s "$2" ] && [ ! "$2" -nt "$1" ] && [ ! "$2" -ot "$1" ]; }

# Makes the preview of $1 at $2 unless it is fresh.
ensure_thumb() { "$_foredge/foredge" thumb "$1" "$2"; }

# Prints a seed colour for a picture without a colour of its own, else nothing.
achromatic_seed() { "$_foredge/foredge" seed "$1"; }
