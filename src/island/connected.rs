//! Lyrics, Cassette, Ask, Shelf, Phone transfer and Finance, as the app shows them.

use super::tests::*;
use super::*;
use crate::ask::{tests as asks, Plan, State, Wish};
use crate::finance::{Account, Category, Currency, Entry};
use crate::i18n;
use crate::store::TestDir;
use winit::keyboard::NamedKey;

fn sing(r: &mut Run) {
    r.i.cx.lyrics.on = true;
    r.i.go(PageId::Music);
    r.ms(100);
    r.i.asks();
    let ask = r.i.cx.lyrics_ask.take().expect("the song's words are asked for");
    r.i.cx.lyrics.answer(crate::lyrics::Answer(ask, Ok(Some(crate::lyrics::tests::sample()))));
    r.i.touch();
}

/// Money in and out, today and yesterday.
fn ledger(r: &mut Run) {
    let day = |n| crate::days::key(crate::days::plus(crate::days::date(r.i.cx.time), n));
    let (now, f) = (r.t, &mut r.i.cx.finance);
    f.currency = Currency::from_code("IDR").unwrap();
    for (n, income, amount, category, note) in [
        (-1, true, 12_500_000, Category::Salary, "Salary December"), (-1, false, 1_500_000, Category::Savings, "Holiday"),
        (-1, false, 2_350_000, Category::Home, "Rent"), (0, false, 185_000, Category::Food, "Groceries for the whole week and the guests"),
        (0, false, 25_000, Category::Food, "coffee"),
    ] {
        f.add(now, Entry { day: day(n), income, amount, category, account: Account::Bank, note: note.into(), ..Entry::default() });
    }
}

fn files(r: &mut Run, d: &TestDir) {
    std::fs::create_dir_all(d.0.join("Holiday")).unwrap();
    for (name, n) in [("December report.pdf", 482_133), ("sunset.jpg", 2_400_000), ("song.mp3", 5_100_000), ("notes.txt", 812), ("backup.tar.gz", 91_000), ("gone.docx", 5)] {
        std::fs::File::create(d.0.join(name)).unwrap().set_len(n).unwrap();
        r.i.cx.shelf.add(r.t, &d.0.join(name));
    }
    r.i.cx.shelf.add(r.t, &d.0.join("Holiday"));
    std::fs::remove_file(d.0.join("gone.docx")).unwrap();
    r.t += Duration::from_secs(4);
    r.i.cx.shelf.look(r.t);
    r.i.touch();
}

fn copied(r: &mut Run) {
    r.i.cx.clips.turn(true);
    for s in ["Mind the gap between the train and the platform, please, and hold on", "#ff8800", "let x = map.get(&key)?;\nreturn x;", "https://example.org/a/long/address?with=things", "See you at 10:30"] {
        r.i.cx.clips.add(s.into());
    }
    let mut pm = tiny_skia::Pixmap::new(320, 200).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(40, 120, 200, 255));
    let p = crate::clipboard::Picture::of(pm.encode_png().unwrap()).unwrap();
    r.i.cx.clips.add_picture(std::sync::Arc::new(p));
    r.i.touch();
}

fn key(r: &mut Run, k: NamedKey) -> Option<Outcome> {
    r.i.key(&Key::Named(k), None, ModifiersState::empty(), &mut NoClip, &mut r.text)
}

#[test]
fn the_tape_moves_with_the_song() {
    let mut r = Run::new(Island::new());
    r.i.cx.cassette = true;
    r.open();
    let mut tapes = Vec::new();
    for part in [0.0, 0.5, 1.0] {
        r.i.set_media(Some(MediaInfo { position: 220.0 * part, position_at: r.t, ..media(false) }));
        r.i.go(PageId::Music);
        r.ms(600);
        let pm = r.draw();
        // the tape at 25 points left of the left hub and right of the right one
        let (x0, y0) = ((r.i.win.0 - 690.0) / 2.0 + 44.0 - 8.0, 44.0 + (177.0 - 142.0) / 2.0);
        let cy = y0 + 12.0 + 36.0 + 23.0;
        let brown = |x: f32| {
            let p = pm.pixel((x0 + x) as u32, cy as u32).unwrap();
            p.red() > 50 && p.red() > p.blue() + 10
        };
        tapes.push((brown(111.0 - 40.0 - 25.0), brown(111.0 + 40.0 + 25.0)));
    }
    assert_eq!(tapes, [(true, false), (false, false), (false, true)]);
    let size = r.i.pill_rect().2;
    r.i.set_media(Some(media(true)));
    sing(&mut r);
    r.ms(600);
    assert_eq!((size, r.i.pill_rect().2), (690.0, 805.0), "wider with the words");
}

