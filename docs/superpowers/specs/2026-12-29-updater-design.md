# In-app updater

## Intent

guake2 notices a new release, offers it, and installs it when the user agrees, as Grin does. Unlike Grin it runs for days and holds the user's shells, so an update must never interrupt them.

## Approaches

- **Copy Grin's updater code (chosen).** It is small and has no UI code. Grin is GPL-3.0-or-later and guake2 GPL-2.0-or-later; the author of both relicenses the copy.
- **Depend on Grin's crate, or a shared one.** One place for fixes, but it ties guake2 to GPL-3 or needs a third repository to release, for about 300 lines.

## Behaviour

- Check once a day while running, starting at launch. A failed check, such as at login before the network is up, is silent and retried later. Prereleases are ignored.
- Offer at the right end of the tab bar, never over the terminal: `guake2 X.Y.Z is available [Update] [Later]`.
- Update: download, verify the SHA-256 digest, run the release's installer. Failure keeps the current version and shows the error with a link to the release page.
- Later: hide that version for a week.
- After installing: `Updated, takes effect next start [Restart now]`. Restarting first asks `Restart and close N shells?`. guake2 never restarts by itself.
- Quitting waits for a running install.
- `check_for_updates = true` in `config.toml`, and `guake2 update` to check on demand, which reports its result.
- Only for copies installed from a release: `~/.local/bin/guake2` on x86_64. Not cargo installs.
- The installer gains an upgrade mode that leaves the start-at-login choice alone, and swaps the program file in one step.

## Non-goals

Signed releases, automatic installs, restoring shells after a restart.

## Calls made while writing this up

- The upgrade mode is a flag, `install.sh --update`. A plain `./install.sh` still turns start-at-login back on, as the README documents.
- After "Restart now" the terminal opens again, rather than starting hidden.
