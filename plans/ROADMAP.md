# Roadmap: everything Aya Notch does, in creative-island

Reference: <https://ayasa.id/notch/> (version 1.3.3) and its privacy page, read on 22 Dec 2026.
All 18 interactive demos were opened; sizes below were measured from them at 1440 × 900.

**Goal:** someone who reads that page can do everything it describes in creative-island, with
the same layout and behaviour.

- Section 1: what "the same" means, and the places where it can't be literal
- Section 2: feature checklist (every item on the site, mapped to a plan)
- Section 3: look and behaviour to match
- Section 4: architecture
- Section 5: phases and plans
- Section 6: risks to test first

Phase 1 has ready-to-run plans in `01-foundation/`. Phases 2–8 are specified here, plan by
plan; write each phase's `PLAN.md` files when the phase before it is done, because they build
on interfaces that do not exist yet.

## 1. What can't be a literal copy

| Topic | On the site | Here |
|---|---|---|
| Name, mascot, icons | Aya, Aya Icons, robot logo | Same functions; own name ("Ask"), own eyes and icon theme. Their artwork is not ours to ship |
| Ayasa Finance | Private service (`api.ayasa.id`) | Same pages and quick log on a local ledger with CSV export. "Open Ayasa" becomes "Open ledger" |
| Pro licence | 24 h trial, lifetime key | Left out: this repo is MIT, so every Pro feature is simply available |
| Adhan and takbir sounds | Bundled | Needs recordings licensed for redistribution; "own audio file" and a tone work regardless |
| Microsoft Store edition | Store and ZIP | ZIP only. The "two copies installed, copy newest settings" feature covers two ZIP copies |
| Prayer times | Indonesia (myQuran), Malaysia (JAKIM), manual elsewhere | The same. Anywhere else needs manual entry unless calculated times are added (not on the site) |

### Operating systems

The site is Windows-only; this app is not. Notch pages work on Windows and Linux (macOS was dropped on 22 Dec 2026). Shell
features need window-manager access:

| Area | Windows 10/11 | Linux (X11) |
|---|---|---|
| Notch and its pages | yes | yes |
| Notifications in the notch | yes, see risk R1 | read over D-Bus; the desktop's own popup still shows |
| Wi-Fi, Bluetooth, airplane | Radio API | NetworkManager, BlueZ, rfkill |
| Per-app volume, output choice | WASAPI (output choice uses an undocumented interface) | `pactl` |
| Dock, top bar, Start menu, Stage Manager | yes | yes (EWMH) |
| Desktop widgets, Standby, Teleprompter | yes | yes |
| Voice input | Windows speech | no system service: mic button hidden |

## 2. Feature checklist

"P" marks a feature the site sells as Pro. ✓: it is built (gone through for 08-03, 26 Dec 2026); that does not say that it
was tried on Windows. *Limits*: it differs, or something is missing; the README tells what, under Limits.

### Notch shell
| Feature as described | Plan | Done |
|---|---|---|
| Quiet clock in the pill; eyes that blink; when idle the clock fades and the eyes take over | 01-05 | ✓ |
| Opens on hover or click (setting); closes on leaving or clicking elsewhere; clicks nearby go through | 01-03, 01-05 | ✓ |
| Pin (tray, Settings, Ctrl+Alt+N) | 01-04 | ✓ |
| Pages with dots, previous/next; reorder, hide, open on last page used | 01-03 | ✓ |
| Idle slim pill that peeks every few minutes; over full screen, glances at time, battery, focus, tasks, water | 01-05 | ✓ |
| Light notch, gentle gradients, own keyboard shortcuts | 01-05, 01-04 | ✓ |
| Settings window; 7 languages (EN, ID, MS, AR, RU, ES, PT) with flags; follows system language; Arabic right to left, layout not mirrored | 01-06 | ✓ |
| Tray: Open, Previous/Play/Next, Settings, Finance, Pomodoro, Pin, Dock, Exit | 04-06 | ✓ |
| Two installed copies: tell the user, offer newest settings | 08-01 | ✓, *Limits* |
| Update check at most daily, can be turned off, never downloads by itself | 08-01 | ✓ |

