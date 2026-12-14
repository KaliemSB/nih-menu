# nih-menu

A launcher and dmenu replacement for X11 that looks like the
[shadcn/ui](https://ui.shadcn.com) command menu. Written in Rust with
[GPUI](https://github.com/zed-industries/gpui), the UI framework behind the Zed editor,
and [gpuicn](https://github.com/karyalabs/gpuicn), shadcn/ui's components for GPUI.
Inspired by [rofi](https://github.com/davatorium/rofi). A sibling of
[nih-notifyd](https://github.com/KaliemSB/nih-notifyd).

<p align="center">
  <img src="docs/demo.gif" width="560" alt="The menu opening over the desktop, filtering applications as letters are typed with the matched letters in bold, then the command list, the window switcher, a dmenu list piped in from a script, and the same menu in a custom theme">
</p>

**Themable the way shadcn/ui is.** The menu is drawn from shadcn/ui's own CSS variables,
so any shadcn/ui theme file works as is, and one file themes both nih-menu and
nih-notifyd. See [Themes](#themes).

> [!WARNING]
> **This is personal slop.**
>
> I wanted rofi with the shadcn command menu look, for my own i3 setup, and had an AI
> write all of it over a few sessions. "NIH" stands for Not Invented Here, and it is
> meant.
>
> - The code was generated, not designed. Nobody has reviewed it properly.
> - It has run on one machine: Arch Linux with i3, picom and an NVIDIA GPU. Nothing
>   else has been tried.
> - There is no support, no roadmap and no promise that anything keeps working.
> - It keeps a daemon running, holding tens of megabytes, so that menus open fast.
>   rofi and dmenu use nothing between menus.
>
> If you want a launcher you can rely on, use [rofi](https://github.com/davatorium/rofi).
> If you want to poke at this one, fork it, break it, do what you like: it is MIT
> licensed.

## What it does

- **Applications** (`-show apps`, or rofi's `drun`): installed applications with their
  icons, from their `.desktop` files. They are launched detached, and those that need a
  terminal get one.
- **Commands** (`-show run`): the programs on your `PATH`, or any command line typed.
- **Windows** (`-show windows`, or rofi's `window`): open windows with their icons and
  workspace; choosing one switches to it.
- **dmenu mode:** `ls | nih-menu` lists the lines and prints the one chosen. It accepts
  dmenu's options, so it drops into existing scripts.
- Fuzzy matching with the matcher of the Helix editor: fzf's ranking and syntax
  (`^start`, `end$`, `'exact`, `!not`), with the matched letters in bold. Applications
  and commands you pick often move up.
- The look of shadcn/ui's command menu in a dialog, down to its sizes, with a fade in.
- Opens about 50 ms after the key press. Pressing the key binding again closes it.

## Themes

shadcn/ui is a set of components you restyle by changing CSS variables, and nih-menu
works the same way. Out of the box it uses shadcn/ui's neutral theme, in dark or light.
To change it, save any shadcn/ui theme as a file, the CSS you would paste into
`globals.css`, and point the configuration at it. Put that in `~/.config/nih/config.toml`,
the file every nih program reads, and nih-notifyd's toasts get the same theme:

```toml
# ~/.config/nih/config.toml
theme = "dark"
theme_file = "theme.css"   # next to this file: ~/.config/nih/theme.css
```

```css
/* theme.css: bare variables apply in both modes */
--radius: 0.5rem;
--popover: 240 21% 15%;
--popover-foreground: 226 64% 88%;
--muted: 237 16% 23%;
```

To change only a few colors, set them in `[colors]`, which goes on top of the theme file.
`theme`, `theme_file`, `[colors]` and `font` in the menu's own file,
`~/.config/nih/menu/config.toml`, override the shared ones, so the menu can differ:

```toml
[colors]
muted = "#313244"       # the chosen row
radius = "0"            # square corners
```

- **Any shadcn/ui theme file works unchanged.** Declarations that are not shadcn/ui
  colors or `--radius`, such as `--font-sans` or `--shadow-md`, are ignored.
- **Every color format in those files is understood**: the Tailwind 3 style `240 10% 4%`,
  `hsl()`, Tailwind 4's `oklch()`, `rgb()`, hex and color names, with alpha.
- Every shadcn/ui variable (`background`, `primary`, `muted`, `ring`, `chart-1`,
  `sidebar`, ...) goes to the components, as in shadcn/ui; what shows in the menu is
  mostly `popover`, `popover-foreground`, `foreground`, `muted`, `muted-foreground`,
  `border`, `ring` (the text selection) and `radius`. In the shared `[colors]`, a name
  that is not a shadcn/ui variable is skipped, so other nih programs can have their own;
  in the menu's own file it is an error.

## Requirements

- **X11.** There is no Wayland support.
- **A compositor**, for example [picom](https://github.com/yshui/picom). The rounded
  panel and the overlay rely on transparency; without one they are drawn black.
- **A GPU with Vulkan.** GPUI renders on the GPU.

[Geist](https://github.com/vercel/geist-font), the typeface shadcn/ui uses, is built in.
A `font` you configure instead needs a real bold face: GPUI treats a variable font as a
single weight.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/KaliemSB/nih-menu/main/install.sh | bash
```

This downloads the latest [release](https://github.com/KaliemSB/nih-menu/releases),
checks its checksum and puts `nih-menu` and `nih-menud` in `~/.local/bin`, with a
commented `config.example.toml` in `~/.config/nih/menu`. It warns about a missing
Vulkan loader, compositor or `PATH` entry, and stops a running daemon so the next menu
starts the new one. Set `NIH_MENU_VERSION=v0.1.0` to pin a release or
`NIH_MENU_INSTALL_DIR` to install elsewhere; pass `--uninstall`
(`... | bash -s -- --uninstall`) to remove it.

The prebuilt binary is x86_64 only and built on Arch Linux, so it needs glibc 2.44 or
newer: Arch and other rolling distributions. Elsewhere, build from source.

## Build

Needs the Rust toolchain pinned in `rust-toolchain.toml` (rustup installs it for you)
and GPUI's Linux build dependencies: at least the development files for xcb,
xkbcommon, fontconfig, freetype and Vulkan.

```sh
cargo build --release
install -Dm755 target/release/nih-menu target/release/nih-menud -t ~/.local/bin
```

## Use

```sh
nih-menu -show apps                       # applications
nih-menu -show run                        # commands
nih-menu -show windows                    # window switcher
ls ~/Music | nih-menu -p 'Play...'        # dmenu mode: prints the line chosen
```

In i3:

```
# Start the daemon with the session, so even the first menu opens at once.
exec --no-startup-id nih-menud
bindsym $mod+d exec --no-startup-id nih-menu -show apps
bindsym $mod+Shift+d exec --no-startup-id nih-menu -show run
bindsym $mod+Tab exec --no-startup-id nih-menu -show windows
```

Options: `-p` sets the placeholder, `-l` the number of rows, `-q` the starting query.
dmenu's and rofi's look options (`-fn`, `-nb`, `-i`, ...) are accepted and ignored, so
scripts written for them run unchanged.

| Key | Does |
|---|---|
| Up, Down, Ctrl+P, Ctrl+N, Tab | Move |
| Page Up, Page Down | Move a page |
| Enter | Choose; with nothing matching, use the typed text |
| Shift+Enter | Use the typed text as it is |
| Ctrl+Enter | Run the application or command in a terminal |
| Escape, Ctrl+G, a click beside the menu | Close |
| Ctrl+Backspace, Ctrl+W | Delete a word |
| Ctrl+U | Delete to the start |
| Ctrl+A, Ctrl+V | Select all, paste |

Exit status: 0 when something was chosen, 1 when closed without a choice, 2 on error.
Errors from a daemon that `nih-menu` started go to `~/.local/state/nih-menu/daemon.log`.

### How it is built

GPUI takes about 250 ms to start, too slow to run once per menu. So nih-menu is two
programs:

- `nih-menu`, the client: what scripts and key bindings run. Standard library only, a
  few hundred kilobytes. It sends the request to the daemon over a Unix socket, waits,
  and prints the answer. It starts the daemon if none is running.
- `nih-menud`, the daemon: keeps GPUI, the GPU and the application list ready.

The menu is an override-redirect window covering the screen, as dmenu and rofi use: no
window manager border and no rules needed.

## Configure

Two files, both optional, read each time a menu opens, so a change applies to the next
menu. A mistake is reported by `nih-menu`, naming the file it is in, instead of a menu.

- `~/.config/nih/config.toml`, shared by every nih program: `theme`, `theme_file`,
  `[colors]` and `font`.
- `~/.config/nih/menu/config.toml`, the menu's own: the same four, which override the
  shared ones, plus width, rows, overlay, terminal and icon theme. Copy
  [`config.example.toml`](config.example.toml) there; it documents every option.

```toml
width = 640
lines = 12
terminal = "alacritty -e"
icon_theme = "Papirus-Dark"
```

## Resource use

Measured once, release build, on an NVIDIA GPU. Treat as a rough idea.

| State | Memory (RSS) | CPU |
|---|---|---|
| Daemon idle | 390 MB, of which 47 MB its own | 0.1% |
| Menu open | 400 MB | |

Most of that is the GPU driver's libraries, mapped into the process and shared with
every other program using the GPU; the daemon's own memory is the 47 MB. rofi and dmenu
use nothing between menus. This is the price of opening a GPU UI in 50 ms.

## Known gaps

Compared to rofi, and in general:

- No Wayland, and nothing without a compositor.
- The menu always opens on the primary monitor.
- No combined mode (applications, commands and windows in one list), no script modes,
  no SSH mode.
- dmenu mode has no icons, no multiple selection and no markup.
- dmenu's and rofi's look options are ignored; the look comes from the theme only.

## Credits

- [rofi](https://github.com/davatorium/rofi) and
  [dmenu](https://tools.suckless.org/dmenu/), the inspiration and the command-line
  interface it follows. No code from either is used.
- [GPUI](https://github.com/zed-industries/gpui) by Zed Industries, which draws
  everything.
- [shadcn/ui](https://ui.shadcn.com), whose command menu and dialog the look is ported
  from.
- [gpuicn](https://github.com/karyalabs/gpuicn) by Karya Labs, shadcn/ui's components and
  theme for GPUI, which the menu is built from, and
  [GPUI Kit](https://github.com/longbridge/gpui-kit) under it.
- [nucleo](https://github.com/helix-editor/nucleo), the Helix editor's fuzzy matcher.
- [Lucide](https://lucide.dev) for the icons, through gpui-icons (ISC license).
- [Geist](https://github.com/vercel/geist-font) by Vercel, the typeface, bundled by
  gpuicn (SIL Open Font License).

## License

[MIT](LICENSE). Use it, change it, distribute it.
