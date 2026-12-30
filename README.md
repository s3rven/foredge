<h1><img src="share/foredge.svg" width="36" alt=""> Foredge</h1>

A full-screen wallpaper picker for Wayland. Your library is a book lying open over
the desktop: the wallpaper in front is at its real size and place, the rest fan out
to both sides, down to page edges in their own colours. Nothing changes until Enter.

![The picker opens around the current wallpaper; leafing, choosing a theme colour, folding a corner, searching for "field" and setting a painting](docs/demo.avif)

The *fore-edge* is the edge of a book where the pages open. Painters used to hide
pictures there that only show when the pages are fanned.

- **No toolbar.** The front page's edge is drawn in the theme colours that image
  offers. The long piece is the one you get.
- **A ribbon marks the wallpaper you have now**, however far you have leafed.
- **Live wallpapers play** in the page, silent, before you choose them.
- **Runs only while open.** No daemon, nothing drawn while it waits for you.

## Install

```sh
git clone https://github.com/s3rven/foredge && cd foredge && ./install.sh
```

| Needed | For |
|---|---|
| [awww](https://codeberg.org/LGFae/awww) | setting wallpapers |
| Rust 1.89+ (`cargo`) | building it, once |
| [Quickshell](https://quickshell.org) 0.3+ | the picker |
| [matugen](https://github.com/InioX/matugen), optional | theme colours |
| mpvpaper, ffmpeg, Qt Multimedia, optional | live wallpapers |
| ImageMagick, optional | previews of AVIF and JPEG XL |

Pictures come from `~/Pictures/wallpaper` ([change it](#settings)): JPEG, PNG, WebP, GIF,
AVIF, JPEG XL, MP4, WebM and MKV, in folders or linked.

Then bind a key, and add `foredge restore` to your login: nothing else brings the
wallpaper back after a restart.

**Hyprland** (`hyprland.lua`; the layer animation is off because the picker has its own)

```lua
hl.bind("SUPER + SHIFT + W", hl.dsp.exec_cmd("~/.local/bin/foredge"))
hl.layer_rule({ match = { namespace = "foredge" }, no_anim = true })
hl.on("hyprland.start", function() hl.exec_cmd("~/.local/bin/foredge restore") end)
```

<details><summary>Hyprland before 0.57 with a <code>hyprland.conf</code>, Sway, niri</summary>

```ini
# hyprland.conf
bind = SUPER SHIFT, W, exec, ~/.local/bin/foredge
layerrule = no_anim on, match:namespace foredge
exec-once = ~/.local/bin/foredge restore
```

```
# Sway; also remove the "output * bg" line it comes with
bindsym $mod+Shift+w exec ~/.local/bin/foredge
exec ~/.local/bin/foredge restore
```

```kdl
// niri; the first line goes inside binds { }
Mod+Shift+W { spawn "~/.local/bin/foredge"; }
spawn-at-startup "~/.local/bin/foredge" "restore"
```

</details>

The first open makes thumbnails in the background, about 6 seconds for 500
pictures; you can already leaf through them meanwhile. A list of 5000 opens in 0.6 s.

`./install.sh --uninstall` removes it and leaves your settings and favourites.

## Keys

| Key | Does |
|---|---|
| ← → , wheel, touchpad | turn the page |
| Ctrl + ← → | next colour family |
| letters | search this folder, then everything |
| Tab, Shift + Tab | all, new, favourites, recent, folders |
| ↑ ↓ , click the coloured edge | choose the theme colour |
| Space | the picture alone |
| Enter, click the front page | set it |
| Ctrl + F, click the top right corner | favourite: folds the corner |
| Ctrl + G | variants of this picture, and back |
| Ctrl + R | random page |
| Ctrl + B | back to the ribbon: the wallpaper you have now |
| Ctrl + I | name, folder and size |
| Ctrl + O | show the file |
| Delete twice, Ctrl + Z | to the trash, and back |
| F1 | these keys |
| Esc, right click | one step back, then close; nothing changed |

Files named `lake.png`, `lake-red.png`, `lake-blue.png` are one page with variants.
A folder called `Archive` or `Old` stays out of *All* and random.

## Commands

```
foredge                 open the picker; again closes it
foredge set FILE        set a picture or a clip
foredge random          set another still at random, not one you just had
foredge previous        go back to the last wallpaper; again swaps back
foredge live [ACTION]   toggle, pause, resume or status of a live wallpaper
foredge import FILE...  add clips, converted to play cheaply
foredge restore         put the wallpaper back; run it at login
```

For a lock screen, `~/.local/state/foredge/current-image` always links to the picture on
the desktop, a still if it is a clip. If the picker does not open, the reason is in
`$XDG_RUNTIME_DIR/foredge.log`.

## Settings

`~/.config/foredge/env`, a shell file. All optional; see [the example](examples/env.example).

| Setting | Default |
|---|---|
| `WALLPAPER_DIR` | `~/Pictures/wallpaper` |
| `WALLPAPER_TRANSITION` | `soft-fade`, for set, random and previous |
| `WALLPAPER_PICKER_POST_APPLY` | none; a script to run after each change, [for theming](examples/matugen) |
| `FOREDGE_THEME` | none; JSON with `text`, `subtext`, `accent`, `error` |
| `FOREDGE_QUICKSHELL` | `quickshell` |

Titles and tags come from `.wallpaper-library.json` in the library, if there is one:

```json
{ "version": 1, "wallpapers": { "Sea/abc123.jpg": { "title": "Harbour", "tags": ["rain"] } } }
```

## Working on it

`ui/` is the picker, in QML. `src/` is everything behind it, in Rust: the scan, previews,
setting wallpapers, live wallpapers. `foredge` is a few lines of shell that read the settings.

```sh
cargo build --release   # then ./foredge runs from the checkout
cargo test --release && python3 -m unittest discover tests && node tests/test_library.mjs
ui/shaders/build.sh     # after editing a shader
```

Slanted previews are also a view in [skwd-wall](https://github.com/liixini/skwd-wall),
which does far more. Foredge shares no code with it.

The paintings in the demo are public domain, from
[The Met's open collection](https://www.metmuseum.org/about-the-met/policies-and-documents/open-access). MIT.
