# User guide

How each part of creative-island works. To install it, see the [README](../README.md#installation); for the settings
file and commands for scripts, see [Configuration](CONFIGURATION.md).

- [The notch](#the-notch)
- [The tray menu](#the-tray-menu)
- [Calendars](#calendars)
- [Control Center](#control-center)
- [Wi-Fi and Bluetooth](#wi-fi-and-bluetooth)
- [Notifications](#notifications)
- [Screenshots](#screenshots)
- [Mirror](#mirror)
- [Dock](#dock)
- [Top bar](#top-bar)
- [Weather and prayer times](#weather-and-prayer-times)
- [Lyrics](#lyrics)
- [Ask](#ask)
- [AI agents](#ai-agents)
- [Add-ons](#add-ons)
- [Shelf, clipboard and phone](#shelf-clipboard-and-phone)
- [Finance](#finance)
- [Search](#search)
- [Widgets](#widgets)
- [Standby](#standby)
- [Teleprompter](#teleprompter)
- [Stage Manager](#stage-manager)
- [Appearance and language](#appearance-and-language)

## The notch

Rest the pointer on the pill, or tap it, and it opens on one of its pages. Turn the pages with the icons at the top, the
arrows or the wheel; on a touch screen, swipe left or right, and up to close. Move the pointer away and it closes again.
Everywhere else, clicks go straight through to the windows underneath.

While it is closed, the pill shows:

| | |
|---|---|
| **Music and videos** | the cover and little bouncing bars while something plays (Spotify, browsers, VLC…); opened, a turning record or a cassette, the song's words if you like, and a progress bar you can drag |
| **Timer** | a countdown in the pill, a chime when it's done; any length, and you can pause it |
| **Pomodoro** | focus rounds with breaks in between, going on by themselves |
| **Volume and brightness** | a level bar in the pill when you change them |
| **Battery** | the level when you plug in or unplug the charger, and a warning when it runs low |
| **Meetings** | your next meeting from a calendar link: a bar fills up in the ten minutes before it, then a **Join** button for Zoom, Teams, Meet… |
| **Reminders** | to drink water, of a note of your own, of tasks and of prayer times, with buttons to answer them |

![The closed pill while music plays: a small cover at the left, green bars at the right](compact.png)
![The pill after the volume changed: a loudspeaker, a level bar and the number 40](volume.png)
![The pill with a running timer: an alarm clock and six seconds left](timer.png)

The pages:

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

The magnifying glass opens [Ask](#ask).

## The tray menu

Right-click the tray icon:

- **Open** – the notch, as if you had pointed at the pill.
- **Previous**, **Play** or **Pause**, **Next** – for the music or video that is on.
- **Settings…** – everything else: what the pill shows, timers, calendars, start at login.
- **Finance** – opens that page.
- **Pomodoro** – 25 minutes of focus, a 5-minute break, and so on, with a 15-minute break after
  every fourth round. It chimes and goes on to the next step until you click it again.
- **Keep the notch open**, **Quit**.

## Calendars

Copy your calendar's private iCal link and add it in **Settings → Calendar**:

- *Google Calendar*: Settings → your calendar → *Secret address in iCal format*
- *Outlook / Microsoft 365*: Settings → Calendar → Shared calendars → *Publish a calendar* →
  ICS link
- *Apple iCloud*: Calendar → share icon → *Public Calendar* → copy the `webcal://` link

The link stays on your computer (in the settings file) and is read every 15 minutes.

## Control Center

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

## Wi-Fi and Bluetooth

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

## Notifications

What other programs tell appears in the pill for a few seconds: one line, or two when it is long.
**Open** goes to the program, a click anywhere else sends it away, and while the pointer is on it, it
stays. Several come one after the other. While a page is open they wait, and over a full-screen
program there are none.

- The **Notifications** tile of the Control Center turns them off and on.
- **Settings → Reminders → Show what they say**: off, the pill only tells who it is from.
- The **Notifications page** has a card for each program with the latest it has told. **Win+N** opens it on Windows instead of its
  own notification centre (**Settings → Reminders** gives the key back), and so does `creative-island --notifications`.
  - A click opens the program. Where a program has told more, the click fans its stack out; the arrow folds it again.
  - Pull a card to the left, with the mouse, a finger or two fingers on the touchpad: **Options** and **Clear**. Pulled far, to
    either side, it is cleared, and a stack as a whole.
  - **Options**, or the bell on a card, mutes a program for an hour, for today or for good: the pill does not tell of it then, but it is still listed.
  - Hold a card, or click its arrow, to read a long text. The cross at the bottom clears everything, after a second click.
  - On Windows it is the system's own list: what you clear here is cleared there, too. On Linux it is what has come since the app
    was started.
- On Windows its own popup is out of sight meanwhile, so each one shows once. Nothing in Windows' settings is changed. A call, an alarm or a
  reminder with buttons still shows there when it stays for more than a few seconds.
- While you keep the notch open with the pin, or a program is full screen, Windows shows them as before;
  also when you turn the pill's notifications off or quit, and after a crash.
- On Linux the desktop's own popup still shows.
- They are only read, never written down by this app or sent anywhere.

## Who uses the camera and microphone

When a program begins to use the camera or the microphone, the pill says which one. As long as that lasts, a sign stays in
the pill (a green camera, an orange microphone), also where nothing else is shown at rest, and below an open page. On the slim
pill it is a dot. A program that lets go and takes it again within a minute is not told of twice. **Settings → Reminders** turns
it off. On Linux only programs of your own user can be seen.

## Screenshots

**Ctrl+Alt+P**, or the **Screenshot** tile of the Control Center, freezes the screen the pointer is on: drag an
area, click a window, or take the whole screen (Enter). Esc or a right click calls it off. The picture is
saved in *Pictures → Screenshots* and copied; the pill then shows it. **Drag it** from there into a message, a folder or
any other program, or let the pill read the text in it, show its folder, or open it for **editing**.

- The text is read on your computer: by Windows itself, or on Linux by `tesseract`, if you install it.
- **Search** and **Translate** open Google in your browser with the text, never with the picture, and only
  when you click them.
- On Windows the pill shows **Windows' own** screenshots, too: those of Win+Shift+S and Win+PrtSc. One that was only
  copied can be saved with a click; until then its file is only there for now, and is gone after an hour or at the next
  start. **Settings → Reminders** turns this off.
- The pill itself is not on the pictures. On Wayland the desktop's own dialog takes them.

## Mirror

The **Mirror** tile of the Control Center shows the camera's picture, mirrored, for a quick look. The camera
is on only while this page is open; its light goes off when you leave. Nothing is saved or sent.
On Linux it needs `ffmpeg`.

## Dock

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
- The Dock is a plate of **glass** with your wallpaper behind it. While Windows' transparency effects are
  off, it is a plain colour. Battery saver leaves it as it is, unless you turn *Glass in battery saver* off
  (Settings, below the theme).
- **Icons**: the programs' own, all in the same shape, or your own pictures (.png, .jpg, .webp, .svg) from a
  folder. On Linux a program without a picture of its own gets the one from your icon theme.
- **App animation** (Windows, off unless you turn it on): windows fly into their icon when they are put away, and
  back out of it, as a **card** that grows out of the icon or as a **genie** that pours into it. Also when a swipe
  on the touchpad, Win+D or Alt+Tab brings them back. A Dock that is out of sight comes up for that. Another click
  on the way turns the window around. With the card, a program you **start** grows out of its icon, too, at once and to
  where its window was the last time. When it takes long, or that place is not known, the icon hops until the window
  is there.
- **Leave a program alone**: *Turn its animation off* in the menu of its icon. Windows then animates its windows as
  usual. Games in full screen are left alone by themselves (Windows knows which programs are games).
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

## Top bar

Turn on **Top bar** in the tray menu or under **Settings › Desktop**. At the left it names the program in use; at the
right it shows processor, memory, network speed, connection, battery and the clock. Windows leave room for it, and a
program that fills the whole screen hides it.

- The sign at the left opens the **system menu**: Task Manager, Force quit, Settings, Lock, Sleep, Restart, Shut down
  and Sign out. Force quit and the last three ask first.
- A click on processor, memory or network opens the **Task Manager** (also in the Dock's menu, and by a click on the
  System module's card). On the clock it opens the calendar, on the battery or connection the Control Center.
- On Linux it needs X11, and a task manager of your desktop. Your desktop's own panel at the top would be below or above it.

## Weather and prayer times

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

## Lyrics

Off at first, because the song's name has to leave your computer for them. Turn on
**Settings → Music and sound → Show lyrics**. Then, while the Music page is open:

| Service | What it gets | When |
|---|---|---|
| [LRCLIB](https://lrclib.net) | title, artist and length of the song that plays | once per song |

**Lyrics in the closed pill**, below it, shows the line that is sung beside the cover, also while no page is open; a long
one takes two lines, and on glass the pill has the cover's colours. LRCLIB is then asked once about every song that plays,
not only those you open the Music page for; that can be a video in your browser, too. Nothing is asked while a program
fills the screen. A running timer, a meeting or an AI agent at work comes before the words, and when nothing is sung for a while the
pill is small again. Not every song has words with times: then it stays as it was.

## Ask

Some things it does by itself, without a key and without the network, in all seven languages:
sums that end in `=` (`12*7=`), `open Spotify`, `volume 40`, `timer 10 minutes`, `pause`, `next`.

Everything else goes to the service you choose in **Settings → Ask**: Google Gemini, OpenAI, Claude or
OpenRouter. You need your own key and the service may charge you. Copy the key and press
**Paste key**; it is kept in your system's key store (Windows Credential Manager, or the
keyring of your desktop), never in the settings file. The service gets your question, today's date and
up to six earlier questions and answers of the same conversation, and nothing before you ask. When an
answer suggests a task or an event, it is only saved when you click it.

## AI agents

Follow **Claude Code** and **Codex** without watching them. Off at first: turn them on one by one in
**Settings → Ask → AI agents**.

- **While one works**, the closed pill shows its name and a clock, with an orange line round it. A click opens the page:
  how far it is (read, edit, run, done), the file it is changing with the lines that go and come, and the command that runs.
  Several at once each have a tab. The round arrow shows all its steps instead.
- **When it asks leave** to run a command or change a file, a card shows all of it with **Allow** and **Deny**. **Always allow**
  is about that very command in that very folder, and nothing else; take it back in the same place in the settings.
- **When it is done** after more than ten seconds of work, a message with a blue line says so, and for how long it worked.
- **What that changes**: it adds hooks, which both offer for this, to `~/.claude/settings.json` or `~/.codex/hooks.json`.
  Everything else in the file stays, a copy of how it was is kept beside it (`….before-creative-island`), and turning it off
  takes them out again. Codex wants to know whether you trust them: type `/hooks` there once.
- **What you allow is what you see**: a command that does not fit in the card has to be opened first, characters that can't
  be seen are written out, the page says when there are more lines, and what is too long to show (32 KB) can't be allowed here
  at all. A click within the first 0.6 seconds does not count.
- **Without an answer** within a minute, or when the app is not running, the agent asks you itself, as always. Questions that
  need more than yes or no are answered in the agent.
- **Scripts** that run Claude Code by themselves (`claude -p`) are left alone: they never wait for the notch.
- **Nothing leaves your computer**, and nothing of it is written down but the commands you always allow. Only programs that
  can read your own files can speak to the page.

## Add-ons

An add-on is a web service of someone's own, your company's say, with a page in the notch. There is none at first. Copy the link you
were given and click **Paste link** in **Settings → Pages → Add-on**.

- **Its page** has the lists, fields and buttons that the service sends.
- **Its reminders** come in the closed pill, with their buttons.
- **A task that runs** there comes up in the closed pill for a few seconds, with its name and time: when it begins, and then every
  15 minutes. Choose how often, always or never in **Settings → Pages → Add-on**. On Home (**Running task**, with the pen) you also see
  how much of its estimate is used. **Pomodoro** begins a cycle for it; pausing one pauses the other.

The service gets what you write and press on its page, your options there and the app's language. The key in the link is in the system's key store. Only use links
from people you trust. [How to write one](ADD-ONS.md).

## Shelf, clipboard and phone

The shelf remembers where files are; it doesn't copy them. **Clipboard history** is off until you turn it
on; **Settings → Shelf** turns it off again. It keeps texts and pictures in memory only, and they are gone when the app quits; what password managers mark as secret
is left out.

While it is on, **Win+V** opens it on Windows, instead of Windows' own (**Settings → Shelf** turns that off). On Linux, or
for other keys, choose a shortcut there, or use `creative-island --clipboard`. Type to search, and click something or press
**Enter** to paste it straight into the program you came from; **Shift+Enter** only copies it. **Tab** goes through the kinds
(links, pictures, colours…), the arrow keys through the list, and **Delete** then takes one away.

The **star** (or **Ctrl+D**) makes something a favourite. Favourites stay when you clear the list and when the app quits: they
are the only ones that are written to a file.

**Phone** shows a code to scan with the phone's camera. The phone then sends files to your
*Downloads* folder, or takes those on the shelf when you choose **Send**. Both must be in the same
network. The app only listens there while that page is open, for ten minutes at most.

Names and contents are encrypted with a key that is only in the code (and in the link, if you copy it: give it to nobody
else). So nobody who listens in the network can read them. The phone's page itself comes over plain HTTP, and someone who can
change what goes through the network could change it: in a network you don't trust, better don't use it. The phone puts a file
from the computer together before it saves it; very large ones may be too much for its browser.

## Finance

Everything stays in a file on your computer, and **CSV** saves the list for a spreadsheet. The currency
follows your language unless you choose one. On Windows you can also speak an entry.

## Search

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

## Widgets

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

## Standby

**Standby** in the tray menu (or `--standby`, or a shortcut of your own) fills the screen with the time, the weather,
the next prayer and the music. It is always dark, in the theme you chose. Any key, click or movement ends it. When there are [lyrics](#lyrics), they show in one
of three styles, chosen in the Settings under **Stage and Standby**: word by word, as a poster (in another colour for each line in the Colour theme), or as lines. Standby
does not keep the screen awake and has nothing to do with the screen lock.

## Teleprompter

**Teleprompter** in the tray menu opens a small window below the camera. Write or paste your text, then press play:
it scrolls by between the two marks. Space pauses; Up and Down change the speed, + and - the size; Left, Right and the
wheel go back and forth; Esc closes it. Drag it anywhere. It keeps the text, on your computer only. Others see it when
you share or record the whole screen.

## Stage Manager

With **Stage Manager** on, one program at a time has the main screen. The others wait in stacks at the left (at the
right when the Dock is at the left), with live pictures. Click a stack to swap; the Dock, the task bar and Alt+Tab work
as well. Other screens and minimised windows are left alone.

Windows that wait are moved beside the screen. Each one's place is written down before that, and all go back when you
turn it off, when you quit, and also after a crash: a second, sleeping `creative-island` sees to that.

## Appearance and language

Times are written as your system writes them, "22:39" or "10:39 PM". On Windows that is the *Short time* in Windows' own
regional settings, and a change there shows here within a second. On Linux it is GNOME's switch or your locale, read when
the app starts.

**Settings…** opens a window with everything the app can be told: language, theme, how the pill
opens and what it does when nothing is going on, the order of the pages, shortcuts, timers and
calendars. Changes apply at once.

Under **Appearance** you choose one of four themes for the whole app, each dark or light: **Glass** (your wallpaper
shines through, nearly no colour), **Gradient** (smoky grey, the colours behind it flow into each other), **Matte** (plain and solid, one touch of colour) and **Colour** (what matters stands
on a block of colour).

With **Glass** the pill and its pages are clear, too: what is behind them is only a little blurred, and dimmed just as much
as white letters need where it is bright (in the light look: lit as much as dark letters need where it is dark). The pill, the widgets and the Dock bend what is behind them at their edge, as thick
glass does, and so does each tile and button on them; the light comes from the upper left. A light follows the pointer, and
what you press gives way a little. Search, the Settings, the teleprompter and Standby, with more to read on them, are dimmed more. On Windows, and on Linux with a
compositor (Xfce's own will do), you see the windows that are really behind the pill, the Dock, Search, the Settings and the
teleprompter, once to a few times a second while something changes there; they are only blurred on your screen and kept
nowhere. Behind the widgets and Standby it is the wallpaper. Where nobody can tell what is there, glass
is a plain colour.

**Gradient** sees the same, but so blurred that only colours are left. Its tiles are a pale veil without an edge, and what is
on is white with a coloured sign. White is written on it in the light look, too: that is only a lighter grey.

The app speaks English, Indonesian, Malay, Arabic, Russian, Spanish and Portuguese, and follows
your system's language unless you choose one. Arabic is written from right to left; the layout
stays as it is. *All but the English texts were written by a machine and have not been read by
someone who speaks the language yet: corrections in `src/lang` are welcome.*
