//! The first page: what the other pages know, on tiles. Daily has music, the next days, the
//! weather and water; Work has the computer and the tasks instead of the last two.

use std::time::Duration;

use chrono::Datelike;

use super::calendar::{agenda, Line};
use super::weather::sky;
use super::{clock_time, tasks, Action, Cx, Outcome, Page, PageId};
use crate::days;
use crate::draw::{Align, Icon};
use crate::i18n::{near_day, t, tf};
use crate::model::MediaCmd;
use crate::ui::access::Is;
use crate::ui::theme::Style;
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look};

pub const SIZE: (f32, f32) = (1000.0, 245.0);
const COVER: f32 = 100.0;
/// Where the four columns begin and how wide they are, from the area's left edge.
const COLUMNS: [(f32, f32); 4] = [(0.0, 246.0), (278.0, 202.0), (512.0, 202.0), (746.0, 166.0)];
const DAYS_AHEAD: i64 = 4;

pub struct Home;

fn column(area: Rect, i: usize) -> Rect {
    Rect::new(area.x + COLUMNS[i].0, area.y, COLUMNS[i].1, 152.0)
}

/// Clicking on the tile (but not on its buttons) opens its page.
fn link(ui: &mut Ui<Action>, cx: &Cx, r: Rect, to: PageId) {
    if cx.pages.contains(&to) {
        ui.click(r, to.title(), Action::GoTo(to));
    }
}