### Pages
| Feature | Plan | Done |
|---|---|---|
| Home "Daily": music, 5-day strip with next event, weather, water with +200 ml; "Work" layout: clipboard and system stats; P wide layout | 02-08 | ✓ |
| Music: cover, seekable wavy progress, controls, volume; vinyl look | 02-01 | ✓ |
| Retro cassette: turning reels, colour from the cover, key-style buttons | 03-02 | ✓ |
| Synced lyrics (LRCLIB, then NetEase; backup can be turned off) | 03-01 | ✓ |
| Focus: Timer, Pomodoro, Stopwatch; 5–60 min blocks; short 5, long 15, 4 per long break; done today | 02-02 | ✓ |
| Water: ring with waves, % of goal, amount left, 7-day bars, +200 ml, active-hours reminders | 02-03 | ✓ |
| Tasks: ring n/m, start and due time, reminders, Focus button on a task | 02-04 | ✓ |
| Calendar: month, day agenda, + Task, `.ics` import, iCalendar links | 02-05 | ✓ |
| Reminder: note and picture, countdown, repeats every N minutes | 02-03 | ✓ |
| Weather: current, feels like, low/high arc, 4-day ranges; any city, star up to five; own city stays on widgets | 02-06 | ✓ |
| Prayer: next prayer ring, countdown, five times, location, reminders, sounds, manual mode, village lookup, detect location | 02-07 | ✓ |
| Finance: month balance, income, expense, savings, % used, transaction count, + Log, voice | 03-07 | ✓, *Limits* |
| Quick log: one line or voice; Expense/Income, presets, category, account, date; Enter saves, Esc cancels, Tab moves | 03-07 | ✓, *Limits* |
| Ask: Gemini, OpenAI, Claude, OpenRouter with own key; follow-ups (6 earlier pairs); translate, summarize, tidy; add suggested event/task | 03-03 | ✓ |
| Sums ending in `=` offline; commands ("open Spotify", "volume 40", "timer 10 minutes") without a key | 03-04 | ✓ |
| Shelf: drop files in, drag out, remove, count and size | 03-05 | ✓ |
| Clipboard: text, links, colours, code; filters; memory only; clear or turn off | 03-05 | ✓ |
| Phone transfer: QR, countdown, Detected/Receiving/Saved, copy link, Receive and Send, Done | 03-06 | ✓ |
| Control: brightness and volume sliders, Airplane, Wi-Fi, Bluetooth, Quiet, music, lock, capture, power | 04-01, 04-02 | ✓ |
| Sound panel: choose the output; volume of each app | 04-02 | ✓ |
| Notifications: one line, two for long text, buttons beside it, quiet mode, hide content | 04-03 | ✓, *Limits* |
| P Screen capture; banner opens file or folder; Search or Translate recognised text in the browser | 04-04 | ✓, *Limits* |
| Camera mirror: preview only, never saved | 04-05 | ✓ |

