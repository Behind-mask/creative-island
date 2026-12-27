//! The list of Bluetooth devices, and the questions while one is paired.

use super::list::{Group, Row};
use super::{Blank, Control, Step, FORM};
use crate::control::bluetooth::{Answer, Ask, Device, Offer, Question};
use crate::control::fault::Fault;
use crate::control::secret::Secret;
use crate::control::Near;
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, Outcome};
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

const QUESTION: f32 = 78.0;

fn row(d: &Device, cx: &Cx) -> Row {
    let bt = &cx.control.bluetooth;
    let busy = bt.busy.as_ref() == Some(&d.id);
    let fault = bt.fault.as_ref().filter(|(i, _)| *i == d.id).map(|(_, f)| f);
    let question = bt.question.as_ref().filter(|(i, _)| *i == d.id).map(|(_, q)| q);
    let offer = d.offers();
    let sub = match fault {
        _ if busy && offer == Offer::Pair => t("bluetooth.pairing").to_string(),
        _ if busy && d.connected => t("bluetooth.disconnecting").to_string(),
        _ if busy => t("control.connecting").to_string(),
        Some(f) => f.text().to_string(),
        None if d.connected => match d.battery {
            Some(b) => tf("bluetooth.battery", &[("state", t("control.connected")), ("percent", &tf("percent", &[("n", &b.to_string())]))]),
            None => t("control.connected").to_string(),
        },
        None if offer == Offer::Nothing => t("bluetooth.by_itself").to_string(),
        None => String::new(),
    };
    let word = match offer {
        Offer::Pair => Some("bluetooth.pair"),
        Offer::Connect => Some("control.connect"),
        Offer::Disconnect => Some("control.disconnect"),
        Offer::Nothing => None,
    };
    let free = bt.busy.is_none();
    let step = || Step::Device(d.id.clone());
    Row {
        icon: d.kind.icon(),
        on: d.connected,
        title: d.name.clone(),
        sub,
        bad: fault.is_some() && !busy,
        lock: false,
        busy: busy && question.is_none(),
        button: word.filter(|_| free).map(|w| (t(w), step())),
        // (a click beside the button does not cut anything off)
        tap: (free && matches!(offer, Offer::Pair | Offer::Connect)).then(step),
        more: match question {
            Some(Question::Code) => FORM,
            Some(_) => QUESTION,
            None => 0.0,
        },
        level: None,
    }
}

pub fn groups(cx: &Cx) -> (Vec<Group>, Option<Blank>) {
    let list = match &cx.control.bluetooth.list {
        None => return (Vec::new(), None),
        Some(Err(f)) => {
            let text = if *f == Fault::Other(String::new()) { String::new() } else { f.text().into() };
            return (Vec::new(), Some(Blank { icon: Icon::Info, title: t("control.failed"), text, button: Some((t("control.again"), Step::Again)) }));
        }
        Some(Ok(l)) if l.is_empty() => {
            if cx.control.bluetooth.searching {
                return (Vec::new(), None);
            }
            let button = Some((t("control.again"), Step::Again));
            return (Vec::new(), Some(Blank { icon: Icon::Bluetooth, title: t("bluetooth.none"), text: t("bluetooth.none_hint").into(), button }));
        }
        Some(Ok(l)) => l,
    };
    let of = |want: &dyn Fn(&Device) -> bool| list.iter().filter(|d| want(d)).map(|d| row(d, cx)).collect::<Vec<_>>();
    let all = [
        (t("control.connected"), of(&|d| d.connected)),
        (t("bluetooth.paired"), of(&|d| !d.connected && d.paired)),
        (t("bluetooth.others"), of(&|d| !d.connected && !d.paired)),
    ];
    (all.into_iter().filter(|(_, r)| !r.is_empty()).map(|(caption, rows)| Group { caption, rows }).collect(), None)
}

/// The question, as long as its device is in the list.
pub fn asked(cx: &Cx) -> Option<&(String, Question)> {
    cx.control.bluetooth.question.as_ref().filter(|(id, _)| cx.control.bluetooth.find(id).is_some())
}

