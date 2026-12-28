//! The bar at the top of the main screen, left and right of the notch: which program is in use, how
//! busy the computer is, and a menu for the system. No windows here: `app/topbar.rs` has those.

use std::time::{Duration, Instant};

use crate::control::power::End;
use crate::draw::{Align, Icon, Painter};
use crate::i18n::{t, tf};
use crate::shell::Program;
use crate::sysinfo::Link;
use crate::ui::theme::{self, Style, Theme};
use crate::ui::{hit_at, Hit, Rect, Ui};
use crate::widgets::menu::{apart as part, mark};

/// Its height (points).
pub const HIGH: f32 = 28.0;
/// Around the menu's plate, for the shadow.
pub const AROUND: f32 = 6.0;
const PAD: f32 = 6.0;
const LINE: f32 = 30.0;
const WIDE: f32 = 264.0;
/// So many programs fit into the menu.
const MOST: usize = 12;
/// A menu nobody has touched for so long goes.
const WAITS: Duration = Duration::from_secs(45);

/// What it shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The program in use; empty: the desktop.
    pub app: String,
    /// Processor and memory (percent). None: not wanted, or not known.
    pub load: (Option<u32>, Option<u32>),
    /// What comes in and goes out (bytes in a second).
    pub net: Option<(f64, f64)>,
    pub link: Option<Link>,
    /// Percent, and whether it is charging.
    pub battery: Option<(u32, bool)>,
    pub clock: String,
}

/// What was clicked on the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Menu,
    /// How busy it is: opens the system's list of programs.
    Load,
    Controls,
    Calendar,
}

/// "1.2 MB/s": as short as it can be, so that it stays in its place.
pub fn speed(bytes: f64) -> String {
    let k = bytes / 1000.0;
    let (v, unit) = match k {
        k if k < 999.5 => (k, "KB/s"),
        k if k < 999_500.0 => (k / 1000.0, "MB/s"),
        k => (k / 1e6, "GB/s"),
    };
    let v = if unit != "KB/s" && v < 9.95 { crate::i18n::decimal((v * 10.0).round() / 10.0) } else { format!("{v:.0}") };
    format!("{v} {unit}")
}

/// The bar's own colour in the glass theme: nothing is blurred behind it, but letters must be
/// readable on any wallpaper.
const GLASS: f32 = 0.86;

fn solid(th: &Theme) -> f32 {
    match th.style {
        Style::Glass => GLASS,
        // (its own grey is brighter: less may be added to that)
        Style::Gradient => 0.94,
        _ => 1.0,
    }
}

