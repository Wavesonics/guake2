# guake2

A drop-down terminal for GNOME. F12 slides it in from the top of the screen; F12 again hides it, and your shells keep running.

It is a Rust port of [Guake](https://github.com/Guake/guake), built with [egui](https://github.com/emilk/egui) and [egui_xterm](https://crates.io/crates/egui_xterm). It covers the core of Guake, not every setting.

## Install

You need GNOME 48 or later for the F12 dialog. Download the tarball from the [releases page](https://github.com/Wavesonics/guake2/releases) (x86_64 only), then:

```bash
tar xzf guake2-*-x86_64-linux.tar.gz
cd guake2-*-x86_64-linux
./install.sh
```

To build it yourself, install [Rust](https://rustup.rs) and run `./install.sh` in a checkout.

Start guake2 from your apps. It stays hidden, and GNOME asks whether it may use F12. Accept, then press F12.

`./install.sh --uninstall` removes it and keeps your settings.

guake2 starts hidden at login. To stop that, delete `~/.config/autostart/io.github.guake2.Guake2.desktop`; running `./install.sh` again puts it back.

### Changing or replacing F12

Once you accept F12, GNOME owns it: change it in Settings > Apps > guake2. The `toggle` setting only suggests a key for the first time.

If F12 cannot be set up, add a custom shortcut in Settings > Keyboard that runs `guake2 toggle`, and set `toggle = ""` so GNOME is not asked again.

## Commands

| Command | |
|---|---|
| `guake2` | Start, or show the running terminal |
| `guake2 toggle` | Show or hide |
| `guake2 show`, `guake2 hide` | |
| `guake2 update` | Check for a new version |
| `guake2 quit` | Quit, closing all shells |

## Settings

Settings live in `~/.config/guake2/config.toml`. Create the file if it does not exist. Changes apply when you save; mistakes are shown in the terminal and the old settings stay. These are the defaults:

```toml
width = 100                 # percent of the usable screen
height = 50
opacity = 90                # background only; text stays solid
on_top = true
hide_on_focus_loss = false  # hide when you click another window
start_fullscreen = false    # applies at the next start
check_for_updates = true    # once a day, see Updates
toggle = "F12"              # suggested key, "" for none; applies at the next start
font = "Monospace"          # or an installed font, such as "Ubuntu Mono"
font_size = 10.0
palette = "Tango"           # any of Guake's palettes, listed in src/palettes.rs
bold_is_bright = false
copy_on_select = false
scrollback = 1000           # lines; scrollback and shells apply to new terminals
login_shell = false
# shell = "/usr/bin/fish"   # defaults to $SHELL
```

Zoom, height and transparency changed with shortcuts last until you quit or save the file.

## Shortcuts

| Action | Name | Default |
|---|---|---|
| New tab | `new-tab` | Ctrl+Shift+T |
| Close tab | `close-tab` | Ctrl+Shift+W |
| Previous, next tab | `previous-tab`, `next-tab` | Ctrl+PageUp, Ctrl+PageDown, or Ctrl+(Shift+)Tab |
| Move tab | `move-tab-left`, `move-tab-right` | Ctrl+Shift+PageUp, Ctrl+Shift+PageDown |
| Rename tab | `rename-tab` | Ctrl+Shift+R, or double-click |
| Go to tab 1 to 10 | `switch-tab-1` to `switch-tab-10` | Ctrl+F1 to Ctrl+F10 |
| Go to last tab | `switch-tab-last` | Ctrl+F12 |
| Split side by side | `split-vertical` | Super+Shift+, |
| Split top and bottom | `split-horizontal` | Super+- |
| Close split | `close-pane` | Super+X |
| Move between splits | `focus-up`, `focus-down`, `focus-left`, `focus-right` | Ctrl+Shift+arrows |
| Copy, paste | `copy`, `paste` | Ctrl+Shift+C, Ctrl+Shift+V or Shift+Insert |
| Select all | `select-all` | Ctrl+Shift+A |
| Search | `search` | Ctrl+Shift+F |
| Zoom | `zoom-in`, `zoom-out` | Ctrl++, Ctrl+- |
| Height | `increase-height`, `decrease-height` | Ctrl+Down, Ctrl+Up |
| Transparency | `increase-transparency`, `decrease-transparency` | Ctrl+Shift+B, Ctrl+Shift+N |
| Fullscreen | `fullscreen` | F11 |
| Hide when unfocused | `toggle-hide-on-focus-loss` | Ctrl+Shift+F1 |
| Quit | `quit` | Ctrl+Shift+Q |

Ctrl+click opens links. To change shortcuts, list them by name; an empty list turns one off:

```toml
[shortcuts]
new-tab = ["<Control><Shift>t", "<Control>n"]
quit = []
```

## Updates

Once a day guake2 asks GitHub for the latest release, and offers a newer one at the right end of the tab bar.

- **Update** downloads it, verifies its checksum and runs its installer. Your shells keep running, and the new version starts the next time guake2 does. **Restart now** starts it at once, closing your shells after asking.
- **Later** hides that version for a week.

Run `guake2 update` to check at any time. To stop the daily check, set `check_for_updates = false`. This works for releases installed with `./install.sh`, not for copies built from source.

## Known limits

- The window runs through XWayland, because GNOME does not let Wayland windows place themselves.
- Splits move focus with Ctrl+Shift+arrows, not Guake's Super+Shift+arrows, which GNOME uses to move windows between monitors.
- Not included: a settings window, tray icon, session restore, background images and Guake's full D-Bus API.

## Releasing

Set `version` in `Cargo.toml`, run `cargo build` to update `Cargo.lock`, commit to `main`, then push a matching tag:

```bash
git tag 0.2.0 && git push origin main 0.2.0
```

GitHub Actions checks the tag, runs the tests and publishes the tarball. A suffix such as `0.2.0-rc.1` makes a prerelease, which is not offered as an update.

Installed copies update themselves from these releases, so keep the tarball's name, its top folder, `install.sh --update` and `guake2 --restarted` as they are.

## License

GPL-2.0-or-later, like Guake. See [COPYING](COPYING). The palettes and default shortcuts come from Guake.