/// A field for the code while the device asks for one.
pub fn settle(c: &mut Control, cx: &Cx) {
    let id = asked(cx).map(|(id, _)| id.clone());
    if c.asked != id {
        c.scroll.reveal |= id.is_some();
        c.asked = id;
        c.code = matches!(asked(cx), Some((_, Question::Code))).then(|| {
            let mut f = TextField::new(t("bluetooth.code"), false);
            f.focus(true);
            f
        });
    }
}

fn buttons(ui: &mut Ui<Action>, right: f32, cy: f32, yes: Option<&str>) -> f32 {
    let th = *ui.theme;
    let mut x = right;
    if let Some(label) = yes {
        let w = (ui.p.text_width(label, 9.5, true) + 30.0).max(84.0);
        ui.filled_button(Rect::new(x - w, cy - 16.0, w, 32.0), label, th.accents.control, Some(Action::Near(Step::Say(true))));
        x -= w + 8.0;
    }
    let label = t("tasks.cancel");
    let w = (ui.p.text_width(label, 9.5, true) + 26.0).max(70.0);
    ui.button(Rect::new(x - w, cy - 16.0, w, 32.0), label, Action::Near(Step::Say(false)));
    x - w - 8.0
}

/// The question below the device's row. Returns where the field is, if there is one.
pub fn question(ui: &mut Ui<Action>, code: Option<&mut TextField>, cx: &Cx, r: Rect) -> Option<Rect> {
    let th = *ui.theme;
    let (_, q) = cx.control.bluetooth.question.as_ref()?;
    let (shown, what, yes) = match q {
        Question::Code => {
            let f = code?;
            let ready = !f.text().trim().is_empty();
            let left = buttons(ui, r.x + r.w, r.y + 18.0, ready.then(|| t("bluetooth.pair")));
            let place = Rect::new(r.x, r.y + 1.0, left - r.x, 34.0);
            f.draw(ui, place, cx.now);
            return Some(place);
        }
        Question::Same(c) => (c, "bluetooth.same", Some(t("bluetooth.pair"))),
        Question::Type(c) => (c, "bluetooth.type", None),
    };
    // the digits apart, so that they are easy to compare
    let apart: String = shown.chars().flat_map(|c| [c, '\u{2009}']).collect();
    ui.label(apart.trim_end(), r.x, r.y + 16.0, 20.0, false, th.text, None, Align::Left);
    let left = buttons(ui, r.x + r.w, r.y + 34.0, yes);
    ui.p.text_block(t(what), r.x, r.y + 34.0, left - r.x - 4.0, 2, 9.0, false, th.dim, ui.a);
    None
}

/// The button of a device.
pub fn choose(id: String, cx: &mut Cx) -> Option<Outcome> {
    let offer = cx.control.bluetooth.find(&id)?.offers();
    let ask = match offer {
        Offer::Pair => Ask::Pair(id.clone()),
        Offer::Connect | Offer::Disconnect => Ask::Link(id.clone(), offer == Offer::Connect),
        Offer::Nothing => return None,
    };
    cx.control.bluetooth.start(&id);
    Some(Outcome::Near(Near::Bluetooth(ask)))
}

/// Yes (with the code, when one was typed) or no.
pub fn say(c: &mut Control, yes: bool, cx: &mut Cx) -> Option<Outcome> {
    let (_, q) = cx.control.bluetooth.question.as_ref()?;
    let answer = match (yes, q) {
        (false, _) => Answer::No,
        (true, Question::Code) => {
            let code = c.code.as_ref()?.text().trim().to_string();
            if code.is_empty() {
                return None;
            }
            Answer::Code(Secret::new(code))
        }
        (true, _) => Answer::Yes,
    };
    // (the device answers in a moment: "pairing" until then)
    cx.control.bluetooth.question = None;
    (c.code, c.asked) = (None, None);
    Some(Outcome::Near(Near::Bluetooth(Ask::Answer(answer))))
}
