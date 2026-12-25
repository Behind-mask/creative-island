//! Programs that are pinned to the Dock, and behind them some things the app itself does.

use super::{Do, Size, Widget};
use crate::control;
use crate::draw::Icon;
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::settings_window::Section;
use crate::ui::{Rect, Ui};

const PICTURE: f32 = 36.0;

pub struct Shortcuts;

/// How many are side by side, and below each other.
fn cells(size: Size) -> (usize, usize) {
    match size {
        Size::Small => (2, 2),
        Size::Medium => (4, 2),
        Size::Tall => (2, 4),
        Size::Large => (4, 4),
    }
}

fn own(cx: &Cx) -> Vec<(Icon, String, Action)> {
    let mut all = vec![
        (Icon::Crop, t("capture").into(), Action::Capture),
        (Icon::Alarm, tf("timer.min", &[("n", "5")]), Action::StartTimer(300.0)),
        (Icon::Search, t("ask").into(), Action::GoTo(PageId::Ask)),
        (Icon::Lock, t("control.lock").into(), Action::Control(control::Do::Lock)),
        (Icon::Watch, t("pomodoro").into(), Action::StartPomodoro),
        (Icon::Gear, t("tray.settings").into(), Action::Settings(Section::General)),
    ];
    for (icon, p) in [(Icon::Clipboard, PageId::Shelf), (Icon::Calendar, PageId::Calendar), (Icon::Sliders, PageId::Control), (Icon::Check, PageId::Tasks), (Icon::Note, PageId::Music), (Icon::Bell, PageId::Reminder)] {
        if cx.pages.contains(&p) {
            all.push((icon, p.title().into(), Action::GoTo(p)));
        }
    }
    all
}

impl Widget for Shortcuts {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        let th = *ui.theme;
        let (across, down) = cells(size);
        let (w, h) = ((r.w - 16.0) / across as f32, (r.h - 16.0) / down as f32);
        let pins = cx.pins.iter().map(|p| (Err(p.icon.clone()), p.name.clone(), Action::Widget(Do::Open(p.key.clone()))));
        let all = pins.chain(own(cx).into_iter().map(|(i, n, a)| (Ok(i), n, a)));
        for (i, (picture, name, act)) in all.take(across * down).enumerate() {
            let cell = Rect::new(r.x + 8.0 + w * (i % across) as f32, r.y + 8.0 + h * (i / across) as f32, w, h);
            if ui.hovered(cell) {
                ui.p.round_rect(cell.x + 2.0, cell.y + 2.0, w - 4.0, h - 4.0, 12.0, th.control_hover, 0.55 * ui.a);
            }
            let (x, y) = (cell.x + (w - PICTURE) / 2.0, cell.y + 7.0);
            match picture {
                Err(Some(art)) => ui.p.sticker(art.at(PICTURE * ui.p.scale), x, y, PICTURE, ui.a),
                other => {
                    ui.p.round_rect(x, y, PICTURE, PICTURE, 11.0, th.control, ui.a);
                    ui.p.icon(other.unwrap_or(Icon::Computer), x + 9.0, y + 9.0, 18.0, th.text, ui.a);
                }
            }
            ui.small(&name, cell.x + w / 2.0, y + PICTURE + 13.0, 8.5, th.dim, w - 3.0);
            ui.click(cell, &name, act);
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?} {:?}", cx.pins.iter().map(|p| (&p.key, &p.name, p.icon.is_some())).collect::<Vec<_>>(), cx.pages)
    }

    fn wants_pins(&self) -> bool {
        true
    }
}
