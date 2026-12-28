# creative-island

A small black pill at the top centre of your screen, in the spirit of the "island" around a
phone's camera or a MacBook's notch. It stays out of the way and only shows up when something
is going on:

| | |
|---|---|
| **Music and videos** | the cover and little bouncing bars while something plays (Spotify, browsers, VLC…); opened, a turning record or a cassette, the song's words if you like, and a progress bar you can drag |
| **Timer** | a countdown in the pill, a chime when it's done; any length, and you can pause it |
| **Pomodoro** | focus rounds with breaks in between, going on by themselves |
| **Volume and brightness** | a level bar in the pill when you change them |
| **Battery** | the level when you plug in or unplug the charger, and a warning when it runs low |
| **Meetings** | your next meeting from a calendar link: a bar fills up in the ten minutes before it, then a **Join** button for Zoom, Teams, Meet… |
| **Reminders** | to drink water, of a note of your own, of tasks and of prayer times, with buttons to answer them |

Rest the pointer on the pill (or tap it) and it opens on one of its pages. Turn them with the
icons at its top, the arrows or the wheel. On a touch screen, swipe left or right to turn them and up to close:

| | |
|---|---|
| **Home** | a row of widgets you choose, one for every day and one for work (at the top left). The pen lets you drag them, take them out, pull a corner to resize them, and add others from the small pictures below |
| **Music** | what's playing, as a record, a cover or a cassette, with a progress bar to drag |
| **Focus** | a timer, a Pomodoro cycle and a stopwatch; they go on after a restart |
| **Water** | today's glasses, your goal and the last seven days |
| **Shelf** | drop files on the pill and drag them out again later, somewhere else; what you copied lately; files to and from your phone |
| **Tasks** | a to-do list with start and due times, and **Focus** to begin a Pomodoro on one |
| **Calendar** | a month and what is on each day, from calendar links and `.ics` files; how many tasks are due that day, and a click opens them |
| **Prayer** | the next of the five prayers with a countdown, and the day's times |
| **Finance** | what you earned and spent this month; type "coffee 25k" and it's sorted in |
| **Control Center** | Tiles you arrange as you like: Wi-Fi and Bluetooth with what they are connected to, what is playing, the brightness of your screens, the volume, and everything from Windows' quick settings: airplane mode, night light, energy saver, hotspot, dark mode, live captions and more. On Windows **Win+A** opens it. The arrow on the volume opens the outputs and a slider for each program. Open Wi-Fi or Bluetooth to connect to a network, type its password, or connect and pair a device |
| **Reminder** | a note and a picture of your own that come back every so many minutes |
| **Weather** | now and the next days, for your city and up to five more with a star |

The magnifying glass opens **Ask**: sums and small orders ("volume 40") right away, and questions
for Gemini, OpenAI, Claude or OpenRouter with a key of your own.

Move away and it closes again. Everywhere else, clicks go straight through to the windows
underneath.

![The opened pill: a song with its cover, progress bar and keys, the next meeting with a Join button, and four timer lengths](docs/open.png)

![The closed pill while music plays: a small cover at the left, green bars at the right](docs/compact.png)
![The pill after the volume changed: a loudspeaker, a level bar and the number 40](docs/volume.png)
![The pill with a running timer: an alarm clock and six seconds left](docs/timer.png)