### Dock and desktop (all P on the site)
| Feature | Plan | Done |
|---|---|---|
| Dock: magnification, running dots, pins, size, position, auto-hide, every monitor | 05-02, 05-03 | ✓ |
| Window previews; several windows of one app in one popup | 05-04 | ✓ |
| Maximised windows end above the Dock; steps aside for tall dialogs; tidy on two screens | 05-05 | ✓ |
| Hide the system taskbar, restored when the Dock goes off or the app quits | 05-05 | ✓ |
| Glass Dock with blur and edge settings | 05-06 | ✓, *Limits* |
| Icon theme, or an icon pack from a folder | 05-06 | ✓, *Limits* |
| + panel: Apps, Modules, Widgets | 06-01 | ✓ |
| Modules: clock with seconds, music, weather, battery, CPU/RAM, prayer, agenda, tasks, microphone, Pomodoro, water, sun clock | 06-01 | ✓ |
| Modules: colour picker with loupe, currency, voice memo, repeat timer, notes, wallpapers | 06-02 | ✓ |
| Task Manager from the Dock menu, System module and top-bar logo | 06-03 | ✓ |
| Quick Panel / Control Center: themes, "Edit controls…", hotspot | 06-04 | ✓, *Limits* |
| Top bar: active app, battery, Wi-Fi, clock | 06-03 | ✓ |
| Start menu: search, apps, recent files, power, Groups tab; opens left, centre or right | 06-05 | ✓, *Limits* |
| Widgets: clock, weather, water, prayer, music, tasks, battery, notes (incl. Tall and Large), date, photos, System, World clock, Shortcuts, agenda, month | 07-01, 07-02 | ✓ |
| Standby: full screen clock, weather, prayer, music; Kinetic, Poster and Stacked lyrics | 07-03 | ✓ |
| Stage Manager: live stacks at the side, click to swap | 07-04 | ✓ |
| Teleprompter (named on the site, not described): scrolling script, speed, size, pause | 07-03 | ✓ |

## 3. Look and behaviour to match

Sizes in points, bottom corner radius 40, top edge flush with the screen (square top corners):

| View | Width × height |
|---|---|
| Ordinary page | 690 × 247 |
| Home, wide | 1000 × 245 |
| Cassette with lyrics | 805 × 247 |
| Ask, input only → with text | 690 × 75 → 690 × 120, grows with the answer |
| Quick log | 848 × 446 |
| Phone transfer | 851 × 460 |
| One-line notification | 417 × 63, radius 24 |

- Header on every page: name left, battery ring and "Tue 22 Dec 2026" centre, time, page action
  right. Page dots at the bottom (the current one is a short bar), round arrows at each side.
- Dark: near-black vertical gradient, thin light edge. Cassette: gradient tinted from the cover.
- Accent per page: Focus orange, Water and Prayer blue, Tasks green, Calendar red for today,
  Shelf purple, Finance teal and orange.
- Page order: Home, Music, Focus, Water, Shelf, Tasks, Calendar, Prayer, Finance, Control,
  Reminder, Weather.
- Budget: idle at most 20 MB and 1 % of one CPU; music with lyrics at most 45 MB and 3 %.
  (The site claims 2.8 MB / 0.6 % and 32.3 MB / 1.9 %.)
  Measured at rest on 22 Dec 2026 (virtual screen, no tray, 60 s): 18.8 MB, 0.5 % with the clock and
  0.55 % with the eyes.
- Glances over full screen show time, battery and timer (`idle.rs`, `Glance`). So do the
  tasks and the water of the day, once there are any.

## 4. Architecture

Today one `Island` draws one 480 × 240 window that never takes the keyboard. Kept: tiny-skia,
winit, one thread per backend, `AppEvent` channel, sleeping when nothing moves.

- **Pages.** `src/pages/<name>.rs` implements `Page`; `island.rs` keeps only the shell.
- **UI kit.** `src/ui/`: buttons, rings, sliders, lists, text fields, shared by the notch, Dock,
  widgets and Settings. A widget and a page read the same model.
- **Surfaces.** `src/surface.rs` owns a window, pixmap and presenter; `App` holds a map by
  `WindowId`. Dock, widgets and Settings are more surfaces.
- **Data.** `src/store.rs`: versioned JSON, written to a temporary file and renamed.
  Windows `%LOCALAPPDATA%\creative-island`, Linux `$XDG_DATA_HOME/creative-island`.
- **Network.** `src/net.rs` runs the system `curl`. Headers, keys and bodies go in through
  standard input, never the command line, where other programs could read them.
- **Keys.** The system's own store (`keyring` crate), never `settings.json`.
- **Clipboard history** is never written to disk.

## 5. Phases and plans

Plans in one phase with the same wave can run in parallel. After each phase: `cargo test
--locked`, CI green on both systems, and a look at the running app.

