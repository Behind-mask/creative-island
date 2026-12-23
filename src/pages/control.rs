//! Control Center: the radios, locking and sleeping, and each screen's brightness.

use super::{Action, Cx, Outcome, Page, PageId};
use crate::control::Do;
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::ui::{Axis, Rect, Ui};

const GAP: f32 = 10.0;
const TILE_H: f32 = 86.0;
/// More screens than this have no room side by side.
const SCREENS: usize = 3;

#[derive(Default)]
pub struct Control {
    /// This would cut the connection: waiting for a yes.
    sure: Option<Do>,
}

struct Tile {
    icon: Icon,
    name: &'static str,
    /// None: a button, not a switch.
    on: Option<bool>,
    act: Do,
}

fn tiles(cx: &Cx) -> Vec<Tile> {
    let s = &cx.control.state;
    let switch = |icon, name, on: Option<bool>, act: fn(bool) -> Do| on.map(|on| Tile { icon, name: t(name), on: Some(on), act: act(!on) });
    let button = |icon, name, act| Some(Tile { icon, name: t(name), on: None, act });
    [
        switch(Icon::Wifi(s.radios.wifi == Some(true)), "control.wifi", s.radios.wifi, Do::Wifi),
        switch(Icon::Bluetooth, "control.bluetooth", s.radios.bluetooth, Do::Bluetooth),
        switch(Icon::Airplane, "control.airplane", s.radios.airplane(), Do::Airplane),
        button(Icon::Lock, "control.lock", Do::Lock),
        button(Icon::Moon, "control.sleep", Do::Sleep).filter(|_| s.can_sleep),
    ].into_iter().flatten().collect()
}

impl Control {
    fn draw_tile(&self, ui: &mut Ui<Action>, r: Rect, tile: &Tile) {
        let th = *ui.theme;
        let on = tile.on == Some(true);
        let c = if ui.hovered(r) { th.control_hover } else { th.control };
        ui.p.round_rect(r.x, r.y, r.w, r.h, 16.0, c, ui.a);
        let cx = r.x + r.w / 2.0;
        let (cy, d) = (r.y + 25.0, 32.0);
        if on {
            ui.p.circle(cx, cy, d / 2.0, th.accents.control, ui.a);
        }
        let fg = if on { th.on_accent } else { th.text };
        ui.p.icon(tile.icon, cx - 9.0, cy - 9.0, 18.0, fg, ui.a);
        let name_y = if tile.on.is_some() { r.y + 54.0 } else { r.y + 60.0 };
        ui.small(tile.name, cx, name_y, 9.5, th.text, r.w - 10.0);
        if let Some(on) = tile.on {
            ui.small(t(if on { "control.on" } else { "control.off" }), cx, r.y + 71.0, 8.5, th.dim, r.w - 10.0);
        }
        ui.click(r, tile.name, Action::Control(tile.act));
    }

    fn draw_question(&self, ui: &mut Ui<Action>, r: Rect, d: Do) {
        let th = *ui.theme;
        ui.p.round_rect(r.x, r.y, r.w, r.h, 16.0, th.control, ui.a);
        let cy = r.y + r.h / 2.0;
        let (yes, no) = (Rect::new(r.x + r.w - 122.0, cy - 15.0, 110.0, 30.0), Rect::new(r.x + r.w - 242.0, cy - 15.0, 110.0, 30.0));
        let w = no.x - r.x - 30.0;
        ui.name(t("control.cut"), r.x + 16.0, cy - 10.0, 10.5, th.text, w);
        let why = t("control.cut_why");
        let size = (9.0 * (w - 1.0) / ui.p.text_width(why, 9.0, false).max(1.0)).clamp(6.0, 9.0);
        ui.label(why, r.x + 16.0, cy + 10.0, size, false, th.dim, Some(w), Align::Left);
        ui.tint_button(no, t("control.keep"), th.accents.control, Action::ControlSure(None));
        ui.tint_button(yes, t("control.turn_off"), th.accents.calendar, Action::ControlSure(Some(d)));
    }

    fn draw_screens(&self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let th = *ui.theme;
        let screens = &cx.control.state.screens;
        let n = screens.len().min(SCREENS);
        let w = (r.w - GAP * 2.0 * n.saturating_sub(1) as f32) / n.max(1) as f32;
        for (i, s) in screens.iter().take(n).enumerate() {
            let x = r.x + i as f32 * (w + GAP * 2.0);
            let name = match (s.built_in, s.name.as_str()) {
                (true, _) => t("control.brightness").to_string(),
                (false, "") => tf("control.screen", &[("n", &(i + 1).to_string())]),
                (false, name) => name.to_string(),
            };
            let percent = tf("percent", &[("n", &(s.level * 100.0).round().to_string())]);
            let pw = ui.label(&percent, x + w - 4.0, r.y + 9.0, 9.0, false, th.dim, None, Align::Right);
            // (a monitor's own name may be cut off: it is not ours to shorten)
            let size = (9.5 * (w - pw - 17.0) / ui.p.text_width(&name, 9.5, true).max(1.0)).clamp(7.0, 9.5);
            ui.label(&name, x + 4.0, r.y + 9.0, size, true, th.text, Some(w - pw - 16.0), Align::Left);
            let id = s.id;
            ui.slider(Rect::new(x, r.y + 24.0, w, 28.0), Axis::Horizontal, s.level, Some(Icon::Sun), th.accents.control, &name, move |v| Action::Control(Do::Screen(id, v)));
        }
    }
}

impl Page for Control {
    fn id(&self) -> PageId {
        PageId::Control
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let tiles = tiles(cx);
        let w = (area.w - GAP * (tiles.len() - 1) as f32) / tiles.len() as f32;
        // (few of them would be too wide)
        let w = w.min(150.0);
        let all = w * tiles.len() as f32 + GAP * (tiles.len() - 1) as f32;
        let left = area.x + (area.w - all) / 2.0;
        for (i, tile) in tiles.iter().enumerate() {
            self.draw_tile(ui, Rect::new(left + i as f32 * (w + GAP), area.y, w, TILE_H), tile);
        }
        let below = Rect::new(area.x, area.y + TILE_H + 14.0, area.w, 54.0);
        match self.sure {
            Some(d) => self.draw_question(ui, below, d),
            None => self.draw_screens(ui, cx, below),
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let d = match a {
            Action::Control(d) if cx.control.cuts_off(d) => {
                self.sure = Some(d);
                return None;
            }
            Action::Control(d) => d,
            Action::ControlSure(d) => {
                self.sure = None;
                d?
            }
            _ => return None,
        };
        self.sure = None;
        cx.control.expect(cx.now, d);
        Some(Outcome::Control(d))
    }

    fn left(&mut self, _cx: &mut Cx) {
        self.sure = None;
    }
}
