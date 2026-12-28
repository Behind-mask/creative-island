# Phase 7 on Windows: what to test

For allrxx. Everything here was built and tried on Linux (a virtual Xfce screen). For Windows it only compiles: **nobody
has run it there yet.** About 45 minutes. Parts 1 and 5 matter most.

**Before you start**
- Get the build: on GitHub, Actions, "build", Run workflow on the branch; then its Artifacts, `creative-island-windows-x86_64`. Or `cargo build --release`.
- Quit a running creative-island first.
- Save your work: Stage Manager (part 5) moves the windows of other programs.
- Your files: `%LOCALAPPDATA%\creative-island` (`widgets.json`, `teleprompter.json`, `stage.json`).

**How to report**: the number, what you saw, Windows 10 or 11, how many screens and their scale (100 %, 150 %...). A photo or
recording helps. `ok` is enough when it works.

## 1. Widgets: the windows (07-01)

| # | Do this | This should happen | Result |
|---|---|---|---|
| 1.1 | Settings, Widgets: add a clock | It appears at the top right of the main screen, below all windows | |
| 1.2 | Drag another window over it, then click the widget's visible part | The other window stays on top and keeps the keyboard | |
| 1.3 | Press Win+D, look, press it again. Then click the far right end of the task bar twice | The widget stays in sight on the desktop; afterwards your windows are back on top of it | |
| 1.4 | Alt+Tab and the task bar | No widget in either | |
| 1.5 | Drag it to the edge, and beside a second widget | It snaps, with the same gap everywhere; two never overlap | |
| 1.6 | Drag the right lower corner | It goes through its sizes without flicker | |
| 1.7 | Right-click it | A menu with sizes, "Add widget…" and "Remove"; a click elsewhere closes it | |
| 1.8 | Task Manager: restart "Windows Explorer" | The widgets are still there, or again, and still below windows | |
| 1.9 | Quit, start again. Then sign out and in | Each is in the same place | |
| 1.10 | Change the scale of the screen (100 to 150 %) and back | Sharp, right size, same distance to its corner | |
| 1.11 | *Two screens:* drag one to the other screen (best with another scale) | It follows the pointer and is sharp there | |
| 1.12 | *Two screens:* unplug that screen, plug it in | It is gone, then back in its place. Settings offers "Bring here" meanwhile | |
| 1.13 | *Touch:* drag; hold still for the menu | As with the mouse | |

## 2. Widgets: the 15 kinds (07-02)

| # | Do this | This should happen | Result |
|---|---|---|---|
| 2.1 | Add each kind once, look at each size | Nothing is cut off; the numbers are the same as in the notch | |
| 2.2 | Notes: click, type several lines, also with an emoji (Win+.) and, if you use one, an input method. Esc | The text is there, also after a restart. The keyboard goes back to the window you used before | |
| 2.3 | Photo: click, choose a photo from a phone | It fills the widget, the right way up | |
| 2.4 | Water +, a task's circle, music buttons | They work, and the notch shows the same | |
| 2.5 | Shortcuts, with programs pinned to the Dock | It shows their icons, and a click starts them | |
| 2.6 | Battery and System | Right numbers (a PC without a battery says so) | |
| 2.7 | Glass on and off (Settings, Widgets); then change the wallpaper | Your wallpaper shines through, blurred; it follows the new one | |
| 2.8 | Light and dark theme; Arabic, if you like | Readable | |

## 3. Standby (07-03)

| # | Do this | This should happen | Result |
|---|---|---|---|
| 3.1 | Tray, Standby | The whole screen is dark with time, date, weather and prayer (if you set a place). No task bar, no pointer | |
| 3.2 | Bump the table | It stays | |
| 3.3 | End it: move the mouse; a key; a left click; a **right click**; a finger | Each ends it. The click does nothing in the window below | |
| 3.4 | Volume keys and play/pause | They work, and Standby stays | |
| 3.5 | Play a song with lyrics turned on (Settings, Music). Try the three styles in Settings, Stage and Standby | The words come in time; movement is smooth | |
| 3.6 | Leave it alone longer than your screen's timeout | The screen turns off or locks as always | |
| 3.7 | Win+L during Standby, then sign in | The lock screen is normal; no black window is left | |
| 3.8 | *Two screens:* open it with the pointer on the second | It is on that screen, in full | |

