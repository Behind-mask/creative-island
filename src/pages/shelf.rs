//! The shelf: files put down for a while, to be opened or dragged on to another program, and
//! beside them what was copied. Files stay where they are; only their places are kept.

use std::path::PathBuf;
use std::time::Duration;

use super::{transfer, Action, Cx, Outcome, Page, PageId, PAGE};
use crate::clipboard::{colour, Kind as Copied, Only};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tn};
use crate::shelf::{size_text, Item, Kind};
use crate::ui::access::Is;
use crate::ui::{Rect, Ui};

const TILES: usize = 5;
const CLIPS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// The files, or what was copied.
    Side(bool),
    Open(PathBuf),
    Remove(PathBuf),
    Clear,
    Turn(i32),
    Phone,
    Only(Only),
    Copy(u64),
    /// A favourite, or no longer.
    Keep(u64, bool),
    Forget(u64),
    History(bool),
}

#[derive(Default)]
pub struct Shelf {
    clips: bool,
    from: usize, // the first one shown
    only: Only,
}

/// A picture for a kind of file: a sheet with its ending on it.
fn sheet(ui: &mut Ui<Action>, i: &Item, cx: f32, cy: f32) {
    let th = *ui.theme;
    let a = th.accents;
    let c = match i.kind {
        Kind::Folder => return ui.p.icon(Icon::Folder, cx - 21.0, cy - 21.0, 42.0, a.shelf, ui.a),
        Kind::Picture => a.tasks,
        Kind::Sound => a.music,
        Kind::Film => a.focus,
        Kind::Text => a.control,
        Kind::Archive => a.expense,
        Kind::Other => th.dim,
    };
    ui.p.round_rect(cx - 16.0, cy - 20.0, 32.0, 40.0, 6.0, c, ui.a);
    for k in 0..2 {
        ui.p.round_rect(cx - 10.0, cy - 13.0 + 6.0 * k as f32, 20.0 - 7.0 * k as f32, 2.0, 1.0, th.on_accent, 0.55 * ui.a);
    }
    let end: String = i.path.extension().map(|e| e.to_string_lossy().chars().take(4).collect::<String>().to_uppercase()).unwrap_or_default();
    let size = (8.0 * 26.0 / ui.p.text_width(&end, 8.0, true).max(26.0)).max(5.0);
    ui.label(&end, cx, cy + 10.0, size, true, th.on_accent, None, Align::Center);
}

