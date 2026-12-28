//! Widgets on the desktop: what they are, how large, and which there are. `app/widgets.rs` has their
//! windows.
//!
//! A new kind is a file here and a line in `KINDS`.

pub mod layout;
pub mod look;
pub mod menu;
pub mod motion;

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

use crate::dock::modules;
use crate::draw::{Align, Icon, Painter, Rgb, TextEngine};
use crate::glass::Sheet;
use crate::pages::{Action, Cx, PageId};
use crate::ui::textfield::TextField;
use crate::ui::theme::{self, Theme};
use crate::ui::{Hit, Rect, Ui};
use layout::Spot;

/// The corners of its plate (points).
const ROUND: f32 = 22.0;
/// The upper part of a large one.
const HALF: f32 = 160.0;
/// The handle in its corner is so far from the edge.
const INSIDE: f32 = 5.0;
/// From one line with a time below it to the next (`entries`), and how high its mark is.
const ENTRY: f32 = 49.0;
const MARK: f32 = 31.0;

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

    /// It covers all of its plate, as a photo does.
    fn fills(&self) -> bool {
        false
    }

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

/// Things with a time, when and what: as many as there is room for above the lower edge of `r`, at
/// most `most`. They begin at the top of these places.
fn entries(ui: &mut Ui<Action>, r: Rect, all: &[(String, String)], most: usize, rgb: Rgb) {
    let on = look::Part::plain(ui, r, rgb);
    let (x, w) = (r.x + look::PAD, r.w - 2.0 * look::PAD);
    if all.is_empty() {
        ui.p.text_block(crate::i18n::t("calendar.nothing"), x, r.y + r.h - look::PAD - MARK - ENTRY * (most - 1) as f32, w, 2, 9.5, false, on.dim, ui.a);
    }
    for (i, (when, what)) in all.iter().take(most).enumerate() {
        let y = r.y + r.h - look::PAD - MARK - ENTRY * (most - 1 - i) as f32;
        ui.p.round_rect(x, y, 3.0, MARK, 1.5, on.mark, ui.a);
        ui.label(what, x + 12.0, y + 7.5, 9.5, false, on.text, Some(w - 12.0), Align::Left);
        let size = ui.fitting(when, 8.5, false, w - 13.0).max(6.0);
        ui.label(when, x + 12.0, y + 24.0, size, false, on.dim, Some(w - 12.0), Align::Left);
    }
}

/// Why there is nothing to see.
pub fn nothing(ui: &mut Ui<Action>, r: Rect, icon: Icon, text: &str) {
    let (dim, x, w) = (ui.theme.dim, r.x + look::PAD, (r.w - 2.0 * look::PAD).min(220.0));
    ui.p.icon(icon, x, r.y + look::PAD, 22.0, dim, ui.a);
    let lines = ui.p.wrapped(text, w, 4, 9.5);
    for (i, line) in lines.iter().rev().enumerate() {
        ui.label(line, x, r.y + r.h - look::LAST - 17.0 * i as f32, 9.5, false, dim, Some(w), Align::Left);
    }
}

/// A widget on its plate at `r` (of `glass`: a picture, and the pixel where its corner is), and under the pointer the handle in its corner, when it `resizes`.
/// Returns what can be clicked.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, th: &Theme, cx: &Cx, w: &mut dyn Widget, r: Rect, size: Size, pointer: Option<(f32, f32)>, resizes: bool, glass: Option<(&Sheet, (i32, i32))>) -> Vec<Hit<Action>> {
    theme::liquid(p, th, (r.x, r.y, r.w, r.h), ROUND, glass);
    let mut ui = Ui::new(p, th, 1.0, pointer);
    w.draw(&mut ui, cx, r, size);
    let hits = ui.hits;
    if resizes && pointer.is_some() {
        handle(p, r, false);
    }
    hits
}

