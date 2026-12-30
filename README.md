<div align="center">

# creative-island

**A dynamic notch for your desktop: music, meetings, timers, system controls and more, at the top of your screen.**

[![Latest release](https://img.shields.io/github/v/release/Behind-mask/creative-island?label=release)](https://github.com/Behind-mask/creative-island/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)
![Platforms: Windows 10/11 and Linux (X11)](https://img.shields.io/badge/platforms-Windows%2010%2F11%20%7C%20Linux%20X11-lightgrey)

[Download](https://github.com/Behind-mask/creative-island/releases/latest) · [User guide](docs/GUIDE.md) · [Report a problem](https://github.com/Behind-mask/creative-island/issues)

<img src="docs/open.png" width="800" alt="The opened notch in the Glass theme: a turning record, the song, its progress and the player's buttons">

</div>

creative-island puts a small pill at the top centre of your screen. It stays out of the way until something happens: a
song starts, a meeting is near, a timer ends. Rest the pointer on it and it opens into a set of pages; move away and it
closes. Clicks anywhere else go straight through to your windows.

It is a single native program written in Rust, with no account, no advertising and no tracking.

## Features

| | |
|---|---|
| **Now playing** | Cover, progress bar and controls for Spotify, browsers, VLC and other players, as a record, a cover or a cassette, with optional synchronised lyrics, on the page and in the closed pill |
| **Meetings and calendar** | Your next meeting from Google, Outlook or iCloud calendar links, with a **Join** button for Zoom, Teams and Meet |
| **Focus** | Timer, Pomodoro cycle and stopwatch, together with tasks and reminders |
| **Control Center** | Wi-Fi, Bluetooth, brightness, sound for each program, screenshots and more, on tiles you can arrange |
| **Everyday pages** | Weather, water, prayer times, finance, and a shelf for files, copied items and transfers to and from your phone |
| **Dock** | Pinned programs, groups, live window previews and widgets, on one screen or on all of them |
| **Search** | One field for programs, windows, files, your tasks, sums, conversions and commands |
| **Desktop** | Widgets, a top bar, Standby, Stage Manager and a teleprompter |
| **Ask** | Quick commands on your computer, and questions for Gemini, OpenAI, Claude or OpenRouter with your own key |
| **AI agents** | What Claude Code and Codex read, change and run, live in the notch; Allow, Deny or Always allow; a message when they are done |
| **Add-ons** | A page, reminders and a running task from a [web service of your own](docs/ADD-ONS.md); there is none at first |

Choose one of four themes, **Glass**, **Gradient**, **Matte** or **Colour**, each dark or light. The app is available in
English, Indonesian, Malay, Arabic, Russian, Spanish and Portuguese.

Some features differ between Windows and Linux: see [Platform support](#platform-support).

| Control Center (Gradient theme) | Focus (Glass theme) |
|---|---|
| ![Tiles for Wi-Fi, Bluetooth, music, brightness and more](docs/control-center.png) | ![A timer set to 25 minutes on a ruler](docs/focus.png) |

## Installation

Download the file for your system from the [latest release](https://github.com/Behind-mask/creative-island/releases/latest).

### Windows 10 and 11

1. Run `creative-island-<version>-windows-setup.exe`.
2. Read and accept the terms, then choose whether you want a desktop icon and whether it starts at login.

It is installed for you only and needs no administrator. Remove it like any other app, in **Settings → Apps → Installed
apps**; you are asked whether your settings and notes go, too.

> [!NOTE]
> The program is not signed yet, so Windows may show *"Windows protected your PC"* when you open the setup. Choose
> **More info → Run anyway**.

### Linux

On Debian, Ubuntu, Mint and systems made from them, open `creative-island_<version>_amd64.deb` with a double click, or:

```bash
sudo apt install ./creative-island_*_amd64.deb
```

It is then in the menu of your desktop. If you turned on **AI agents**, turn it off before you remove the program.

On other systems, take the portable archive:

```bash
tar -xzf creative-island-*-portable-linux-x86_64.tar.gz
install -Dm755 creative-island/creative-island ~/.local/bin/creative-island
~/.local/bin/creative-island &
```

To start it with your session, right-click its tray icon and turn on **Settings… → Start at login**. On GNOME, the tray
icon needs the *AppIndicator* extension; the pill works without it.

<details>
<summary>What it uses on Linux</summary>

| For | Needed |
|---|---|
| Transparency | a compositor; Xfce, Cinnamon, KDE and GNOME have one built in (in Xfce: *Window Manager Tweaks → Compositor*) |
| Music | a player with MPRIS media controls |
| Volume | `pactl` (PulseAudio or PipeWire) |
| Calendars, weather and other online features | `curl` |
| Wi-Fi and Bluetooth lists | NetworkManager and BlueZ |
| Keys for Ask | a keyring, such as GNOME Keyring or KWallet |
| Choosing a picture or sound file | `zenity` or `kdialog` |
| Your own prayer sound | `mpv`, `ffplay`, `pw-play` or `paplay` |
| Voice memos | `parec` or `arecord` |
| Text in screenshots | `tesseract` |
| Mirror | `ffmpeg` |

</details>

### Updates

creative-island looks for a new version at most once a day and tells you in the pill. Nothing is downloaded until you
click **Update**. The download is verified against the checksum GitHub publishes, and the previous version comes back if
the new one does not start. You can turn the check off in **Settings → About**.

The `.deb` puts the program where only the system can change it. There, the button is called **Download** and opens the
page with the new package.

### Portable

The files with `portable` in their names are only the program and its licences: unpack them where you like. Such a copy
updates itself as well.

## Getting started

- **Open the notch**: rest the pointer on the pill, or tap it.
- **Change the page**: use the icons at the top, the arrows or the wheel, or swipe on a touch screen.
- **Set things up**: right-click the tray icon and choose **Settings…**. Changes apply at once.
- **Add a calendar**: paste its private iCal link in **Settings → Calendar**.
- **Turn on the extras**: the Dock, the top bar and widgets are in the tray menu.

| Shortcut | What it does |
|---|---|
| **Alt+Space**, or the **Windows key** on Windows | Search |
| **Win+A** (Windows) | Control Center |
| **Win+V** (Windows, once the clipboard history is on) | What you copied |
| **Ctrl+Alt+P** | Screenshot |
| **Ctrl+Alt+N** | Keep the notch open |

All of them can be changed or turned off in the Settings.

## Documentation

| | |
|---|---|
| [User guide](docs/GUIDE.md) | Every page and feature in detail |
| [Configuration](docs/CONFIGURATION.md) | The settings file, and commands for scripts |
| [Platform differences and known limits](docs/LIMITS.md) | What works where, and what doesn't |
| [Development](docs/DEVELOPMENT.md) | Building, source layout and measurements |
| [Accessibility](ACCESSIBILITY.md) | Keyboard and screen reader support |

## Platform support

| | Windows 10/11 | Linux (X11) |
|---|---|---|
| Notch, pages, themes, Dock, widgets | Yes | Yes |
| Control Center | All tiles | Main tiles; no hotspot, night light, energy saver, captions or cast |
| Search in files | By name and content | Recently used files |
| App animation in the Dock | Yes | No |
| Speaking instead of typing | Yes | No |

On **Wayland**, creative-island runs through XWayland where that is available. Without XWayland it cannot stay on top of
other windows. There is no macOS version; 0.1.0 was the last one. The full list is in
[Platform differences and known limits](docs/LIMITS.md).

## Privacy

What you write stays on your computer. Online features contact only the services they need, and the
[privacy policy](PRIVACY.md) lists each one, what it receives and how to turn it off. Lyrics and clipboard history are off
until you turn them on, and Ask needs a key of your own.

## Building from source

You need [Rust](https://rustup.rs), and a C linker on Linux or the Visual Studio C++ build tools on Windows.

```bash
git clone https://github.com/Behind-mask/creative-island.git
cd creative-island
cargo build --release
```

The program is then in `target/release`. See [Development](docs/DEVELOPMENT.md) for more.

## Contributing

Bug reports, ideas and pull requests are welcome in the [issues](https://github.com/Behind-mask/creative-island/issues).
For a bug, please include your system, the version, and the output of the program started from a terminal with
`CREATIVE_ISLAND_DEBUG=1`.

Translations are especially welcome: all texts except the English ones were written by a machine and have not been
checked by a speaker yet. They are in [`src/lang`](src/lang).

## Licence

creative-island is released under the [MIT licence](LICENSE). See also the [terms of use](TERMS.md) and the
[licences and credits](CREDITS.md) of the data and libraries it uses.

This is an independent project, not made or approved by Apple, Microsoft or any other company named here.
