//! Where the sound comes out, and how loud each program is.

use super::list::{Group, Level, Row};
use super::Step;
use crate::control::sound::{App, Do, Kind, Output};
use crate::draw::Icon;
use crate::i18n::t;
use crate::pages::Cx;

fn output(o: &Output) -> Row {
    Row {
        icon: match o.kind {
            Kind::Headphones => Icon::Headphones,
            Kind::Screen => Icon::Screen,
            Kind::Speaker => Icon::Speaker(2),
        },
        on: o.used,
        title: o.name.clone(),
        sub: o.of.clone(),
        bad: false,
        lock: false,
        busy: false,
        button: None,
        tap: (!o.used).then(|| Step::Sound(Do::Output(o.id.clone()))),
        more: 0.0,
        level: None,
    }
}

fn app(a: &App) -> Row {
    Row {
        icon: Icon::speaker(a.level as f64 * 100.0, a.muted),
        on: false,
        title: if a.name.is_empty() { t("control.system_sounds").into() } else { a.name.clone() },
        sub: String::new(),
        bad: false,
        lock: false,
        busy: false,
        button: None,
        tap: None,
        more: 0.0,
        level: Some(Level { id: a.id.clone(), value: a.level, muted: a.muted }),
    }
}

pub fn groups(cx: &Cx) -> Vec<Group> {
    let s = &cx.control.sound.state;
    let all = [
        (t("control.outputs"), s.outputs.iter().map(output).collect::<Vec<_>>()),
        (t("control.apps"), s.apps.iter().map(app).collect()),
    ];
    all.into_iter().filter(|(_, r)| !r.is_empty()).map(|(caption, rows)| Group { caption, rows }).collect()
}
