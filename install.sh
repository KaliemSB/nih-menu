#!/usr/bin/env bash
# Install nih-menu from its GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/KaliemSB/nih-menu/main/install.sh | bash
#
# Environment:
#   NIH_MENU_VERSION      release tag to install, such as v0.1.0 (default: the latest)
#   NIH_MENU_INSTALL_DIR  where the binaries go (default: ~/.local/bin)
#
# Pass --uninstall to remove the binaries again. The configuration is left alone.

set -euo pipefail

repo="KaliemSB/nih-menu"
asset="nih-menu-x86_64-linux.tar.gz"
install_dir="${NIH_MENU_INSTALL_DIR:-$HOME/.local/bin}"
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/nih/menu"
min_glibc="2.44"

if [ -t 1 ]; then
    bold=$'\033[1m' dim=$'\033[2m' red=$'\033[31m' green=$'\033[32m' yellow=$'\033[33m' reset=$'\033[0m'
else
    bold="" dim="" red="" green="" yellow="" reset=""
fi
info() { printf '%s\n' "$*"; }
warn() { printf '%swarning:%s %s\n' "$yellow" "$reset" "$*" >&2; }
fail() { printf '%serror:%s %s\n' "$red" "$reset" "$*" >&2; exit 1; }

if [ "${1:-}" = "--uninstall" ]; then
    pkill -x nih-menud 2>/dev/null || true
    rm -f "$install_dir/nih-menu" "$install_dir/nih-menud"
    info "Removed nih-menu and nih-menud from $install_dir."
    info "${dim}Your configuration in $config_dir was left in place.${reset}"
    exit 0
fi

# Prebuilt binaries exist for one platform only.
[ "$(uname -s)" = "Linux" ] || fail "nih-menu runs on Linux only (X11)."
[ "$(uname -m)" = "x86_64" ] || fail "There is no prebuilt binary for $(uname -m). Build from source: https://github.com/$repo#build"

# The binaries are built on Arch Linux and need its recent glibc.
glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')"
if [ -n "$glibc" ] && [ "$(printf '%s\n%s\n' "$min_glibc" "$glibc" | sort -V | head -n1)" != "$min_glibc" ]; then
    fail "The prebuilt binary needs glibc $min_glibc or newer; this system has $glibc. Build from source instead: https://github.com/$repo#build"
fi

for tool in curl tar sha256sum; do
    command -v "$tool" >/dev/null || fail "$tool is required."
done

if [ -n "${NIH_MENU_VERSION:-}" ]; then
    base="https://github.com/$repo/releases/download/$NIH_MENU_VERSION"
else
    base="https://github.com/$repo/releases/latest/download"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

info "Downloading ${bold}nih-menu${reset} ${NIH_MENU_VERSION:-(latest)}..."
curl -fsSL "$base/$asset" -o "$tmp/$asset" || fail "Could not download $base/$asset"
curl -fsSL "$base/$asset.sha256" -o "$tmp/$asset.sha256" || fail "Could not download the checksum."
(cd "$tmp" && sha256sum --check --status "$asset.sha256") || fail "Checksum mismatch: the download is corrupt."

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$install_dir"
# A running daemon keeps the old binary: stop it, and the next menu starts the new one.
restarted=""
if pgrep -x nih-menud >/dev/null; then
    pkill -x nih-menud || true
    restarted=1
fi
install -m 755 "$tmp/nih-menu/nih-menu" "$tmp/nih-menu/nih-menud" "$install_dir/"

# A reference copy of every option; the real config file is never touched.
mkdir -p "$config_dir"
install -m 644 "$tmp/nih-menu/config.example.toml" "$config_dir/config.example.toml"

info "${green}Installed${reset} nih-menu and nih-menud to $install_dir"
if [ -n "$restarted" ]; then
    info "${dim}Stopped the running nih-menud; the next menu starts the new one.${reset}"
fi
info "${dim}Every option is documented in $config_dir/config.example.toml${reset}"

case ":$PATH:" in
    *":$install_dir:"*) ;;
    *) warn "$install_dir is not in your PATH. Add it, for example in ~/.bashrc:
    export PATH=\"$install_dir:\$PATH\"" ;;
esac

# Runtime requirements the binary cannot check before it starts.
# Not `grep -q`: it stops reading early, ldconfig dies of SIGPIPE, and pipefail fails the test.
if ! ldconfig -p 2>/dev/null | grep 'libvulkan\.so\.1' >/dev/null; then
    warn "No Vulkan loader found (libvulkan.so.1). nih-menu renders with Vulkan: install vulkan-icd-loader and your GPU's Vulkan driver."
fi
if ! pgrep -x picom >/dev/null && ! pgrep -x compton >/dev/null && ! pgrep -x xcompmgr >/dev/null; then
    warn "No compositor seems to be running. The menu's rounded corners and overlay need one, such as picom."
fi

cat <<EOF

${bold}Next steps${reset}
  Try it:              ls | nih-menu
  Bind it in ~/.config/i3/config:
                       exec --no-startup-id $install_dir/nih-menud
                       bindsym \$mod+d exec --no-startup-id $install_dir/nih-menu -show apps
                       bindsym \$mod+Tab exec --no-startup-id $install_dir/nih-menu -show windows
EOF
