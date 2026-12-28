//! The notch without a pointer: by keyboard, and with a screen reader.

use super::tests::*;
use super::*;
use crate::model::MediaCmd;

fn key(r: &mut Run, k: NamedKey) -> Option<Outcome> {
    with(r, k, ModifiersState::empty())
}

fn with(r: &mut Run, k: NamedKey, m: ModifiersState) -> Option<Outcome> {
    let what = r.i.key(&Key::Named(k), None, m, &mut NoClip, &mut r.text);
    r.ms(16);
    what
}

/// As the app does for a shortcut.
fn summon(r: &mut Run) {
    r.i.toggle_open();
    r.i.take_keys();
    r.ms(600);
}

fn at(r: &Run) -> Option<String> {
    r.i.at.map(|s| match s.stop.what {
        What::Hit(i) => r.i.hits[i].name(),
        What::Field(i) => format!("field {}", r.i.fields[i].name),
    })
}

/// Tab until this one.
fn tab_to(r: &mut Run, name: &str) {
    for _ in 0..60 {
        key(r, NamedKey::Tab);
        if at(r).as_deref() == Some(name) {
            return;
        }
    }
    panic!("Tab does not get to {name}: {:?}", r.told);
}

fn on(r: &mut Run, p: PageId) {
    r.i.go(p);
    r.ms(600);
}

#[test]
fn only_a_shortcut_gives_it_the_keyboard() {
    let mut r = Run::new(Island::new());
    // by the pointer
    r.open();
    assert!(!r.i.wants_keyboard());
    assert_eq!((key(&mut r, NamedKey::Tab), at(&r)), (None, None), "and it does nothing with keys");
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    assert!(!r.i.expanded);
    // by a click, from the tray, a widget or a pin
    r.i.click(r.i.win.0 / 2.0, 12.0, false);
    assert!(r.i.expanded && !r.i.wants_keyboard());
    r.i.close();
    r.ms(600);
    r.i.show();
    assert!(r.i.expanded && !r.i.wants_keyboard());
    r.i.close();
    r.ms(600);
    r.i.toggle_pin();
    assert!(r.i.expanded && !r.i.wants_keyboard());
    r.i.toggle_pin();
    r.i.close();
    r.ms(600);
    // a message
    // (it goes by the real time, and a busy computer may be ahead of ours)
    r.t = r.t.max(std::time::Instant::now());
    r.i.announce("Hello", "", "", "", &mut r.text);
    r.ms(300);
    assert!(!r.i.wants_keyboard());
    r.ms(4000);
    // the shortcut; and again, to close it
    summon(&mut r);
    assert!(r.i.wants_keyboard() && !r.i.types());
    r.i.toggle_open();
    r.i.take_keys();
    r.ms(600);
    assert!(!r.i.wants_keyboard() && !r.i.keys);
    // Esc closes it and gives the keyboard back; a pinned one stays there
    summon(&mut r);
    key(&mut r, NamedKey::Escape);
    assert!(!r.i.wants_keyboard() && !r.i.expanded);
    r.ms(600);
    r.i.pinned = true;
    summon(&mut r);
    r.i.keys = true;
    key(&mut r, NamedKey::Escape);
    assert!(!r.i.wants_keyboard() && r.i.expanded);
}

#[test]
fn another_window_takes_the_keyboard() {
    let mut r = Run::new(Island::new());
    summon(&mut r);
    r.i.lost_keyboard();
    r.ms(100);
    assert!(r.i.expanded && !r.i.wants_keyboard(), "nobody has used it: they look at it");
    r.i.close();
    r.ms(600);
    summon(&mut r);
    key(&mut r, NamedKey::Tab);
    r.i.lost_keyboard();
    r.ms(600);
    assert!(!r.i.expanded);
}