/// `middle`: this much belongs to the notch.
pub fn draw(p: &mut Painter, th: &Theme, f: &Facts, w: f32, middle: f32, pointer: Option<(f32, f32)>, open: bool) -> Vec<Hit<Press>> {
    p.clear((0.0, 0.0, w, HIGH));
    p.round_rect(0.0, 0.0, w, HIGH, 0.0, th.bg_top, solid(th));
    p.round_rect(0.0, HIGH - 1.0, w, 1.0, 0.0, th.edge, th.edge_alpha);
    let (th, mid) = (*th, HIGH / 2.0);
    let mut ui = Ui::new(p, &th, 1.0, pointer);
    let over = |ui: &mut Ui<Press>, r: Rect, on: bool, label: &str, act: Press| {
        let at = Rect::new(r.x, 3.0, r.w, HIGH - 6.0);
        if on {
            mark(ui.p, &th, at, 7.0);
        } else if ui.hovered(r) {
            ui.p.round_rect(at.x, at.y, at.w, at.h, 7.0, th.text, 0.08);
        }
        ui.click(r, label, act);
    };
    // our own sign: the notch itself
    over(&mut ui, Rect::new(6.0, 0.0, 34.0, HIGH), open, t("top.menu"), Press::Menu);
    let (pill, dot) = th.blocks.filter(|_| open).map_or((th.accents.control, th.on_accent), |b| (b.control.text, b.control.fill));
    ui.p.round_rect(14.0, mid - 4.0, 18.0, 8.0, 4.0, pill, 1.0);
    ui.p.circle(28.0, mid, 2.0, dot, 1.0);
    let (left, right) = ((w - middle) / 2.0, (w + middle) / 2.0);
    let name = if f.app.is_empty() { t("top.desktop") } else { &f.app };
    ui.name(name, 48.0, mid, 11.0, th.text, left - 48.0 - 8.0);

    // from the right; what does not fit any more is left out
    let mut x = w - 8.0;
    let wide = |ui: &mut Ui<Press>, s: &str, bold| ui.p.text_width(s, 10.0, bold);
    let own = wide(&mut ui, &f.clock, true) + 16.0;
    x -= own;
    over(&mut ui, Rect::new(x, 0.0, own, HIGH), false, &f.clock, Press::Calendar);
    ui.label(&f.clock, x + 8.0, mid, 10.0, true, th.text, None, Align::Left);
    if let Some((v, on)) = f.battery {
        let s = format!("{v} %");
        let own = wide(&mut ui, "100 %", false) + 34.0;
        if x - own > right {
            x -= own;
            over(&mut ui, Rect::new(x, 0.0, own, HIGH), false, t("home.battery"), Press::Controls);
            let c = if v <= 20 && !on { th.accents.calendar } else { th.text };
            ui.p.icon(Icon::Battery(on), x + 8.0, mid - 7.5, 15.0, if on { th.accents.tasks } else { c }, 1.0);
            ui.label(&s, x + own - 8.0, mid, 10.0, false, c, None, Align::Right);
        }
    }
    if let Some(l) = f.link.filter(|_| x - 30.0 > right) {
        x -= 30.0;
        let (icon, label) = match l {
            Link::Wifi => (Icon::Wifi(true), "top.wifi"),
            Link::Cable => (Icon::Computer, "top.cable"),
            Link::Off => (Icon::Wifi(false), "top.offline"),
        };
        over(&mut ui, Rect::new(x, 0.0, 30.0, HIGH), false, t(label), Press::Controls);
        ui.p.icon(icon, x + 8.0, mid - 7.0, 14.0, if l == Link::Off { th.dim } else { th.text }, 1.0);
    }
    if let Some((down, up)) = f.net {
        let slot = wide(&mut ui, "888 MB/s", false) + 11.0;
        let own = 2.0 * slot + 22.0;
        if x - own > right {
            x -= own;
            over(&mut ui, Rect::new(x, 0.0, own, HIGH), false, t("top.net"), Press::Load);
            for (i, v) in [down, up].into_iter().enumerate() {
                let x = x + 8.0 + (slot + 6.0) * i as f32;
                // an arrow, down or up
                let tip = if i == 0 { 3.5 } else { -3.5 };
                ui.p.polyline(&[(x + 3.0, mid - tip), (x + 3.0, mid + tip)], 1.4, th.dim, 1.0);
                ui.p.polyline(&[(x, mid + tip * 0.2), (x + 3.0, mid + tip), (x + 6.0, mid + tip * 0.2)], 1.4, th.dim, 1.0);
                ui.label(&speed(v), x + slot, mid, 10.0, false, th.text, None, Align::Right);
            }
        }
    }
    for (name, v) in [("top.memory", f.load.1), ("top.processor", f.load.0)] {
        let Some(v) = v else { continue };
        let name = t(name);
        let own = wide(&mut ui, name, false) + wide(&mut ui, "100 %", false) + 22.0;
        if x - own > right {
            x -= own;
            over(&mut ui, Rect::new(x, 0.0, own, HIGH), false, name, Press::Load);
            ui.label(name, x + 8.0, mid, 10.0, false, th.dim, None, Align::Left);
            ui.label(&format!("{v} %"), x + own - 8.0, mid, 10.0, false, if v >= 90 { th.accents.calendar } else { th.text }, None, Align::Right);
        }
    }
    ui.hits
}

