//! Programs that are pinned to the Dock, and behind them some things the app itself does.

use super::{Do, Size, Widget};
use crate::control;
use crate::draw::Icon;
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::settings_window::Section;
use crate::ui::theme::{Block, Blocks};
use crate::ui::{Rect, Ui};

const PICTURE: f32 = 34.0;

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

/// In the colour theme each has the colour of its page.
fn block(b: &Blocks, icon: Icon) -> Block {
    match icon {
        Icon::Alarm | Icon::Watch => b.focus,
        Icon::Clipboard | Icon::Search => b.shelf,
        Icon::Calendar => b.calendar,
        Icon::Check => b.tasks,
        Icon::Note => b.music,
        Icon::Bell => b.prayer,
        _ => b.control,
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
        let (w, h) = ((r.w - 24.0) / across as f32, (r.h - 24.0) / down as f32);
        let pins = cx.pins.iter().map(|p| (Err(p.icon.clone()), p.name.clone(), Action::Widget(Do::Open(p.key.clone()))));
        let all = pins.chain(own(cx).into_iter().map(|(i, n, a)| (Ok(i), n, a)));
        for (i, (picture, name, act)) in all.take(across * down).enumerate() {
            let cell = Rect::new(r.x + 12.0 + w * (i % across) as f32, r.y + 12.0 + h * (i / across) as f32, w, h);
            if ui.hovered(cell) {
                ui.p.round_rect(cell.x + 2.0, cell.y + 2.0, w - 4.0, h - 4.0, 12.0, th.text, 0.10 * ui.a);
            }
            let (x, y) = (cell.x + (w - PICTURE) / 2.0, cell.y + (h - PICTURE - 22.0) / 2.0);
            match picture {
                Err(Some(art)) => ui.p.sticker(art.at(PICTURE * ui.p.scale), x, y, PICTURE, ui.a),
                other => {
                    let icon = other.unwrap_or(Icon::Computer);
                    let on = th.blocks.map(|b| block(&b, icon));
                    ui.p.circle(x + PICTURE / 2.0, y + PICTURE / 2.0, PICTURE / 2.0, on.map_or(th.text, |b| b.fill), ui.a * if on.is_some() { 1.0 } else { 0.10 });
                    ui.p.icon(icon, x + 9.0, y + 9.0, 16.0, on.map_or(th.text, |b| b.text), ui.a);
                }
            }
            // (a long name on two lines, where even small letters don't bring it onto one)
            let (cx, cy, wide) = (cell.x + w / 2.0, y + PICTURE + 13.0, w - 3.0);
            if ui.p.text_width(&name, 7.0, false) < wide {
                ui.small(&name, cx, cy, 8.5, th.dim, wide);
            } else {
                let lines = ui.p.wrapped(&name, wide, 2, 7.0);
                let top = cy - 5.0 * (lines.len() as f32 - 1.0);
                for (i, line) in lines.iter().enumerate() {
                    ui.small(line, cx, top + 10.0 * i as f32, 7.0, th.dim, wide);
                }
            }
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
