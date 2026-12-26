# Accessibility

*Last changed: 26 December 2026.*

We want everyone to be able to use creative-island. It is **not there yet**: above all, it does not work with screen
readers. This page says what works and what doesn't. We measure against
[WCAG 2.2](https://www.w3.org/TR/WCAG22/), level AA, as far as it fits a desktop program. Nobody from outside has tested it.

## What works

- **Contrast**: text has at least 4.5 to 1 in the dark and in the light theme, and icons and switches at least 3 to 1. A test
  checks the colours of the pages and the Settings each time the program is built.
- **Size**: the notch can be 80 to 160 % of its size (**Settings → Appearance**), and everything follows the system's scale.
- **Settings by keyboard**: **Tab** and **Shift+Tab** go through all controls, with a line around the one in use; **Enter**
  or **Space** presses it; **Ctrl+Tab** goes to the next section; on **Pages**, **Alt+Up** and **Alt+Down** move a page.
- **Search by keyboard**, all of it. Shortcuts for the rest can be chosen in **Settings → Shortcuts**.
- **Opening by click** instead of by resting the pointer: **Settings → Appearance**.
- **The page on the phone** has names for all its controls, tells screen readers what happens, and works with a keyboard.
- **Seven languages**, Arabic from right to left.

## What doesn't work yet

- **Screen readers** (Narrator, NVDA, Orca) can't read the program's windows: it draws them itself and does not yet tell the
  system what is in them.
- **The pages of the notch, the Dock and the widgets** need a pointer or a finger for most of their buttons.
- **On glass**, over your wallpaper, contrast depends on the picture. **Glass** can be turned off in the Settings.
- **Animations** can't all be turned off, and the system's setting for fewer of them is not followed everywhere.
- **Arabic** is written from right to left, but the layout stays as it is.

## Tell us

Is something in your way? [Open an issue](https://github.com/Behind-mask/creative-island/issues) and say what you wanted to
do, and which system and assistive program you use.