/// The line around what the keyboard is on: a control, or all of the widget.
pub fn draw_keys(p: &mut Painter, th: &Theme, plate: Rect, at: Option<Rect>) {
    match at.filter(|r| *r != plate) {
        Some(r) => crate::ui::access::frame(p, r, th.text),
        // (there is little room around it)
        None => {
            let c = p.against(plate.x + 4.0, plate.y + plate.h / 2.0, th.text);
            p.frame(plate.x + 1.0, plate.y + 1.0, plate.w - 2.0, plate.h - 2.0, ROUND - 1.0, 2.5, c, 1.0);
        }
    }
}

/// Along the plate's right lower corner, light or dark as it is seen on what is there. (`arc` counts
/// from the top.)
fn handle(p: &mut Painter, r: Rect, held: bool) {
    let (x, y, round) = (r.x + r.w - ROUND, r.y + r.h - ROUND, ROUND - INSIDE);
    let px = |v: f32| (v * p.scale) as u32;
    let on = p.pm.as_ref().pixel(px(x + round * 0.7), px(y + round * 0.7)).map_or(0, |c| c.demultiply().green());
    let c = if on > 140 { 0.0 } else { 1.0 };
    p.arc(x, y, round, 100.0, 70.0, if held { 4.0 } else { 3.0 }, (c, c, c), if held { 0.9 } else { 0.6 });
}

/// What is on a widget of this size, without its plate: for while it moves.
pub fn content(text: &mut TextEngine, th: &Theme, cx: &Cx, w: &mut dyn Widget, size: Size, scale: f32) -> Option<Pixmap> {
    let (wide, high) = (size.points().0 as f32, size.points().1 as f32);
    let mut pm = Pixmap::new((wide * scale).round() as u32, (high * scale).round() as u32)?;
    if th.blocks.is_some() {
        // (a block is painted on something solid only)
        pm.fill(tiny_skia::Color::from_rgba(th.bg_top.0, th.bg_top.1, th.bg_top.2, 1.0)?);
    }
    let mut p = Painter::new(pm.as_mut(), scale, text);
    w.draw(&mut Ui::new(&mut p, th, 1.0, None), cx, Rect::new(0.0, 0.0, wide, high), size);
    Some(pm)
}

/// All of a widget on a plate of its own, `scale` pixels to a point: for the gallery.
pub fn shot(text: &mut TextEngine, th: &Theme, cx: &Cx, w: &mut dyn Widget, size: Size, scale: f32) -> Option<Pixmap> {
    let (wide, high) = (size.points().0 as f32, size.points().1 as f32);
    let mut pm = Pixmap::new((wide * scale).round() as u32, (high * scale).round() as u32)?;
    let mut p = Painter::new(pm.as_mut(), scale, text);
    let r = Rect::new(0.0, 0.0, wide, high);
    theme::plate(&mut p, th, (0.0, 0.0, wide, high), ROUND, None);
    w.draw(&mut Ui::new(&mut p, th, 1.0, None), cx, r, size);
    Some(pm)
}

