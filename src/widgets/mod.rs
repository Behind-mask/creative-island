//! Widgets on the desktop: what they are, how large, and which there are. `app/widgets.rs` has their
//! windows.
//!
//! A new kind is a file here and a line in `KINDS`.

pub mod layout;
pub mod menu;

mod clock;
mod computer;
mod date;
mod music;
mod notes;
pub mod photos;
mod prayer;
mod shortcuts;
mod tasks;
mod water;
mod weather;
mod world;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use tiny_skia::Pixmap;

use crate::draw::{Align, Icon, Painter};
use crate::pages::{Action, Cx, PageId};
use crate::ui::textfield::TextField;
use crate::ui::theme::Theme;
use crate::ui::{Hit, Rect, Ui};
use layout::Spot;

/// The corners of its plate (points).
const ROUND: f32 = 22.0;
/// From the plate's edge to what is on it.
const PAD: f32 = 18.0;
/// The height of a line with a time below it (`entry`).
const ENTRY: f32 = 42.0;

/// With the gap between two widgets, two small ones are as wide as a medium one, so that rows line up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Small,
    Medium,
    Tall,
    Large,
}

impl Size {
    #[cfg(test)]
    pub const ALL: [Size; 4] = [Size::Small, Size::Medium, Size::Tall, Size::Large];

    pub fn points(self) -> (f64, f64) {
        const ONE: f64 = 160.0;
        const TWO: f64 = 2.0 * ONE + layout::GAP;
        match self {
            Size::Small => (ONE, ONE),
            Size::Medium => (TWO, ONE),
            Size::Tall => (ONE, TWO),
            Size::Large => (TWO, TWO),
        }
    }

    /// Its name's text.
    pub fn label(self) -> &'static str {
        match self {
            Size::Small => "widgets.small",
            Size::Medium => "widgets.medium",
            Size::Tall => "widgets.tall",
            Size::Large => "widgets.large",
        }
    }
}

/// One of them, on the desktop.
pub trait Widget {
    /// Draw inside `area`, on a plate that is there already.
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect, size: Size);

    /// Something that is different when it has to be drawn again. It is looked at once a second.
    fn looks(&self, cx: &Cx, size: Size) -> String;

    /// The moment (Unix seconds) when it will look different, if that is known: then it is drawn at
    /// once, and not up to a second later.
    fn wake(&self, _cx: &Cx) -> Option<f64> {
        None
    }

    /// Called once a second: see to it that what it shows is not too old.
    fn refresh(&mut self, _cx: &mut Cx) {}

    /// It shows this month's events.
    fn wants_month(&self) -> bool {
        false
    }

    /// It shows the programs that are pinned to the Dock.
    fn wants_pins(&self) -> bool {
        false
    }

    /// It shows a file that someone chooses.
    fn chooses(&self) -> bool {
        false
    }

    /// What is saved with it (`Placed::data`).
    fn set(&mut self, _data: &str) {}

    /// A picture it needs in this size (pixels). Each is asked for once.
    fn wants(&mut self, _size: (u32, u32)) -> Option<PathBuf> {
        None
    }

    /// ... and here it is; None: it can't be read. False: it was not meant for this one.
    fn give(&mut self, _path: &Path, _size: (u32, u32), _picture: &Option<Pixmap>) -> bool {
        false
    }
}

/// What a click does that only the widget's window can.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Open the note, to write.
    Write,
    /// Choose a picture.
    Choose,
    /// The next one in its folder.
    Next,
    /// Start this program.
    Open(String),
}

/// A click beside everything else opens this page, if there is one.
fn link(ui: &mut Ui<Action>, cx: &Cx, r: Rect, page: PageId) {
    if cx.pages.contains(&page) {
        ui.click(r, page.title(), Action::GoTo(page));
    }
}

/// Something with a time: `ENTRY` high.
fn entry(ui: &mut Ui<Action>, x: f32, y: f32, w: f32, what: &str, when: &str) {
    let th = *ui.theme;
    ui.p.round_rect(x, y + 4.0, 3.5, ENTRY - 10.0, 1.7, th.accents.calendar, ui.a);
    ui.label(what, x + 12.0, y + 13.0, 10.5, true, th.text, Some(w - 12.0), Align::Left);
    let size = ui.fitting(when, 9.5, false, w - 13.0).max(6.0);
    ui.label(when, x + 12.0, y + 29.0, size, false, th.dim, Some(w - 12.0), Align::Left);
}

