# Add-ons

An add-on is a web service of your own that shows something in Creative Island: a page with lists, fields and buttons,
a task that runs, and reminders. It is not a program on your computer. The app asks the service what to show, draws it
with its own controls, and tells it which button was pressed. There is none until you connect one.

## Connect one

Copy the link you were given, such as `https://example.org/notch#key`, and click **Paste link** in
**Settings → Pages → Add-on**. **Remove** there forgets the link and the key.

The part after `#` is the key. It is kept in the system's key store and sent only to the address in front of it. The address
has to begin with `https://`; `http://localhost:` and `http://127.0.0.1:` work, too, for those who write an add-on. There can be
one add-on at a time.

- **Name** there gives its page another name than its own.
- When it has many pages, the first few are in front and **…** shows them all; the pin there says which ones are in front.
- What you write stays until it is sent, also when you go to another page, but not when the app quits.
- **Save by itself** in the settings sends a page 1.5 seconds after each change and when you go away from it.
  It is off at first, and each page has its own. Turn it on only where sending twice does no harm, not where each time makes
  something new. When the answer looks like that, the app turns it off again.
- On the **Tasks** page each open task gets a small plane: it writes the task on the add-on's page for new tasks, where you look at
  it and send it. What is written there stays: another task comes below it, or, where there is only one line, after that is sent.
  When the page has several boxes, such as for what is done and what is planned, you say which one it is for.
  Nothing goes there by itself, and what is done later is not told.
- With **GitHub repository** in the settings, a number such as `#12` in a list gets a small sign that opens that issue.

## The exchange

About once a minute, when the page is opened and after each click, the app sends a `POST` to the address, with
`Authorization: Bearer <key>`. It does not follow redirects.

```json
{ "v": 1, "page": true, "at": "today", "do": "save", "fields": { "done": "Mowed the lawn", "marks": ["done 2"] },
  "keep": { "tone": "loud" }, "lang": "en" }
```

| Name | What it is |
| --- | --- |
| `page` | Whether someone looks at the page. If not, leave out `at`, `form` and `blocks` |
| `at` | The page of the add-on that is wanted; empty at first |
| `do` | What is to be done, from the button that was pressed, or null |
| `fields` | What is in the page's fields (text), its choices (lists) and `marks` (the chips that are chosen), or null |
| `keep` | The choices with `keep`, for good. The app remembers them, so the service need not |
| `lang` | The language of the app |

The answer is `{ "ok": true, "data": … }`, or `{ "ok": false, "error": { "message": "…" } }`, whose message is shown and which
leaves what was typed as it is. [add-on-sample.json](add-on-sample.json) is a whole `data`:

| Name | What it is |
| --- | --- |
| `name` | The add-on's name. Without one, nothing is shown |
| `tabs` | Its pages: `at`, `label` |
| `at` | The page this is |
| `form` | Any text. While it stays the same, what was typed stays, too |
| `blocks` | What is on the page, from top to bottom; what does not fit comes with the wheel |
| `running` | The task that runs or ran last, or null: `id`, `title`, `sub`, `bar`, `more` (how many others run), `toggle` and `finish` (what to `do` to pause it or go on, and when it is done), `breaks` (it rests in the breaks of a Pomodoro) |
| `notices` | Reminders: `id`, `title`, `text`, up to four `buttons`, `again` (minutes until it comes back; 0: once). One that is no longer in the answer is over |
| `every` | Seconds until the app asks again, from 20 to 3600 |
| `say` | A short message about what was done |

A **bar** is `done` and `all` in seconds and `runs`. The app counts on by itself. The bar turns orange at 80 % and red above 100 %;
without `all` there is only the time.

A **button** has a `label` and maybe an `icon` (`play`, `pause`, `check`, `timer`, `pen`, `link`, `plus` …), `main` (the thing to do next),
and one of these: `do` (with `fields`, the page's fields go along), `at` (another page) or `url` (https only, opens in the browser). `do`: `focus`
begins a Pomodoro for the running task. One with none of them only closes a reminder.

| Block | What is in it |
| --- | --- |
| `title`, `text` | `text`; `warn` for a colour |
| `row` | `title`, `sub`, `warn`, `at` (a click opens that page), `bar`, `buttons` |
| `field` | `id`, `label`, `hint`, `value`, `lines` (more than one: a larger field) |
| `choice` | `id`, `label`, `values` (`value`, `label`), `value` (a list), `many`, `keep` (remember it), `go` (open this page at once) |
| `chips` | `into` (a field's id) and `items`: `label`, `text` (the line it writes there), `mark`, `on` |
| `buttons` | `items` |
| `columns` | `parts`: lists of blocks, side by side |

The app passes over blocks and names it does not know.

## The task that runs

The closed notch shows it for a few seconds when it begins and then every 15 minutes, but never over a meeting, a timer or a full-screen
program. **Settings → Pages → Add-on → Running task in the notch** changes how often, or shows it always or never. It is also on Home as
the tile **Running task** (add it with the pen). **Pomodoro** there begins a cycle with the task's name and starts the task. Pausing one pauses the other, wherever that is
done, and a finished task ends the cycle.
