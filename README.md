# creative-island

A small black pill at the top centre of your screen, in the spirit of the "island" around a
phone's camera or a MacBook's notch. It stays out of the way and only shows up when something
is going on:

| | |
|---|---|
| **Music and videos** | the cover and little bouncing bars while something plays (Spotify, browsers, VLC, Music…) |
| **Timer** | a countdown in the pill, a chime when it's done; any length, and you can pause it |
| **Pomodoro** | focus rounds with breaks in between, going on by themselves |
| **Volume and brightness** | a level bar in the pill when you change them |
| **Battery** | the level when you plug in or unplug the charger, and a warning when it runs low |
| **Meetings** | your next meeting from a calendar link, with a **Join** button for Zoom, Teams, Meet… |

Rest the pointer on the pill (or tap it) and it opens: what's playing with
previous / play-pause / next and the progress, your next meeting, and the timer: buttons for
the usual lengths, **−** / **+** and **Start** for any other, and **Pomodoro**. Move away and
it closes again. Everywhere else, clicks go straight through to the windows underneath.

![The pill, opened](docs/open.png)

![Playing](docs/compact.png)
![Volume](docs/volume.png)
![Timer](docs/timer.png)

It runs on **Windows 10/11**, **macOS 11 or later** and **Linux** (X11 desktops such as Xfce,
Cinnamon, MATE, KDE on X11; see [Limits](#limits) for Wayland). It's a single small program
(written in Rust), uses about 10–20 MB of memory and next to no processor time while idle.

## Install

Download the file for your system from the
[Releases page](https://github.com/Behind-mask/creative-island/releases).

### Windows

1. Download `creative-island-…-windows-x86_64.zip` and unzip it (for example into
   `Documents\creative-island`).
2. Double-click `creative-island.exe`. Windows may say *"Windows protected your PC"*, because
   the program isn't signed by a paid certificate: click **More info → Run anyway**.
3. The pill icon appears in the tray (bottom right; it may be behind the **^** arrow).
   Right-click it for the menu and tick **Start at login** to have it start with Windows.

### macOS

1. Download `creative-island-…-macos-universal.zip` and double-click it to unzip. Move
   **creative-island.app** to your **Applications** folder.
2. The app isn't notarised by Apple, so the first time: **right-click the app → Open → Open**.
   (If macOS still refuses, open **System Settings → Privacy & Security** and click
   **Open Anyway**.)
3. A pill icon appears in the menu bar. Tick **Start at login** in its menu if you like.
4. On **macOS 15.4 and later**, Apple only lets its own apps read "Now Playing". There the app
   asks **Music** and **Spotify** directly instead; macOS asks you once to allow that. Media
   playing in a browser can't be shown on those macOS versions.

### Linux

1. Download `creative-island-…-linux-x86_64.tar.gz` and unpack it:
   ```bash
   tar -xzf creative-island-*-linux-x86_64.tar.gz
   ```
2. Copy the program somewhere on your path and start it:
   ```bash
   install -Dm755 creative-island/creative-island ~/.local/bin/creative-island
   ```
   ```bash
   creative-island &
   ```
3. The pill icon appears in your panel's tray (on GNOME you need the *AppIndicator* extension
   for the icon; the pill works without it). Tick **Start at login** in its menu.

It needs a compositor for the see-through corners (Xfce, Cinnamon, KDE and GNOME have one
built in; in Xfce it's *Window Manager Tweaks → Compositor*). For media it uses MPRIS (any
player that shows media controls), for the volume `pactl` (PulseAudio or PipeWire), and `curl`
for calendars; all are there on usual desktops.

## Using it

Right-click (macOS: click) the tray / menu-bar icon:

- **Timer** – start a 1, 5, 10 or 25-minute timer (or your own lengths, see
  [Settings file](#settings-file)), pause it or cancel it.
- **Pomodoro** – 25 minutes of focus, a 5-minute break, and so on, with a 15-minute break after
  every fourth round. It chimes and goes on to the next step until you stop it; *Skip* goes on
  right away.
- **Show music and videos**, **Show volume changes**, **Show brightness changes**,
  **Show battery alerts**, **Show meetings** – turn each on or off.
- **Calendar → Add calendar link from clipboard** – copy your calendar's private iCal link
  first:
  - *Google Calendar*: Settings → your calendar → *Secret address in iCal format*
  - *Outlook / Microsoft 365*: Settings → Calendar → Shared calendars → *Publish a calendar* →
    ICS link
  - *Apple iCloud*: Calendar → share icon → *Public Calendar* → copy the `webcal://` link

  The link stays on your computer (in the settings file) and is read every 15 minutes.
- **Always show the pill** – a clock when nothing is going on, or else nothing at all.
- **Hide over full-screen programs** – step aside for films, games and presentations
  (Windows and Linux; on macOS full-screen apps have their own Space anyway).
- **Chime when a timer ends**, **Start at login**, **Settings…**, **Quit**.

### Settings

**Settings…** opens a window with everything the app can be told: language, theme, how the pill
opens and what it does when nothing is going on, the order of the pages, shortcuts, timers and
calendars. Changes apply at once.

The app speaks English, Indonesian, Malay, Arabic, Russian, Spanish and Portuguese, and follows
your system's language unless you choose one. Arabic is written from right to left; the layout
stays as it is. *All but the English texts were written by a machine and have not been read by
someone who speaks the language yet: corrections in `src/lang` are welcome.*

### Settings file

The window keeps the settings in a small text file, which you can also edit by hand
(**Settings… → About**). The app notices when you save it.

| System | Where |
|---|---|
| Windows | `%APPDATA%\creative-island\settings.json` |
| macOS | `~/Library/Application Support/creative-island/settings.json` |
| Linux | `~/.config/creative-island/settings.json` |

```json
{
  "language": "system",
  "show_media": true,
  "show_volume": true,
  "show_brightness": true,
  "show_battery": true,
  "battery_low": 20,
  "show_meetings": true,
  "calendars": ["https://calendar.google.com/calendar/ical/…/basic.ics"],
  "idle_style": "clock",
  "idle": {
    "eyes_after": 60, "slim_after": 300, "peek_every": 300, "peek_for": 4,
    "glance_every": 600, "glance_for": 3
  },
  "glances": true,
  "theme": "dark",
  "top_gap": 0.0,
  "hide_in_fullscreen": true,
  "timer_sound": true,
  "timer_minutes": [1, 5, 10, 25],
  "pomodoro_focus": 25,
  "pomodoro_break": 5,
  "pomodoro_long_break": 15,
  "pomodoro_rounds": 4,
  "open_on": "hover",
  "page_order": ["music", "focus", "calendar"],
  "hidden_pages": [],
  "open_last_page": false,
  "shortcuts": { "toggle_pin": "Ctrl+Alt+N", "open_notch": "" }
}
```

`language` is `system`, or one of `en`, `id`, `ms`, `ar`, `ru`, `es` and `pt`.

`top_gap` is the space in points between the top of the screen and the pill. With 0 it hangs
from the edge, flat at the top; with more it floats as a round pill.

`idle_style` is what you see when nothing is going on: `clock` or `hidden`. The clock makes way
for a pair of eyes, and later for a slim pill that peeks out now and then; `idle` has the times
in seconds. Over a full-screen program the pill is hidden, and with `glances` it shows the time,
the battery or a running timer for a moment every ten minutes (not with `hidden`).

`theme` is `dark`, `light` or `system` (as the desktop is).

`open_on` is `hover` (rest the pointer on the pill, or click it) or `click`. `page_order` and
`hidden_pages` arrange the pages of the opened notch; with `open_last_page` it opens on the
page you used last.

`shortcuts` work in any program: `toggle_pin` keeps the notch open until you press it again,
`open_notch` opens and closes it. Leave one empty (`""`) to turn it off. They need Ctrl, Alt or
Super (Cmd on macOS), or an F key.

`battery_low` is the percentage for the low-battery warning, which comes
once more at half of it (0 turns it off). `timer_minutes` are the timer lengths offered in the
pill (as many as fit) and the menu; the `pomodoro_` settings are in minutes, and
`pomodoro_rounds` is how many focus rounds come before the long break.

### From scripts

A second copy of the program hands its command to the running one:

```bash
creative-island --timer 5
```

Also `--pause-timer` (again to go on), `--cancel-timer`, `--pomodoro`, `--skip` (to the next
Pomodoro step), `--level volume 40` (or `brightness`), `--announce "Title" "Text"`
(add `--icon wifi` and `--color "#30d158"` for a different icon and colour: `battery`,
`battery-charging`, `bluetooth`, `wifi`, `wifi-off`, `calendar`, `alarm`, `music`),
`--pin` (keep the notch open, or no longer), `--settings`, `--quit` and `--help`.

Other programs can skip starting a copy: they connect to `127.0.0.1:48651`, send one line of
tab-separated fields (for example `announce`, title, text, icon, colour) and get the line
`creative-island 1` back. [Best of Both Worlds](https://github.com/Behind-mask/best-of-both-worlds)
uses this to show the brightness keys and charger, Bluetooth and Wi-Fi messages in the pill.

## Build it yourself

You need Rust (from [rustup.rs](https://rustup.rs)); then in this folder:

```bash
cargo build --release
```

The program is `target/release/creative-island` (`creative-island.exe` on Windows).

- **Windows**: install Rust with the default (MSVC) choice; rustup offers to install the
  Visual Studio C++ build tools it needs. Nothing else.
- **macOS**: the Xcode command line tools (`xcode-select --install`). For one app that runs on
  both Apple silicon and Intel Macs, build both targets and join them as
  [the build workflow](.github/workflows/build.yml) does.
- **Linux**: nothing besides Rust and a C linker (`build-essential` on Debian/Ubuntu,
  `base-devel` on Arch). No GTK or other development packages.

`cargo test` runs the tests (calendar reading, repeating meetings, timers and Pomodoro, battery
and brightness, command line).

Every push to GitHub builds all three systems; pushing a tag such as `v0.1.0` makes a release
with the downloads.

## How it works

```
src/island.rs     the pill: what it shows, its animation, clicks (no system code)
src/draw.rs       shapes, icons and text (tiny-skia, cosmic-text)
src/app.rs        the windows' events, the pointer, tray events, settings (winit)
src/surface.rs    a window and the picture on it
src/settings_window.rs   the Settings window
src/i18n.rs, src/lang/   the texts in seven languages
src/platform/     per system: see-through always-on-top window, click-through, pointer
src/media/        per system: what's playing
                    Linux   MPRIS over D-Bus (zbus)
                    Windows Global System Media Transport Controls (WinRT)
                    macOS   MediaRemote; Music/Spotify by AppleScript on 15.4+
src/volume.rs     per system: pactl / Core Audio / Windows endpoint volume
src/calendar.rs   iCal links: events, repeats (rrule), Windows time zone names
src/brightness.rs per system: backlight files / DisplayServices / WMI
src/battery.rs    per system: power supply files / pmset / GetSystemPowerStatus
src/timer.rs      the countdown, pausing, the Pomodoro cycle (no system code)
src/tray.rs       the tray / menu-bar menu (tray-icon)
src/ipc.rs        one copy at a time, commands from the command line (local port 48651)
```

## Limits

- **Wayland** (GNOME and KDE on Wayland): Wayland doesn't let programs keep a window on top or
  see the pointer, so the app uses XWayland where it's available, which works on most desktops.
  On a pure Wayland session without XWayland it can't stay on top.
- **macOS 15.4 and later**: media from browsers isn't shown (see Install).
- **Brightness** is watched on built-in screens only: monitors on a cable don't report theirs.
  Scripts can show a level with `--level brightness 60`.
- Calendar time zones: IANA names (`Europe/Berlin`) and the common Windows names Outlook uses
  are understood; anything else is taken as your own time zone.

## Trouble?

Start it from a terminal with `CREATIVE_ISLAND_DEBUG=1 creative-island` to see what it does
(how often it wakes up and draws), and any error messages.

## Licence

MIT: see [LICENSE](LICENSE).
