# screenfreeze

A tiny macOS menu-bar app for presenters: **freeze** or **blank** the audience screen
(projector) while you keep working on your own screen. Like the Freeze and Blank buttons on
a projector remote, but from the keyboard.

- **Freeze** (default `⌃⌥⌘F`) takes a snapshot of the audience display and shows it
  full-screen above everything there. Leave the presentation, switch slide deck, open a
  terminal: the audience keeps seeing the frozen picture until you press the shortcut again.
- **Blank** (default `⌃⌥⌘B`) covers the audience display with black, or with an image you
  choose (a logo, a "back in 10 minutes" slide).

Press the same shortcut again to lift the overlay. The ❄︎ in the menu bar shows
`❄︎ FROZEN` or `◼︎ BLANK` while an overlay is up, so you can see it from the presenter screen.

The default shortcuts are free on a stock Mac and do not collide with the reveal.js decks,
which only use plain keys, Shift+key and Alt+Shift+key.

## Menu

- Freeze audience screen / Blank audience screen
- Audience display: Automatic (the external display), or a named display
- Blank shows: Black, or Image…
- Freeze shortcut… / Blank shortcut…: type a shortcut such as `ctrl+alt+cmd+F`
- Quit

Settings live in `~/Library/Application Support/screenfreeze/config.toml`.

## Build

```sh
./scripts/bundle.sh
open target/release/screenfreeze.app
```

Needs Rust and macOS 14 or later. Freeze needs the **Screen Recording** permission (System
Settings → Privacy & Security → Screen & System Audio Recording). The bundle is ad-hoc
signed, so macOS may ask again after a rebuild. To start it at login, add the app under
System Settings → General → Login Items.

## How it works

A borderless window at screen-saver level, set to join every Space and sit over full-screen
apps, covers the audience display and ignores the mouse. Freeze grabs the display with
macOS's own `screencapture` before showing the window. Global shortcuts come from the
`global-hotkey` crate, the menu from `tray-icon`.