/// What asks before it is done.
#[derive(Clone, Debug, PartialEq)]
pub enum Sure {
    End(End),
    /// End the program with this key and name.
    Kill(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    System,
    /// Which program to end.
    Kill,
    Sure(Sure),
}

/// A line or a button of the menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Go(Page),
    Do(Act),
    Cancel,
}

/// What it leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    TaskManager,
    Settings,
    Lock,
    Sleep,
    End(End),
    Kill(String),
}

pub struct Menu {
    pub page: Page,
    programs: Vec<Program>,
    can_sleep: bool,
    pointer: Option<(f32, f32)>,
    pressed: Option<Pick>,
    hits: Vec<Hit<Pick>>,
    touched: Instant,
    pub dirty: bool,
}

impl End {
    pub fn label(self) -> &'static str {
        t(match self {
            End::Restart => "top.restart",
            End::Off => "top.off",
            End::Leave => "top.leave",
        })
    }
}

impl Menu {
    pub fn new(programs: Vec<Program>, can_sleep: bool, now: Instant) -> Menu {
        Menu { page: Page::System, programs, can_sleep, pointer: None, pressed: None, hits: Vec::new(), touched: now, dirty: true }
    }

    /// The programs that run now.
    pub fn set_programs(&mut self, all: Vec<Program>) {
        self.dirty |= self.programs != all;
        self.programs = all;
    }

    /// The lines of the first page; a line goes before those with `true`.
    fn lines(&self) -> Vec<(Option<Icon>, String, Pick, bool)> {
        let line = |icon, label: &str, pick, apart| (Some(icon), label.to_string(), pick, apart);
        let more = |s: &str| format!("{s}…");
        let mut all = vec![
            line(Icon::Computer, t("top.tasks"), Pick::Do(Act::TaskManager), false),
            line(Icon::Stop, &more(t("top.kill")), Pick::Go(Page::Kill), false),
            line(Icon::Gear, t("tray.settings"), Pick::Do(Act::Settings), true),
            line(Icon::Lock, t("top.lock"), Pick::Do(Act::Lock), true),
        ];
        if self.can_sleep {
            all.push(line(Icon::Moon, t("top.sleep"), Pick::Do(Act::Sleep), false));
        }
        for (e, icon) in [(End::Restart, Icon::Again), (End::Off, Icon::Power), (End::Leave, Icon::Expand)] {
            all.push(line(icon, &more(e.label()), Pick::Go(Page::Sure(Sure::End(e))), false));
        }
        all
    }

    /// Its window (points).
    pub fn size(&self) -> (f32, f32) {
        let inside = match &self.page {
            Page::System => LINE * self.lines().len() as f32,
            Page::Kill => LINE * (1 + self.programs.len().clamp(1, MOST)) as f32,
            Page::Sure(_) => 112.0,
        };
        (WIDE + 2.0 * AROUND, inside + 2.0 * (PAD + AROUND))
    }

    pub fn plate(&self) -> Rect {
        let (w, h) = self.size();
        Rect::new(AROUND, AROUND, w - 2.0 * AROUND, h - 2.0 * AROUND)
    }

    fn at(&self, p: Option<(f32, f32)>) -> Option<Pick> {
        let (x, y) = p?;
        hit_at(&self.hits, x, y).map(|h| h.action(x, y))
    }

    pub fn moved(&mut self, at: Option<(f32, f32)>, now: Instant) {
        self.dirty |= self.at(at) != self.at(self.pointer);
        (self.pointer, self.touched) = (at, now);
    }

    pub fn press(&mut self) {
        self.pressed = self.at(self.pointer);
    }

    /// It was pressed and let go on the same line: what is to be done now. `Some(None)`: only close it.
    pub fn release(&mut self) -> Option<Option<Act>> {
        let was = self.pressed.take()?;
        match self.at(self.pointer).filter(|p| *p == was)? {
            Pick::Go(page) => {
                (self.page, self.dirty) = (page, true);
                self.hits.clear();
                None
            }
            Pick::Do(a) => Some(Some(a)),
            Pick::Cancel => Some(None),
        }
    }

