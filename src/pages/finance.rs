//! This month's money: what came in, what went out, what is left, and the latest entries. The
//! button "+ Log" (or a click on the numbers) opens the Quick log.

use std::time::Duration;

use chrono::Datelike;
use winit::keyboard::{Key, ModifiersState};

use super::quicklog::{self, Log};
use super::{Action, Cx, Outcome, Page, PageId, PAGE};
use crate::days;
use crate::draw::{Align, Icon};
use crate::finance::{Account, Category};
use crate::i18n::{near_day, t, tf, tn};
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

const ROWS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Log,
    Ledger,
    /// Speak an entry.
    Speak,
    /// Choose an entry of the list, or no longer.
    Mark(u64),
    Delete(u64),
    // in the Quick log
    Income(bool),
    Category(Category),
    Account(Account),
    Day(i64),
    Preset(String),
    Save,
    Cancel,
}

#[derive(Default)]
pub struct Finance {
    log: Option<Log>,
    account: Account,
    marked: Option<u64>,
}

impl Finance {
    fn save(&mut self, cx: &mut Cx) {
        let Some(l) = &mut self.log else { return };
        if let Some(e) = l.entry(cx) {
            self.account = l.account;
            cx.finance.add(cx.now, e);
            self.close(cx);
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        self.log = None;
        cx.listening = false;
    }

    fn list(&self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let th = *ui.theme;
        ui.divider(r.x, r.y + 2.0, r.h - 4.0);
        let (today, cur) = (days::date(cx.time), cx.finance.currency);
        let all = cx.finance.latest();
        if all.is_empty() {
            let (mid, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let size = ui.fitting(t("finance.none"), 11.0, true, r.w - 28.0);
            ui.label(t("finance.none"), mid, cy - 11.0, size, true, th.text, Some(r.w - 28.0), Align::Center);
            ui.small(t("finance.none_hint"), mid, cy + 13.0, 9.0, th.dim, r.w - 28.0);
            return;
        }
        let h = (r.h - 16.0) / ROWS as f32;
        for (i, e) in all.into_iter().take(ROWS).enumerate() {
            let cy = r.y + 8.0 + h * (i as f32 + 0.5);
            let row = Rect::new(r.x + 8.0, cy - h / 2.0 + 2.0, r.w - 16.0, h - 4.0);
            let on = self.marked == Some(e.id);
            if on || ui.hovered(row) {
                ui.face(row, 12.0, true, if on { 0.9 } else { 0.5 });
            }
            let name = if e.note.is_empty() { e.category.title() } else { &e.note };
            ui.click(row, name, Action::Finance(Do::Mark(e.id)));
            let c = match e.category {
                _ if e.income => th.accents.income,
                Category::Savings => th.accents.control,
                _ => th.accents.expense,
            };
            ui.p.circle(r.x + 22.0, cy - 7.0, 3.0, c, ui.a);
            let right = r.x + r.w - 18.0;
            let used = if on {
                ui.of(name, |ui| ui.round_button(Icon::Close, right - 10.0, cy, 26.0, Some(th.accents.calendar), t("tasks.delete"), Action::Finance(Do::Delete(e.id))));
                34.0
            } else {
                let text = if e.income { format!("+{}", cur.show(e.amount)) } else { cur.show(e.amount) };
                ui.label(&text, right, cy - 7.0, 9.5, true, if e.income { c } else { th.text }, Some(r.w * 0.5), Align::Right) + 10.0
            };
            let w = right - used - r.x - 34.0;
            ui.label(name, r.x + 34.0, cy - 7.0, 9.5, true, th.text, Some(w), Align::Left);
            let day = days::from_key(&e.day).map(|d| if d == days::plus(today, -1) { t("yesterday").into() } else { near_day(d, today) }).unwrap_or_default();
            let under = format!("{day} · {}", e.category.title());
            // below the amount, too
            let w = if on { w } else { right - r.x - 34.0 };
            let size = ui.fitting(&under, 8.0, false, w);
            ui.label(&under, r.x + 34.0, cy + 8.0, size, false, th.dim, Some(w), Align::Left);
        }
    }
}

impl Page for Finance {
    fn id(&self) -> PageId {
        PageId::Finance
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        if self.log.is_some() { quicklog::SIZE } else { PAGE }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        quicklog::SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        if let Some(l) = &mut self.log {
            return l.draw(ui, cx, area);
        }
        let th = *ui.theme;
        let (green, orange) = (th.accents.income, th.accents.expense);
        let today = days::date(cx.time);
        let (m, cur) = (cx.finance.month(today), cx.finance.currency);
        let act = |d: Do| Action::Finance(d);

        // what is left
        let (x, w) = (area.x + 6.0, 206.0);
        let main = if m.balance() < 0 { orange } else { green };
        let has = ui.block(main).is_some();
        let y = if has { area.y + 6.0 } else { area.y }; // (a block keeps away from the icons above it)
        ui.click(Rect::new(x, y, w, 104.0), t("finance.log"), act(Do::Log));
        ui.main(Rect::new(x - 6.0, y - 6.0, w + 8.0, 114.0), main, |ui| {
            let (th, x, w) = if has { (*ui.theme, x + 8.0, w - 20.0) } else { (*ui.theme, x, w) };
            let (green, orange) = (th.accents.income, th.accents.expense);
            let month = t(&format!("month.long.{}", today.month()));
            let title = format!("{} · {month}", t("finance.balance"));
            let size = ui.fitting(&title, 9.5, false, w * 0.95);
            ui.label(&title, x, y + 12.0, size, false, th.dim, Some(w), Align::Left);
            let left = cur.show(m.balance());
            let size = (22.0 * w / ui.p.text_width(&left, 22.0, false).max(w)).max(11.0);
            ui.label(&left, x, y + 38.0, size, false, if m.balance() < 0 { orange } else { th.text }, Some(w), Align::Left);
            let used = m.used().unwrap_or(if m.expense > 0 { 100 } else { 0 });
            ui.meter(x, y + 66.0, w, used.min(100) as f32 / 100.0, if used >= 100 { orange } else { green });
            let count = tn("finance.entries", m.count as u64);
            let cw = ui.label(&count, x + w, y + 88.0, 9.0, false, th.dim, Some(w * 0.55), Align::Right);
            if m.used().is_some() {
                ui.label(&tf("finance.used", &[("n", &used.to_string())]), x, y + 88.0, 9.0, false, th.dim, Some(w - cw - 8.0), Align::Left);
            }
        });
        let y = area.y + 136.0;
        let from = if has { x - 6.0 } else { x };
        let mut at = from + ui.pill_button(from, y, 34.0, Some(Icon::Plus), t("finance.log"), green, act(Do::Log)) + 8.0;
        if crate::speech::AVAILABLE {
            ui.round_button(Icon::Mic, at + 17.0, y + 17.0, 34.0, None, t("speech.speak"), act(Do::Speak));
            at += 42.0;
        }
        if !cx.finance.is_empty() {
            let room = x + w + 134.0 - at;
            let lw = (ui.p.text_width(t("finance.ledger"), 9.5, true) + 28.0).min(room);
            ui.button(Rect::new(at, y, lw, 34.0), t("finance.ledger"), act(Do::Ledger));
        }

        // in, out and put aside
        let (tx, tw) = (x + w + 16.0, 118.0);
        for (i, (name, v, c)) in [("finance.income", m.income, green), ("finance.expense", m.expense, orange), ("finance.savings", m.savings, th.accents.control)].into_iter().enumerate() {
            let y = area.y + 2.0 + 43.0 * i as f32;
            ui.p.round_rect(tx, y + 3.0, 2.5, 30.0, 1.2, c, ui.a);
            ui.label(t(name), tx + 12.0, y + 9.0, 8.5, false, th.dim, Some(tw - 12.0), Align::Left);
            ui.name(&cur.show(v), tx + 12.0, y + 27.0, 10.5, th.text, tw - 12.0);
        }

        let lx = tx + tw + 16.0;
        self.list(ui, cx, Rect::new(lx, area.y + 2.0, area.x + area.w - lx, 172.0));
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let Action::Finance(what) = a else { return None };
        match what {
            Do::Log => self.log = Some(Log::new(self.account)),
            Do::Speak => {
                self.log.get_or_insert_with(|| Log::new(self.account));
                cx.listening = true;
                return Some(Outcome::Listen);
            }
            Do::Ledger => return Some(match cx.finance.export() {
                Ok(p) => Outcome::OpenPath(p),
                Err(e) => Outcome::Say(e),
            }),
            Do::Mark(id) => self.marked = Some(id).filter(|_| self.marked != Some(id)),
            Do::Delete(id) => {
                cx.finance.delete(cx.now, id);
                self.marked = None;
            }
            Do::Save => self.save(cx),
            Do::Cancel => self.close(cx),
            other => {
                if let Some(l) = &mut self.log {
                    l.act(other, cx);
                }
            }
        }
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        self.marked = None;
        self.close(cx);
    }

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        self.log.iter_mut().map(|l| &mut l.field).collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.save(cx);
        None
    }

    fn key(&mut self, key: &Key, m: ModifiersState, cx: &mut Cx) -> bool {
        cx.listening = false; // typing instead
        self.log.as_mut().is_some_and(|l| l.key(key, m, cx))
    }

    fn chooses(&self) -> Option<&'static str> {
        self.log.as_ref().and_then(|l| l.chooses())
    }

    fn escaped(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.close(cx);
        None
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        self.log.as_ref().and_then(|l| l.field.frame_every())
    }
}