/// Only what moves is drawn again: that must look like the whole.
#[test]
fn moving_parts_of_music_match_the_whole() {
    // (from there on the tape goes on by a step at different moments)
    for (cassette, from) in [(true, 68.0), (true, 69.65), (true, 73.7), (false, 70.0)] {
        let mut r = Run::new(Island::new());
        r.i.set_media(Some(MediaInfo { position: from, position_at: r.t, ..media(true) }));
        r.i.cx.cassette = cassette;
        r.open();
        sing(&mut r);
        r.ms(800);
        let mut pm = r.draw();
        let mut parts = 0;
        for _ in 0..40 {
            r.t += Duration::from_millis(50);
            if !r.step().redraw {
                continue;
            }
            let part = r.i.only_moving;
            r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
            if part {
                parts += 1;
                let whole = r.draw();
                let off: Vec<u8> = pm.data().iter().zip(whole.data()).map(|(a, b)| a.abs_diff(*b)).filter(|d| *d > 4).collect();
                assert!(off.len() < 400 && off.iter().all(|d| *d < 60), "{cassette} {from}: {} {:?}", off.len(), off.iter().max());
            }
        }
        assert!(parts > 5);
    }
}

#[test]
fn words_are_asked_for_only_on_the_music_page() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.open();
    r.i.go(PageId::Music);
    r.ms(100);
    r.i.asks();
    assert!(r.i.cx.lyrics_ask.is_none(), "off");
    r.i.cx.lyrics.on = true;
    r.i.go(PageId::Water);
    r.ms(100);
    r.i.asks();
    assert!(r.i.cx.lyrics_ask.is_none(), "another page");
    sing(&mut r);
    r.i.asks();
    assert!(r.i.cx.lyrics_ask.is_none(), "once");
}

#[test]
fn ask_opens_types_and_closes() {
    let mut r = Run::new(Island::new());
    r.i.toggle_ask();
    r.ms(800);
    assert_eq!((r.i.page, r.i.wants_keyboard()), (PageId::Ask, true));
    let low = r.i.pill_rect().3;
    assert_eq!(low, 75.0);
    assert!(!r.i.hits.iter().any(|h| h.label == "Home"), "no dots");
    r.type_in("12*7=");
    r.ms(50); // it knows its height once it has drawn itself
    r.ms(600);
    assert_eq!(r.i.pill_rect().3, 120.0);
    assert_eq!(key(&mut r, NamedKey::Enter), None);
    r.ms(50);
    r.ms(600);
    assert!(r.i.cx.talk.answer.contains("84") && r.i.cx.talk.job.is_none(), "no service is asked");
    assert!(r.i.pill_rect().3 > 120.0);
    r.type_in("Why is the sky blue?");
    key(&mut r, NamedKey::Enter);
    assert!(r.i.cx.talk.busy() && r.i.cx.talk.job.is_some());
    asks::answer(&mut r.i.cx.talk, &"Air scatters blue light the most. ".repeat(60));
    r.i.touch();
    r.ms(50);
    r.ms(800);
    let tall = r.i.pill_rect().3;
    assert!((300.0..=430.0).contains(&tall), "{tall}");
    r.i.wheel(3.0, r.t);
    assert_eq!(r.i.page, PageId::Ask, "the wheel moves the answer");
    key(&mut r, NamedKey::Escape);
    assert!(!r.i.expanded && !r.i.wants_keyboard());
    r.ms(1000);
    r.open();
    assert_eq!(r.i.page, PageId::Home, "hovering opens the usual page");
    r.press("Ask");
    r.ms(600);
    r.press("Back");
    assert!(!r.i.expanded);
}

#[test]
fn orders_are_carried_out_here() {
    let mut r = Run::new(Island::new());
    r.i.volume(60.0, false, false);
    r.i.toggle_ask();
    r.ms(800);
    r.type_in("volume 40");
    assert!(matches!(key(&mut r, NamedKey::Enter), Some(Outcome::Volume(crate::volume::Set { level: Some(v), .. })) if v == 40.0));
    r.ms(50);
    r.type_in("timer 10 minutes");
    key(&mut r, NamedKey::Enter);
    assert!(r.i.cx.timer.timer.is_some() && r.i.cx.talk.job.is_none());
}

