//! Choosing a city, for Weather and Prayer: search for one, let the computer find it, or
//! take one with a star.

use std::time::Duration;

use super::{Action, Cx};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::online::Ask;
use crate::place::{Place, Search};
use crate::ui::access::Is;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

const ROWS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Open,
    Close,
    Search,
    Here,
    /// Take this one.
    Choose(Place),
    /// It is where you live.
    Home(Place),
    Star(Place),
    /// More rows of the list.
    Turn(i32),
    /// Ask for the page's data once more.
    Again,
}

pub struct Picker {
    field: TextField,
    open: bool,
    from: usize,
}

impl Picker {
    pub fn new() -> Picker {
        Picker { field: TextField::new(t("place.search"), false), open: false, from: 0 }
    }

    /// Shown instead of the page: asked for, or there is no city yet.
    pub fn shown(&self, cx: &Cx) -> bool {
        self.open || cx.places.home().is_none()
    }

    pub fn close(&mut self, cx: &mut Cx) {
        *self = Picker::new();
        (cx.places.search, cx.places.text) = (Search::None, String::new());
    }

    pub fn search(&mut self, cx: &mut Cx) {
        let text = self.field.text().trim().to_string();
        if text.chars().count() >= 2 {
            self.from = 0;
            (cx.places.search, cx.places.text) = (Search::Busy, text.clone());
            cx.asks.push(Ask::Find(text));
        }
    }

    /// Returns the city that was taken.
    pub fn act(&mut self, what: Do, cx: &mut Cx) -> Option<Place> {
        match what {
            Do::Open => {
                self.open = true;
                self.field.focus(true);
            }
            Do::Close => self.close(cx),
            Do::Search => self.search(cx),
            Do::Here => {
                self.from = 0;
                (cx.places.search, cx.places.text) = (Search::Busy, String::new());
                cx.asks.push(Ask::Here);
            }
            Do::Choose(p) => {
                if cx.places.home().is_none() {
                    cx.places.set_home(cx.now, p.clone());
                }
                self.close(cx);
                return Some(p);
            }
            Do::Home(p) => cx.places.set_home(cx.now, p),
            Do::Star(p) => cx.places.star(cx.now, &p),
            Do::Turn(by) => self.from = self.from.saturating_add_signed(by as isize * ROWS as isize),
            Do::Again => {}
        }
        None
    }

    pub fn fields(&mut self, cx: &Cx) -> Vec<&mut TextField> {
        if self.shown(cx) { vec![&mut self.field] } else { Vec::new() }
    }

    pub fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        self.field.frame_every().filter(|_| self.shown(cx))
    }

    pub fn field_part(area: Rect) -> Rect {
        Rect::new(area.x, area.y - 2.0, area.w, 42.0)
    }

    pub fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, blue) = (*ui.theme, ui.theme.accents.control);
        let act = Action::Place;
        let cy = area.y + 18.0;
        let mut right = area.x + area.w - 4.0;
        if cx.places.home().is_some() {
            ui.icon_button(Icon::Close, right - 15.0, cy, 28.0, None, t("place.close"), Some(act(Do::Close)));
            right -= 38.0;
        }
        let here = t("place.here");
        let w = ui.p.text_width(here, 9.5, true) + 48.0;
        ui.tint_icon_button(right - w, cy, 32.0, Icon::Location, here, blue, act(Do::Here));
        right -= w + 10.0;
        ui.icon_button(Icon::Search, right - 16.0, cy, 32.0, None, t("place.find"), Some(act(Do::Search)));
        right -= 42.0;
        self.field.draw(ui, Rect::new(area.x + 4.0, area.y, right - area.x - 4.0, 36.0), cx.now);

        let own;
        let list: Vec<&Place> = match &cx.places.search {
            Search::Found(l) if !l.is_empty() => l.iter().collect(),
            Search::None => {
                own = cx.places.all();
                own
            }
            other => {
                let text = match other {
                    Search::Busy => t("place.busy").to_string(),
                    Search::Failed(e) => e.clone(),
                    _ => tf("place.none", &[("name", &cx.places.text)]),
                };
                return self.message(ui, area, &text);
            }
        };
        if list.is_empty() {
            return self.message(ui, area, t("place.hint"));
        }
        self.from = self.from.min((list.len() - 1) / ROWS * ROWS);
        let more = list.len() > ROWS;
        let end = area.x + area.w - if more { 40.0 } else { 4.0 };
        for (i, p) in list.iter().skip(self.from).take(ROWS).enumerate() {
            let r = Rect::new(area.x + 4.0, area.y + 46.0 + 44.0 * i as f32, end - area.x - 4.0, 40.0);
            let cy = r.y + r.h / 2.0;
            ui.p.round_rect(r.x, r.y, r.w, r.h, 12.0, if ui.hovered(r) { th.control_hover } else { th.control }, 0.6 * ui.a);
            ui.click(r, &p.name, act(Do::Choose((*p).clone())));
            let home = cx.places.is_home(p);
            ui.of = p.name.clone();
            ui.icon_button(Icon::Location, r.x + 22.0, cy, 26.0, home.then_some(blue), t("place.home"), Some(act(Do::Home((*p).clone()))));
            ui.is(Is::Switch(home));
            let star = cx.places.starred(p);
            let can = star || !cx.places.full();
            ui.icon_button(Icon::Star(star), r.x + r.w - 22.0, cy, 26.0, None, t(if star { "place.unstar" } else { "place.star" }), can.then(|| act(Do::Star((*p).clone()))));
            ui.of.clear();
            let (x, room) = (r.x + 44.0, r.w - 90.0);
            let side = if home { t("place.yours") } else { "" };
            let sw = if home { ui.label(side, x + room, cy, 9.0, false, blue, None, Align::Right) + 12.0 } else { 0.0 };
            let nw = ui.label(&p.name, x, cy, 10.5, true, th.text, Some((room - sw) * 0.55), Align::Left);
            ui.label(&p.whereabouts(), x + nw + 10.0, cy, 9.0, false, th.dim, Some(room - sw - nw - 10.0), Align::Left);
        }
        if more {
            let x = area.x + area.w - 18.0;
            let turn = |by: i32, can: bool| can.then(|| act(Do::Turn(by)));
            ui.icon_button(Icon::ChevronLeft, x, area.y + 88.0, 26.0, None, t("place.up"), turn(-1, self.from > 0));
            ui.icon_button(Icon::ChevronRight, x, area.y + 132.0, 26.0, None, t("place.down"), turn(1, self.from + ROWS < list.len()));
        }
    }

    fn message(&self, ui: &mut Ui<Action>, area: Rect, text: &str) {
        let (dim, w) = (ui.theme.dim, area.w - 80.0);
        ui.p.text_block(text, area.x + 40.0, area.y + 78.0, w, 3, 10.0, false, dim, ui.a);
    }
}