### Phase 1: Foundation (detailed plans in `01-foundation/`)
| Plan | Wave | Result |
|---|---|---|
| 01-01 | 1 | Drawing primitives and UI kit |
| 01-02 | 2 | Store, network, key storage |
| 01-03 | 3 | Page shell: header, dots, arrows, order, sizes |
| 01-04 | 4 | Keyboard focus, text field, hotkeys, pin |
| 01-05 | 5 | Clock, eyes, peeks, glances, light theme |
| 01-06 | 6 | Several windows, Settings, seven languages |

01-06, 22 Dec 2026: built and tried on a private Xfce screen; at rest 0.35 % CPU and 19.3 MB, 1.5 MB more after
Settings was open. Not in Settings yet because the feature is not there: update check (08-01), lyrics (03-01),
`.ics` import (02-05). Still open: a speaker of each language has to read `src/lang/*.json` before a release.

### Phase 2: Everyday pages (after 1)
Each plan owns its page file and model; 02-08 registers and joins them.

| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 02-01 Music | 1 | `pages/music.rs`, `media/*.rs`, `model.rs` | `MediaCmd::Seek(f64)`: GSMTC `TryChangePlaybackPositionAsync`, MPRIS `SetPosition`; `can_seek`; wavy bar; vinyl | Tests: seek clamps to length; MPRIS seek against a fake D-Bus player |
| 02-02 Focus | 1 | `pages/focus.rs`, `focus.rs` | Pure state machine for three modes, persisted; replaces the timer in `island.rs`; `--timer` still works | Tests: 4 focus rounds give a long break; restart resumes; midnight resets "done today" |
| 02-03 Water, Reminder | 1 | `pages/water.rs`, `pages/reminder.rs`, `remind.rs` | One scheduler for all reminders with active hours, snooze, repeat; day log | Tests: quiet outside active hours; snooze; suspend causes one reminder, not many |
| 02-04 Tasks | 1 | `pages/tasks.rs`, `tasks.rs` | Create, edit, complete, delete; start and due; Focus starts Pomodoro named after the task | Tests: due order, persistence |
| 02-05 Calendar | 1 | `pages/calendar.rs`, `calendar.rs` | Widen reading from 2 days to the shown month, include all-day events, import files | Tests: all-day, month-spanning and repeating events; meeting pill unchanged |
| 02-06 Weather | 1 | `pages/weather.rs`, `weather.rs` | Open-Meteo search and forecast; 30 min cache; stars; stale data labelled when offline | Tests on saved responses |
| 02-07 Prayer | 1 | `pages/prayer.rs`, `prayer.rs` | myQuran v3 (v2 and v3 both answered; the v3 city id is a hash), JAKIM zones, month cache, manual mode, Open-Meteo for villages, BigDataCloud for detected location after consent, sounds | Tests on saved responses; after Isha comes tomorrow's Fajr |
| 02-08 Home, joining | 2 | `pages/home.rs`, `pages/mod.rs`, `sysinfo.rs` | Daily, Work and wide layouts from shared models; CPU, RAM, battery. The clipboard tile joins in 03-05 | Snapshot test of every page; tap +200 ml on Home, Water agrees |

Phase 2, 22 Dec 2026: built and tried on a private screen. Release build at rest 0.5 % CPU and 21.7 MB
(over the 20 MB goal: for 08-02), Home and Calendar open 1.3 to 2 %, Music with the record more than the
goal of 3 % (08-02). No adhan comes with the app: people choose a file of their own. Not tried on a
Windows computer yet, only compiled for it.

