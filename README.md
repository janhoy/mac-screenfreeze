# screenfreeze

A tiny macOS menu-bar app for presenters: **freeze**, **blank** or put an **image** on the audience screen
(projector) while you keep working on your own screen. Like the Freeze and Blank buttons on
a projector remote, but from the keyboard.

- **Freeze** (default `⌃⌥⌘F`) takes a snapshot of the audience display and shows it
  full-screen above everything there. Leave the presentation, switch slide deck, open a
  terminal: the audience keeps seeing the frozen picture until you press the shortcut again.
- **Blank** (default `⌃⌥⌘B`) covers the audience display with black.
- **Image** (default `⌃⌥⌘I`) covers it with a picture you choose in the menu (a logo, a
  "back in 10 minutes" slide). The first time, it asks which picture.

Press the same shortcut again to lift the overlay; another action's shortcut switches
straight to that one. The ❄︎ in the menu bar shows `❄︎ FROZEN`, `◼︎ BLANK` or `▣ IMAGE`
while an overlay is up, so you can see it from the presenter screen.

The default shortcuts are free on a stock Mac and do not collide with the reveal.js decks,
which only use plain keys, Shift+key and Alt+Shift+key.

## Menu

- Freeze audience screen / Blank audience screen (black) / Show image on audience screen
- Audience display: Automatic (the external display), or a named display
- Choose image…: the picture for Image
- Freeze, Blank and Image shortcut…: press the new key combination and Save

With only one display connected, the actions show a message instead of covering your own
screen.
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