/// Why there is nothing to see.
pub fn nothing(ui: &mut Ui<Action>, r: Rect, icon: Icon, text: &str) {
    let (th, w) = (*ui.theme, r.w - 2.0 * PAD);
    let lines = ui.p.wrapped(text, w, 4, 10.0);
    let y = r.y + r.h / 2.0 - 20.0 - 7.0 * lines.len() as f32;
    ui.p.icon(icon, r.x + r.w / 2.0 - 13.0, y, 26.0, th.dim, ui.a);
    for (i, line) in lines.iter().enumerate() {
        ui.label(line, r.x + r.w / 2.0, y + 42.0 + 17.0 * i as f32, 10.0, false, th.dim, Some(w), Align::Center);
    }
}

/// A widget on its plate at `r` (of `glass`: a picture, and the pixel where its corner is), and under the pointer the handle in its corner, when it `resizes`.
/// Returns what can be clicked.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, th: &Theme, cx: &Cx, w: &mut dyn Widget, r: Rect, size: Size, pointer: Option<(f32, f32)>, resizes: bool, glass: Option<(&Pixmap, (i32, i32))>) -> Vec<Hit<Action>> {
    match glass {
        Some(g) => p.plate_with(r.x, r.y, r.w, r.h, ROUND, g, (th.edge, th.edge_alpha.max(0.16))),
        None => p.plate(r.x, r.y, r.w, r.h, ROUND, (th.bg_top, th.bg_bottom), 0.92, (th.edge, th.edge_alpha)),
    }
    let mut ui = Ui::new(p, th, 1.0, pointer);
    w.draw(&mut ui, cx, r, size);
    if resizes && pointer.is_some() {
        // (along the plate's right lower corner; `arc` counts from the top)
        let (x, y) = (r.x + r.w - ROUND, r.y + r.h - ROUND);
        ui.p.arc(x, y, ROUND - 7.0, 100.0, 70.0, 3.0, th.dim, 0.9);
    }
    ui.hits
}

/// A note while someone writes on it: the text is where it is on the widget.
pub fn write_on(p: &mut Painter, th: &Theme, field: &mut TextField, r: Rect, now: std::time::Instant) {
    p.plate(r.x, r.y, r.w, r.h, ROUND, (th.bg_top, th.bg_bottom), 0.97, (th.accents.control, 0.9));
    let mut ui = Ui::<Action>::new(p, th, 1.0, None);
    field.draw(&mut ui, Rect::new(r.x + PAD - 12.0, r.y + PAD - 7.0, r.w - 2.0 * PAD + 24.0, r.h - 2.0 * PAD + 14.0), now);
}

pub struct Kind {
    /// In the file.
    pub key: &'static str,
    /// Its name's text.
    pub title: &'static str,
    /// In the list of what can be added.
    pub icon: Icon,
    /// The first one is what a new one has.
    pub sizes: &'static [Size],
    pub make: fn() -> Box<dyn Widget>,
}

const S: Size = Size::Small;
const M: Size = Size::Medium;
const T: Size = Size::Tall;
const L: Size = Size::Large;

pub const KINDS: &[Kind] = &[
    Kind { key: "clock", title: "widget.clock", icon: Icon::Alarm, sizes: &[S, M, L], make: || Box::new(clock::Clock) },
    Kind { key: "date", title: "widget.date", icon: Icon::Calendar, sizes: &[S], make: || Box::new(date::Date) },
    Kind { key: "month", title: "widget.month", icon: Icon::Calendar, sizes: &[S, M, L], make: || Box::new(date::Month) },
    Kind { key: "agenda", title: "widget.agenda", icon: Icon::Calendar, sizes: &[M, S, T, L], make: || Box::new(date::Agenda) },
    Kind { key: "world", title: "widget.world", icon: Icon::Location, sizes: &[M, S], make: || Box::new(world::World) },
    Kind { key: "weather", title: "page.weather", icon: Icon::Cloud, sizes: &[S, M, L], make: || Box::new(weather::Weather) },
    Kind { key: "water", title: "page.water", icon: Icon::Drop, sizes: &[S, M], make: || Box::new(water::Water) },
    Kind { key: "prayer", title: "page.prayer", icon: Icon::Moon, sizes: &[S, M, T], make: || Box::new(prayer::Prayer) },
    Kind { key: "music", title: "page.music", icon: Icon::Note, sizes: &[M, S, L], make: || Box::new(music::Music) },
    Kind { key: "tasks", title: "page.tasks", icon: Icon::Check, sizes: &[M, S, T, L], make: || Box::new(tasks::Tasks) },
    Kind { key: "notes", title: "widget.notes", icon: Icon::Pen, sizes: &[S, M, T, L], make: || Box::<notes::Notes>::default() },
    Kind { key: "photos", title: "widget.photos", icon: Icon::Camera, sizes: &[S, M, T, L], make: || Box::<photos::Photos>::default() },
    Kind { key: "shortcuts", title: "widget.shortcuts", icon: Icon::Star(true), sizes: &[M, S, T, L], make: || Box::new(shortcuts::Shortcuts) },
    Kind { key: "battery", title: "home.battery", icon: Icon::Battery(false), sizes: &[S], make: || Box::new(computer::Battery) },
    Kind { key: "system", title: "home.computer", icon: Icon::Computer, sizes: &[M, S], make: || Box::<computer::System>::default() },
];

