# Configuration

## Settings file

The window keeps the settings in a small text file, which you can also edit by hand
(**Settings… → About**). The app notices when you save it.

| System | Where |
|---|---|
| Windows | `%APPDATA%\creative-island\settings.json` |
| Linux | `~/.config/creative-island/settings.json` |

```json
{
  "language": "system",
  "show_media": true,
  "music_look": "vinyl",
  "lyrics": false,
  "pill_lyrics": false,
  "show_volume": true,
  "show_brightness": true,
  "show_keys": true,
  "show_battery": true,
  "show_sensors": true,
  "show_screenshots": true,
  "battery_low": 20,
  "show_notifications": true,
  "notifications_win_n": true,
  "notifications_quiet": {},
  "notification_text": true,
  "show_meetings": true,
  "calendars": ["https://calendar.google.com/calendar/ical/…/basic.ics"],
  "idle_style": "clock",
  "idle": {
    "eyes_after": 60, "slim_after": 300, "peek_every": 300, "peek_for": 4,
    "glance_every": 600, "glance_for": 3
  },
  "glances": true,
  "style": "matte",
  "theme": "dark",
  "glass_in_saver": true,
  "top_gap": 0.0,
  "notch_size": 100,
  "widgets": false,
  "widgets_glass": true,
  "stage": false,
  "search": true,
  "search_files": true,
  "search_contents": true,
  "search_outside": true,
  "search_learns": true,
  "search_words": {},
  "search_win": true,
  "search_win_s": false,
  "search_at": [0.5, 0.2],
  "topbar": false,
  "topbar_load": true,
  "standby_lyrics": "kinetic",
  "hide_in_fullscreen": true,
  "timer_sound": true,
  "pomodoro_focus": 25,
  "pomodoro_break": 5,
  "pomodoro_long_break": 15,
  "pomodoro_rounds": 4,
  "water_goal": 2000,
  "water_glass": 200,
  "water_reminders": false,
  "water_every": 60,
  "active_from": 8,
  "active_to": 22,
  "reminder_sound": true,
  "prayer_reminders": true,
  "prayer_before": 0,
  "prayer_sound": "tone",
  "home_layout": "daily",
  "home_daily": [],
  "home_work": [],
  "open_on": "hover",
  "page_order": ["home", "music", "focus", "water", "shelf", "tasks", "calendar", "prayer", "finance", "reminder", "weather"],
  "hidden_pages": [],
  "page_arrows": "sides",
  "page_dots": true,
  "open_last_page": false,
  "ask_provider": "gemini",
  "ask_models": {},
  "add_on": "",
  "add_on_keeps": {},
  "add_on_name": "",
  "add_on_front": [],
  "add_on_saves": [],
  "add_on_repo": "",
  "add_on_tasks": "",
  "add_on_task_shown": "every",
  "add_on_task_every": 15.0,
  "clipboard_history": false,
  "clipboard_win_v": true,
  "currency": "auto",
  "shortcuts": { "toggle_pin": "Ctrl+Alt+N", "open_notch": "", "ask": "", "capture": "Ctrl+Alt+P", "standby": "", "teleprompter": "", "stage": "", "search": "Alt+Space", "clipboard": "", "dock": "", "widgets": "" }
}
```

`language` is `system`, or one of `en`, `id`, `ms`, `ar`, `ru`, `es` and `pt`.

`standby_lyrics` is `kinetic`, `poster` or `stacked`.

`top_gap` is the space in points between the top of the screen and the pill. With 0 it hangs
from the edge, flat at the top; with more it floats as a round pill.

`idle_style` is what you see when nothing is going on: `clock` or `hidden`. The clock makes way
for a pair of eyes, and later for a slim pill that peeks out now and then; `idle` has the times
in seconds. Over a full-screen program the pill is hidden, and with `glances` it shows the time,
the battery or a running timer for a moment every ten minutes (not with `hidden`).

`style` is the theme of the whole app: `glass`, `gradient`, `matte` or `colour`; anything else is taken as `matte`. `theme` is `dark`, `light` or `system` (as the desktop is). `notifications_quiet` has the programs that are muted, by name, and until when (Unix seconds; 0 is for good). `glass_in_saver` keeps `glass` and `gradient` see-through while Windows' battery saver is on; without it they are a plain colour then. `music_look` is `vinyl` (the cover on
a turning record), `cover` or `cassette`. `lyrics` shows the song's words, and
with `pill_lyrics` they are in the closed pill, too.