    pub fn ends(&self) -> Instant {
        self.touched + WAITS
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let ((w, h), m) = (self.size(), self.plate());
        p.clear((0.0, 0.0, w, h));
        theme::plate(p, th, (m.x, m.y, m.w, m.h), 14.0, None);
        // (what ends something is a red block where there are blocks)
        let mut own = *th;
        if let Some(b) = th.blocks {
            (own.accents.calendar, own.on_accent) = (b.calendar.fill, b.calendar.text);
        }
        // (a plain button would hardly be seen on bright glass)
        if th.style.is_clear() {
            (own.control, own.control_hover) = (th.control_hover, th.faint);
        }
        let mut ui = Ui::new(p, &own, 1.0, self.pointer);
        let row = |i: usize| Rect::new(m.x + PAD, m.y + PAD + LINE * i as f32, m.w - 2.0 * PAD, LINE);
        let over = |ui: &mut Ui<Pick>, r: Rect| {
            if ui.hovered(r) { mark(ui.p, th, r, 8.0) } else { (th.text, th.dim) }
        };
        match self.page.clone() {
            Page::System => for (i, (icon, label, pick, apart)) in self.lines().into_iter().enumerate() {
                let r = row(i);
                if apart {
                    part(ui.p, th, r);
                }
                let (text, dim) = over(&mut ui, r);
                if let Some(icon) = icon {
                    ui.p.icon(icon, r.x + 9.0, r.y + LINE / 2.0 - 7.0, 14.0, dim, 1.0);
                }
                ui.label(&label, r.x + 33.0, r.y + LINE / 2.0, 10.0, false, text, Some(r.w - 41.0), Align::Left);
                ui.click(r, &label, pick);
            },
            Page::Kill => {
                let r = row(0);
                ui.label(t("top.kill"), r.x + 10.0, r.y + LINE / 2.0, 10.0, true, th.text, Some(r.w - 44.0), Align::Left);
                ui.icon_button(Icon::Close, r.x + r.w - 16.0, r.y + LINE / 2.0, 22.0, None, t("timer.cancel"), Some(Pick::Cancel));
                if self.programs.is_empty() {
                    let r = row(1);
                    ui.label(t("top.kill_none"), r.x + 10.0, r.y + LINE / 2.0, 10.0, false, th.dim, Some(r.w - 20.0), Align::Left);
                }
                for (i, a) in self.programs.iter().take(MOST).enumerate() {
                    let r = row(i + 1);
                    let (text, _) = over(&mut ui, r);
                    let cy = r.y + LINE / 2.0;
                    match &a.icon {
                        Some(art) => ui.p.image(art.at(18.0 * ui.p.scale), r.x + 8.0, cy - 9.0, 18.0, 4.0, 1.0),
                        None => ui.p.round_rect(r.x + 8.0, cy - 9.0, 18.0, 18.0, 5.0, own.control_hover, 1.0),
                    }
                    ui.name(&a.name, r.x + 33.0, cy, 10.0, text, r.w - 41.0);
                    ui.click(r, &a.name, Pick::Go(Page::Sure(Sure::Kill(a.key.clone(), a.name.clone()))));
                }
            }
            Page::Sure(s) => {
                let (title, why, yes, act) = match s {
                    Sure::End(e) => (format!("{}?", e.label()), t("top.save_first"), e.label(), Act::End(e)),
                    Sure::Kill(key, name) => (tf("top.kill_sure", &[("name", &name)]), t("top.kill_lost"), t("top.kill_yes"), Act::Kill(key)),
                };
                let (x, w) = (m.x + 16.0, m.w - 32.0);
                ui.name(&title, x, m.y + 24.0, 11.0, th.text, w);
                ui.p.text_block(why, x, m.y + 38.0, w, 2, 9.5, false, th.dim, 1.0);
                let (no, b) = (92.0, w - 100.0);
                let y = m.y + m.h - 44.0;
                ui.button(Rect::new(x, y, no, 30.0), t("timer.cancel"), Pick::Cancel);
                ui.filled_button(Rect::new(x + no + 8.0, y, b, 30.0), yes, own.accents.calendar, Some(Pick::Do(act)));
            }
        }
        self.hits = ui.hits;
        (0.0, 0.0, w, h)
    }
}