/// On every page: Tab gets to each control, or to its group; back is the other way round.
#[test]
fn tab_reaches_every_control() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    control_open(&mut r);
    sound(&mut r);
    cities(&mut r);
    for text in ["Buy milk", "Call the bank"] {
        r.i.cx.tasks.save(r.t, r.i.cx.time, None, text, None, None);
    }
    r.i.keys = true;
    for p in r.i.shown.clone() {
        on(&mut r, p);
        let (forth, back) = [false, true].map(|back| {
            let mut seen = Vec::new();
            loop {
                with(&mut r, NamedKey::Tab, if back { ModifiersState::SHIFT } else { ModifiersState::empty() });
                assert_eq!(r.i.page, p);
                let id = r.i.at.expect("somewhere").stop.id;
                if seen.contains(&id) {
                    break;
                }
                seen.push(id);
            }
            r.i.at = None;
            r.i.stop_typing();
            r.draw();
            seen
        }).into();
        let mut turned = back.clone();
        turned.reverse();
        assert_eq!(forth, turned, "{p:?}");
        for s in r.i.stops() {
            let h = match s.what {
                What::Hit(i) => r.i.hits[i].clone(),
                What::Field(_) => {
                    assert!(forth.contains(&s.id));
                    continue;
                }
            };
            let grouped = matches!(h.is, Is::Choice(false) | Is::Tab(false));
            assert!(forth.contains(&s.id) || grouped || h.is == Is::Thing, "{p:?}: {}", h.name());
        }
        // the header comes last
        let last = r.i.stops().into_iter().find(|s| s.id == *forth.last().unwrap()).unwrap();
        assert!(matches!(last.what, What::Hit(i) if i < r.i.head), "{p:?}");
    }
}

#[test]
fn enter_and_space_press() {
    let mut r = Run::new(Island::new());
    r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Buy milk", None, None);
    summon(&mut r);
    on(&mut r, PageId::Tasks);
    tab_to(&mut r, "Buy milk");
    assert!(r.told.contains(&"CheckBox Buy milk [off]".into()), "{:?}", r.told);
    key(&mut r, NamedKey::Space);
    assert_eq!(r.i.cx.tasks.count(r.i.cx.time), (1, 1));
    assert!(r.told.contains(&"CheckBox Buy milk [on]".into()), "{:?}", r.told);
    assert_eq!(at(&r).as_deref(), Some("Buy milk"));
    // a form: its field has the keyboard at once, Tab goes on from there, Esc leaves it
    tab_to(&mut r, "New task");
    key(&mut r, NamedKey::Enter);
    r.ms(100);
    assert!(r.i.types());
    r.type_in("Tea");
    key(&mut r, NamedKey::Tab);
    assert!(!r.i.types() && r.i.wants_keyboard());
    assert_eq!(at(&r).as_deref(), Some("Starts, No time: More"));
    with(&mut r, NamedKey::Tab, ModifiersState::SHIFT);
    assert!(r.i.types());
    tab_to(&mut r, "Save");
    key(&mut r, NamedKey::Enter);
    r.ms(100);
    assert_eq!(r.i.cx.tasks.count(r.i.cx.time), (1, 2));
    assert!(r.i.expanded && r.i.wants_keyboard());
}

#[test]
fn arrows_choose_and_set() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(false)));
    control_open(&mut r);
    r.i.keys = true;
    on(&mut r, PageId::Focus);
    // the length: twelve blocks of five minutes
    tab_to(&mut r, "Length in minutes");
    let was = r.i.cx.timer.minutes;
    key(&mut r, NamedKey::ArrowRight);
    assert_eq!(r.i.cx.timer.minutes, was + 5);
    key(&mut r, NamedKey::ArrowDown);
    key(&mut r, NamedKey::ArrowLeft);
    assert_eq!(r.i.cx.timer.minutes, was - 5);
    assert!(r.told.contains(&format!("Slider Length in minutes [{}]", was - 5)), "{:?}", r.told);
    // the kinds of timer are one stop, the arrows go among them
    tab_to(&mut r, "Timer");
    key(&mut r, NamedKey::ArrowRight);
    assert_eq!((at(&r).as_deref(), r.i.cx.timer.tab), (Some("Pomodoro"), crate::focus::Tab::Timer));
    key(&mut r, NamedKey::Enter);
    assert_eq!(r.i.cx.timer.tab, crate::focus::Tab::Pomodoro);
    // the song: 1/20 on, once it is let go
    on(&mut r, PageId::Music);
    tab_to(&mut r, "Progress");
    let Some(Outcome::Media(MediaCmd::Seek(to))) = key(&mut r, NamedKey::ArrowRight) else { panic!("{:?}", r.told) };
    assert!((to - 77.0).abs() < 1.0, "{to}");
    on(&mut r, PageId::Control);
    tab_to(&mut r, "Volume");
    let Some(Outcome::Volume(v)) = key(&mut r, NamedKey::ArrowUp) else { panic!() };
    assert_eq!(v.level.map(f64::round), Some(45.0));
    assert!(!r.i.holding());
}