`ask_provider` is `gemini`, `openai`, `claude` or `openrouter`. `ask_models` chooses other models than the
usual ones, for example `{ "claude": "claude-sonnet-5-6" }`. `currency` is `auto` or a code such as `EUR`.

`add_on` is the address of an add-on, `add_on_keeps` what you chose in it, `add_on_name` what you call it (empty: its own name) and `add_on_front` which of its pages are in front (none: the first few). `add_on_saves` has those that save by themselves, and `add_on_repo` (`owner/name`) is where issue numbers lead. `add_on_tasks` is the page on which new tasks are made. `add_on_task_shown` says when the closed notch shows its running task: `always`, `every` (for a moment, every `add_on_task_every` minutes) or `never`. Connect one in the settings window: its key is in the system's
key store.

`agent_claude` and `agent_codex` tell whether the agents' hooks were added: change them in the settings window, which also
adds and removes them. `agent_sound` is the sound when one is done or asks, and
`agent_always` the commands you always allow: agent, folder and command.

`water_goal` and `water_glass` are in millilitres, `water_every` in minutes. `active_from` and
`active_to` are the hours in which water and your own note may remind you (22.5 is half past
ten in the evening). `prayer_before` reminds so many minutes early as well (0: not);
`prayer_sound` is `tone`, `none` or the path of a sound file. `home_layout` is `daily` or `work`; `home_daily` and `home_work` are the widgets there in their order, as `"music medium"` (empty: the usual ones).

`open_on` is `hover` (rest the pointer on the pill, or click it) or `click`. `page_order` and
`hidden_pages` arrange the pages of the opened notch; `page_arrows` puts the arrows to the other pages
at the `"sides"`, at the `"bottom"` beside the day and time, or leaves them out (`"hidden"`); `page_dots` is the row of page icons at the top; `show_keys` tells of Caps Lock,
Num Lock and another keyboard language (Windows); with `open_last_page` it opens on the
page you used last.

`shortcuts` work in any program: `toggle_pin` keeps the notch open until you press it again,
`open_notch` opens and closes it, `ask` opens Ask, `dock` and `widgets` give the Dock or the widgets the
keyboard and take it back (see [ACCESSIBILITY.md](../ACCESSIBILITY.md)). Leave one empty (`""`) to turn it off. They need Ctrl, Alt or
Super, or an F key.

`battery_low` is the percentage for the low-battery warning, which comes
once more at half of it (0 turns it off). It also holds for a connected Bluetooth mouse, keyboard
or headset, if the device tells how full it is. The `pomodoro_` settings are in minutes, and
`pomodoro_rounds` is how many focus rounds come before the long break.

What you write on the pages (tasks, water, the note, your cities, imported calendars, money, the list of the shelf) is kept in
`~/.local/share/creative-island` (Linux) or `%LOCALAPPDATA%\creative-island` (Windows).

## Commands for scripts

A second copy of the program hands its command to the running one:

```bash
creative-island --timer 5
```

Also `--pause-timer` (again to go on), `--cancel-timer`, `--pomodoro`, `--skip` (to the next
Pomodoro step), `--level volume 40` (or `brightness`), `--announce "Title" "Text"`
(add `--icon wifi` and `--color "#30d158"` for a different icon and colour: `battery`,
`battery-charging`, `bluetooth`, `wifi`, `wifi-off`, `calendar`, `alarm`, `music`),
`--pin` (keep the notch open, or no longer), `--ask`, `--capture`, `--standby`, `--teleprompter`,
`--stage` (Stage Manager on or off), `--search` (Search), `--settings`, `--quit` and `--help`.

Other programs can skip starting a copy: they connect to `127.0.0.1:48651`, send one line of
tab-separated fields (for example `announce`, title, text, icon, colour) and get the line
`creative-island 1` back. [Best of Both Worlds](https://github.com/Behind-mask/best-of-both-worlds)
uses this to show the brightness keys and charger, Bluetooth and Wi-Fi messages in the pill.