/// How a widget looks on its way.
pub struct Moving<'a> {
    /// Its plate (points), and how much larger it looks.
    pub plate: Rect,
    pub zoom: f32,
    pub lift: f32,
    pub seen: f32,
    /// What is on it; and what was on it before, with how much there is of the new one.
    pub content: &'a Pixmap,
    pub before: Option<(&'a Pixmap, f32)>,
    pub fills: bool,
    /// Someone holds its corner.
    pub stretched: bool,
    pub glass: Option<(&'a Sheet, (i32, i32))>,
}

pub fn draw_moving(p: &mut Painter, th: &Theme, m: &Moving) {
    let (s, k, r) = (p.scale, m.zoom, m.plate);
    let at = Rect::new(r.x + r.w * (1.0 - k) / 2.0, r.y + r.h * (1.0 - k) / 2.0, r.w * k, r.h * k);
    let round = ROUND * k;
    theme::liquid(p, th, (at.x, at.y, at.w, at.h), round, m.glass);
    let shape = motion::Shape { x: at.x * s, y: at.y * s, w: at.w * s, h: at.h * s, r: round * s };
    if m.fills {
        // (as large as the plate, whatever that is just now)
        let mut cover = |img: &Pixmap, share: f32| {
            let (w, h) = (img.width() as f32, img.height() as f32);
            let z = (shape.w / w).max(shape.h / h);
            motion::lay(&mut p.pm, img, (shape.x + (shape.w - w * z) / 2.0, shape.y + (shape.h - h * z) / 2.0), z, share, shape);
        };
        if let Some((b, _)) = m.before {
            cover(b, 1.0);
        }
        cover(m.content, m.before.map_or(1.0, |(_, k)| k));
    } else {
        let mixed = m.before.and_then(|(b, k)| motion::blend(b, m.content, k));
        motion::lay(&mut p.pm, mixed.as_ref().unwrap_or(m.content), (shape.x, shape.y), k, 1.0, shape);
    }
    if m.stretched {
        p.frame(at.x + 0.75, at.y + 0.75, at.w - 1.5, at.h - 1.5, round, 1.5, th.accents.control, 0.8 * m.lift.min(1.0));
        handle(p, at, true);
    }
    if m.lift > 0.0 {
        motion::shade(&mut p.pm, motion::Shape { y: shape.y + 5.0 * s * m.lift, ..shape }, 20.0 * s, 0.42 * m.lift);
    }
    motion::dim(&mut p.pm, m.seen);
}

/// Where a widget lands that is held.
pub fn draw_landing(p: &mut Painter, th: &Theme, r: Rect, seen: f32) {
    p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.text, 0.07 * seen);
    p.frame(r.x + 0.75, r.y + 0.75, r.w - 1.5, r.h - 1.5, ROUND, 1.5, th.text, 0.30 * seen);
}

/// A note while someone writes on it: the text is where it is on the widget.
pub fn write_on(p: &mut Painter, th: &Theme, field: &mut TextField, r: Rect, now: std::time::Instant) {
    theme::plate(p, th, (r.x, r.y, r.w, r.h), ROUND, None);
    p.frame(r.x + 0.75, r.y + 0.75, r.w - 1.5, r.h - 1.5, ROUND - 0.75, 1.5, th.accents.control, 0.9);
    let mut ui = Ui::<Action>::new(p, th, 1.0, None);
    let at = notes::mark(&mut ui, r);
    field.draw(&mut ui, Rect::new(at.x - 12.0, at.y - 7.0, at.w + 24.0, at.h + 14.0), now);
}

pub struct Kind {
    /// In the file.
    pub key: &'static str,
    /// Its name's text.
    pub title: &'static str,
    /// The first one is what a new one has.
    pub sizes: &'static [Size],
    pub make: fn() -> Box<dyn Widget>,
}

const S: Size = Size::Small;
const M: Size = Size::Medium;
const T: Size = Size::Tall;
const L: Size = Size::Large;