/// The notch at rest is about this wide (points); its sides stay free when nothing is known.
pub const NOTCH: f32 = 230.0;

/// How wide the program's name may be is up to it: nothing to know beforehand.
#[cfg(test)]
pub fn sample() -> Facts {
    Facts {
        app: "Text Editor".into(), load: (Some(100), Some(71)), net: Some((123_400_000.0, 12_000.0)), link: Some(Link::Wifi),
        battery: Some((100, true)), clock: "Wed 30 Dec  23:59".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::TextEngine;
    use crate::i18n::{self, Lang};
    use tiny_skia::Pixmap;

    fn shot(f: &Facts, w: f32, middle: f32, th: &Theme, text: &mut TextEngine) -> (Pixmap, Vec<Hit<Press>>) {
        let mut pm = Pixmap::new(w as u32 * 2, HIGH as u32 * 2).unwrap();
        let hits = draw(&mut Painter::new(pm.as_mut(), 2.0, text), th, f, w, middle, None, false);
        (pm, hits)
    }

    #[test]
    fn as_fast_as_it_is() {
        i18n::choose("en");
        let all = [0.0, 499.0, 12_300.0, 999_400.0, 999_600.0, 1_240_000.0, 45_600_000.0, 999_600_000.0].map(speed);
        assert_eq!(all, ["0 KB/s", "0 KB/s", "12 KB/s", "999 KB/s", "1 MB/s", "1.2 MB/s", "46 MB/s", "1 GB/s"]);
    }

    /// Nothing is under the notch or cut off, however narrow the screen is.
    #[test]
    fn it_leaves_the_middle_free() {
        let mut text = TextEngine::new();
        for l in Lang::ALL {
            i18n::choose(l.code());
            for (w, least) in [(900.0, 4), (1366.0, 7), (1920.0, 7)] {
                let (_, hits) = shot(&sample(), w, NOTCH, &Theme::dark(), &mut text);
                assert!(hits.len() >= least - 1, "{} {w}: {}", l.code(), hits.len());
                for h in &hits {
                    let r = h.rect;
                    assert!(r.x + r.w <= (w - NOTCH) / 2.0 || r.x >= (w + NOTCH) / 2.0, "{} {w}: {r:?}", l.code());
                    assert!(r.x >= 0.0 && r.x + r.w <= w);
                }
            }
        }
        i18n::choose("en");
        assert!(text.cut.is_empty(), "{:?}", text.cut);
    }

    fn programs() -> Vec<Program> {
        ["Files", "Text Editor", "Firefox"].map(|n| Program { key: n.to_lowercase(), name: n.into(), icon: None }).into()
    }

    /// Everything on the bar, in each theme; on glass over a white and a black wallpaper.
    #[test]
    fn the_bar_can_be_read() {
        use crate::widgets::menu::contrast;
        for (name, th) in theme::all() {
            let k = solid(&th);
            for paper in [0.0, 1.0] {
                let on = |v: f32| v * k + paper * (1.0 - k);
                let under = (on(th.bg_top.0), on(th.bg_top.1), on(th.bg_top.2));
                for c in [th.text, th.dim, th.accents.calendar] {
                    assert!(contrast(c, under) >= 4.5, "{name} {paper}: {}", contrast(c, under));
                }
            }
        }
    }

    /// On Linux the letters may be wider: a tenth of the room stays free.
    #[test]
    fn there_is_room_for_wider_letters() {
        let mut text = TextEngine::new();
        for l in Lang::ALL {
            i18n::choose(l.code());
            let m = Menu::new(programs(), true, Instant::now());
            for (_, label, ..) in m.lines() {
                assert!(1.1 * text.width(&label, 10.0, false) <= WIDE - 2.0 * PAD - 41.0, "{}: {label}", l.code());
            }
        }
        i18n::choose("en");
    }

    /// Click the line that does this.
    fn click(m: &mut Menu, text: &mut TextEngine, what: &Pick) -> Option<Option<Act>> {
        let (w, h) = m.size();
        let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
        m.draw(&mut Painter::new(pm.as_mut(), 1.0, text), &Theme::dark());
        let r = m.hits.iter().find(|h| h.action(h.rect.x, h.rect.y) == *what).unwrap_or_else(|| panic!("no {what:?}")).rect;
        assert!(r.x >= 0.0 && r.y + r.h <= h);
        m.moved(Some((r.x + 5.0, r.y + 5.0)), Instant::now());
        m.press();
        m.release()
    }

    /// Nothing that ends something is done with one click.
    #[test]
    fn it_asks_first() {
        let mut text = TextEngine::new();
        for l in Lang::ALL {
            i18n::choose(l.code());
            for e in [End::Restart, End::Off, End::Leave] {
                let mut m = Menu::new(programs(), true, Instant::now());
                assert!(m.lines().iter().all(|(_, _, p, _)| !matches!(p, Pick::Do(Act::End(_) | Act::Kill(_)))));
                assert_eq!(click(&mut m, &mut text, &Pick::Go(Page::Sure(Sure::End(e)))), None);
                m.press();
                assert_eq!(m.release(), None, "a second click at the same place does nothing");
                assert_eq!(click(&mut m, &mut text, &Pick::Do(Act::End(e))), Some(Some(Act::End(e))));
                assert_eq!(click(&mut m, &mut text, &Pick::Cancel), Some(None));
            }
            let mut m = Menu::new(programs(), true, Instant::now());
            assert_eq!(click(&mut m, &mut text, &Pick::Go(Page::Kill)), None);
            let one = Page::Sure(Sure::Kill("firefox".into(), "Firefox".into()));
            assert_eq!(click(&mut m, &mut text, &Pick::Go(one)), None);
            assert_eq!(click(&mut m, &mut text, &Pick::Do(Act::Kill("firefox".into()))), Some(Some(Act::Kill("firefox".into()))));
            let mut m = Menu::new(Vec::new(), false, Instant::now());
            assert_eq!(click(&mut m, &mut text, &Pick::Go(Page::Kill)), None);
            click(&mut m, &mut text, &Pick::Cancel);
            assert!(text.cut.is_empty(), "{}: {:?}", l.code(), text.cut);
        }
        i18n::choose("en");
    }

    /// Pictures to look at: UI_GALLERY=folder.
    #[test]
    #[ignore]
    fn topbar_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut text = TextEngine::new();
        for (name, th) in theme::all() {
            shot(&sample(), 1366.0, NOTCH, &th, &mut text).0.save_png(dir.join(format!("bar-{name}.png"))).unwrap();
            let mut pm = Pixmap::new(1366 * 2, HIGH as u32 * 2).unwrap();
            draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th, &Facts { load: (Some(34), Some(93)), battery: Some((15, false)), ..sample() }, 1366.0, NOTCH, Some((1300.0, 10.0)), true);
            pm.save_png(dir.join(format!("bar-{name}-open.png"))).unwrap();
            for (page, what) in [("system", Page::System), ("kill", Page::Kill), ("sure", Page::Sure(Sure::End(End::Off))), ("end", Page::Sure(Sure::Kill("a".into(), "Firefox".into())))] {
                let mut m = Menu::new(programs(), true, Instant::now());
                m.page = what;
                let (w, h) = m.size();
                let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                m.pointer = Some((60.0, AROUND + PAD + 1.5 * LINE));
                m.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th);
                pm.save_png(dir.join(format!("top-{name}-{page}.png"))).unwrap();
            }
        }
    }
}
