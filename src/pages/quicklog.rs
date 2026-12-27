//! Quick log: an entry written as one line, with what was understood of it below. Everything
//! can be put right by a click, or with Tab and the arrow keys.

use chrono::NaiveDate;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::finance::Do;
use super::{Action, Cx};
use crate::days;
use crate::draw::{Align, Icon};
use crate::finance::{read_line, Account, Category, Draft, Entry};
use crate::i18n::{near_day, t};
use crate::ui::access::Is;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

pub const SIZE: (f32, f32) = (848.0, 446.0);
const PRESETS: usize = 4;
/// The line, the type, the category, the account and the date.
const STOPS: usize = 5;

pub struct Log {
    pub field: TextField,
    fresh: bool,
    put: Option<String>,
    // what was chosen by hand goes before what the line says
    income: Option<bool>,
    category: Option<Category>,
    pub account: Account,
    day: Option<NaiveDate>,
    /// Where Tab has gone.
    at: usize,
    /// Saving was tried without an amount.
    missing: bool,
}

impl Log {
    pub fn new(account: Account) -> Log {
        Log {
            field: TextField::new("", false), fresh: true, put: None, income: None, category: None, account, day: None, at: 0,
            missing: false,
        }
    }

    fn draft(&self, cx: &Cx) -> Draft {
        let mut d = read_line(&self.field.text(), cx.finance.currency);
        if let Some(i) = self.income {
            d.income = i;
        }
        if let Some(c) = self.category {
            d.category = c;
        }
        if !Category::of(d.income).contains(&d.category) {
            d.category = Category::Other;
        }
        d
    }

    fn day(&self, cx: &Cx, d: &Draft) -> NaiveDate {
        self.day.unwrap_or(crate::finance::day_of(cx.time, d.yesterday))
    }

    /// The entry, once there is an amount.
    pub fn entry(&mut self, cx: &Cx) -> Option<Entry> {
        let d = self.draft(cx);
        self.missing = d.amount.is_none();
        let day = days::key(self.day(cx, &d));
        Some(Entry { day, income: d.income, amount: d.amount?, category: d.category, account: self.account, note: d.note, ..Entry::default() })
    }

    pub fn act(&mut self, what: Do, cx: &Cx) {
        match what {
            Do::Income(on) => {
                self.income = Some(on);
                self.category = self.category.filter(|c| Category::of(on).contains(c));
            }
            Do::Category(c) => self.category = Some(c),
            Do::Account(a) => self.account = a,
            Do::Day(by) => {
                let today = days::date(cx.time);
                let day = self.day(cx, &self.draft(cx));
                self.day = Some(days::plus(day, by).min(today));
            }
            Do::Preset(line) => self.put = Some(line),
            _ => return,
        }
        self.fresh = true; // (back to typing)
    }