#[test]
fn a_plan_is_saved_only_by_a_click() {
    let mut r = Run::new(Island::new());
    r.i.toggle_ask();
    r.ms(800);
    let at = r.i.cx.time + 86400.0;
    for event in [false, true] {
        r.i.cx.talk.ask("lunch with Ana tomorrow", Wish::Plan, 0.0);
        r.i.cx.talk.plan = Some(Plan { event, title: "Lunch with Ana".into(), start: Some(at), end: None });
        r.i.cx.talk.state = State::Over(crate::ask::End::Done);
        r.i.touch();
        r.ms(600);
        assert!(r.i.cx.tasks.list(r.i.cx.time).len() == event as usize);
        let out = r.press("Save");
        assert_eq!(matches!(out, Some(Outcome::AddEvent(_))), event);
        r.ms(50);
        assert!(!r.i.hits.iter().any(|h| h.label == "Save"), "once");
    }
}

#[test]
fn a_line_becomes_an_entry() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.cx.finance.currency = Currency::from_code("IDR").unwrap();
    r.i.go(PageId::Finance);
    r.ms(500);
    r.press_nth("Log", 1);
    r.ms(600);
    assert_eq!((r.i.pill_rect().2, r.i.pill_rect().3), (848.0, 446.0));
    r.type_in("coffee");
    key(&mut r, NamedKey::Enter);
    assert!(r.i.cx.finance.is_empty(), "no amount yet");
    r.type_in(" 25k");
    // Tab: the type, the category, the account
    for k in [NamedKey::Tab, NamedKey::Tab, NamedKey::Tab, NamedKey::ArrowRight] {
        key(&mut r, k);
    }
    r.ms(50);
    r.press("Less");
    r.ms(50);
    key(&mut r, NamedKey::Enter);
    let e = r.i.cx.finance.latest()[0].clone();
    assert_eq!((e.amount, e.category, e.account, e.note.as_str()), (25_000, Category::Food, Account::Bank, "coffee"));
    assert_eq!(e.day, crate::days::key(crate::days::plus(crate::days::date(r.i.cx.time), -1)));
    r.ms(600);
    assert_eq!(r.i.pill_rect().2, 690.0, "back to the month");
    r.press_nth("Log", 1);
    r.ms(50);
    r.type_in("tea 5k");
    key(&mut r, NamedKey::Escape);
    assert_eq!((r.i.cx.finance.latest().len(), r.i.expanded), (1, true));
    r.ms(600);
    r.press("coffee");
    r.ms(50);
    r.press("Delete");
    assert!(r.i.cx.finance.is_empty());
}

#[test]
fn files_on_the_shelf() {
    let d = TestDir::new("shelf-page");
    let mut r = Run::new(Island::new());
    let a = d.0.join("a b.txt");
    std::fs::write(&a, "hello").unwrap();
    // held over the closed pill it opens, and waits as long as it takes
    r.i.files_above(true);
    r.ms(3000);
    assert_eq!((r.i.page, r.i.expanded), (PageId::Shelf, true));
    r.i.drop_file(&a);
    r.i.drop_file(&a);
    r.point(0.0, 100.0);
    r.ms(300);
    assert_eq!(r.i.cx.shelf.items.len(), 1);
    // a short pull is a click, a long one takes it along
    let b = r.i.hits.iter().find(|h| h.label == "a b.txt").unwrap().rect;
    let (x, y) = (b.x + 20.0, b.y + 40.0);
    r.i.press(x, y, false, &mut r.text);
    assert_eq!(r.i.pull(x + 3.0, y, &mut r.text), None);
    assert_eq!(r.i.pull(x + 9.0, y + 4.0, &mut r.text), Some(Outcome::DragOut(vec![a.clone()])));
    assert_eq!(r.i.pull(x + 30.0, y, &mut r.text), None, "once");
    assert!(r.i.release(true).0, "letting go is no click");
    assert_eq!(r.press("a b.txt"), Some(Outcome::OpenPath(a.clone())));
    r.i.set_pointer(None, r.t);
    r.ms(1000);
    r.open();
    r.i.go(PageId::Shelf);
    r.ms(300);
    r.press("Remove");
    assert!(r.i.cx.shelf.items.is_empty() && a.exists(), "only the shelf forgets it");
}

