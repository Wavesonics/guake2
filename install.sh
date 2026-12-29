#!/bin/sh
# Installs guake2 for the current user, from a release or by building the source.
# Run with --update to replace the program only, or --uninstall to remove it.
set -eu
cd "$(dirname "$0")"

file=io.github.guake2.Guake2.desktop
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
built="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin/guake2"
released="$HOME/.local/bin/guake2"

# The rename keeps the program whole if this is interrupted, or run by guake2 itself.
install_released() {
    install -Dm755 guake2 "$released.new"
    mv -f "$released.new" "$released"
}

install_launcher() {
    mkdir -p "$apps"
    sed "s|^Exec=.*|Exec=\"$1\"|" "data/$file" >"$apps/$file"
}

# Not -x: the release may be unpacked where programs cannot run.
case "${1:-}" in
"")
    if [ -f guake2 ]; then
        bin=$released
        install_released
    else
        bin=$built
        cargo install --path . --locked
    fi
    install_launcher "$bin"
    mkdir -p "$autostart"
    cp "$apps/$file" "$autostart/$file"
    echo "Installed. guake2 starts at login. For now, start guake2 from your apps, then accept the shortcut to use F12."
    ;;
--update)
    if [ ! -f guake2 ]; then
        echo "--update needs a release, not the source." >&2
        exit 1
    fi
    install_released
    install_launcher "$released"
    ;;
--uninstall)
    rm -f "$apps/$file" "$autostart/$file" "$released"
    [ ! -e "$built" ] || cargo uninstall guake2
    echo "Removed. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/guake2."
    ;;
*)
    echo "usage: ./install.sh [--update | --uninstall]" >&2
    exit 2
    ;;
esac