    /// The choice Tab has gone to.
    pub fn chooses(&self) -> Option<&'static str> {
        [None, Some("finance.type"), Some("finance.category"), Some("finance.account"), Some("finance.date")][self.at].map(t)
    }

    /// Tab goes from one choice to the next, the arrows change it. At either end it goes on to
    /// the buttons.
    pub fn key(&mut self, key: &Key, m: ModifiersState, cx: &Cx) -> bool {
        let by: isize = match key {
            Key::Named(NamedKey::Tab) => {
                let to = if m.shift_key() { self.at.checked_sub(1) } else { Some(self.at + 1).filter(|to| *to < STOPS) };
                self.at = to.unwrap_or(0);
                return to.is_some();
            }
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) if self.at > 0 => -1,
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) if self.at > 0 => 1,
            Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::Shift | NamedKey::Control | NamedKey::Alt) => return false,
            _ => {
                self.at = 0; // typing goes to the line
                self.missing = false;
                return false;
            }
        };
        let d = self.draft(cx);
        fn next<T: PartialEq + Copy>(all: &[T], now: T, by: isize) -> T {
            let i = all.iter().position(|x| *x == now).unwrap_or(0) as isize;
            all[(i + by).rem_euclid(all.len() as isize) as usize]
        }
        match self.at {
            1 => self.act(Do::Income(!d.income), cx),
            2 => self.act(Do::Category(next(Category::of(d.income), d.category, by)), cx),
            3 => self.act(Do::Account(next(&Account::ALL, self.account, by)), cx),
            _ => self.act(Do::Day(by as i64), cx),
        }
        true
    }

    /// Lines written before, to use again.
    fn presets(cx: &Cx, income: bool) -> Vec<String> {
        let mut out: Vec<(String, String)> = Vec::new();
        for e in cx.finance.latest() {
            let note = e.note.trim();
            if e.income == income && !note.is_empty() && !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(note)) {
                out.push((note.into(), format!("{note} {}", cx.finance.currency.plain(e.amount))));
            }
            if out.len() == PRESETS {
                break;
            }
        }
        out.into_iter().map(|p| p.1).collect()
    }

    pub fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        self.field.placeholder = if cx.listening { t("speech.listening") } else { t("finance.line") }.into();
        if let Some(s) = self.put.take() {
            self.field.set_text(&s, ui.p.text);
        }
        if std::mem::take(&mut self.fresh) {
            self.field.focus(true);
        }
        let d = self.draft(cx);
        let c = if d.income { th.accents.income } else { th.accents.expense };
        let act = |d: Do| Action::Finance(d);
        let (x, w) = (area.x + 6.0, area.w - 12.0);
        // a line around where Tab has gone
        let mark = |ui: &mut Ui<Action>, on: bool, r: Rect| if on {
            ui.p.round_rect(r.x - 6.0, r.y - 5.0, r.w + 12.0, r.h + 10.0, 16.0, c, 0.18 * ui.a);
        };

        // the line
        let mut right = x + w;
        if crate::speech::AVAILABLE {
            ui.round_button(Icon::Mic, right - 18.0, area.y + 22.0, 34.0, cx.listening.then_some(th.accents.calendar), t("speech.speak"), act(Do::Speak));
            right -= 46.0;
        }
        self.field.draw(ui, Rect::new(x, area.y + 4.0, right - x, 36.0), cx.now);

        // the type and the amount
        let y = area.y + 58.0;
        let names = [t("finance.expense"), t("finance.income")];
        let sw = names.iter().map(|n| ui.p.text_width(n, 9.0, true)).fold(60.0, f32::max) * 2.0 + 56.0;
        let r = Rect::new(x, y, sw, 32.0);
        mark(ui, self.at == 1, r);
        ui.tone = Some(c);
        ui.of(t("finance.type"), |ui| ui.segmented(r, &names, d.income as usize, |i| act(Do::Income(i == 1))));
        let (text, rgb, size) = match d.amount {
            Some(a) => (cx.finance.currency.show(a), c, 21.0),
            None if self.missing => (t("finance.no_amount").into(), th.alarm, 11.0),
            None => (cx.finance.currency.show(0), th.dim, 21.0),
        };
        ui.label(&text, x + w, y + 16.0, size, size < 18.0, rgb, Some(w - sw - 20.0), Align::Right);

        // what was logged before
        let mut left = x;
        for line in Log::presets(cx, d.income) {
            let pw = (ui.p.text_width(&line, 9.0, false) + 24.0).min(190.0);
            if left + pw > x + w {
                break;
            }
            let r = Rect::new(left, y + 46.0, pw, 28.0);
            let over = ui.hovered(r);
            ui.face(r, 14.0, over, 0.6);
            ui.label(&line, r.x + 12.0, r.y + 14.0, 9.0, false, th.text, Some(pw - 22.0), Align::Left);
            ui.click(r, &line, act(Do::Preset(line.clone())));
            left += pw + 8.0;
        }

        let choice = |ui: &mut Ui<Action>, r: Rect, name: &str, on: bool, a: Do| {
            let rgb = if on {
                ui.filled(r, r.h / 2.0, c)
            } else {
                let over = ui.hovered(r);
                ui.face(r, r.h / 2.0, over, 1.0);
                th.text
            };
            ui.small(name, r.x + r.w / 2.0, r.y + r.h / 2.0, 9.0, rgb, r.w - 14.0);
            ui.click_is(r, name, Is::Choice(on), act(a));
        };
        // the categories, in two rows
        let y = y + 90.0;
        ui.label(t("finance.category"), x, y + 8.0, 9.0, true, th.dim, Some(w), Align::Left);
        let all = Category::of(d.income);
        let n = 5;
        let cw = (w - 8.0 * (n - 1) as f32) / n as f32;
        let rows = all.len().div_ceil(n) as f32;
        mark(ui, self.at == 2, Rect::new(x, y + 22.0, w, 36.0 * rows - 6.0));
        ui.of = t("finance.category").into();
        for (i, cat) in all.iter().enumerate() {
            let r = Rect::new(x + (cw + 8.0) * (i % n) as f32, y + 22.0 + 36.0 * (i / n) as f32, cw, 30.0);
            choice(ui, r, cat.title(), *cat == d.category, Do::Category(*cat));
        }

        // the account and the date
        let y = y + 102.0;
        let half = w * 0.6;
        ui.label(t("finance.account"), x, y + 8.0, 9.0, true, th.dim, Some(half), Align::Left);
        let aw = (half - 24.0) / 4.0;
        mark(ui, self.at == 3, Rect::new(x, y + 22.0, half, 30.0));
        ui.of = t("finance.account").into();
        for (i, a) in Account::ALL.into_iter().enumerate() {
            choice(ui, Rect::new(x + (aw + 8.0) * i as f32, y + 22.0, aw, 30.0), a.title(), a == self.account, Do::Account(a));
        }
        ui.of.clear();
        let (dx, dw) = (x + half + 28.0, w - half - 28.0);
        ui.label(t("finance.date"), dx, y + 8.0, 9.0, true, th.dim, Some(dw), Align::Left);
        mark(ui, self.at == 4, Rect::new(dx, y + 22.0, dw, 30.0));
        let (day, today) = (self.day(cx, &d), days::date(cx.time));
        let more = (day < today).then_some(act(Do::Day(1)));
        let shown = if day == days::plus(today, -1) { t("yesterday").into() } else { near_day(day, today) };
        ui.of(t("finance.date"), |ui| ui.stepper(dx, y + 37.0, dw, &shown, (t("less"), Some(act(Do::Day(-1)))), (t("more"), more)));

        // save or not
        let cy = area.y + area.h - 22.0;
        let mut right = x + w;
        for (key, main) in [("tasks.save", true), ("tasks.cancel", false)] {
            let bw = (ui.p.text_width(t(key), 9.5, true) + 28.0).max(96.0);
            let r = Rect::new(right - bw, cy - 17.0, bw, 34.0);
            if main {
                ui.tint_button(r, t(key), c, act(Do::Save));
            } else {
                ui.button(r, t(key), act(Do::Cancel));
            }
            right -= bw + 10.0;
        }
        ui.label(t("finance.keys"), x, cy, 9.0, false, th.dim, Some(right - x - 10.0), Align::Left);
    }
}
