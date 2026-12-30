# shellcheck shell=bash
# Folder names and the user's settings file, for every script here.
if [ -z "${FOREDGE_NAME:-}" ]; then
    FOREDGE_NAME=foredge
    # This began as wallpaper-picker. A machine that has that state keeps using it, so the
    # lock screens and login hooks that read those files go on working.
    _fe_state=${XDG_STATE_HOME:-$HOME/.local/state}
    if [ ! -e "$_fe_state/foredge" ] && [ -e "$_fe_state/wallpaper-picker/current" ]; then FOREDGE_NAME=wallpaper-picker; fi
    unset _fe_state
fi
export FOREDGE_NAME
_fe_env="${XDG_CONFIG_HOME:-$HOME/.config}/$FOREDGE_NAME/env"
# shellcheck source=/dev/null
if [ -r "$_fe_env" ]; then . "$_fe_env"; fi
unset _fe_env