### Phase 3: Connected features (after 2)
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 03-01 Lyrics | 1 | `lyrics.rs` | LRC and word timing; LRCLIB, then NetEase; off by default because titles leave the computer | Tests: parser, line at time t, backup off is respected |
| 03-02 Cassette | 2 | `pages/cassette.rs` | Reels, colour from cover, lyric lines, block progress | Snapshot at 0, 50, 100 % |
| 03-03 Ask | 1 | `ask/*.rs`, `pages/ask.rs` | Four providers behind one trait, streamed; date and 6 pairs sent; suggestions as structured output, saved only on click. Read each provider's current docs first | Tests against a local fake server; key absent from process list and logs |
| 03-04 Commands | 2 | `commands.rs` | Sum parser; open app, volume, timer, media; run before any provider, in 7 languages | Tests: precedence, division by zero, no network use |
| 03-05 Shelf, Clipboard | 1 | `pages/shelf.rs`, `shelf.rs`, `clipboard.rs`, `platform/drag_*.rs` | Drop through winit; drag out by `drag` crate on Windows, own XDND source on X11; references, not copies; skip content that password managers mark as concealed; add the clipboard tile to Home "Work" | Tests: classification, missing files; drag to the file manager by hand |
| 03-06 Phone transfer | 1 | `transfer.rs`, `pages/transfer.rs`, `transfer.html` | Server on the LAN only during a session; 128-bit token in the URL; expiry; size limit; cleaned file names, never overwriting; `qrcode` crate | Tests: wrong token 403, `../` names, expiry, interrupted upload |
| 03-07 Finance | 1 | `finance.rs`, `pages/finance.rs`, `pages/quicklog.rs`, `speech.rs` | Whole minor units, no floats; currency setting; one-line parser ("coffee 25k"); CSV export; voice where available | Tests: parser, month totals, CSV round trip |

Phase 3, 23 Dec 2026: built and tried on a private Xfce screen. Dragging in and out with Thunar, a phone's
uploads and downloads (with curl), the keyring and the clipboard work; the key is in no command line, file or log.
Release build at rest 0.4 % CPU and 20 MB. Cassette 6 % while its page is open: less than half of the record
(17 % there), but more than the goal of 3 % (both for 08-02). Not tried: a real key with any of the four services
(only local servers that answer like them), a real phone, and Windows (dragging out, speech), only compiled for it.

### Phase 4: System control (after 1; may run beside 2 and 3)
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 04-01 Radios, brightness | 1 | `control/radio.rs`, `control/wifi/`, `control/bluetooth/`, `control/brightness.rs`, `control/power.rs` | Laptop panel and DDC/CI brightness; radios; lists to connect to networks and devices; lock, sleep; hide what a system can't do | Read, set, read back, restore; confirm before turning off the network in use |
| 04-02 Sound | 1 | `volume.rs`, `control/audio.rs`, `pages/control.rs` | Set volume, per-app sessions, outputs, microphone mute; Control page | Parser tests for `pactl`; round trip |
| 04-03 Notifications | 1 | `notify/*.rs`, `island.rs` | Windows listener, Linux D-Bus monitor; one or two lines, queue, buttons, quiet, hidden content | Tests: queue and wrapping; `notify-send` shows in the pill |
| 04-04 Capture | 1 | `capture/*.rs` | Screen, window, area; banner; text by Windows OCR, or `tesseract` if installed; only text goes to the browser | Capture size and scale; own windows excluded |
| 04-05 Mirror | 1 | `mirror.rs`, `pages/mirror.rs` | Camera on only while the page is open (`nokhwa` or native) | Camera light goes off on close |
| 04-06 Tray | 2 | `tray.rs`, `app.rs` | Menu exactly as on the site; existing settings move to the Settings window | Every item does its job |

