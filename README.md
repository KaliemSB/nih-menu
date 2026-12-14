# nih-menu

A launcher and dmenu replacement for X11 that looks like the
[shadcn/ui](https://ui.shadcn.com) command menu. Written in Rust with
[GPUI](https://github.com/zed-industries/gpui), the UI framework behind the Zed editor.
Inspired by [rofi](https://github.com/davatorium/rofi). A sibling of
[nih-notifyd](https://github.com/KaliemSB/nih-notifyd).

> [!WARNING]
> **This is personal slop**, like nih-notifyd: written by an AI for one i3 setup, run on
> one machine (Arch Linux, i3, picom, NVIDIA). No support, no promises. MIT licensed.

## What it does

- **dmenu mode:** `ls | nih-menu` shows the lines, prints the one chosen. Accepts
  dmenu's options, so it drops into existing scripts.
- **Applications** (`-show apps`, or `drun`): `.desktop` files with their icons,
  launched detached; those needing a terminal get one.
- **Commands** (`-show run`): programs on PATH, or any command line typed.
- **Windows** (`-show windows`, or `window`): open windows with their icons and
  workspace; choosing one focuses it.
- Fuzzy matching with the matcher of the Helix editor: fzf's ranking and syntax
  (`^start`, `end$`, `'exact`, `!not`), matched letters highlighted. Applications and
  commands chosen often come first.
- Themes from shadcn/ui's CSS variables, the same files nih-notifyd reads.

## How it is built

GPUI takes about 250 ms to start, too slow to run once per menu. So nih-menu is two
programs:

- `nih-menu`, the client: what scripts and key bindings run. Standard library only, a
  few hundred kilobytes. It sends the request to the daemon over a Unix socket, waits,
  and prints the answer. It starts the daemon if none is running.
- `nih-menud`, the daemon: keeps GPUI, the GPU and the application list ready. A menu
  appears about 50 ms after `nih-menu` runs.

The menu is an override-redirect window covering the screen, as dmenu and rofi use: no
window manager border, no rules needed, and a click beside the panel closes it.

## Requirements

- X11 with a compositor (picom or similar) for the overlay's transparency.
- A Vulkan driver, as for nih-notifyd.
- Optional: the [Geist](https://vercel.com/font) font, which shadcn/ui uses.

## Build

```sh
cargo build --release
install -Dm755 target/release/nih-menu target/release/nih-menud -t ~/.local/bin
```

## Use

```sh
nih-menu -show apps                       # applications
nih-menu -show run                        # commands
nih-menu -show windows                    # window switcher
ls ~/Music | nih-menu -p 'Play...'        # dmenu mode
```

In i3:

```
# Start the daemon with the session, so even the first menu opens at once.
exec --no-startup-id nih-menud
bindsym $mod+d exec --no-startup-id nih-menu -show apps
bindsym $mod+Shift+d exec --no-startup-id nih-menu -show run
bindsym $mod+Tab exec --no-startup-id nih-menu -show windows
```

Pressing the binding again while a menu is open closes it, as does Escape.

| Key | Does |
|---|---|
| Up, Down, Ctrl+P, Ctrl+N, Tab | Move |
| Page Up, Page Down | Move a page |
| Enter | Choose; with nothing matching, use the typed text |
| Shift+Enter | Use the typed text as it is |
| Ctrl+Enter | Run the application or command in a terminal |
| Escape, Ctrl+G | Close |
| Ctrl+Backspace, Ctrl+W | Delete a word |
| Ctrl+U | Delete to the start |
| Ctrl+A, Ctrl+V | Select all, paste |

Exit status: 0 when something was chosen, 1 when closed without a choice, 2 on error.
Errors from the daemon itself go to `~/.local/state/nih-menu/daemon.log`.

## Configure

Two files, both optional, read each time a menu opens:

- `~/.config/nih/config.toml`, shared by every nih program: `theme`, `theme_file`,
  `[colors]` and `font`. One theme for the menu and nih-notifyd's toasts.
- `~/.config/nih/menu/config.toml`, the menu's own: the same four, which override the
  shared ones, plus width, rows, overlay, terminal and icon theme. See
  [`config.example.toml`](config.example.toml).

```toml
# ~/.config/nih/config.toml
theme = "dark"
theme_file = "theme.css"   # next to this file: ~/.config/nih/theme.css
```

The theme is built in layers: shadcn/ui's neutral theme, the shared theme file, the
shared `[colors]`, the menu's theme file, the menu's `[colors]`. In the shared
`[colors]`, a variable the menu does not use (such as `primary`, which toasts use) is
skipped; in the menu's own file it is an error.

## License

MIT