pub const KINDS: &[Kind] = &[
    Kind { key: "clock", title: "widget.clock", sizes: &[S, M, L], make: || Box::new(clock::Clock) },
    Kind { key: "date", title: "widget.date", sizes: &[S, M], make: || Box::new(date::Date) },
    Kind { key: "month", title: "widget.month", sizes: &[S, M, L], make: || Box::new(date::Month) },
    Kind { key: "agenda", title: "widget.agenda", sizes: &[M, S, T, L], make: || Box::new(date::Agenda) },
    Kind { key: "world", title: "widget.world", sizes: &[M, S], make: || Box::new(world::World) },
    Kind { key: "weather", title: "page.weather", sizes: &[S, M, L], make: || Box::new(weather::Weather) },
    Kind { key: "water", title: "page.water", sizes: &[S, M], make: || Box::new(water::Water) },
    Kind { key: "prayer", title: "page.prayer", sizes: &[S, M, T], make: || Box::new(prayer::Prayer) },
    Kind { key: "music", title: "page.music", sizes: &[M, S, L], make: || Box::<music::Music>::default() },
    Kind { key: "tasks", title: "page.tasks", sizes: &[M, S, T, L], make: || Box::new(tasks::Tasks) },
    Kind { key: "notes", title: "widget.notes", sizes: &[S, M, T, L], make: || Box::<notes::Notes>::default() },
    Kind { key: "photos", title: "widget.photos", sizes: &[S, M, T, L], make: || Box::<photos::Photos>::default() },
    Kind { key: "shortcuts", title: "widget.shortcuts", sizes: &[M, S, T, L], make: || Box::new(shortcuts::Shortcuts) },
    Kind { key: "battery", title: "home.battery", sizes: &[S, M], make: || Box::new(computer::Battery) },
    Kind { key: "system", title: "home.computer", sizes: &[M, S], make: || Box::<computer::System>::default() },
    // (what these do is with their other half, for the Dock)
    Kind { key: "sun", title: "dock.sun", sizes: &[S, M], make: || Box::new(modules::sun::Card) },
    Kind { key: "currency", title: "tool.currency", sizes: &[L], make: || Box::new(modules::currency::Card) },
    Kind { key: "picker", title: "tool.picker", sizes: &[M], make: || Box::new(modules::picker::Card) },
    Kind { key: "memo", title: "tool.memo", sizes: &[M], make: || Box::<modules::memo::Card>::default() },
    Kind { key: "repeat", title: "tool.repeat", sizes: &[M], make: || Box::new(modules::repeat::Card) },
    Kind { key: "wallpaper", title: "tool.wallpaper", sizes: &[L], make: || Box::new(modules::wallpaper::Card) },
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
    /// Returns its number.
    pub fn add(&mut self, kind: &str, size: Size, spot: Spot) -> u32 {
        let id = self.all.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        self.all.push(Placed { id, kind: kind.into(), size, spot, data: String::new() });
        id
    }

    /// Those that this version knows.
    pub fn known(&self) -> impl Iterator<Item = (&Placed, &'static Kind)> {
        self.all.iter().filter_map(|p| Some((p, kind(&p.kind)?)))
    }
}