#[test]
fn the_clipboard_beside_it() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Shelf);
    r.ms(300);
    r.press("Clipboard");
    r.ms(50);
    assert_eq!(r.press("Turn on"), Some(Outcome::ClipboardHistory(true)));
    copied(&mut r);
    r.ms(50);
    assert!(!r.i.hits.iter().any(|h| h.label == "Turn off"), "that is in the Settings");
    for l in i18n::Lang::ALL {
        i18n::choose(l.code());
        r.i.touch();
        r.ms(50);
        for (_, name) in crate::clipboard::Only::EACH {
            assert!(r.i.hits.iter().any(|h| h.label == i18n::t(name)), "{} {name}", l.code());
        }
    }
    i18n::choose("en");
    r.i.touch();
    r.ms(50);
    // a favourite stays when the others go
    r.press("Add to favourites");
    r.ms(50);
    r.press("Favourites");
    r.ms(50);
    assert!(r.i.hits.iter().filter(|h| h.label == "Remove from favourites").count() == 1);
    r.press("Remove from favourites");
    r.ms(50);
    r.press("Colours");
    r.ms(50);
    assert_eq!(r.press("#ff8800"), Some(Outcome::Copy("#ff8800".into())));
    r.press("All");
    r.ms(50);
    assert!(matches!(r.press("Picture, 320 × 200"), Some(Outcome::CopyPicture(p)) if p.size == (320, 200)));
    r.press("Clear");
    assert!(r.i.cx.clips.items.is_empty());
}

#[test]
fn a_phone_and_the_shelf() {
    let d = TestDir::new("transfer-page");
    let mut r = Run::new(Island::new());
    r.open();
    files(&mut r, &d);
    r.i.go(PageId::Shelf);
    r.ms(300);
    assert_eq!(r.press("Phone"), Some(Outcome::Transfer));
    r.i.cx.transfer = Some(Ok(crate::transfer::tests::session(&d)));
    r.i.touch();
    r.ms(600);
    assert_eq!((r.i.pill_rect().2, r.i.pill_rect().3), (851.0, 460.0));
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert!(r.i.expanded, "it stays while someone reaches for the phone");
    r.press("Send");
    r.ms(50);
    let offer = r.i.cx.transfer.as_ref().unwrap().as_ref().unwrap().status().offer.len();
    assert_eq!(offer, 5, "neither folders nor what is gone");
    assert!(matches!(r.press("Copy link"), Some(Outcome::Copy(u)) if u.starts_with("http://")));
    r.press("Done");
    assert!(r.i.cx.transfer.is_none());
}

