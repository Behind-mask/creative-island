# Accessibility

*Last changed: 27 December 2026.*

We want everyone to be able to use creative-island. It is **not there yet**: the notch, the Settings, the Dock and the
widgets work with a keyboard and tell screen readers what is in them, but other parts don't. This page says what works and what doesn't. We
measure against [WCAG 2.2](https://www.w3.org/TR/WCAG22/), level AA, as far as it fits a desktop program. Nobody from
outside has tested it.

## What works

- **Contrast**: text has at least 4.5 to 1 in the dark and in the light theme, and icons and switches at least 3 to 1. A
  test checks the colours of the pages and the Settings each time the program is built.
- **Size**: the notch can be 80 to 160 % of its size (**Settings → Appearance**), and everything follows the system's
  scale.
- **Settings by keyboard**: **Tab** and **Shift+Tab** go through all controls, with a line around the one in use;
  **Enter** or **Space** presses it; **Ctrl+Tab** goes to the next section; on **Pages**, **Alt+Up** and **Alt+Down**
  move a page.
- **The notch by keyboard**, when a shortcut has opened it: **open the notch** or **Ask** (choose their keys in
  **Settings → Shortcuts**, they have none at first), or **Win+A** on Windows. The one that keeps the notch open leaves
  the keyboard alone. **Tab** and **Shift+Tab** go through the controls of the page and then those above it, with a line
  around the one in use; **Enter** or **Space** presses it; the **arrows** go among choices that belong together, move a
  slider, and scroll a list; **Ctrl+Tab** goes to the next page; **Esc** leaves a form, or closes the notch and gives
  the keyboard back. When the notch opens by itself, by the pointer or by a message, the keyboard stays with the program
  you are in.
- **The Dock by keyboard**, when the shortcut **use the Dock by keyboard** has asked for it (choose its keys in
  **Settings → Shortcuts**, it has none at first). **Tab**, **Shift+Tab** and the **arrows** go through the icons and
  the buttons of its widgets, with a line around the one in use and its name above it; **Enter** or **Space** presses
  it; **Shift+F10** or the menu key opens its menu; the arrow away from the screen's edge shows a program's windows, to
  choose or close one; **Alt** with an arrow moves the icon. In what is open above the Dock (a menu, a folder, a
  widget's card, the gallery of widgets and programs) the same keys work. **Esc** closes that, and then gives the
  keyboard back, as the shortcut does when it is pressed again. A hidden Dock stays for as long as you use it.
- **The widgets by keyboard**, with the shortcut **use the widgets by keyboard** (no keys at first, too). They come above
  the windows for that. **Tab** goes through the buttons of a widget and on to the next widget, the **arrows** also to
  the widget beside it; **Enter** or **Space** presses; **Shift+F10** or the menu key opens the widget's menu (its
  size, its picture, another widget, take it away); **Alt** with an arrow moves the widget; **Esc** gives the keyboard
  back.
- **The keyboard stays with the program you are in** until you press one of these shortcuts, or a screen reader goes to
  the Dock or a widget. The pointer never takes it there, except to write a note.
- **Screen readers in the Settings, the notch, the Dock and the widgets**: every control there has a name, what it is
  (button, switch, check box, choice, tab, slider, text field), its state or value, and can be pressed or set from the
  screen reader; text is typed as usual. The other texts can be read, too. Messages and levels that appear in the notch
  are read out. See below for what was tried.
- **Search by keyboard**, all of it. Shortcuts for the rest can be chosen in **Settings → Shortcuts**.
- **Opening by click** instead of by resting the pointer: **Settings → Appearance**.
- **The page on the phone** has names for all its controls, tells screen readers what happens, and works with a
  keyboard.
- **Seven languages**, Arabic from right to left.

## What doesn't work yet

- **Search, Standby, the teleprompter, Stage Manager, the bar at the top, the window of a note and choosing a part of
  the screen** tell screen readers nothing yet. Stage Manager and the bar at the top also need a pointer.
- **In the Dock**, things can't be dragged by keyboard: files into it, or a widget from the gallery to a place of your
  choice (its button puts it on the desktop, and **Alt** with an arrow moves it on). Icons can't be put into a group.
- **In the notch**, tiles of the Control Center can't be moved, added or resized by keyboard, and files can't be
  dragged. Of a long list, screen readers get only the part that is in view: scroll it with the arrows or **Page Up**
  and **Page Down**.
- **On glass**, over your wallpaper, contrast depends on the picture. **Glass** can be turned off in the Settings.
- **Animations** can't all be turned off, and the system's setting for fewer of them is not followed everywhere.
- **Arabic** is written from right to left, but the layout stays as it is.

## Which screen readers were tried

- **Orca 50.3 on Linux (X11)**: tried on 27 December 2026, by reading what Orca was about to say: the pages Focus and
  Water, the first section of the Settings, and a message. A form was filled in and a task ticked off through the same
  system interface that Orca uses. In the same way, the same day: the icons of the Dock, one of its menus, a widget's
  card, a program's windows and the gallery, and the widgets clock, water and battery with their menu; water was added
  from outside while another program kept the keyboard. The other pages, cards and widgets are covered by tests of what
  is told, not by listening. No one who needs a screen reader every day has tried it yet.
- **Narrator and NVDA on Windows**: **not tried**, and neither are the Dock and the widgets by keyboard there. The
  program tells Windows the same things, through the same library ([AccessKit](https://accesskit.dev/)), but nobody has
  listened to it yet. Please tell us how it goes.

As long as no screen reader runs, none of this is gathered. Being ready for one takes about 1 MB of memory.

## Tell us

Is something in your way? [Open an issue](https://github.com/Behind-mask/creative-island/issues) and say what you wanted
to do, and which system and assistive program you use.