/// What someone wants from the Settings window or the gallery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Add(&'static str),
    Remove(u32),
    /// To the main screen: its own is not there.
    Bring(u32),
    /// A new one is held, as if it had been taken from there; the pointer is here now (pixels); it is
    /// let go; or it goes back to where it came from.
    Carry(&'static str),
    To(f64, f64),
    Release,
    Back,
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
        for (size, (_, th)) in kind("clock").unwrap().sizes.iter().flat_map(|s| theme::all().into_iter().map(move |t| (s, t))) {
            let r = Rect::new(5.0, 5.0, size.points().0 as f32, size.points().1 as f32);
            let mut shot = |pointer| {
                let mut pm = Pixmap::new(r.w as u32 + 10, r.h as u32 + 10).unwrap();
                draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, &cx, (kind("clock").unwrap().make)().as_mut(), r, *size, pointer, true, None);
                pm
            };
            let (with, without) = (shot(Some((6.0, 60.0))), shot(None));
            let (x, y, mut n) = (r.x + r.w - ROUND, r.y + r.h - ROUND, 0);
            for (i, (a, b)) in with.pixels().iter().zip(without.pixels()).enumerate().filter(|(_, (a, b))| a != b) {
                let (dx, dy) = ((i as u32 % with.width()) as f32 + 0.5 - x, (i as u32 / with.width()) as f32 + 0.5 - y);
                assert!(dx > -1.0 && dy > -1.0 && (dx.hypot(dy) - (ROUND - INSIDE)).abs() < 3.0, "{size:?}: {dx}, {dy}: {a:?} {b:?}");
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
        // (a sun over hills, bright above and dark below)
        let mut art = Pixmap::new(400, 400).unwrap();
        for (i, c) in art.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % 400) as f32, (i / 400) as f32);
            let k = y / 400.0;
            let hill = 270.0 + 34.0 * (x / 52.0).sin();
            let [r, g, b] = if y > hill + 60.0 { [38.0, 28.0, 60.0] } else if y > hill { [110.0, 50.0, 92.0] }
                else if (x - 260.0).hypot(y - 170.0) < 70.0 { [255.0, 226.0, 160.0] } else { [120.0 + 130.0 * k, 130.0 - 10.0 * k, 190.0 - 90.0 * k] };
            c.copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
        let art = std::sync::Arc::new(art);
        cx.media = Some(model::MediaInfo {
            title: "Sunset over the harbour and the hills".into(), artist: "Band".into(), app: "x".into(), playing: true, length: 220.0, position: 70.0, position_at: now, can_next: true, can_prev: false, can_seek: true,
            art: Some(art.clone()), cover: Some(art),
        });
        cx.battery = Some((0.64, true));
        (cx.load.processor, cx.load.memory) = (Some(0.23), Some(0.71));
        let memo = |i: usize| modules::memo::Memo { path: format!("{i}.wav").into(), made: time - 80_000.0 * i as f64, seconds: 95.0 + 3000.0 * i as f64 };
        cx.tools.memo.all = (0..3).map(memo).collect();
        cx.tools.act(now, time - 40.0, &modules::tools::Do::Memo(modules::memo::Do::Play("0.wav".into())));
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
            // (dark and light have the same places)
            for ((look, th), (name, cx)) in theme::all().into_iter().filter(|t| t.1.is_dark()).flat_map(|t| [(t, ("busy", busy(now, time))), (t, ("quiet", quiet(now, time)))]) {
                for k in KINDS {
                    for size in k.sizes {
                        let r = Rect::new(5.0, 5.0, size.points().0 as f32, size.points().1 as f32);
                        let mut pm = Pixmap::new(r.w as u32 + 10, r.h as u32 + 10).unwrap();
                        text.cut.clear();
                        let hits = draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, &cx, (k.make)().as_mut(), r, *size, None, true, None);
                        text.cut.retain(|c| !["Review of", "Finish the", "Sunset", "Kuala", "Birthday", "Water the", "harbour", "Call grandma"].iter().any(|t| c.starts_with(t)));
                        if !text.cut.is_empty() {
                            wrong.push(format!("{} {look} {} {size:?} {name}: {:?}", l.code(), k.key, text.cut));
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

    /// Everything on them has a name, and what they show is there in words; Tab gets to all of it.
    #[test]
    fn screen_readers_and_the_keyboard_get_to_all_of_it() {
        use crate::ui::access::{self, Keys, Scene, Turn};
        use winit::keyboard::{Key, ModifiersState, NamedKey};
        let (now, time, mut text) = (Instant::now(), 1_798_230_600.0, crate::draw::TextEngine::new());
        for (busy_one, cx) in [(true, busy(now, time)), (false, quiet(now, time))] {
            for k in KINDS {
                for size in k.sizes {
                    let r = Rect::new(5.0, 5.0, size.points().0 as f32, size.points().1 as f32);
                    let mut pm = Pixmap::new(r.w as u32 + 10, r.h as u32 + 10).unwrap();
                    text.said = Some(Vec::new());
                    let hits = draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), &cx, (k.make)().as_mut(), r, *size, None, true, None);
                    let said = text.said.take().unwrap();
                    let what = format!("{} {size:?} {busy_one}", k.key);
                    assert!(hits.iter().all(|h| !h.label.trim().is_empty()), "{what}: {:?}", hits.iter().map(|h| &h.label).collect::<Vec<_>>());
                    let all = access::read(&access::tree(&Scene { window: k.key, title: "", news: false, hits: &hits, fields: &[], head: 0, said: &said, scale: 1.0, size: (r.w, r.h), at: None }));
                    assert!(all.len() > 1, "{what} says nothing");
                    match k.key {
                        "battery" if busy_one => assert!(all.iter().any(|s| s.contains("64")), "{what}: {all:?}"),
                        "tasks" if busy_one && *size != Size::Small => assert!(all.iter().any(|s| s.starts_with("CheckBox")), "{what}: {all:?}"),
                        _ => {}
                    }
                    let (stops, mut keys, mut n) = (access::stops(&hits, &[], 0), Keys { on: true, at: None }, 1);
                    keys.enter(&hits, &stops, false);
                    if keys.at.is_none() {
                        assert!(hits.iter().all(|h| h.is == crate::ui::Is::Thing), "{what}");
                        continue;
                    }
                    while keys.turn(&hits, &stops, &Key::Named(NamedKey::Tab), ModifiersState::empty()) != Some(Turn::Past(false)) {
                        n += 1;
                        assert!(n <= stops.len(), "{what}: Tab goes in circles");
                    }
                    assert_eq!(n, hits.iter().filter(|h| h.is != crate::ui::Is::Thing).count(), "{what}: {all:?}");
                }
            }
        }
    }

    /// Each kind in each size, and the menu: UI_GALLERY=/some/folder cargo test widget_gallery -- --ignored
    /// (UI_KIND=music: only that one)
    #[test]
    #[ignore]
    fn widget_gallery() {
        use crate::draw::TextEngine;
        let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) else { return };
        let (now, time, mut text) = (Instant::now(), 1_798_230_600.0, TextEngine::new());
        let only = std::env::var("UI_KIND").ok();
        let save = |pm: &Pixmap, name: String| image::save_buffer(dir.join(name), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        for (look, th) in theme::all() {
            for scale in [1.0f32, 2.0] {
                for (name, cx) in [("busy", busy(now, time)), ("quiet", quiet(now, time))] {
                    for k in KINDS.iter().filter(|k| only.as_ref().is_none_or(|o| o == k.key)) {
                        for size in k.sizes {
                            let (w, h) = (size.points().0 as f32, size.points().1 as f32);
                            let mut pm = Pixmap::new(((w + 10.0) * scale) as u32, ((h + 10.0) * scale) as u32).unwrap();
                            let pointer = (name == "busy").then_some((20.0, 20.0));
                            // (some wallpaper, for glass)
                            let part = crate::shell::Area { x: 0, y: 0, w: pm.width() as i32, h: pm.height() as i32 };
                            let mut paper = Pixmap::new(pm.width().div_ceil(4), pm.height().div_ceil(4)).unwrap();
                            let wide = paper.width() as usize;
                            for (i, c) in paper.data_mut().chunks_exact_mut(4).enumerate() {
                                let (x, y) = ((i % wide * 60 / wide) as u8, (i / wide).min(60) as u8);
                                c.copy_from_slice(&if th.is_dark() { [24 + x, 40, 150 - y, 255] } else { [150 + x, 190, 240 - y / 2, 255] });
                            }
                            let (over, share) = crate::glass::tint(&th);
                            let glass = crate::glass::pane(&crate::glass::Behind::new(part, std::sync::Arc::new(paper)), over, share).map(Sheet::from);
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

    /// All of them on one wallpaper, a picture for each theme:
    /// UI_PAPER=/some/picture.jpg UI_GALLERY=/some/folder cargo test widget_wall -- --ignored
    #[test]
    #[ignore]
    fn widget_wall() {
        use crate::glass::{self, Behind};
        use crate::shell::Area;
        const SCALE: f32 = 1.5;
        const ACROSS: usize = 12;
        let (Some(dir), Some(photo)) = (std::env::var_os("UI_GALLERY").map(PathBuf::from), std::env::var_os("UI_PAPER")) else { return };
        let (now, time, mut text) = (Instant::now(), 1_798_230_600.0, TextEngine::new());
        let only = std::env::var("UI_KIND").ok();
        let mut cx = busy(now, time);
        modules::tests::fill(&mut cx);
        // (each at the first free place)
        let mut full: Vec<[bool; ACROSS]> = Vec::new();
        let mut all = Vec::new();
        for (k, size) in KINDS.iter().filter(|k| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == k.key))).flat_map(|k| k.sizes.iter().map(move |s| (k, *s))) {
            let (w, h) = ((size.points().0 / 160.0) as usize, (size.points().1 / 160.0) as usize);
            let at = (0..).flat_map(|y| (0..=ACROSS - w).map(move |x| (x, y))).find(|(x, y)| (0..h).all(|j| (0..w).all(|i| full.get(y + j).is_none_or(|l| !l[x + i])))).unwrap();
            full.resize(full.len().max(at.1 + h), [false; ACROSS]);
            (0..h).for_each(|j| (0..w).for_each(|i| full[at.1 + j][at.0 + i] = true));
            all.push((k, size, at));
        }
        let px = |v: f32| (v * SCALE).round() as i32;
        let (w, h) = (px(176.0 * ACROSS as f32 + 16.0) as u32, px(176.0 * full.len() as f32 + 16.0) as u32);
        let paper = crate::model::picture_of(&image::open(photo).unwrap().to_rgba8(), w, h).unwrap();
        let small = image::imageops::thumbnail(&image::RgbaImage::from_raw(w, h, paper.data().to_vec()).unwrap(), w.div_ceil(4), h.div_ceil(4));
        let mut soft = Pixmap::new(small.width(), small.height()).unwrap();
        soft.data_mut().copy_from_slice(&small);
        let mut small_picture = soft.clone();
        glass::blur(&mut small_picture, 1);
        glass::blur(&mut soft, 5);
        let sharp = small_picture;
        let behind = Behind { sharp: std::sync::Arc::new(sharp), ..Behind::new(Area { x: 0, y: 0, w: w as i32, h: h as i32 }, std::sync::Arc::new(soft)) };
        for (look, th) in theme::all() {
            let mut wall = paper.clone();
            for (k, size, (x, y)) in &all {
                let (x, y) = (px(16.0 + 176.0 * *x as f32), px(16.0 + 176.0 * *y as f32));
                let (w, h) = (size.points().0 as f32, size.points().1 as f32);
                let cut = behind.cut(Area { x, y, w: px(w), h: px(h) }).unwrap();
                let pane = glass::clear(&cut, &th).unwrap();
                let mut one = (k.make)();
                match k.key {
                    "notes" => one.set("Milk, bread, eggs\n\nAsk about the key for the garden house\nThursday: pay the rent"),
                    "photos" => _ = (one.set("x"), one.wants((8, 8)), one.give(Path::new("x"), (8, 8), &cx.media.as_ref().and_then(|m| m.art.as_deref().cloned()))),
                    _ => {}
                }
                let around = 12;
                let mut pm = Pixmap::new((px(w) + 2 * around) as u32, (px(h) + 2 * around) as u32).unwrap();
                let at = around as f32 / SCALE;
                draw(&mut Painter::new(pm.as_mut(), SCALE, &mut text), &th, &cx, one.as_mut(), Rect::new(at, at, w, h), *size, None, true, Some((&pane, (cut.part.x - x + around, cut.part.y - y + around))));
                wall.draw_pixmap(x - around, y - around, pm.as_ref(), &Default::default(), Default::default(), None);
            }
            image::save_buffer(dir.join(format!("wall-{look}.png")), wall.data(), w, h, image::ColorType::Rgba8).unwrap();
        }
    }

    /// Some wallpaper, `SMALLER` times smaller, and the glass of it.
    fn paper(w: i32, h: i32, th: &Theme) -> Sheet {
        let mut small = Pixmap::new(w as u32 / 4, h as u32 / 4).unwrap();
        let wide = small.width() as usize;
        for (i, c) in small.data_mut().chunks_exact_mut(4).enumerate() {
            c.copy_from_slice(&[(i % wide * 200 / wide) as u8 + 40, 120, 200 - (i / wide * 2).min(150) as u8, 255]);
        }
        let (over, share) = crate::glass::tint(th);
        crate::glass::pane(&crate::glass::Behind::new(crate::shell::Area { x: 0, y: 0, w, h }, std::sync::Arc::new(small)), over, share).unwrap().into()
    }

    /// The weather grows from small to medium, picture by picture, and is lifted: UI_GALLERY=/some/folder
    /// cargo test --release widget_film -- --ignored. Also what one picture of the largest takes.
    #[test]
    #[ignore]
    fn widget_film() {
        use crate::draw::TextEngine;
        use motion::{Goal, Motion};
        let (now, time, mut text, th, s) = (Instant::now(), 1_798_230_600.0, TextEngine::new(), Theme::of(theme::Style::Glass, true), 1.5f32);
        let cx = busy(now, time);
        let shot = |text: &mut TextEngine, key: &str, size| content(text, &th, &cx, (kind(key).unwrap().make)().as_mut(), size, s).unwrap();
        let glass = paper(620, 620, &th);
        let frame = |text: &mut TextEngine, m: &Motion, a: &Pixmap, b: Option<&Pixmap>, stretched: bool| {
            let [_, _, w, h] = m.at();
            let mut pm = Pixmap::new(620, 620).unwrap();
            draw_moving(&mut Painter::new(pm.as_mut(), s, text), &th, &Moving {
                plate: Rect::new(34.0, 34.0, w / s, h / s), zoom: if stretched { 1.0 } else { m.zoom() }, lift: m.lift(), seen: m.seen(), content: a,
                before: b.map(|b| (b, m.mix())), fills: false, stretched, glass: Some((&glass, (0, 0))),
            });
            pm
        };
        let (small, medium, large) = (shot(&mut text, "weather", Size::Small), shot(&mut text, "weather", Size::Medium), shot(&mut text, "weather", Size::Large));
        let mut m = Motion::new([0.0, 0.0, 240.0, 240.0], true);
        let hand = Goal { at: [0.0, 0.0, 330.0, 250.0], lifted: true, seen: true };
        (0..12).for_each(|_| _ = m.step(&hand, false, true, 0.016));
        let mut film = vec![frame(&mut text, &m, &small, None, true)];
        m.mix_anew();
        for i in 0..5 {
            (0..2).for_each(|_| _ = m.step(&Goal { at: [0.0, 0.0, 380.0 + 25.0 * i as f32, 246.0], ..hand }, false, true, 0.016));
            film.push(frame(&mut text, &m, &medium, Some(&small), true));
        }
        let mut up = Motion::new([0.0, 0.0, 240.0, 240.0], true);
        (0..15).for_each(|_| _ = up.step(&Goal { at: [0.0, 0.0, 240.0, 240.0], ..hand }, true, false, 0.016));
        film.push(frame(&mut text, &up, &small, None, false));
        let mut most = Motion::new([0.0, 0.0, 504.0, 504.0], true);
        most.step(&Goal { at: [0.0, 0.0, 504.0, 504.0], ..hand }, true, false, 0.05);
        most.mix_anew();
        most.step(&Goal { at: [0.0, 0.0, 504.0, 504.0], ..hand }, true, false, 0.05);
        let took = |f: &mut dyn FnMut()| { let t = Instant::now(); (0..50).for_each(|_| f()); t.elapsed() / 50 };
        let held = Motion::new([0.0, 0.0, 504.0, 504.0], true);
        println!("large, mixed and lifted: {:?}", took(&mut || _ = frame(&mut text, &most, &large, Some(&medium), false)));
        println!("large, gliding: {:?}", took(&mut || _ = frame(&mut text, &held, &large, None, false)));
        println!("its glass: {:?}", took(&mut || _ = paper(724, 724, &th)));
        println!("its content: {:?}", took(&mut || _ = content(&mut text, &th, &cx, (kind("weather").unwrap().make)().as_mut(), Size::Large, s)));
        let mut pm = Pixmap::new(520, 520).unwrap();
        for (name, th) in theme::all().into_iter().filter(|t| t.1.is_dark()) {
            println!("the usual way, {name}: {:?}", took(&mut || _ = draw(&mut Painter::new(pm.as_mut(), s, &mut text), &th, &cx, (kind("weather").unwrap().make)().as_mut(), Rect::new(5.0, 5.0, 336.0, 336.0), Size::Large, None, true, Some((&glass, (0, 0))))));
        }
        if let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) {
            for (i, f) in film.iter().enumerate() {
                image::save_buffer(dir.join(format!("film-{i}.png")), f.data(), 620, 620, image::ColorType::Rgba8).unwrap();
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