fn music(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let th = *ui.theme;
    let y = r.y + 8.0;
    link(ui, cx, Rect::new(r.x, y, r.w, 62.0), PageId::Music);
    let x = r.x + COVER + 14.0;
    let w = r.x + r.w - x;
    let art = cx.media.as_ref().and_then(|m| m.art.as_ref());
    match art {
        Some(img) => ui.p.image(img, r.x, y, COVER, 14.0, ui.a),
        None => {
            ui.face(Rect::new(r.x, y, COVER, COVER), 14.0, false, 1.0);
            ui.p.icon(Icon::Note, r.x + COVER / 2.0 - 20.0, y + COVER / 2.0 - 20.0, 40.0, th.dim, ui.a);
        }
    }
    let Some(m) = &cx.media else {
        ui.p.text_block(t("music.none"), x, y + 32.0, w, 3, 9.5, false, th.dim, ui.a);
        return;
    };
    ui.label(&m.title, x, y + 14.0, 11.5, true, th.text, Some(w), Align::Left);
    ui.label(if m.artist.is_empty() { &m.app } else { &m.artist }, x, y + 35.0, 9.5, false, th.dim, Some(w), Align::Left);
    if m.length > 0.0 {
        let part = (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32;
        ui.p.round_rect(x, y + 54.0, w, 3.0, 1.5, th.faint, ui.a);
        ui.p.round_rect(x, y + 54.0, (w * part).max(3.0), 3.0, 1.5, th.text, ui.a);
    }
    let (mid, cy) = (x + w / 2.0, y + 84.0);
    let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
    ui.icon_button(Icon::Previous, mid - 42.0, cy, 28.0, None, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
    ui.icon_button(play.0, mid, cy, 34.0, None, play.1, Some(Action::Media(MediaCmd::PlayPause)));
    ui.icon_button(Icon::Next, mid + 42.0, cy, 28.0, None, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
}

fn next_days(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let (th, red) = (*ui.theme, ui.theme.accents.calendar);
    link(ui, cx, r, PageId::Calendar);
    let today = days::date(cx.time);
    ui.label(t(&format!("month.long.{}", today.month())), r.x, r.y + 14.0, 11.0, true, red, Some(r.w), Align::Left);
    let step = r.w / 5.0;
    for i in 0..5 {
        let d = days::plus(today, i - 2);
        let x = r.x + step * (i as f32 + 0.5);
        let now = d == today;
        ui.small(t(&format!("weekday.{}", d.weekday().num_days_from_monday())), x, r.y + 38.0, 8.0, if now { red } else { th.dim }, step - 2.0);
        let mut c = th.text;
        if now {
            let (back, on) = ui.active(red);
            ui.p.circle(x, r.y + 61.0, 14.0, back, ui.a);
            c = on;
        }
        ui.label(&d.day().to_string(), x, r.y + 61.0, if now { 12.5 } else { 10.5 }, now, c, None, Align::Center);
        if cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some() {
            ui.p.circle(x, r.y + 82.0, 2.0, th.dim, ui.a);
        }
    }
    // the first thing that is still to come
    let next = (0..=DAYS_AHEAD).map(|i| days::plus(today, i)).find_map(|d| {
        agenda(cx, d).into_iter().find_map(|l| match l {
            Line::Event(e) if !e.all_day && e.what.end > cx.time => Some((d, e.what.start, e.what.title_shown())),
            Line::Task(t, at) if t.done.is_none() && at > cx.time => Some((d, at, t.text.as_str())),
            _ => None,
        })
    });
    let y = r.y + 104.0;
    match next {
        Some((d, at, title)) => {
            let mut when = clock_time(at);
            if d != today {
                when = format!("{} {when}", near_day(d, today));
            }
            ui.p.round_rect(r.x, y - 12.0, 2.5, 30.0, 1.2, red, ui.a);
            ui.label(title, r.x + 12.0, y - 5.0, 10.0, true, th.text, Some(r.w - 12.0), Align::Left);
            ui.label(&when, r.x + 12.0, y + 12.0, 9.0, false, th.dim, Some(r.w - 12.0), Align::Left);
        }
        None => _ = ui.label(t("calendar.nothing"), r.x, y, 9.5, false, th.dim, Some(r.w), Align::Left),
    }
    if cx.pages.contains(&PageId::Calendar) {
        let w = ui.label(t("home.agenda"), r.x, r.y + 142.0, 9.5, true, red, Some(r.w - 14.0), Align::Left);
        ui.p.icon(Icon::ChevronRight, r.x + w + 3.0, r.y + 137.0, 10.0, red, ui.a);
    }
}

fn weather(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let th = *ui.theme;
    link(ui, cx, r, PageId::Weather);
    let mid = r.x + r.w / 2.0;
    let city = cx.places.home();
    let Some((city, f)) = city.and_then(|c| Some((c, cx.weather.at(c, cx.time)?))) else {
        ui.p.icon(Icon::Cloud, mid - 20.0, r.y + 22.0, 40.0, th.dim, ui.a);
        let text = match city {
            None => t("home.no_city"),
            Some(_) if cx.weather.wrong.is_some() => t("home.no_weather"),
            Some(_) => t("weather.busy"),
        };
        ui.small(text, mid, r.y + 84.0, 10.0, th.dim, r.w);
        return;
    };
    sky(ui, f.code, f.light, r.x + 28.0, r.y + 18.0, 46.0);
    ui.label(&degrees(f.now), r.x + 92.0, r.y + 42.0, 28.0, false, th.text, None, Align::Left);
    ui.small(look(f.code, f.light).1, mid, r.y + 88.0, 11.0, th.text, r.w);
    if let Some((_, d)) = f.from(city.day(cx.time)).next() {
        ui.label(&format!("{} – {}", degrees(d.low), degrees(d.high)), mid, r.y + 108.0, 9.5, false, th.dim, None, Align::Center);
    }
    let nw = ui.p.text_width(&city.name, 9.5, false).min(r.w - 18.0);
    let x = mid - (nw + 16.0) / 2.0;
    ui.p.icon(Icon::Location, x, r.y + 126.0, 12.0, th.accents.control, ui.a);
    ui.label(&city.name, x + 16.0, r.y + 132.0, 9.5, false, th.dim, Some(nw + 1.0), Align::Left);
}

fn water(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let (th, c, w) = (*ui.theme, ui.theme.accents.water, &cx.water);
    link(ui, cx, r, PageId::Water);
    let ml = w.today(cx.time);
    let (mx, my) = (r.x + 36.0, r.y + 46.0);
    ui.ring(mx, my, 30.0, 7.0, w.part(cx.time), c);
    let percent = tf("percent", &[("n", &(ml as f64 * 100.0 / w.goal.max(1) as f64).round().to_string())]);
    ui.small(&percent, mx, my, 10.0, th.text, 48.0);
    let x = r.x + 82.0;
    ui.label(&w.litres(ml), x, my - 9.0, 13.0, true, th.text, Some(r.w - 82.0), Align::Left);
    ui.label(&tf("water.of", &[("goal", &w.litres(w.goal))]), x, my + 11.0, 9.0, false, th.dim, Some(r.w - 82.0), Align::Left);
    let label = tf("water.add", &[("n", &w.glass.to_string())]);
    ui.tint_button(Rect::new(r.x, r.y + 100.0, r.w, 34.0), &label, c, Action::Drink);
}

fn computer(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let th = *ui.theme;
    let a = th.accents;
    let battery = cx.battery.map(|b| b.0);
    let rows = [("home.processor", cx.load.processor, a.control), ("home.memory", cx.load.memory, a.control), ("home.battery", battery, a.control)];
    ui.label(t("home.computer"), r.x, r.y + 14.0, 11.0, true, th.text, Some(r.w), Align::Left);
    for (i, (name, v, c)) in rows.into_iter().filter(|r| r.0 != "home.battery" || r.1.is_some()).enumerate() {
        let y = r.y + 44.0 + 36.0 * i as f32;
        let text = v.map_or("–".into(), |v| tf("percent", &[("n", &(v * 100.0).round().to_string())]));
        let w = ui.label(&text, r.x + r.w, y, 10.0, true, th.text, None, Align::Right);
        ui.label(t(name), r.x, y, 9.5, false, th.dim, Some(r.w - w - 8.0), Align::Left);
        ui.meter(r.x, y + 14.0, r.w, v.unwrap_or(0.0), c);
    }
}

fn copied(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let th = *ui.theme;
    link(ui, cx, r, PageId::Shelf);
    ui.label(t("shelf.clipboard"), r.x, r.y + 14.0, 11.0, true, th.text, Some(r.w), Align::Left);
    if cx.clips.items.is_empty() {
        ui.p.text_block(t("clip.none"), r.x, r.y + 36.0, r.w, 2, 9.5, false, th.dim, ui.a);
    }
    for (i, item) in cx.clips.items.iter().take(3).enumerate() {
        super::shelf::clip(ui, item, Rect::new(r.x, r.y + 32.0 + 40.0 * i as f32, r.w, 34.0), 1);
    }
}

fn to_do(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let (th, green) = (*ui.theme, ui.theme.accents.tasks);
    link(ui, cx, r, PageId::Tasks);
    let (done, all) = cx.tasks.count(cx.time);
    let w = ui.label(&format!("{done}/{all}"), r.x + r.w, r.y + 14.0, 10.0, true, green, None, Align::Right);
    ui.label(PageId::Tasks.title(), r.x, r.y + 14.0, 11.0, true, th.text, Some(r.w - w - 8.0), Align::Left);
    let list = cx.tasks.list(cx.time);
    if list.is_empty() {
        ui.label(t("tasks.none"), r.x, r.y + 46.0, 9.5, false, th.dim, Some(r.w), Align::Left);
    }
    for (i, task) in list.into_iter().take(4).enumerate() {
        let cy = r.y + 44.0 + 30.0 * i as f32;
        tasks::tick_row(ui, task, r.x, cy, 9.5, r.w);
        ui.click_is(Rect::new(r.x - 4.0, cy - 14.0, r.w + 8.0, 28.0), &task.text, Is::Check(task.done.is_some()), Action::TaskDone(task.id, task.done.is_none()));
    }
}

impl Page for Home {
    fn id(&self) -> PageId {
        PageId::Home
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        // one of them is the main one: on a block it needs no lines beside it
        let (main, c) = if cx.work { (3, th.accents.tasks) } else { (2, th.accents.control) };
        let has = ui.block(c).is_some();
        // on glass each of them is a tile; else there are lines between them
        let tiles = th.style == Style::Glass;
        for i in (0..4).filter(|_| tiles) {
            let r = column(area, i);
            ui.card(Rect::new(r.x - 10.0, r.y - 3.0, r.w + 20.0, r.h + 6.0), 18.0);
        }
        for i in (1..4).filter(|_| !tiles).filter(|i| !has || *i != main && *i != main + 1) {
            ui.divider(area.x + COLUMNS[i].0 - 16.5, area.y + 6.0, 142.0);
        }
        music(ui, cx, column(area, 0));
        if cx.work && cx.clips.on {
            copied(ui, cx, column(area, 1));
        } else {
            next_days(ui, cx, column(area, 1));
        }
        let r = column(area, main);
        // (the last one is beside an arrow)
        let side = if main == 3 { 9.0 } else { 14.0 };
        let block = Rect::new(r.x - side, r.y - 2.0, r.w + 2.0 * side, r.h + 2.0);
        if cx.work {
            computer(ui, cx, column(area, 2));
            ui.main(block, c, |ui| to_do(ui, cx, r));
        } else {
            ui.main(block, c, |ui| weather(ui, cx, r));
            water(ui, cx, column(area, 3));
        }
        let names = [t("home.daily"), t("home.work")];
        let w = names.iter().map(|n| ui.p.text_width(n, 9.0, true)).fold(50.0, f32::max) + 26.0;
        ui.segmented(Rect::new(area.x - if tiles { 10.0 } else { 0.0 }, area.y + if tiles { 160.0 } else { 156.0 }, 2.0 * w, 26.0), &names, cx.work as usize, |i| Action::Work(i == 1));
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Media(c) => Some(Outcome::Media(c)),
            Action::Shelf(super::shelf::Do::Copy(id)) => cx.clips.get(id).map(|c| Outcome::Copy(c.text.clone())),
            Action::Work(on) => {
                cx.work = on;
                Some(Outcome::Work(on))
            }
            _ => None,
        }
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        let mut parts = Vec::new();
        if cx.playing() {
            parts.push(Rect::new(area.x + COVER + 12.0, area.y + 58.0, COLUMNS[0].1 - COVER - 10.0, 12.0));
        }
        if cx.work {
            parts.push(column(area, 2));
        }
        parts
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        (cx.work || cx.media.as_ref().is_some_and(|m| m.playing && m.length > 0.0)).then_some(Duration::from_secs(1))
    }
}
