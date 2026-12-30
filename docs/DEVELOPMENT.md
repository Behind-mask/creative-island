# Development

## Building

You need Rust (from [rustup.rs](https://rustup.rs)); then, in the folder of the repository:

```bash
cargo build --release
```

The program is `target/release/creative-island` (`creative-island.exe` on Windows).

- **Windows**: install Rust with the default (MSVC) choice; rustup offers to install the
  Visual Studio C++ build tools it needs. Nothing else.
- **Linux**: nothing besides Rust and a C linker (`build-essential` on Debian/Ubuntu,
  `base-devel` on Arch). No GTK or other development packages.

`cargo test` runs the tests (calendar reading, repeating meetings, timers and Pomodoro, battery
and brightness, command line).

Pull requests are not tested or built on GitHub. Pushing a tag such as `v0.2.4` tests and builds
both systems and makes a release with the downloads. Before that, start the same by hand on
`main`: Actions, "build", Run workflow.

## Installers

The build on GitHub makes them, installs each and removes it again.

- **Windows**: `packaging/windows/setup.iss`, for [Inno Setup](https://jrsoftware.org/isinfo.php); its first lines say how
  to make it by hand. The terms to accept come from `TERMS.md` and `LICENSE` (`packaging/terms.py`).
- **Debian and Ubuntu**: `packaging/linux/deb.sh dist`, after a release build and `packaging/licences.py`.
- **Icon**: `packaging/icon.py` draws it, and the pictures of the setup.

The program updates itself from the archives with `portable` in their names. Versions from 0.2.0 on look for
`creative-island-…-windows-x86_64.zip` and `creative-island-…-linux-x86_64.tar.gz`: keep the beginning and the end.

## Source layout

```
src/island.rs     the pill: what it shows, its animation, clicks (no system code)
src/draw.rs       shapes, icons and text (tiny-skia, cosmic-text)
src/app.rs        the windows' events, the pointer, tray events, settings (winit)
src/surface.rs    a window and the picture on it
src/rhythm.rs     when the screen shows its next picture, so that what moves is even
src/settings_window.rs   the Settings window
src/i18n.rs, src/lang/   the texts in seven languages
src/platform/     per system: see-through always-on-top window, click-through, pointer
src/media/        per system: what's playing
                    Linux   MPRIS over D-Bus (zbus)
                    Windows Global System Media Transport Controls (WinRT)
src/volume.rs     per system: pactl / Windows endpoint volume
src/pages/        the pages of the opened notch, one file each
src/ui/           the controls they are made of
                    access     what screen readers are told, and the order of Tab
src/focus.rs, water.rs, tasks.rs, note.rs, weather.rs, place.rs, prayer.rs
                  what the pages know (no drawing)
src/finance.rs, shelf.rs, clipboard.rs, lyrics.rs
                  the same for money, files, copies and the song's words
src/clock.rs      how the system writes the time of day: everything that is shown goes through it
src/clips.rs      the window with what was copied (Win+V)
src/agents/       what AI agents do: their hooks, and the door they speak to
src/addon.rs      an add-on: what a web service shows here (docs/ADD-ONS.md)
src/ask/          one file per service that answers questions
src/commands.rs, apps.rs   what Ask does by itself
src/transfer.rs, transfer.html, transfer.js   files to and from the phone: a small web server, and the phone's page with its encryption
src/speech.rs     speaking instead of typing (Windows)
src/secrets.rs    keys, in the system's key store
src/remind.rs     when to remind of what
src/online.rs, net.rs    questions for web services (curl)
src/store.rs      files in the data folder
src/calendar.rs   iCal links and files: events, repeats (rrule), Windows time zone names
src/brightness.rs per system: backlight files / WMI
src/control/      the Control Center: Radio API, WMI, DDC/CI, Core Audio / rfkill, logind, pactl
                    wifi       Native Wifi API / NetworkManager
                    bluetooth  Windows.Devices, audio drivers / BlueZ
src/battery.rs    per system: power supply files / GetSystemPowerStatus
src/timer.rs      the countdown, pausing, the Pomodoro cycle (no system code)
src/tray.rs       the tray menu (tray-icon)
src/shell/        the windows of other programs: Win32 / EWMH
src/dock/         the Dock: where its icons are, how it moves and looks, its widgets and the gallery (no system code)
src/search/       Search: what is found and how it looks (no windows)
src/widgets/      widgets on the desktop: what is on them, where they are (no system code)
src/standby.rs, src/teleprompter.rs, src/stage.rs, src/topbar.rs
                  what they show and do (no system code); their windows are in src/app/
src/update.rs     newer versions: looking, installing, going back
src/copies.rs     which copies there are on this computer
src/ipc.rs        one copy at a time, commands from the command line (local port 48651)
packaging/measure.py   how much memory and processor time it takes (Linux)
```

## Memory and processor

Measured on 26 December 2026 on Linux, with a laptop from 2015 (Core i5-6200U, on a virtual screen, scale 1). The processor
is one core; the numbers go up and down with its clock speed, so these are the least and the most of three runs.

| | Memory | Processor | Our goal |
|---|---|---|---|
| At rest, with the clock | 24–25 MB | 0.4–0.7 % | 20 MB, 1 % |
| Music plays, the pill is closed | 25–26 MB | 2.3–3.9 % | 45 MB, 3 % |
| Music page with the record and lyrics | 30–31 MB | 4.5–6.9 % | 45 MB, 3 % |
| Music page as a cassette, with lyrics | 30–31 MB | 2.7–4.4 % | 45 MB, 3 % |

So the memory at rest and the turning record are still above their goals; the closed pill and the cassette are around theirs.
The Dock, the top bar and widgets take a little more. On Windows only the notch's own drawing has been measured (28 December
2026, Core i5-1335U, 1920 × 1200 at 150 %, 60 Hz), not the whole program: the wave on the Music page 2.6–3.5 % of a core at 60
frames a second, the record with the wave 3.5–4.2 % and the cassette 1.6–2.3 % at 30, next to nothing when paused.

`packaging/measure.py` measures it on your computer (Linux), with settings and a music player of its own; every build on
GitHub does so, too.