pub fn kind(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// A widget as it is saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub id: u32,
    /// (as text: one of a newer version stays in the file, and is not shown)
    pub kind: String,
    pub size: Size,
    pub spot: Spot,
    /// What someone wrote on it, or the picture it shows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data: String,
}

/// All of them: `widgets.json` in the data folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub all: Vec<Placed>,
}

impl List {
    pub fn add(&mut self, kind: &str, size: Size, spot: Spot) {
        let id = self.all.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        self.all.push(Placed { id, kind: kind.into(), size, spot, data: String::new() });
    }

    /// Those that this version knows.
    pub fn known(&self) -> impl Iterator<Item = (&Placed, &'static Kind)> {
        self.all.iter().filter_map(|p| Some((p, kind(&p.kind)?)))
    }
}

/// What someone wants from the Settings window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Add(&'static str),
    Remove(u32),
    /// To the main screen: its own is not there.
    Bring(u32),
}

/// A widget in the list there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub id: u32,
    pub title: &'static str,
    pub size: Size,
    /// Which of the screens, counted from 1, when there are several. None: only one.
    pub screen: Option<usize>,
    pub gone: bool,
}

#[cfg(test)]
pub mod tests {
    use std::time::Instant;

    use super::*;
    use crate::store::Store;

    #[test]
    fn rows_line_up() {
        let two = 2.0 * Size::Small.points().0 + layout::GAP;
        assert_eq!((Size::Medium.points().0, Size::Tall.points().1), (two, two));
        for k in KINDS {
            assert!(!k.sizes.is_empty() && kind(k.key).is_some_and(|f| f.title == k.title));
        }
    }