It runs on **Windows 10/11** and **Linux** (X11 desktops such as Xfce,
Cinnamon, MATE, KDE on X11; see [Limits](#limits) for Wayland). It's a single small program
(written in Rust) that needs little: see [Memory and processor](#memory-and-processor).

## Install

Download the file for your system from the
[Releases page](https://github.com/Behind-mask/creative-island/releases).

### Windows

1. Download `creative-island-…-windows-x86_64.zip` and unzip it (for example into
   `Documents\creative-island`).
2. Double-click `creative-island.exe`. Windows may say *"Windows protected your PC"*, because
   the program isn't signed by a paid certificate: click **More info → Run anyway**.
3. The pill icon appears in the tray (bottom right; it may be behind the **^** arrow).
   Right-click it and turn on **Settings… → Start at login** to have it start with Windows.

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
   for the icon; the pill works without it). **Start at login** is in its **Settings…**.

It needs a compositor for the see-through corners (Xfce, Cinnamon, KDE and GNOME have one
built in; in Xfce it's *Window Manager Tweaks → Compositor*). For media it uses MPRIS (any
player that shows media controls), for the volume `pactl` (PulseAudio or PipeWire), and `curl`
for calendars, weather and prayer times; all are there on usual desktops. Choosing a picture or a
sound file uses `zenity` or `kdialog`. An own sound for prayers is played by `mpv`, `ffplay`,
`pw-play` or `paplay`, whichever is there (the last two know fewer kinds of files).

### Updates

Once a day at most, creative-island asks GitHub whether there is a newer version, and says so in the
pill. Nothing is downloaded until you click **Update** there or in **Settings → About**. Then the
file must have the checksum GitHub names for it, and the new version must start: if it doesn't, the
old one comes back by itself. Turn off **Look for updates once a day** there and GitHub is only asked
when you click **Check now**.

If the program is in a folder you can't write to (`/usr/bin`, `C:\Program Files`), update it the way
you installed it.

If you start a second copy from another folder, the running one tells you and offers to change over
to it. All copies use the same settings, and an older one keeps those that only a newer one knows.

## Using it

Right-click the tray icon:

- **Open** – the notch, as if you had pointed at the pill.
- **Previous**, **Play** or **Pause**, **Next** – for the music or video that is on.
- **Settings…** – everything else: what the pill shows, timers, calendars, start at login.
- **Finance** – opens that page.
- **Pomodoro** – 25 minutes of focus, a 5-minute break, and so on, with a 15-minute break after
  every fourth round. It chimes and goes on to the next step until you click it again.
- **Keep the notch open**, **Quit**.

### Calendars

Copy your calendar's private iCal link and add it in **Settings → Calendar**:

- *Google Calendar*: Settings → your calendar → *Secret address in iCal format*
- *Outlook / Microsoft 365*: Settings → Calendar → Shared calendars → *Publish a calendar* →
  ICS link
- *Apple iCloud*: Calendar → share icon → *Public Calendar* → copy the `webcal://` link

The link stays on your computer (in the settings file) and is read every 15 minutes.

### Control Center

**Win+A** opens it on Windows, instead of Windows' own quick settings. (**Settings → Shortcuts** turns that off.
In front of a program that runs as administrator, Windows' own still opens.)

- The **pen** at the top arranges the tiles: drag one to another place, pull its corner to resize it, and take it
  out with the minus. What you have taken out, and what is new, is below: click it or drag it in. The check is
  *Done*; the arrow beside it brings the usual tiles back.
- A tile that is on lights up. Most are switches; **Cast**, **Project** and those for sharing, VPN, accessibility,
  colours, camera effects and your phone open what Windows has for that. **Power mode** goes on to the next
  one with each click.
- What a computer doesn't have is left out: mobile data without a SIM card slot, say. On Linux there are
  the tiles for Wi-Fi, Bluetooth, airplane mode, sound, brightness, music, notifications, screenshots, the mirror,
  lock and sleep.
- **Energy saver** is a switch on battery. Plugged in, only Windows itself can turn it on, so its page opens.

### Wi-Fi and Bluetooth

On the Control Center, the sign of **Wi-Fi** or **Bluetooth** switches it; the rest of a wide
tile opens its list: what is connected, what is known, and what else is around.

- **Networks**: a click connects. A new one with a password asks for it right there; the eye shows
  what you type, Enter connects, Esc cancels. The password goes to the system, which keeps it as for
  any other network. This app never keeps it or writes it down.
- **Devices**: **Connect**, **Disconnect** or **Pair**. When a device wants a code, it is asked or
  shown there.
- The app looks for networks and devices only while their list is open.

Windows 11 shows the networks only to programs that may know where the computer is (they give that
away). If it hides them, the page says so and opens the right settings: turn on *Location services*
and *Let desktop apps access your location*.

### Notifications

What other programs tell appears in the pill for a few seconds: one line, or two when it is long.
**Open** goes to the program, a click anywhere else sends it away, and while the pointer is on it, it
stays. Several come one after the other. While a page is open they wait, and over a full-screen
program there are none.

- The **Notifications** tile of the Control Center turns them off and on.
- **Settings → Reminders → Show what they say**: off, the pill only tells who it is from.
- On Windows its own popup is out of sight meanwhile, so each one shows once. All of them stay in the
  notification centre (**Win+N**), and nothing in Windows' settings is changed. A call, an alarm or a
  reminder with buttons still shows there when it stays for more than a few seconds.
- While you keep the notch open with the pin, or a program is full screen, Windows shows them as before;
  also when you turn the pill's notifications off or quit, and after a crash.
- On Linux the desktop's own popup still shows.
- They are only read, never kept, written down or sent anywhere.

### Screenshots

**Ctrl+Alt+P**, or the **Screenshot** tile of the Control Center, freezes the screen the pointer is on: drag an
area, click a window, or take the whole screen (Enter). Esc or a right click calls it off. The picture is
saved in *Pictures → Screenshots* and copied; the pill then offers to open it, to show its folder, or
to read the text in it.

- The text is read on your computer: by Windows itself, or on Linux by `tesseract`, if you install it.
- **Search** and **Translate** open Google in your browser with the text, never with the picture, and only
  when you click them.
- The pill itself is not on the pictures. On Wayland the desktop's own dialog takes them.

### Mirror

The **Mirror** tile of the Control Center shows the camera's picture, mirrored, for a quick look. The camera
is on only while this page is open; its light goes off when you leave. Nothing is saved or sent.
On Linux it needs `ffmpeg`.

### Dock

Turn on **Dock** in the tray menu or in the Settings, and your open programs are at the bottom of the
screen. The icons grow under the pointer; the dots show how many windows a program has, blue for the
one in use.

- **Click** a program to bring it to the front. In front already, it goes on to its next window, or
  puts its only one away.
- **Rest the pointer** on an icon to see its windows, live. Click one to go to it, or the cross to close
  it. A window that was put away shows the program's icon instead. (**Window previews** in the Settings
  turns this off. On Linux this needs a compositor, as most desktops have; without one there are only
  the titles and icons.)
- **Right-click** a program to keep it in the Dock, or to take it out again. A pinned program stays
  when you close it, and a click starts it. The same menu closes all its windows.
- **Drag** an icon to give it another place: a pinned program, one that only runs now, a widget, the Recycle Bin.
  It is still there after a restart, and a program that you close comes back to its place.
- When the window in use reaches the Dock's place, the Dock steps aside. Rest the pointer at the bottom
  edge of the screen to have it back.
- **Groups**: hold an icon over another one for a moment and let go. A click shows what is in the group; pull
  a program off it to take it out, or choose **Take apart** in the group's menu.
- The menu of an icon also has the program's **recent files and tasks**, as the task bar shows them. On Linux,
  VS Code and the editors made from it show their recent folders, those on other computers (SSH) too.
- **Drop files** on an icon to open them with that program. With **Recycle Bin** turned on in the settings, the bin
  is at the end of the Dock until you drag it elsewhere: drop files on it, or click it to see what is in it.
- **Right-click › Add widgets…** opens the gallery. It shows each widget as it will look. Drag one onto the Dock, or
  out onto the desktop: your windows fade while you hold it, so that you see where it lands. Or point at one and
  choose the Dock or the desktop. **Programs** has all that are on this computer, to click or to drag into the Dock.
- **Widgets** in the Dock are live: clock, music with its keys, weather, battery, processor and memory, prayer,
  agenda, tasks, water, sun, notes, microphone and Pomodoro. A click opens a card with more; the microphone is muted
  at once, and the Pomodoro starts, pauses and goes on. Drag one to give it another place, right-click it to open its
  page or to take it out. When there are too many for the screen, the last ones get a small form, as all of them have
  in a Dock at the side. The sun's times are worked out on your computer, from the city you chose.
- **Tools** are widgets too. **Colour picker**: point at anything on the screen and click; its HEX is copied. **Currency**
  with the central banks' rates. **Voice memo** records into *Voice memos* in your music folder (on Linux it needs `parec`
  or `arecord`); click a recording to hear it right there, and again to stop. **Repeat timer** rings every so many minutes until you stop it. **Notes**, and **Wallpaper** to choose
  another picture for the desktop.
- The Dock is a plate of **glass** with your wallpaper behind it. While Windows saves power, or its transparency
  effects are off, it is a plain colour.
- **Icons**: the programs' own, all in the same shape, or your own pictures (.png, .jpg, .webp, .svg) from a
  folder. On Linux a program without a picture of its own gets the one from your icon theme.
- **App animation** (Windows, off unless you turn it on): windows fly into their icon when they are put away, and
  back out of it, as a **card** that grows out of the icon or as a **genie** that pours into it. Also when a swipe
  on the touchpad, Win+D or Alt+Tab brings them back. A Dock that is out of sight comes up for that. Another click
  on the way turns the window around. With the card, a program you **start** grows out of its icon, too, at once and to
  where its window was the last time. When it takes long, or that place is not known, the icon hops until the window
  is there.
- Icons **react**: they go down when you press them, duck when a window sets out, and swell when one lands.
- **Settings…** is in the same menu. There you choose the **icon size**, the **screen edge** (bottom, left or
  right), on **which screens** it is, and when it **hides**: when a window covers it, always, or never. With
  *never* windows leave room for it, and only one that is too large for the rest covers it.
- **Background apps** (in the Settings, off at first; Windows 11) adds a folder with the programs that
  run without a window. A click opens one.
- On Windows the system's own taskbar is hidden meanwhile. It comes back when you turn the Dock off
  or quit, and also after a crash: a second, sleeping `creative-island.exe` sees to that. Without the
  taskbar, the **Windows key** opens Search (or Windows' Start menu, if you turn that off), **Win+A** the quick settings, **Win+N** the
  notifications and **Win+B** the tray icons.
- On Linux it needs X11, and your desktop's own panel stays. A pinned program has a letter instead of
  its icon until it runs, when its picture is not a PNG.

### Top bar

Turn on **Top bar** in the tray menu or under **Settings › Desktop**. At the left it names the program in use; at the
right it shows processor, memory, network speed, connection, battery and the clock. Windows leave room for it, and a
program that fills the whole screen hides it.

- The sign at the left opens the **system menu**: Task Manager, Force quit, Settings, Lock, Sleep, Restart, Shut down
  and Sign out. Force quit and the last three ask first.
- A click on processor, memory or network opens the **Task Manager** (also in the Dock's menu, and by a click on the
  System module's card). On the clock it opens the calendar, on the battery or connection the Control Center.
- On Linux it needs X11, and a task manager of your desktop. Your desktop's own panel at the top would be below or above it.

### Weather and prayer times

Both need your city: search for it, or press **Find my city**. Nothing is asked of any web
service before you do one of the two. After that:

| Service | What it gets | When |
|---|---|---|
| [Open-Meteo](https://open-meteo.com) | the name you search for; your city's place, rounded to about a kilometre | when you search; while Home, Weather or a weather widget is open, at most every 30 minutes |
| [BigDataCloud](https://www.bigdatacloud.com) | only your internet address, as every website does | when you press **Find my city** |
| [myQuran](https://api.myquran.com) (Kemenag) | which regency | for prayer times in Indonesia, about once a month |
| [e-Solat](https://www.e-solat.gov.my) (JAKIM) | which zone | for prayer times in Malaysia, about once a year |
| [Frankfurter](https://frankfurter.dev) | nothing but the question for today's rates | while a currency widget is there, or when you search for an amount of money, at most every six hours |

For other countries there is no official source here: write the five times yourself (the pen on
the page). You can do that in Indonesia and Malaysia, too. In Malaysia the app guesses the zone
from the district; the arrows beside it choose another one of the state.

### Lyrics

Off at first, because the song's name has to leave your computer for them. Turn on
**Settings → Music and sound → Show lyrics**. Then, while the Music page is open:

| Service | What it gets | When |
|---|---|---|
| [LRCLIB](https://lrclib.net) | title, artist and length of the song that plays | once per song |

### Ask

Some things it does by itself, without a key and without the network, in all seven languages:
sums that end in `=` (`12*7=`), `open Spotify`, `volume 40`, `timer 10 minutes`, `pause`, `next`.

Everything else goes to the service you choose in **Settings → Ask**: Google Gemini, OpenAI, Claude or
OpenRouter. You need your own key and the service may charge you. Copy the key and press
**Paste key**; it is kept in your system's key store (Windows Credential Manager, or the
keyring of your desktop), never in the settings file. The service gets your question, today's date and
up to six earlier questions and answers of the same conversation, and nothing before you ask. When an
answer suggests a task or an event, it is only saved when you click it.

### Shelf, clipboard and phone

The shelf remembers where files are; it doesn't copy them. **Clipboard history** is off until you turn it
on. It keeps texts and pictures in memory only, and they are gone when the app quits; what password managers mark as secret
is left out.

**Phone** shows a code to scan with the phone's camera. The phone then sends files to your
*Downloads* folder, or takes those on the shelf when you choose **Send**. Both must be in the same
network. The app only listens there while that page is open, for ten minutes at most, and only the
address in the code works. The connection is not encrypted, so don't use it in a network you don't trust.

### Finance

Everything stays in a file on your computer, and **CSV** saves the list for a spreadsheet. The currency
follows your language unless you choose one. On Windows you can also speak an entry.

### Search

The **Windows key** or **Alt+Space** opens one field for everything (or `creative-island --search`). The Windows key or
Esc closes it.

- **Programs, open windows, Windows' settings, files** and what this app can do. Beginnings and first letters are enough
  ("vsc"), and small typing mistakes are forgiven ("chrme"). What you open often comes first.
- **Answers** while you type: sums (`7*12`), measures (`10 km in mi`), money (`20 usd in eur`), the time elsewhere
  (`tokyo`). Enter copies them. Orders work too: `volume 40`, `timer 10 minutes`.
- `creative-island --start`, which opened the Start menu of older versions, opens Search now.
- Before you type: **All programs** from A to Z (arrow keys, Page Up and Down, or the wheel), the settings, lock, sleep,
  sign out, restart and shut down. The last three ask first.
- The field shows how the chosen name goes on: **→** or **End** takes it.
- The arrow keys choose, **Enter** opens, **Ctrl+Enter** shows a file in its folder. **Tab** or a right click shows what
  else can be done: open as administrator, copy the path, keep in the Dock, put on the shelf, close a window.
- The last two lines search the web in your browser, or ask your assistant. Nothing you type goes there before you
  choose them.
- Files come from the index that Windows keeps: by name, and a moment later by the **words in them**. (On Linux: the
  files used lately.)
- **Space** looks into a file that you chose with the arrow keys: a picture of it, or how its text begins. The arrow keys
  go on to the next one. (While you type, Space is a space; **Tab** › Preview does the same.)
- **Short words**: type `gh = github.com`, and from then on `gh` opens that page. It works with a program (`sp = spotify`)
  and with a text (`adr = 1 Long Road`), which is copied. `{q}` in an address is what you type after the word:
  `w = https://en.wikipedia.org/w/index.php?search={q}`, then `w cats`. **Tab** › *Give it a short word* does it for a
  result. The list is in **Settings › Search**.
- **Tab** › *Uninstall…* on a program (Windows): it says what would go, and asks first. If it is not sure which one that
  is, Windows' own list opens.
- Drag the magnifying glass to move the window; it opens there from then on.
- **Any other shortcut**: click the one in **Settings › Search** and press it. On Windows also those it has for itself
  (Win+Q, Win+S; only Win+L stays with Windows), the Windows key alone, or a single key nobody writes with (F9, Insert,
  Pause). **Settings › Shortcuts** has the same for everything else.
- The Windows key together with another one (Win+D, Win+R …) does what it always did. In a remote desktop or a virtual
  machine the key belongs to the other computer.

**Settings › Search** turns all of it off, or each part: the shortcut, the Windows key, **Win+S** (off at first), files,
the web and assistant lines, and learning what you open. Windows' own Start menu and search are back as soon as their key
is off here, or this app quits.

What you opened, not what you typed, is remembered in `search.json` in the data folder, to put it further up.

### Widgets

Turn on **Widgets** in the tray menu, or drag one there from the gallery (right-click the Dock › **Add widgets…**;
without a Dock: in the Settings under **Widgets**). They lie on the desktop, below all windows. There are clock, date,
month, agenda, world clock, weather, water, prayer times, music, tasks, notes, photo, shortcuts, battery, computer, sun
and the Dock's tools.

- **Drag** a widget to move it, also to another screen. An outline shows where it will be: in line with the
  screen's edges and other widgets, with the same gap everywhere. Hold it over another widget and that one makes way,
  or they change places. A right click meanwhile puts all back.
- **Drag its right lower corner** to change its size. It stays where it is, and its neighbours move aside.
- **Right-click** it for its sizes, to add another one, or to remove it. (With a finger: hold it still.)
- Each keeps its distance from the nearest corner of its screen, also with another resolution or scale. When its
  screen is gone, it waits for it; the Settings can bring it to the main screen.
- **Notes**: click the note and type; Esc or a click elsewhere ends that. **Photo**: click it to choose a picture.
  **Shortcuts** shows the programs you pinned to the Dock.
- Your wallpaper shines through them, blurred. **Glass** in the Settings turns that off.

### Standby

**Standby** in the tray menu (or `--standby`, or a shortcut of your own) fills the screen with the time, the weather,
the next prayer and the music. It is always dark, in the theme you chose. Any key, click or movement ends it. When there are lyrics (see above), they show in one
of three styles, chosen in the Settings under **Stage and Standby**: word by word, as a poster (in another colour for each line in the Colour theme), or as lines. Standby
does not keep the screen awake and has nothing to do with the screen lock.

### Teleprompter

**Teleprompter** in the tray menu opens a small window below the camera. Write or paste your text, then press play:
it scrolls by between the two marks. Space pauses; Up and Down change the speed, + and - the size; Left, Right and the
wheel go back and forth; Esc closes it. Drag it anywhere. It keeps the text, on your computer only. Others see it when
you share or record the whole screen.

### Stage Manager

With **Stage Manager** on, one program at a time has the main screen. The others wait in stacks at the left (at the
right when the Dock is at the left), with live pictures. Click a stack to swap; the Dock, the task bar and Alt+Tab work
as well. Other screens and minimised windows are left alone.

Windows that wait are moved beside the screen. Each one's place is written down before that, and all go back when you
turn it off, when you quit, and also after a crash: a second, sleeping `creative-island` sees to that.

### Settings

**Settings…** opens a window with everything the app can be told: language, theme, how the pill
opens and what it does when nothing is going on, the order of the pages, shortcuts, timers and
calendars. Changes apply at once.

Under **Appearance** you choose one of four themes for the whole app, each dark or light: **Glass** (your wallpaper
shines through, nearly no colour), **Gradient** (smoky grey, the colours behind it flow into each other), **Matte** (plain and solid, one touch of colour) and **Colour** (what matters stands
on a block of colour).

With **Glass** the pill and its pages are clear, too: what is behind them is only a little blurred, and dimmed just as much
as white letters need where it is bright (in the light look: lit as much as dark letters need where it is dark). The pill, the widgets and the Dock bend what is behind them at their edge, as thick
glass does, and so does each tile and button on them; the light comes from the upper left. A light follows the pointer, and
what you press gives way a little. Search, the Settings, the teleprompter and Standby, with more to read on them, are dimmed more. On Linux with a
compositor (Xfce's own will do) you see the windows that are really behind the pill, the Dock, Search, the Settings and the
teleprompter, a few times a second while something changes there; they are only blurred on your screen and kept
nowhere. On Windows, and behind the widgets and Standby, it is the wallpaper. Where nobody can tell what is there, glass
is a plain colour.

**Gradient** sees the same, but so blurred that only colours are left. Its tiles are a pale veil without an edge, and what is
on is white with a coloured sign. White is written on it in the light look, too: that is only a lighter grey.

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
| Linux | `~/.config/creative-island/settings.json` |

```json
{
  "language": "system",
  "show_media": true,
  "music_look": "vinyl",
  "lyrics": false,
  "show_volume": true,
  "show_brightness": true,
  "show_keys": true,
  "show_battery": true,
  "battery_low": 20,
  "show_notifications": true,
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
  "clipboard_history": false,
  "currency": "auto",
  "shortcuts": { "toggle_pin": "Ctrl+Alt+N", "open_notch": "", "ask": "", "capture": "Ctrl+Alt+P", "standby": "", "teleprompter": "", "stage": "", "search": "Alt+Space", "dock": "", "widgets": "" }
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

`style` is the theme of the whole app: `glass`, `gradient`, `matte` or `colour`; anything else is taken as `matte`. `theme` is `dark`, `light` or `system` (as the desktop is). `music_look` is `vinyl` (the cover on
a turning record), `cover` or `cassette`. `lyrics` shows the song's words.

`ask_provider` is `gemini`, `openai`, `claude` or `openrouter`. `ask_models` chooses other models than the
usual ones, for example `{ "claude": "claude-sonnet-5-6" }`. `currency` is `auto` or a code such as `EUR`.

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
keyboard and take it back (see [ACCESSIBILITY.md](ACCESSIBILITY.md)). Leave one empty (`""`) to turn it off. They need Ctrl, Alt or
Super, or an F key.

`battery_low` is the percentage for the low-battery warning, which comes
once more at half of it (0 turns it off). It also holds for a connected Bluetooth mouse, keyboard
or headset, if the device tells how full it is. The `pomodoro_` settings are in minutes, and
`pomodoro_rounds` is how many focus rounds come before the long break.

What you write on the pages (tasks, water, the note, your cities, imported calendars, money, the list of the shelf) is kept in
`~/.local/share/creative-island` (Linux) or `%LOCALAPPDATA%\creative-island` (Windows).

### From scripts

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

## Build it yourself

You need Rust (from [rustup.rs](https://rustup.rs)); then in this folder:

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

Pull requests are not tested or built on GitHub. Pushing a tag such as `v0.1.0` tests and builds
both systems and makes a release with the downloads. Before that, start the same by hand on
`main`: Actions, "build", Run workflow.

## How it works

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
src/ask/          one file per service that answers questions
src/commands.rs, apps.rs   what Ask does by itself
src/transfer.rs, transfer.html   files to and from the phone: a small web server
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

## Limits

What only one of the two systems has:

| | Windows 10/11 | Linux (X11) |
|---|---|---|
| **Control Center** | everything the page describes | Wi-Fi, Bluetooth, airplane mode, brightness, sound, microphone, screenshot, mirror, lock, sleep, and dark mode on Xfce and GNOME (with the light or dark theme of the same family, if it is installed, and Xfce's panels). No hotspot, night light, energy saver, captions, cast or other quick settings |
| **Notifications** | instead of Windows' own popup | as well as the desktop's own popup |
| **Speaking** instead of typing | yes | no: Linux has no such service |
| **Search** | files by name and by their words, Windows' settings, uninstalling | programs, windows and the files used lately |
| **Dock** | hides the task bar; recent files and tasks of a program, background apps, genie effect | the desktop's own panel stays |
| **Caps Lock, Num Lock, keyboard language** in the pill | yes | no |
| **The bars** while music plays | follow the sound | move by themselves |
| **Text in a screenshot** | read by Windows | needs `tesseract` |
| **Mirror** | nothing else needed | needs `ffmpeg` |

What you may look for, and is not there:

- There is no **Start menu** of its own: Search took its place, with all programs, the power keys and the web. It has no
  groups; the Dock has them.
- The **Control Center** has no colour themes of its own; it follows the theme of the app.
- The **Dock's** glass is on or off: how much it blurs and its edge can't be set. There is no icon theme of our own, only the
  programs' icons, the same in one shape, or a folder of yours.
- All **copies** of the program share one settings file, so there are no "newest settings" to take over from another one.
- No **adhan** comes with it: choose a sound file of your own, or the tone.
- **Prayer times** are official for Indonesia and Malaysia only; elsewhere you write them yourself.

And on both, or in detail:

- **Wayland** (GNOME and KDE on Wayland): Wayland doesn't let programs keep a window on top or
  see the pointer, so the app uses XWayland where it's available, which works on most desktops.
  On a pure Wayland session without XWayland it can't stay on top.
- **Brightness** is watched on built-in screens only: monitors on a cable don't report theirs.
  Scripts can show a level with `--level brightness 60`.
- **Control Center**: what a computer doesn't have, or doesn't let us change, is not shown. Monitors
  on a cable can be dimmed on Windows if they speak DDC/CI, not on Linux. Airplane mode switches
  Wi-Fi and Bluetooth off, and on again as they were; Windows' own airplane switch stays as it is.
  Before Wi-Fi goes off while the computer is connected through it, the page asks.
- **Wi-Fi**: company and university networks that need more than a password (a user name, a
  certificate), very old ones (WEP) and hidden ones have to be set up in the system's own settings;
  after that they are in the list. A network is also forgotten there, or its saved password changed.
- **Bluetooth**: Windows lets programs connect and disconnect audio devices only. A mouse, a keyboard
  or a phone connects by itself when you use it, and the list says so. Devices are removed in the
  system's settings.
- **Widgets** and **Stage Manager** on Linux need X11, as the Dock does.
- **Stage Manager** on Linux shows live pictures only with a compositor (most desktops have one). On Xfce a narrow strip
  of bare desktop beside the stacks belongs to the windows that wait: a click there brings one of them. On Windows,
  windows of programs that run as administrator can't be moved, and stay where they are.
- On **Linux** the lists need NetworkManager and BlueZ; without them there are only the switches.
- **Dragging out of the shelf** on Linux works to programs that take XDND drags, as file managers do.
- **Ask on Linux** needs a keyring (GNOME Keyring, KWallet) for the key.
- **Windows' own volume and brightness popup** is kept out of sight, because the pill shows the
  level. This was made for Windows 11; on Windows 10 both show. Turn off **Show volume changes**
  and **Show brightness changes** to have it back; with only one of them off, it comes a moment
  late for that one. If the app is killed instead of quit, start and quit it once to have it back.
- Calendar time zones: IANA names (`Europe/Berlin`) and the common Windows names Outlook uses
  are understood; anything else is taken as your own time zone.

## Trouble?

Start it from a terminal with `CREATIVE_ISLAND_DEBUG=1 creative-island` to see what it does
(how often it wakes up and draws), and any error messages.

## Privacy, terms and licence

- [Privacy policy](PRIVACY.md): no account, no tracking; what goes to which service, and how to turn it off
- [Terms of use](TERMS.md): free, without warranty, and what not to rely on
- [Accessibility](ACCESSIBILITY.md): what works with a keyboard and what doesn't work yet
- [Licences and credits](CREDITS.md): where the data and libraries come from

The licence is MIT: see [LICENSE](LICENSE). This is an independent project, not made or approved by Apple, Microsoft or
any other company named here.
