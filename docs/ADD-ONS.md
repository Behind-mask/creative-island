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

Its page has the add-on's own name; **Name** there gives it another one. When it has many pages, a few are in front and **…** shows
them all; the pin there keeps one in front. What you have written stays until it is sent, also when you go to another page, but
not when the app quits.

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
| `tabs` | Its pages: `at`, `label`, `more` (true: it is not needed often, and only behind the **…** button). Without any `more` the first three are in front |
| `at` | The page this is |
| `form` | Any text. While it stays the same, what was typed stays, too |
| `blocks` | What is on the page, from top to bottom; what does not fit comes with the wheel. Any block can have `more`: true; it is then under **More options**, which opens by itself when something was refused |
| `running` | The task that runs or ran last, or null: `id`, `title`, `sub`, `bar`, `more` (how many others run), `toggle` and `finish` (what to `do` to pause it or go on, and when it is done), `breaks` (it rests in the breaks of a Pomodoro) |
| `notices` | Reminders: `id`, `title`, `text`, up to four `buttons`, `again` (minutes until it comes back; 0: once). One that is no longer in the answer is over |
| `every` | Seconds until the app asks again, from 20 to 3600 |
| `say` | A short message about what was done |

A **bar** is `done` and `all` in seconds and `runs`. The app counts on by itself. The bar turns orange at 80 % and red above 100 %;
without `all` there is only the time.

A **button** has a `label` and maybe an `icon` (`play`, `pause`, `check`, `timer`, `pen`, `link`, `plus` …), `main` (the thing to do next),
`auto` (see below), and one of these: `do` (with `fields`, the page's fields go along), `at` (another page) or `url` (https only, opens in the browser). `do`: `focus`
begins a Pomodoro for the running task. One with none of them only closes a reminder.

| Block | What is in it |
| --- | --- |
| `title`, `text` | `text`; `warn` for a colour |
| `row` | `title`, `sub`, `warn`, `at` (a click opens that page), `link` (https only: a small sign behind `sub` that opens it in the browser, such as an issue's page), `bar`, `buttons` |
| `field` | `id`, `label`, `hint`, `value`, `lines` (more than one: a larger field) |
| `choice` | `id`, `label`, `values` (`value`, `label`), `value` (a list), `many`, `keep` (remember it), `go` (open this page at once) |
| `chips` | `into` (a field's id) and `items`: `label`, `text` (the line it writes there), `mark`, `on` |
| `buttons` | `items` |
| `columns` | `parts`: lists of blocks, side by side |

**Saving by itself.** A button with `fields` and `"auto": true` is pressed by the app 1.5 seconds after the last change on the page,
and when someone goes away from it. Only say so if doing it again and again is harmless: it changes what is there, and never makes
something new, such as a task. Without `auto` nothing is sent until someone clicks.

**What is quick.** The app remembers the pages of the add-on while it runs and shows them at once, until the new answer is there. So give
a page the same `at` as in `tabs`, with what is asked of it behind a `?` (`day?when=evening` is the page `day`). When `form` changes, what
the service sends takes the place of what is in the fields, but not of what someone has written and not sent yet.

The app passes over blocks and names it does not know.

## The task that runs

It is in the closed notch while no music plays and nothing more urgent is there, and on Home as the tile **Running task** (add it with
the pen). **Pomodoro** there begins a cycle with the task's name and starts the task. Pausing one pauses the other, wherever that is
done, and a finished task ends the cycle.