    /// The handle runs along the right lower corner, the one that is dragged.
    #[test]
    fn the_handle_follows_its_corner() {
        let (now, mut text) = (Instant::now(), crate::draw::TextEngine::new());
        let cx = quiet(now, 1_798_230_600.0);
        for size in kind("clock").unwrap().sizes {
            let r = Rect::new(5.0, 5.0, size.points().0 as f32, size.points().1 as f32);
            let mut shot = |pointer| {
                let mut pm = Pixmap::new(r.w as u32 + 10, r.h as u32 + 10).unwrap();
                draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), &cx, (kind("clock").unwrap().make)().as_mut(), r, *size, pointer, true, None);
                pm
            };
            let (with, without) = (shot(Some((6.0, 60.0))), shot(None));
            let (x, y, mut n) = (r.x + r.w - ROUND, r.y + r.h - ROUND, 0);
            for (i, (a, b)) in with.pixels().iter().zip(without.pixels()).enumerate().filter(|(_, (a, b))| a != b) {
                let (dx, dy) = ((i as u32 % with.width()) as f32 + 0.5 - x, (i as u32 / with.width()) as f32 + 0.5 - y);
                assert!(dx > -1.0 && dy > -1.0 && (dx.hypot(dy) - (ROUND - 7.0)).abs() < 3.0, "{size:?}: {dx}, {dy}: {a:?} {b:?}");
                n += 1;
            }
            assert!(n > 30, "{size:?}: {n}");
        }
    }

    /// Something to show on each of them.
    pub fn busy(now: Instant, time: f64) -> Cx {
        use crate::{days, model, prayer, weather};
        let mut cx = Cx::new(now, time);
        cx.pages = vec![PageId::Calendar, PageId::Weather, PageId::Water, PageId::Prayer, PageId::Music, PageId::Tasks, PageId::Shelf, PageId::Control];
        let what = |title: &str, hours: f64, long: f64| model::Meeting { title: title.into(), start: time + hours * 3600.0, end: time + (hours + long) * 3600.0, link: String::new() };
        cx.meetings = vec![what("Stand-up", 0.2, 0.5), what("Review of the plans for the next quarter", 1.2, 1.0), what("Lunch", 3.0, 1.0)];
        let mut all: Vec<_> = cx.meetings.iter().map(|m| model::Event { what: m.clone(), all_day: false }).collect();
        let day = days::plus(days::date(time), 2);
        all.push(model::Event { what: model::Meeting { start: days::at(day, 0), end: days::at(days::plus(day, 1), 0), ..what("Birthday", 0.0, 0.0) }, all_day: true });
        all.extend((3..6).map(|i| model::Event { what: what("Dentist", 24.0 * i as f64, 1.0), all_day: false }));
        (cx.calendar.loaded, cx.calendar.events) = (Some(days::month(days::date(time), 0)), all);
        for (text, due) in [("Reply to client", 2.0), ("Finish the report about the last quarter for everyone", 5.0), ("Buy milk", 30.0), ("Call grandma", 50.0), ("Water the plants", 60.0)] {
            cx.tasks.save(now, time, None, text, None, Some(time + due * 3600.0));
        }
        let first = cx.tasks.list(time)[0].id;
        cx.tasks.set_done(now, time, first, true);
        for _ in 0..4 {
            cx.water.drink(now, time);
        }
        let home = prayer::tests::city("Kuala Terengganu", "", "Terengganu", "MY");
        cx.places.set_home(now, home.clone());
        cx.weather.answer(now, time, &home, Ok(weather::tests::sample(home.day(time))));
        prayer::tests::answered(&mut cx.prayer, now, &home, time, 3);
        let mut art = Pixmap::new(128, 128).unwrap();
        art.fill(tiny_skia::Color::from_rgba8(180, 90, 150, 255));
        cx.media = Some(model::MediaInfo {
            title: "Sunset over the harbour and the hills".into(), artist: "Band".into(), app: "x".into(), playing: true, length: 220.0, position: 70.0, position_at: now, can_next: true, can_prev: false, can_seek: true,
            art: Some(std::sync::Arc::new(art)),
        });
        cx.battery = Some((0.64, true));
        (cx.load.processor, cx.load.memory) = (Some(0.23), Some(0.71));
        cx
    }

    fn quiet(now: Instant, time: f64) -> Cx {
        let mut cx = Cx::new(now, time);
        cx.pages = busy(now, time).pages;
        cx
    }

    /// Nothing is cut off but what someone else wrote.
    #[test]
    fn they_fit_in_every_language() {
        use crate::draw::TextEngine;
        use crate::i18n::{self, Lang};
        let (now, time, mut text) = (Instant::now(), 1_798_230_600.0, TextEngine::new());
        let mut wrong = Vec::new();
        for l in Lang::ALL {
            i18n::choose(l.code());
            for (name, cx) in [("busy", busy(now, time)), ("quiet", quiet(now, time))] {
                for k in KINDS {
                    for size in k.sizes {
                        let r = Rect::new(5.0, 5.0, size.points().0 as f32, size.points().1 as f32);
                        let mut pm = Pixmap::new(r.w as u32 + 10, r.h as u32 + 10).unwrap();
                        text.cut.clear();
                        let hits = draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), &cx, (k.make)().as_mut(), r, *size, None, true, None);
                        text.cut.retain(|c| !["Review of", "Finish the", "Sunset", "Kuala", "Birthday", "Water the", "harbour", "Call grandma"].iter().any(|t| c.starts_with(t)));
                        if !text.cut.is_empty() {
                            wrong.push(format!("{} {} {size:?} {name}: {:?}", l.code(), k.key, text.cut));
                        }
                        for h in hits {
                            let (a, b) = (h.rect, r);
                            assert!(a.x >= b.x && a.y >= b.y && a.x + a.w <= b.x + b.w + 0.1 && a.y + a.h <= b.y + b.h + 0.1, "{} {size:?}: {}", k.key, h.label);
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Each kind in each size, and the menu: UI_GALLERY=/some/folder cargo test widget_gallery -- --ignored
    #[test]
    #[ignore]
    fn widget_gallery() {
        use crate::draw::TextEngine;
        let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) else { return };
        let (now, time, mut text) = (Instant::now(), 1_798_230_600.0, TextEngine::new());
        let save = |pm: &Pixmap, name: String| image::save_buffer(dir.join(name), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        for (look, th) in [("dark", Theme::dark()), ("light", Theme::light())] {
            for scale in [1.0f32, 2.0] {
                for (name, cx) in [("busy", busy(now, time)), ("quiet", quiet(now, time))] {
                    for k in KINDS {
                        for size in k.sizes {
                            let (w, h) = (size.points().0 as f32, size.points().1 as f32);
                            let mut pm = Pixmap::new(((w + 10.0) * scale) as u32, ((h + 10.0) * scale) as u32).unwrap();
                            let pointer = (name == "busy").then_some((20.0, 20.0));
                            // (some wallpaper, for glass)
                            let part = crate::shell::Area { x: 0, y: 0, w: pm.width() as i32, h: pm.height() as i32 };
                            let mut paper = Pixmap::new(pm.width().div_ceil(4), pm.height().div_ceil(4)).unwrap();
                            let wide = paper.width() as usize;
                            for (i, c) in paper.data_mut().chunks_exact_mut(4).enumerate() {
                                c.copy_from_slice(&[(i % wide * 200 / wide) as u8 + 40, 120, 200 - (i / wide * 2).min(150) as u8, 255]);
                            }
                            let (over, share) = crate::glass::tint(&th);
                            let glass = crate::glass::pane(&crate::glass::Behind { part, picture: std::sync::Arc::new(paper) }, over, share);
                            let glass = glass.as_ref().filter(|_| name == "busy").map(|g| (g, (0, 0)));
                            let mut one = (k.make)();
                            if name == "busy" && k.key == "notes" {
                                one.set("Milk, bread, eggs\n\nAsk about the key for the garden house, and when they are back from their holiday\nThursday: pay the rent");
                            }
                            draw(&mut Painter::new(pm.as_mut(), scale, &mut text), &th, &cx, one.as_mut(), Rect::new(5.0, 5.0, w, h), *size, pointer, true, glass);
                            save(&pm, format!("{}-{size:?}-{look}-{scale}-{name}.png", k.key));
                        }
                    }
                }
                let mut m = menu::Menu::new(KINDS[0].sizes, Size::Medium, true, now, &mut text);
                let (w, h) = m.size();
                let mut pm = Pixmap::new((w * scale) as u32, (h * scale) as u32).unwrap();
                m.draw(&mut Painter::new(pm.as_mut(), scale, &mut text), &th);
                m.moved(Some((40.0, 60.0)), now);
                m.draw(&mut Painter::new(pm.as_mut(), scale, &mut text), &th);
                save(&pm, format!("menu-{look}-{scale}.png"));
            }
        }
    }

    #[test]
    fn the_file_keeps_what_it_does_not_know() {
        let dir = std::env::temp_dir().join(format!("creative-island-widgets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = r#"{"version":1,"data":{"all":[
            {"id":4,"kind":"hologram","size":"tall","spot":{"screen":"HDMI-1","right":true,"bottom":false,"dx":16.0,"dy":20.5}},
            {"id":2,"kind":"clock","size":"small","spot":{"screen":"eDP-1"}}]}}"#;
        std::fs::write(dir.join("widgets.json"), text).unwrap();
        let load = || Store::<List>::load_in(&dir, "widgets", 1, |_, v| v);
        let (mut s, fault) = load();
        assert_eq!((fault, s.get().known().count()), (None, 1));
        let spot = Spot { screen: "eDP-1".into(), right: true, bottom: true, dx: 16.0, dy: 100.0 / 3.0 };
        s.change(Instant::now(), |l| l.add("clock", Size::Large, spot.clone()));
        s.save().unwrap();
        let (again, _) = load();
        assert_eq!(again.get(), s.get());
        assert_eq!((again.get().all[0].kind.as_str(), again.get().all[2].id), ("hologram", 5));
        assert_eq!(again.get().all[2].spot, spot);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