### Phase 5: Dock (after 1 and 4) — Windows and X11
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 05-01 Windows and apps | 1 | `shell/mod.rs`, `shell/windows.rs`, `shell/linux.rs` | List, watch, activate, minimise, close windows; match to apps; icons; launch | Grouping tests; open and close a real window |
| 05-02 Dock window | 2 | `dock/mod.rs`, `dock/layout.rs` | Cosine magnification, dots, springs, 60 fps only while moving | Layout property tests: no overlap, stable centre |
| 05-03 Pins and settings | 3 | `dock/pins.rs`, `dock/settings.rs` | Pin, reorder, size, edge, auto-hide, per monitor | Persistence; monitor removed |
| 05-04 Previews | 3 | `dock/preview.rs`, `shell/thumbs_*.rs` | DWM thumbnails; XComposite on X11; group popup | Risk R2 |
| 05-05 Room and taskbar | 3 | `shell/reserve.rs`, `shell/taskbar.rs` | `SHAppBarMessage`; `_NET_WM_STRUT_PARTIAL`; taskbar state saved before hiding, restored on exit, panic and next start | Kill the app: next start restores the taskbar |
| 05-06 Glass and icons | 4 | `dock/glass.rs`, `dock/icons.rs` | Blurred wallpaper cache; window behind by capture excluding ourselves, at most 2 a second; own icon theme; folder packs | Cost inside budget; falls back to plain colour in battery saver |

### Phase 6: Dock extras (after 2 and 5)
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 06-01 Modules | 1 | `dock/modules/*.rs`, `dock/add.rs` | Everyday modules over existing models; + panel with three tabs | Each module drawn in each style |
| 06-02 Tools | 2 | `dock/modules/{picker,currency,memo,repeat,notes,wallpaper}.rs` | Loupe; Frankfurter (answered); recorder; repeat timer | Colour under a known pixel; rate cache; WAV opens |
| 06-03 Top bar | 1 | `topbar.rs` | Active app, battery, Wi-Fi, clock; logo menu with Task Manager | Follows focus |
| 06-04 Quick Panel | 1 | `quickpanel.rs` | Phase 4 controls, themes, edit mode, hotspot (Windows, NetworkManager) | Edited layout persists |
| 06-05 Start menu | 1 | `startmenu.rs`, `shell/apps.rs` | Search, apps, recent files, power, Groups; three positions | Search ranking tests; power asks first |

### Phase 7: Desktop (after 2, 3 and 5)
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 07-01 Widget host | 1 | `widgets/mod.rs`, `platform/*.rs` | Bottom-level windows, move, resize, snap, even spacing, per monitor | Positions survive restart and a scale change |
| 07-02 Widgets | 2 | `widgets/*.rs` | All 15 kinds | Snapshot of each size |
| 07-03 Standby, Teleprompter | 1 | `standby.rs`, `teleprompter.rs` | Three lyric styles; any input leaves Standby | Snapshots; no screen lock interference |
| 07-04 Stage Manager | 1 | `stage.rs` | Side stacks with live previews; every window's place saved and restored | Quit or kill: windows return |

Measured for 07-01 (release build, virtual Xfce screen, at rest for 12 s): four clocks cost 0.08 % CPU and 2 MB more than none.

Phase 6, 25 Dec 2026: 06-01 built, and tried on a private Xfce screen: all twelve modules at rest 0.8 % CPU (0.5 % without) and
27 MB. **Not tried on Windows yet**, see [its checklist](06-dock-extras/WINDOWS-CHECKLIST.md), and the microphone not with a real one.

06-02 built, and tried on a private Xfce screen; the microphone only with a stand-in, and not on Windows yet.
06-03 built, and tried on a private Xfce screen up to the question before each power action; not on Windows yet.
06-05 built and tried on a private Xfce screen; not on Windows yet. Its search (`startmenu::rank`) is the start for PX-08.

Phase 7, 25 Dec 2026: 07-01 to 07-04 built, and tried on a private Xfce screen; **not tried on Windows yet**, see
[the checklist](07-desktop/WINDOWS-CHECKLIST.md). Release build: eight widgets with the notch 0.7 % CPU and 26 MB, Standby
0.7 %, a paused teleprompter 0.7 %, a running one 23 %, Stage Manager 2.8 % while four windows change once a second.
A killed app left no window behind: the second process brought back all four. 07-05 Mascot waits for its design.

