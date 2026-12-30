# Privacy policy

*Last changed: 29 December 2026. It is about the program creative-island, from version 0.1.0 on.*

**In short:** creative-island has no account, no advertising, no analytics and no tracking, and its makers run no
server. What you write in it stays on your computer. A few features ask other services on the internet; this page says
which, what they get, and how to turn each off.

## What the makers of creative-island get

Nothing. The program sends us no data, no usage figures and no crash reports. We could not tell that you use it.

We only see what you write to us yourself, on [GitHub](https://github.com/Behind-mask/creative-island/issues).
Those pages are public, and [GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)
holds there.

## Cookies

The program sets none and stores none. The page your phone shows for **Phone** sets none, either, and loads nothing
from anywhere else. When you open a website from the program, it opens in your browser, and that site's own rules hold.

## What goes to other services

Your computer asks these services directly. Like every website, each of them sees your internet address. What they do
with it is in their own privacy policies.

### Without being asked

| Service | What it gets | When | Turn it off |
|---|---|---|---|
| GitHub | the name "creative-island" and nothing about you | once a day at most, to look for a newer version | **Settings → About → Look for updates once a day** |

### Only after you turned it on, or did something that needs it

| Service | What it gets | When |
|---|---|---|
| [Open-Meteo](https://open-meteo.com/en/terms#privacy) | the name of the city you search for; later the place of your city, rounded to about a kilometre | when you search for a city; while the weather is shown, every 30 minutes at most |
| [BigDataCloud](https://www.bigdatacloud.com) | your internet address, from which it guesses the city, and your language | when you press **Find my city** |
| [myQuran](https://api.myquran.com) | which regency | for prayer times in Indonesia |
| [e-Solat](https://www.e-solat.gov.my) (JAKIM) | which zone | for prayer times in Malaysia |
| [Frankfurter](https://frankfurter.dev) | nothing but the question for today's exchange rates | with a currency widget, or when you search for an amount of money |
| [LRCLIB](https://lrclib.net) | title, artist and length of the song that plays | only with **Show lyrics**, which is off at first: once for a song, while the Music page or Standby is open. With **Lyrics in the closed pill**, also off at first, for every song that plays |
| Google Gemini, OpenAI, Anthropic (Claude) or OpenRouter: the one you choose | your question, your own key, the date and time with your time zone, your language, and up to six earlier questions and answers of the same conversation | only when you ask something in **Ask** that the program can't answer itself |
| The server of a calendar | the link you entered | every 15 minutes, for each calendar link you added |
| The server that has a song's cover | the address of the picture, which your music player names | on Linux, when a song with such a cover plays |
| The server of an add-on | what you write and press on its page (also a task of yours, if you send it there), your options there, the app's language, and its key | only once you pasted a link to one: about once a minute, and when you use it. **Remove** in **Settings → Pages → Add-on** ends that |
| Microsoft | what you say | on Windows, when you press the microphone to speak an entry. Windows' own speech recognition does this; its settings are under *Privacy & security → Speech* |

Google (search and translation) and Bing (speed test) open in your browser, with the text you chose, only when you click that.

Connections to these services are encrypted. The exceptions are calendar links and covers whose own address begins with `http://`.

## What stays on your computer

| What | Where | For how long |
|---|---|---|
| Settings, with your calendar links, short words for Search, and the commands an AI agent may always run | the settings file | until you change them |
| Tasks, water, your note, notes in widgets, cities, money, prayer times, the teleprompter's text, the list of files on the shelf, imported calendars | the data folder | until you delete them; finished tasks go after 30 days, water after 400 days |
| The last forecast for your cities | the data folder | seven days |
| What you opened with Search (not what you typed) | `search.json` in the data folder | until you press the button for it in **Settings → Search**; can be turned off |
| Where the window of each program pinned to the Dock was the last time (four numbers, Windows only), so that it can grow out of its icon | `dock-places.json` in the data folder | until you unpin the program |
| Keys for Ask | your system's key store | until you remove them in **Settings → Ask** |
| The key of an add-on | your system's key store | until you remove it in **Settings → Pages** |
| Voice memos and screenshots | your music and pictures folders | until you delete them |
| Favourites of the clipboard history: only what you gave a star | `clips.json` and the folder `clips` in the data folder | until you take the star away |
| The rest of the clipboard history (off at first), notifications, Ask's conversations, what AI agents do (off at first) | in memory only | gone when the program quits |

The folders: settings are in `%APPDATA%\creative-island` (Windows) or `~/.config/creative-island` (Linux), data in
`%LOCALAPPDATA%\creative-island` or `~/.local/share/creative-island`.

These files are not encrypted. Whoever can use your account on the computer can read them.

**To delete everything:** remove the keys in **Settings → Ask** and the add-on in **Settings → Pages**, turn off **Start at login**, quit the program and
delete the two folders.

## Camera, microphone, screen and notifications

- The **camera** is on only while the Mirror page is open. Its picture is neither saved nor sent.
- The **microphone** records only while a voice memo runs, into a file on your computer, or while you speak an entry (see above).
- **Who uses the camera or the microphone** is read from your system (off in the Settings), shown, and not kept. Nothing is listened to or seen for that.
- **Screenshots** are taken when you ask for one. Text in them is read on your computer. On Windows the pill also shows those that
  Windows takes (off in the Settings): one that you have only copied has a file in the temporary folder, for an hour at most or
  until the next start.
- **Notifications** of other programs are shown, and listed until you clear them. The names of programs you mute are in the settings file. On Windows that is the system's own list; on Linux it is in
  memory only. The app writes none of it down.
- What **password managers** mark as secret is left out of the clipboard history.

## Files to and from your phone

They go straight from one device to the other in your own network, not over the internet and not through a server. Their
names and contents are **encrypted** with a key that is made anew each time and is only in the code you scan (and in the link,
if you copy it): whoever listens in the network can't read them. The page your phone opens comes from your computer over plain
HTTP, though, so someone who can *change* what goes through the network could give your phone another page: use it in a network
you trust. It is open only while its page is, for ten minutes at most, and only for whoever has the code.

## Your rights

Many laws, such as the GDPR in Europe, let you see, correct, take along or delete what others have about you. We have
nothing about you, and what the program keeps is in your own hands: the files above are plain text, and you can read,
copy, change and delete them. For what one of the services above has, ask that service.

## Children

The program is not made for children in particular, and we knowingly get no data from anyone, children included.
The services for **Ask** have their own minimum ages.

## Changes and questions

When the program begins to send something else, this page changes with it; all earlier versions are in
[its history](https://github.com/Behind-mask/creative-island/commits/main/PRIVACY.md). Questions:
[open an issue](https://github.com/Behind-mask/creative-island/issues), but don't write anything private there, because everyone can read it.