## 4. Teleprompter (07-03)

| # | Do this | This should happen | Result |
|---|---|---|---|
| 4.1 | Tray, Teleprompter; paste a long text; play | It scrolls evenly | |
| 4.2 | Space, Up, Down, +, -, Left, Right, Home, wheel | Pause; faster, slower; larger, smaller; forth and back | |
| 4.3 | Click into another window while it runs | It goes on, on top, and the other window has the keyboard | |
| 4.4 | Drag it; close with Esc; open it again | Same place, text, speed and size | |
| 4.5 | *Two screens with different scale:* drag it across | Right size and sharp on both, no jumping | |

## 5. Stage Manager (07-04): save your work first

Open Explorer (two windows), a browser, Notepad, and Task Manager (that one runs as administrator).

| # | Do this | This should happen | Result |
|---|---|---|---|
| 5.1 | Tray, Stage Manager | One program stays, the others stand at the left with **live** pictures (play a video in one) | |
| 5.2 | Click a stack | It swaps with the one on the screen; its windows are where they were (moved right only if they were below the stacks) | |
| 5.3 | Explorer's stack | Shows it has two windows; both come together | |
| 5.4 | Swap with Alt+Tab, with the task bar, with our Dock | The same | |
| 5.5 | Maximise a window, swap away and back. Then un-maximise it | Maximised again, beside the stacks, not below them; then its old size | |
| 5.6 | Move a window, swap away and back | It is where you put it | |
| 5.7 | Open a new program; close one; minimise one | The new one gets the screen; closed and minimised ones have no stack | |
| 5.8 | A video or game in full screen | The stacks hide, and come back after | |
| 5.9 | Task Manager | It may refuse to move. Nothing else breaks | |
| 5.10 | Turn Stage Manager off | **Every** window is exactly where it was at the start | |
| 5.11 | On again. End `creative-island.exe` in Task Manager, Details: the one that uses more memory | Within some seconds every window is back | |
| 5.12 | On again. End **all** `creative-island.exe` at once: `taskkill /f /im creative-island.exe` | Windows may stay away. Start creative-island: they come back | |
| 5.13 | On again, then Quit from the tray | All back; no `creative-island.exe` is left | |
| 5.14 | On, then restart the PC with it on | Programs open on the screen, not beside it | |
| 5.15 | Dock at the left edge | The stacks are at the right | |
| 5.16 | *Two screens:* use both; also with the second one **below** or at the right of the main one | Windows on the second screen are left alone; none of the waiting ones appears there | |
| 5.17 | *Two screens:* unplug one while it is on | All windows can be reached | |
| 5.18 | Is a window lost? | Alt+Tab to it, then Win+Shift+Left or Win+Up. Please report how it came to that | |

## 6. Everything together

| # | Do this | This should happen | Result |
|---|---|---|---|
| 6.1 | Task Manager, everything on, hands off for a minute | About 1 % CPU or less with nothing moving. Please write down CPU and memory | |
| 6.2 | The same with Stage Manager and a video in a stack | Please write down CPU | |
| 6.3 | Give Standby, Teleprompter and Stage Manager shortcuts in Settings | They open and close them from any program | |
| 6.4 | `creative-island --standby`, `--teleprompter`, `--stage` | The same | |
| 6.5 | Dock, notch, notifications, screenshots | As before | |

## Known, no need to report
- Stage Manager swaps without an animation.
- The teleprompter is visible when you share the whole screen.
- World clock has four fixed cities.
- The Mascot (07-05) is not in here.
