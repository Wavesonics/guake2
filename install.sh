#!/bin/sh
# Installs guake2 for the current user. Run with --uninstall to remove it.
set -eu
cd "$(dirname "$0")"

file=io.github.guake2.Guake2.desktop
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
bin="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin/guake2"

case "${1:-}" in
"")
    cargo install --path . --locked
    mkdir -p "$apps" "$autostart"
    sed "s|^Exec=.*|Exec=\"$bin\"|" "data/$file" >"$apps/$file"
    cp "$apps/$file" "$autostart/$file"
    echo "Installed. guake2 starts at login. For now, start guake2 from your apps, then accept the shortcut to use F12."
    ;;
--uninstall)
    rm -f "$apps/$file" "$autostart/$file"
    cargo uninstall guake2
    echo "Removed. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/guake2."
    ;;
*)
    echo "usage: ./install.sh [--uninstall]" >&2
    exit 2
    ;;
esac
