# Platform differences and known limits

## Windows and Linux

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
- **AI agents**: tried on Linux with Claude Code 2.1.358, against a stand-in for the service; not yet with a running Codex,
  nor on Windows. Only newer versions of Claude Code (2.1.335) say that they were stopped with Esc: with an older one, or one
  installed in another way than by its own installer or the desktop app, the clock goes on for five minutes (fifteen while a
  command runs).
- **Ask on Linux** needs a keyring (GNOME Keyring, KWallet) for the key.
- **Windows' own volume and brightness popup** is kept out of sight, because the pill shows the
  level. This was made for Windows 11; on Windows 10 both show. Turn off **Show volume changes**
  and **Show brightness changes** to have it back; with only one of them off, it comes a moment
  late for that one. If the app is killed instead of quit, start and quit it once to have it back.
- Calendar time zones: IANA names (`Europe/Berlin`) and the common Windows names Outlook uses
  are understood; anything else is taken as your own time zone.