#[test]
fn control_tab_turns_the_pages() {
    let mut r = Run::new(Island::new());
    summon(&mut r);
    let was = r.i.page;
    with(&mut r, NamedKey::Tab, ModifiersState::CONTROL);
    assert_ne!(r.i.page, was);
    with(&mut r, NamedKey::Tab, ModifiersState::CONTROL | ModifiersState::SHIFT);
    assert_eq!(r.i.page, was);
    // the pointer that has come and gone does not close it under someone's hands
    r.ms(400);
    key(&mut r, NamedKey::Tab);
    r.point(0.0, 60.0);
    r.ms(100);
    r.i.set_pointer(None, r.t);
    r.ms(2000);
    assert!(r.i.expanded);
}

#[test]
fn messages_are_read_out_and_answered() {
    let mut r = Run::new(Island::new());
    assert!(r.told[1].starts_with("Button Open the notch ("), "with the time: {:?}", r.told);
    r.i.announce("Tea is ready", "Now", "", "", &mut r.text);
    // (by the clock of the test)
    if let Some(e) = &mut r.i.event {
        e.until = r.t + EVENT;
    }
    r.ms(600);
    let live = |r: &mut Run| {
        r.i.touch();
        r.step();
        let mut pm = Pixmap::new(r.i.win.0 as u32, r.i.win.1 as u32).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), true);
        let t = r.i.tree(1.0).unwrap();
        t.nodes.iter().filter(|(_, n)| n.live() == Some(accesskit::Live::Polite)).map(|(_, n)| n.value().or(n.label()).unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(live(&mut r), ["Tea is ready", "Now"]);
    r.ms(5000);
    assert!(live(&mut r).is_empty(), "the clock is no news");
    // a screen reader opens it: then the keyboard is there, too
    let id = access::stops(&[r.i.opener()], &[], 0)[0].id;
    r.i.wish(id, Wish::Press, &mut r.text);
    r.ms(600);
    assert!(r.i.expanded && r.i.wants_keyboard());
    assert_eq!(live(&mut r), [r.i.page.title()]);
    // it presses, sets and types
    on(&mut r, PageId::Focus);
    let find = |r: &Run, name: &str| r.i.stops().into_iter().find(|s| matches!(s.what, What::Hit(i) if r.i.hits[i].name() == name)).unwrap().id;
    let id = find(&r, "Length in minutes");
    r.i.wish(id, Wish::To(45.0), &mut r.text);
    assert_eq!(r.i.cx.timer.minutes, 45);
    r.i.wish(id, Wish::Step(-1), &mut r.text);
    assert_eq!(r.i.cx.timer.minutes, 40);
    on(&mut r, PageId::Tasks);
    let id = find(&r, "New task");
    r.i.wish(id, Wish::Press, &mut r.text);
    r.ms(100);
    let id = r.i.typing_stop().unwrap().id;
    r.i.wish(id, Wish::Write("Tea".into()), &mut r.text);
    assert_eq!(r.i.typing_in().unwrap().text(), "Tea");
}

/// A reminder over the open page: the keys are for its buttons, and then for the page again.
#[test]
fn buttons_of_a_message_by_keyboard() {
    let mut r = Run::new(Island::new());
    summon(&mut r);
    key(&mut r, NamedKey::Tab);
    let was = at(&r);
    let buttons = vec![("First", Action::Dismiss), ("Second", Action::Dismiss)];
    r.i.result((Icon::Bell, None), "Drink", "", buttons, &mut r.text);
    r.ms(600);
    assert_eq!(r.i.mode, Some(Mode::Event));
    key(&mut r, NamedKey::Tab);
    assert!(r.i.at_event.is_some());
    key(&mut r, NamedKey::Enter);
    r.ms(600);
    assert_eq!((r.i.mode, at(&r)), (Some(Mode::Open), was));
}