### Phase 8: Release (last)
| Plan | Wave | Files | What to do | Verify |
|---|---|---|---|---|
| 08-01 Copies, updates | 1 | `ipc.rs`, `update.rs` | Second install detection; daily GitHub release check, can be turned off | Fake older/newer versions |
| 08-02 Performance | 1 | `.github/workflows/build.yml` | Measure section 3 budgets in all three states | Numbers recorded in the README |
| 08-03 Docs | 2 | `README.md`, `PRIVACY.md`, `docs/` | Feature list, what goes online and where, limits per system | Every row of section 2 ticked or listed under Limits |

08-01 built, with one-click updates (checksum, trial start, way back); not tried on Windows yet. All copies share one
settings file, so there are no "newest settings" to choose: an older copy keeps the options it does not know instead.

08-02, 26 Dec 2026: `packaging/measure.py` measures the states, also in every Linux build (it fails only far above the goals).
Numbers in the README. Before → after, on the i5-6200U: closed pill with music 6 → 2.3–3.9 % CPU, record 14–16 → 4.5–6.9 %, cassette
10–11 → 2.7–4.4 %. How: what stands still on the Music page is painted once and kept; of the record only label and shine turn; 15
frames a second instead of 20 there, and 30 instead of 60 for the bars on Linux; empty wake-ups end at once. **Goals missed:** the
record (3 %), and the memory at rest: 24–25 MB instead of 20. That is mostly the program's own code (14 MB); making the libraries
small (`opt-level = "s"`, one codegen unit) took 2.5 MB off the code and nothing off the memory in use. Not measured on Windows.

08-03, 26 Dec 2026: section 2 gone through, README with limits per system. `PRIVACY.md` comes from the branch
`feature/legal-accessibility`.

**Signing** (looked up 26 Dec 2026): SignPath Foundation signs open source for free, in its own name; it wants a public
repository, an OSI licence and automated builds, all of which we have. Azure Artifact Signing costs $9.99 a month and takes
individuals from the USA and Canada only. Microsoft says that Azure's gives no SmartScreen trust at once, either: it grows with
downloads. Until then, a wrong alarm by Defender can be reported on Microsoft's "Submit a file" page. To decide: apply to SignPath.

## 6. Risks to test first

| | Risk | Test | If it fails |
|---|---|---|---|
| R1 | Reading Windows notifications may need package identity, which a plain ZIP lacks | Before 04-03: a 50-line program calling `RequestAccessAsync` and `GetNotificationsAsync` from an unpackaged exe | Register a sparse package (needs a signing certificate) |
| R2 | Live previews may not draw on our see-through (layered) windows | Before 05-04: `DwmRegisterThumbnail` onto a layered and an ordinary window | Give previews their own ordinary window |
| R3 | A notification-type X11 window may not get the keyboard | In 01-04, on Xfce, KDE and GNOME/XWayland | Set the input focus directly, or a separate input window. **Xfce, 22 Dec 2026: setting the focus directly works, both ways; a click took the keyboard until the window's `input` hint was off. KDE and GNOME not tried** |
| R4 | Drawing on the CPU at 1000 pt, scale 2, 60 fps | In 01-03: frame time over 8 ms fails | Repaint only changed parts; then a GPU presenter. **22 Dec 2026, i5-6200U on power saving, virtual screen: repainting parts is in. Still over 8 ms: 8 of 187 frames at scale 1 (longest 18 ms), 36 of 173 at scale 2 (longest 37 ms), while opening, closing and changing page. Open for a GPU presenter** |
| R5 | Windows features can be built by CI but not tried on the Linux development machine | Needs a Windows 10 and an 11 machine or VM from phase 4 | Those plans stay unverified: do not call them done |
| R6 | cosmic-text 0.19 loses a number that begins a right-to-left line ("5 دقائق") | Found in 01-06. Labels: a zero-width mark goes in front (`draw::marked`). Text fields: the marks are put in only while the picture is drawn (02-04) | Done. With a newer cosmic-text: check whether both can go |
