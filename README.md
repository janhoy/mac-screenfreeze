<img src="packaging/icon.svg" width="128" alt="screenfreeze icon" align="right">

# screenfreeze

**The projector remote's Freeze and Blank buttons, on your Mac's keyboard.**

screenfreeze is a tiny menu-bar app for presenters. With one shortcut it freezes, blanks or
covers the audience screen (projector, TV, AirPlay display) while your own screen keeps
working. Leave the presentation, switch slide deck, open a terminal or look something up:
the audience only sees what you let them see.

| Action | Default shortcut | The audience sees |
| ------ | ---------------- | ----------------- |
| Freeze | `⌃⌥⌘F` | a still snapshot of their screen, with frost creeping in from the edges |
| Blank  | `⌃⌥⌘B` | their screen fading to black, with a flashlight or a sleeping cat in the corner, or a roller blind pulled down over it |
| Images | `⌃⌥⌘1` … `⌃⌥⌘0` | one of up to ten pictures you choose: a logo, a break slide, "questions?" |

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/freeze-ice-big.png" alt="Freeze with big ice crystals creeping in from the edges of a slide"><br><sub><b>Freeze</b>, big ice crystals</sub></td>
    <td width="50%"><img src="docs/screenshots/freeze-ice-tiny.png" alt="Freeze with fine, feathery frost along the edges of a slide"><br><sub><b>Freeze</b>, tiny ice crystals</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/blank-cat.png" alt="Blank: a black screen with a sleeping cat in the bottom right corner"><br><sub><b>Blank</b>, sleeping cat</sub></td>
    <td><img src="docs/screenshots/blank-roller-blind.png" alt="Blank: a grey roller blind halfway down over a slide, the screen darkening"><br><sub><b>Blank</b>, roller blind halfway down</sub></td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/menu.png" alt="The screenfreeze menu in the menu bar"><br><sub>The menu-bar menu</sub></td>
    <td valign="top"><img src="docs/screenshots/settings.png" alt="The Settings window: open at login, shortcuts, effects and pictures for the number keys"><br><sub>Settings</sub></td>
  </tr>
</table>

Press the same shortcut again to give the screen back; another shortcut switches straight
to that one. While an overlay is up the menu-bar icon changes and reads FROZEN, BLANK or
IMAGE, so you always know what the room sees.

## Install

With [Homebrew](https://brew.sh):

```bash
brew trust --cask janhoy/tap/screenfreeze
brew install --cask janhoy/tap/screenfreeze
```

Homebrew only loads casks from taps outside its own once you trust them; the first line
trusts just this cask.

Or download the latest `.dmg` from [Releases](https://github.com/janhoy/mac-screenfreeze/releases),
open it and drag **screenfreeze** to Applications. It runs on macOS 14 or later, on Apple
silicon and Intel.

The first time, macOS asks for **Screen Recording** permission, which Freeze needs to take
its snapshot (System Settings → Privacy & Security → Screen & System Audio Recording).  It also offers to open at login, so the shortcuts are always ready.

## Menu and settings

The ❄︎ menu has Freeze, Blank, **Show picture** (one entry per number key), **Audience
display** (Automatic picks the external display, or choose one by name), and **Settings…**.

The Settings window holds the rest: change the Freeze and Blank shortcuts or the modifiers
for the number keys by pressing the new combination, and choose, change or remove the
picture on each number key. On first launch screenfreeze asks whether to open at login, so the shortcuts are always
ready; the "Open screenfreeze when you log in" checkbox in Settings changes it later. Under Effects, pick how Freeze shows it is frozen (big ice
crystals, tiny ones, or nothing) and what Blank shows (black at once, a fade to black, a
flashlight or a sleeping cat resting on it, or a roller blind pulled down over the screen). A number key with no picture asks for one the first time you
press it.

The default shortcuts are free on a stock Mac and stay clear of presentation tools, which
use plain keys and Shift+key. With only one display connected, screenfreeze tells you so
rather than covering your own screen.

## Build from source

You need Rust (through [rustup](https://rustup.rs), for the universal build) and Xcode's
command-line tools.

```sh
make help       # list the targets
make test       # run the tests
make run        # build a signed app in dist/ and start it
make dmg        # signed disk image in dist/
make notarize   # notarize and staple the disk image
make release    # notarize, then publish the disk image as a GitHub release
make preview    # render frost frames into dist/, to check the look without a projector
```

Signing uses the **Developer ID Application** certificate in your keychain for `TEAM_ID`
(override with `make app TEAM_ID=XXXXXXXXXX`). Before the first `make notarize`, store
notarization credentials once with an
[app-specific password](https://support.apple.com/102654):

```sh
make notary-setup APPLE_ID=you@example.com
```

`make release` tags `v<version>` from `Cargo.toml` and needs the
[GitHub CLI](https://cli.github.com) signed in.

## How it works

A borderless window at screen-saver level, set to join every Space and to sit over
full-screen apps, covers the audience display and lets the mouse through. Freeze captures
the display with macOS's own `screencapture` just before the window appears. Global
shortcuts come from [global-hotkey](https://crates.io/crates/global-hotkey) and the menu
from [tray-icon](https://crates.io/crates/tray-icon).

## License

[Apache License 2.0](LICENSE)