/// Every state of these pages, one after the other.
fn tour(r: &mut Run, d: &TestDir, look: &mut dyn FnMut(&mut Run, &str)) {
    let settle = |r: &mut Run| {
        r.ms(50); // (Ask knows its height once it has drawn itself)
        r.ms(500);
    };
    r.i.set_media(Some(media(true)));
    r.i.volume(60.0, false, false);
    r.i.cx.cassette = true;
    r.i.go(PageId::Music);
    settle(r);
    look(r, "cassette");
    r.i.cx.lyrics.on = true;
    settle(r);
    look(r, "cassette-busy");
    sing(r);
    settle(r);
    look(r, "cassette-lyrics");
    r.i.cx.cassette = false;
    settle(r);
    look(r, "vinyl-lyrics");
    r.i.cx.lyrics.on = false;

    r.i.go(PageId::Shelf);
    settle(r);
    look(r, "shelf-empty");
    r.i.cx.dropping = true;
    r.i.touch();
    settle(r);
    look(r, "shelf-drop");
    r.i.cx.dropping = false;
    files(r, d);
    settle(r);
    look(r, "shelf");
    r.press(i18n::t("shelf.clipboard"));
    settle(r);
    look(r, "clip-off");
    r.i.cx.clips.turn(true);
    r.i.touch();
    settle(r);
    look(r, "clip-empty");
    copied(r);
    settle(r);
    look(r, "clip");
    r.i.cx.work = true;
    r.i.go(PageId::Home);
    settle(r);
    look(r, "home-work-clip");
    r.i.cx.work = false;
    r.i.go(PageId::Shelf);
    settle(r);
    r.press(i18n::t("shelf.files"));
    r.i.cx.transfer = Some(Ok(crate::transfer::tests::session(d)));
    r.i.touch();
    settle(r);
    look(r, "transfer");
    r.press(i18n::t("transfer.send"));
    r.i.cx.shelf.clear(r.t);
    settle(r);
    look(r, "transfer-nothing");
    {
        use crate::transfer::{downloads, Moved, Part};
        let m = |p: std::path::PathBuf, part| Moved { name: p.file_name().unwrap().to_string_lossy().into(), path: p, part };
        let mut st = r.i.cx.transfer.as_ref().unwrap().as_ref().unwrap().status();
        st.moved = vec![m(downloads().join("IMG_2041.jpg"), Part::Done), m(d.0.join("December report.pdf"), Part::Done), m(d.0.join("song.mp3"), Part::Failed), m(downloads().join("Video from the beach.mp4"), Part::Moving(0.4))];
    }
    r.i.touch();
    settle(r);
    look(r, "transfer-moving");
    r.i.cx.transfer = Some(Err(i18n::t("transfer.no_network").into()));
    r.i.touch();
    settle(r);
    look(r, "transfer-none");
    r.i.cx.transfer = None;

    r.i.go(PageId::Finance);
    settle(r);
    look(r, "finance-empty");
    ledger(r);
    r.i.touch();
    settle(r);
    look(r, "finance");
    r.press_nth(i18n::t("finance.log"), 1);
    settle(r);
    look(r, "quicklog-empty");
    r.type_in("abc");
    key(r, NamedKey::Enter);
    settle(r);
    look(r, "quicklog-missing");
    r.type_in(" 25k");
    key(r, NamedKey::Tab);
    key(r, NamedKey::Tab);
    settle(r);
    look(r, "quicklog");
    r.press(i18n::t("finance.income"));
    settle(r);
    look(r, "quicklog-income");
    key(r, NamedKey::Escape);

    r.i.go(PageId::Ask);
    settle(r);
    look(r, "ask");
    r.type_in("abc");
    settle(r);
    look(r, "ask-text");
    key(r, NamedKey::Enter);
    settle(r);
    look(r, "ask-busy");
    asks::stream(&mut r.i.cx.talk, "Rayleigh scattering");
    r.i.touch();
    settle(r);
    look(r, "ask-stream");
    asks::answer(&mut r.i.cx.talk, "Sunlight is made of all colours. Air scatters the short waves, which are blue, far more than the long ones.\n\nAt sunset the light goes a longer way through the air: most of the blue is gone by then, and red is left.");
    r.i.touch();
    settle(r);
    look(r, "ask-answer");
    r.i.cx.talk.ask("lunch", Wish::Plan, 0.0);
    r.i.cx.talk.plan = Some(Plan { event: true, title: "Lunch with Ana".into(), start: Some(r.i.cx.time + 80_000.0), end: None });
    r.i.cx.talk.state = State::Over(crate::ask::End::Done);
    r.i.touch();
    settle(r);
    look(r, "ask-plan");
    let name = r.i.cx.talk.provider.name();
    r.i.cx.talk.answered("Why?", Err(i18n::tf("ask.no_key", &[("name", name)])));
    r.i.touch();
    settle(r);
    look(r, "ask-key");
}

/// UI_GALLERY=/some/folder cargo test gallery -- --ignored
#[test]
#[ignore]
fn connected_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    for (tone, theme) in crate::ui::theme::all() {
        let d = TestDir::new(&format!("connected-{tone}"));
        let mut r = Run::new(Island::new());
        r.open();
        r.i.set_theme(theme);
        tour(&mut r, &d, &mut |r, name| {
            let (w, h) = r.i.win;
            let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            pm.save_png(dir.join(format!("new-{name}-{tone}.png"))).unwrap();
        });
    }
}

#[test]
fn they_fit_in_every_language() {
    let mut wrong = Vec::new();
    for l in i18n::Lang::ALL {
        i18n::choose(l.code());
        let d = TestDir::new(&format!("connected-{}", l.code()));
        let mut r = Run::new(Island::new());
        r.open();
        // names and texts of people may be cut, ours not
        let theirs = ["Mind the gap", "https://", "let x", "Groceries", "December", "backup", "sunset", "Rayleigh", "Sunlight", "At sunset", "Salary", "Video"];
        tour(&mut r, &d, &mut |r, name| {
            for c in r.text.cut.drain(..).filter(|c| !theirs.iter().any(|t| c.starts_with(t))) {
                wrong.push(format!("{} {name}: {c}", l.code()));
            }
        });
    }
    i18n::choose("en");
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