impl Shelf {
    fn files(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let (th, c) = (*ui.theme, ui.theme.accents.shelf);
        let act = |d: Do| Action::Shelf(d);
        let (mid, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if cx.dropping {
            let (back, much) = ui.block(c).map_or((c, 0.24), |b| (b.fill, 1.0));
            ui.p.round_rect(r.x, r.y, r.w, r.h, 22.0, back, much * ui.a);
        } else {
            ui.card(r, 22.0);
        }
        let (c, words) = ui.block(c).filter(|_| cx.dropping).map_or((c, th.text), |b| (b.text, b.text));
        let items = &cx.shelf.items;
        if cx.dropping || items.is_empty() {
            ui.p.icon(Icon::Folder, mid - 14.0, cy - 40.0, 28.0, c, ui.a);
            ui.label(t(if cx.dropping { "shelf.drop" } else { "shelf.none" }), mid, cy + 6.0, 12.0, true, words, Some(r.w - 40.0), Align::Center);
            if !cx.dropping {
                ui.label(t("shelf.none_hint"), mid, cy + 28.0, 9.5, false, th.dim, Some(r.w - 40.0), Align::Center);
            }
            return;
        }
        // the latest first
        self.from = self.from.min((items.len() - 1) / TILES * TILES);
        let w = (r.w - 72.0) / TILES as f32;
        for (i, item) in items.iter().rev().skip(self.from).take(TILES).enumerate() {
            let tile = Rect::new(r.x + 36.0 + w * i as f32 + 3.0, r.y + 6.0, w - 6.0, r.h - 12.0);
            let (over, mid) = (ui.hovered(tile), tile.x + tile.w / 2.0);
            if over {
                ui.face(tile, 16.0, true, 0.6);
            }
            let was = ui.a;
            ui.a *= if item.missing { 0.45 } else { 1.0 };
            sheet(ui, item, mid, tile.y + 32.0);
            ui.label(&item.name, mid, tile.y + 68.0, 9.0, true, th.text, Some(tile.w - 10.0), Align::Center);
            ui.a = was;
            let about = if item.missing { t("shelf.missing").into() } else { item.size.map_or(t("shelf.folder").into(), size_text) };
            ui.small(&about, mid, tile.y + 85.0, 8.0, if item.missing { th.alarm } else { th.dim }, tile.w - 8.0);
            if !item.missing {
                ui.click(tile, &item.name, act(Do::Open(item.path.clone())));
            }
            ui.of(&item.name, |ui| ui.round_button(Icon::Close, tile.x + tile.w - 13.0, tile.y + 13.0, 20.0, None, t("calendar.remove"), act(Do::Remove(item.path.clone()))));
        }
        self.turning(ui, r, items.len(), TILES);
    }

    /// Arrows at both ends of the box, when there is more than fits.
    fn turning(&self, ui: &mut Ui<Action>, r: Rect, all: usize, at_once: usize) {
        if all <= at_once {
            return;
        }
        let (cy, turn) = (r.y + r.h / 2.0, |by| Some(Action::Shelf(Do::Turn(by * at_once as i32))));
        ui.icon_button(Icon::ChevronLeft, r.x + 19.0, cy, 26.0, None, t("tasks.up"), if self.from > 0 { turn(-1) } else { None });
        ui.icon_button(Icon::ChevronRight, r.x + r.w - 19.0, cy, 26.0, None, t("tasks.down"), if self.from + at_once < all { turn(1) } else { None });
    }

    fn copied(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let (th, c) = (*ui.theme, ui.theme.accents.shelf);
        let act = |d: Do| Action::Shelf(d);
        let (mid, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        ui.card(r, 22.0);
        if !cx.clips.on {
            ui.label(t("clip.off"), mid, r.y + 22.0, 11.5, true, th.text, Some(r.w - 40.0), Align::Center);
            ui.p.text_block(t("clip.off_hint"), r.x + 40.0, r.y + 36.0, r.w - 80.0, 2, 9.0, false, th.dim, ui.a);
            let w = ui.p.text_width(t("clip.turn_on"), 9.5, true) + 28.0;
            ui.pill_button(mid - w / 2.0, r.y + r.h - 40.0, 32.0, None, t("clip.turn_on"), c, act(Do::History(true)));
            return;
        }
        let list: Vec<_> = cx.clips.items.iter().filter(|i| self.only.fits(i)).collect();
        if list.is_empty() {
            ui.label(t("clip.none"), mid, cy - 10.0, 12.0, true, th.text, Some(r.w - 40.0), Align::Center);
            ui.label(t("clip.none_hint"), mid, cy + 14.0, 9.5, false, th.dim, Some(r.w - 40.0), Align::Center);
            return;
        }
        self.from = self.from.min((list.len() - 1) / CLIPS * CLIPS);
        // two columns of two
        let (w, h) = ((r.w - 80.0) / 2.0, (r.h - 24.0) / 2.0);
        for (i, item) in list.iter().skip(self.from).take(CLIPS).enumerate() {
            let b = Rect::new(r.x + 36.0 + (w + 8.0) * (i % 2) as f32, r.y + 8.0 + (h + 8.0) * (i / 2) as f32, w, h);
            clip(ui, item, b, 2);
            let text = ui.hits.last().map(|h| h.label.clone()).unwrap_or_default();
            let star = if item.kept { "clip.unkeep" } else { "clip.keep" };
            ui.of(&text, |ui| ui.icon_button(Icon::Star(item.kept), b.x + b.w - 37.0, b.y + b.h / 2.0, 22.0, None, t(star), Some(act(Do::Keep(item.id, !item.kept)))));
            ui.of(&text, |ui| ui.round_button(Icon::Close, b.x + b.w - 13.0, b.y + b.h / 2.0, 20.0, None, t("calendar.remove"), act(Do::Forget(item.id))));
        }
        self.turning(ui, r, list.len(), CLIPS);
    }
}

/// Copy it once more.
pub fn again(cx: &Cx, id: u64) -> Option<Outcome> {
    cx.clips.get(id).map(|c| match &c.picture {
        Some(p) => Outcome::CopyPicture(p.clone()),
        None => Outcome::Copy(c.text.clone()),
    })
}

/// Something that was copied; a click copies it again.
pub fn clip(ui: &mut Ui<Action>, item: &crate::clipboard::Copied, r: Rect, lines: usize) {
    let th = *ui.theme;
    let over = ui.hovered(r);
    ui.face(r, 12.0, over, 0.9);
    let cy = r.y + r.h / 2.0;
    if let Some(p) = &item.picture {
        // all of it, however wide or high it is
        let (pw, ph) = (p.small.width() as f32, p.small.height() as f32);
        let (bw, bh) = (r.h * 1.3, r.h - 10.0);
        let k = (bw / pw).min(bh / ph);
        let (w, h) = ((pw * k).max(2.0), (ph * k).max(2.0));
        ui.p.picture(&p.small, r.x + 8.0 + (bw - w) / 2.0, cy - h / 2.0, w, h, 5.0_f32.min(w / 2.0).min(h / 2.0), ui.a);
        let (x, name) = (r.x + bw + 18.0, t("clip.picture"));
        let room = r.x + r.w - if lines > 1 { 52.0 } else { 28.0 } - x;
        if lines > 1 {
            ui.label(name, x, cy - 8.0, 9.5, true, th.text, Some(room), Align::Left);
            ui.label(&item.text, x, cy + 8.0, 8.5, false, th.dim, Some(room), Align::Left);
        } else {
            ui.label(&item.text, x, cy, 9.5, false, th.text, Some(room), Align::Left);
        }
        ui.click(r, &format!("{name}, {}", item.text), Action::Shelf(Do::Copy(item.id)));
        return;
    }
    // (a long text is not laid out for one line of it)
    let text: String = item.text.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(160).collect();
    match (item.kind, colour(&item.text)) {
        (Copied::Colour, Some(c)) => {
            ui.p.circle(r.x + 19.0, cy, 10.0, th.dim, ui.a);
            ui.p.circle(r.x + 19.0, cy, 9.0, c, ui.a);
        }
        (Copied::Link, _) => ui.p.icon(Icon::Expand, r.x + 11.0, cy - 8.0, 16.0, th.accents.control, ui.a),
        (Copied::Code, _) => _ = ui.label("{ }", r.x + 19.0, cy, 9.5, true, th.accents.expense, None, Align::Center),
        _ => ui.p.icon(Icon::Clipboard, r.x + 11.0, cy - 8.0, 16.0, th.accents.shelf, ui.a),
    }
    // (beside it are the star and the cross, where there are two lines)
    let w = r.w - if lines > 1 { 88.0 } else { 64.0 };
    let two = lines > 1 && ui.p.text_width(&text, 9.5, false) > w;
    ui.p.text_block(&text, r.x + 36.0, cy - if two { 16.0 } else { 8.0 }, w, lines, 9.5, false, th.text, ui.a);
    ui.click(r, &text, Action::Shelf(Do::Copy(item.id)));
}

impl Page for Shelf {
    fn id(&self) -> PageId {
        PageId::Shelf
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if cx.transfer.is_some() { transfer::SIZE } else { PAGE }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        transfer::SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        if let Some(s) = cx.transfer.as_ref().filter(|_| !cx.dropping) {
            return transfer::draw(ui, cx, s, area);
        }
        let th = *ui.theme;
        let act = |d: Do| Action::Shelf(d);
        let clips = self.clips && !cx.dropping;
        let names = [t("shelf.files"), t("shelf.clipboard")];
        let mut w = names.iter().map(|n| ui.p.text_width(n, 9.0, true)).fold(50.0, f32::max) + 26.0;
        // (the favourites are a star here: there is less room than in the window; where the words
        // are long or the font is wide, links, pictures and colours have the signs of
        // their tiles, so that none is left out)
        let sign = |k: Only, short: bool, on: bool| match k {
            Only::Kept => Some(Icon::Star(on)),
            Only::Of(Copied::Link) if short => Some(Icon::Expand),
            Only::Of(Copied::Picture) if short => Some(Icon::Picture),
            Only::Of(Copied::Colour) if short => Some(Icon::Dropper),
            _ => None,
        };
        let wide = |ui: &mut Ui<Action>, k: Only, name: &str, short: bool, size: f32, pad: f32| if sign(k, short, false).is_some() { 12.0 + pad } else { ui.p.text_width(t(name), size, true) + pad };
        let all = |ui: &mut Ui<Action>, short: bool, size: f32, pad: f32| Only::EACH.iter().map(|(k, name)| wide(ui, *k, name, short, size, pad) + 2.0).sum::<f32>();
        let clear = if cx.clips.can_clear() { ui.p.text_width(t("shelf.clear"), 9.5, true) + 34.0 } else { 0.0 };
        let off = ui.p.text_width(t("shortcut.off"), 9.5, true) + 34.0;
        // still too wide: first the button is a sign, then the names of the two sides are small as well
        let choices = clips && cx.clips.on && !cx.clips.items.is_empty();
        let least = if choices { all(ui, true, 7.0, 6.0) } else { 0.0 };
        let room = area.w - clear - 10.0;
        let tight = choices && least > room - 2.0 * w - off;
        if tight && least > room - 2.0 * w - 36.0 {
            w = names.iter().map(|n| ui.p.text_width(n, 7.0, true)).fold(40.0, f32::max) + 12.0;
        }
        ui.tone = Some(th.accents.shelf);
        ui.segmented(Rect::new(area.x, area.y, 2.0 * w, 28.0), &names, clips as usize, |i| act(Do::Side(i == 1)));
        let (cy, mut right) = (area.y + 14.0, area.x + area.w);
        let button = |ui: &mut Ui<Action>, right: &mut f32, name: &str, a: Do| {
            let w = ui.p.text_width(name, 9.5, true) + 26.0;
            ui.button(Rect::new(*right - w, cy - 14.0, w, 28.0), name, act(a));
            *right -= w + 8.0;
        };
        let r = Rect::new(area.x, area.y + 38.0, area.w, 134.0);
        if clips {
            if cx.clips.on {
                if tight {
                    ui.icon_button(Icon::Power, right - 14.0, cy, 28.0, None, t("shortcut.off"), Some(act(Do::History(false))));
                    right -= 36.0;
                } else {
                    button(ui, &mut right, t("shortcut.off"), Do::History(false));
                }
                if !cx.clips.items.is_empty() {
                    if cx.clips.can_clear() {
                        button(ui, &mut right, t("shelf.clear"), Do::Clear);
                    }
                    // which ones to show
                    let mut x = area.x + 2.0 * w + 10.0;
                    let (mut size, mut pad, mut short) = (8.5, 14.0, false);
                    while pad > 5.0 && all(ui, short, size, pad) > right - x {
                        if size > 7.0 {
                            size -= 0.25;
                        } else if !short {
                            (size, short) = (8.5, true);
                        } else {
                            pad -= 1.0;
                        }
                    }
                    for (k, name) in Only::EACH {
                        let kw = wide(ui, k, name, short, size, pad);
                        if x + kw > right {
                            break;
                        }
                        let b = Rect::new(x, cy - 12.0, kw, 24.0);
                        let on = self.only == k;
                        if on || ui.hovered(b) {
                            ui.face(b, 12.0, false, 1.0);
                        }
                        let c = if on { th.text } else { th.dim };
                        if let Some(i) = sign(k, short, on) {
                            ui.p.icon(i, x + kw / 2.0 - 7.0, cy - 7.0, 14.0, c, ui.a);
                        } else {
                            ui.label(t(name), x + kw / 2.0, cy, size, true, c, None, Align::Center);
                        }
                        ui.click_is(b, t(name), Is::Choice(on), act(Do::Only(k)));
                        x += kw + 2.0;
                    }
                }
            }
            return self.copied(ui, cx, r);
        }
        button(ui, &mut right, t("shelf.phone"), Do::Phone);
        if !cx.shelf.items.is_empty() {
            button(ui, &mut right, t("shelf.clear"), Do::Clear);
            let count = tn("files", cx.shelf.items.len() as u64);
            let mut text = format!("{count} · {}", size_text(cx.shelf.size()));
            let room = right - area.x - 2.0 * w - 16.0;
            if ui.p.text_width(&text, 7.5, false) > room {
                text = count;
            }
            let size = ui.fitting(&text, 9.0, false, room);
            ui.label(&text, right - 4.0, cy, size, false, th.dim, Some(room), Align::Right);
        }
        self.files(ui, cx, r);
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let what = match a {
            Action::Shelf(d) => d,
            Action::Transfer(d) => return transfer::act(d, cx),
            _ => return None,
        };
        match what {
            Do::Side(clips) => (self.clips, self.from) = (clips, 0),
            Do::Open(p) => return Some(Outcome::OpenPath(p)),
            Do::Remove(p) => cx.shelf.remove(cx.now, &p),
            Do::Clear if self.clips => cx.clips.clear(),
            Do::Clear => cx.shelf.clear(cx.now),
            Do::Turn(by) => self.from = self.from.saturating_add_signed(by as isize),
            Do::Phone => return Some(Outcome::Transfer),
            Do::Only(k) => (self.only, self.from) = (k, 0),
            Do::Copy(id) => return again(cx, id),
            Do::Forget(id) => cx.clips.remove(id),
            Do::Keep(id, on) => {
                if !cx.clips.keep(id, on) {
                    return Some(Outcome::Say(t("clip.not_kept").into()));
                }
            }
            Do::History(on) => return Some(Outcome::ClipboardHistory(on)),
        }
        None
    }

    fn left(&mut self, _cx: &mut Cx) {
        self.from = 0;
    }

    /// While a phone is connected the code stays in sight.
    fn holds(&self, cx: &Cx) -> bool {
        matches!(&cx.transfer, Some(Ok(s)) if !s.left().is_zero())
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        self.holds(cx).then_some(Duration::from_secs(1))
    }
}
