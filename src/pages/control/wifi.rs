//! The list of Wi-Fi networks, and the password of a new one.

use super::list::{Group, Row};
use super::{Blank, Control, Step, FORM};
use crate::control::fault::Fault;
use crate::control::secret::Secret;
use crate::control::wifi::{possible, Ask, Needs, Network, Ssid};
use crate::control::Near;
use crate::draw::Icon;
use crate::i18n::t;
use crate::pages::{Action, Cx, Outcome};
use crate::sys::Panel;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

/// The password of this network is being typed.
pub struct Form {
    pub ssid: Ssid,
    pub field: TextField,
    /// It is being tried: the form is out of sight, and comes back if it was wrong.
    pub sent: bool,
}

impl Form {
    fn new(ssid: Ssid) -> Form {
        let mut field = TextField::new(t("wifi.password"), false);
        field.hidden = true;
        field.focus(true);
        Form { ssid, field, sent: false }
    }
}

/// Follow what has become of the password.
pub fn settle(c: &mut Control, cx: &Cx) {
    let wifi = &cx.control.wifi;
    // (its row is gone: the radio is off, say)
    if c.form.as_ref().is_some_and(|f| wifi.find(&f.ssid).is_none()) {
        c.form = None;
    }
    let Some(f) = c.form.as_ref().filter(|f| f.sent && wifi.joining.is_none()) else { return };
    let wrong = matches!(&wifi.fault, Some((s, Fault::WrongPassword)) if *s == f.ssid);
    c.form = wrong.then(|| Form::new(f.ssid.clone()));
    c.scroll.reveal |= wrong;
}

fn row(n: &Network, cx: &Cx, form: Option<&Form>) -> Row {
    let wifi = &cx.control.wifi;
    let busy = wifi.joining.as_ref() == Some(&n.ssid);
    let fault = wifi.fault.as_ref().filter(|(s, _)| *s == n.ssid).map(|(_, f)| f);
    let typing = form.is_some_and(|f| !f.sent && f.ssid == n.ssid);
    let sub = match fault {
        _ if busy => t("control.connecting"),
        Some(f) => f.text(),
        None if n.connected => t("control.connected"),
        None if n.needs() == Needs::Settings => t("wifi.enterprise"),
        None => "",
    };
    let panel = cfg!(windows) && matches!(fault, Some(Fault::SavedPassword | Fault::NeedsSettings));
    Row {
        icon: Icon::Waves(n.waves()),
        on: n.connected,
        title: n.name(),
        sub: sub.into(),
        // (that is how it is, not something that went wrong)
        bad: fault.is_some_and(|f| *f != Fault::NeedsSettings) && !busy,
        lock: n.secured(),
        busy,
        button: match () {
            _ if busy || typing => None,
            _ if panel => Some((t("control.settings"), Step::Panel(Panel::Wifi))),
            _ if n.connected => Some((t("control.disconnect"), Step::Leave)),
            _ => None,
        },
        tap: (!n.connected && wifi.joining.is_none() && !typing).then(|| Step::Network(n.ssid.clone())),
        more: if typing { FORM } else { 0.0 },
        level: None,
    }
}

/// What the list shows; or why there is none.
pub fn groups(cx: &Cx, form: Option<&Form>) -> (Vec<Group>, Option<Blank>) {
    let list = match &cx.control.wifi.list {
        None => return (Vec::new(), None),
        Some(Err(f)) => {
            // (the name in use is no secret, only the ones around)
            let used = cx.control.state.network.iter().map(|name| Row {
                icon: Icon::Waves(3), on: true, title: name.clone(), sub: t("control.connected").into(), bad: false, lock: false, busy: false,
                button: Some((t("control.disconnect"), Step::Leave)), tap: None, more: 0.0, level: None,
            }).collect::<Vec<_>>();
            let used = if used.is_empty() { Vec::new() } else { vec![Group { caption: t("control.connected"), rows: used }] };
            let blank = if *f == Fault::NotAllowed && cfg!(any(windows, test)) {
                Blank { icon: Icon::Location, title: t("wifi.location"), text: t("wifi.location_why").into(), button: Some((t("wifi.location_open"), Step::Panel(Panel::Location))) }
            } else {
                Blank { icon: Icon::Info, title: t("control.failed"), text: if *f == Fault::Other(String::new()) { String::new() } else { f.text().into() }, button: Some((t("control.again"), Step::Again)) }
            };
            return (used, Some(blank));
        }
        Some(Ok(l)) if l.is_empty() => {
            return (Vec::new(), Some(Blank { icon: Icon::Wifi(true), title: t("wifi.none"), text: t("wifi.none_hint").into(), button: Some((t("control.again"), Step::Again)) }));
        }
        Some(Ok(l)) => l,
    };
    let of = |want: &dyn Fn(&Network) -> bool| list.iter().filter(|n| want(n)).map(|n| row(n, cx, form)).collect::<Vec<_>>();
    let all = [
        (t("control.connected"), of(&|n| n.connected)),
        (t("wifi.known"), of(&|n| !n.connected && n.known.is_some())),
        (t("wifi.others"), of(&|n| !n.connected && n.known.is_none())),
    ];
    (all.into_iter().filter(|(_, r)| !r.is_empty()).map(|(caption, rows)| Group { caption, rows }).collect(), None)
}

/// The field, a button to see what is typed, and one to connect.
pub fn form(ui: &mut Ui<Action>, f: &mut Form, cx: &Cx, r: Rect) -> Rect {
    let th = *ui.theme;
    let cy = r.y + 18.0;
    let ready = possible(&f.field.text());
    let mut right = r.x + r.w;
    let label = t("control.connect");
    let w = (ui.p.text_width(label, 9.5, true) + 30.0).max(84.0);
    // (eight letters at least)
    ui.filled_button(Rect::new(right - w, cy - 16.0, w, 32.0), label, th.accents.control, ready.then_some(Action::Near(Step::Join)));
    right -= w + 8.0;
    let label = t("tasks.cancel");
    let w = (ui.p.text_width(label, 9.5, true) + 26.0).max(70.0);
    ui.button(Rect::new(right - w, cy - 16.0, w, 32.0), label, Action::Near(Step::Cancel));
    right -= w + 8.0;
    let hidden = f.field.hidden;
    let field = Rect::new(r.x, cy - 17.0, right - r.x - 40.0, 34.0);
    if f.field.focused {
        // (a line only: on glass the field is see-through)
        ui.p.frame(field.x - 0.75, field.y - 0.75, field.w + 1.5, field.h + 1.5, 10.75, 1.5, th.accents.control, 0.9 * ui.a);
    }
    f.field.draw(ui, field, cx.now);
    ui.icon_button(Icon::Eye(!hidden), right - 18.0, cy, 32.0, None, t(if hidden { "wifi.show" } else { "wifi.hide" }), Some(Action::Near(Step::See(hidden))));
    Rect::new(field.x - 2.0, field.y - 2.0, field.w + 4.0, field.h + 4.0)
}

/// A click on a network.
pub fn choose(c: &mut Control, ssid: Ssid, cx: &mut Cx) -> Option<Outcome> {
    let n = cx.control.wifi.find(&ssid)?.clone();
    c.form = None;
    (cx.control.wifi.fault, cx.control.wifi.hold) = (None, false);
    match n.needs() {
        Needs::Nothing => join(n, None, cx),
        Needs::Password => {
            c.form = Some(Form::new(ssid));
            c.scroll.reveal = true;
            cx.control.wifi.hold = true;
            None
        }
        Needs::Settings => {
            cx.control.wifi.fault = Some((ssid, Fault::NeedsSettings));
            None
        }
    }
}

/// Try the password.
pub fn send(c: &mut Control, cx: &mut Cx) -> Option<Outcome> {
    let f = c.form.as_mut().filter(|f| !f.sent)?;
    let password = Secret::new(f.field.text());
    if !possible(password.reveal()) {
        return None;
    }
    let n = cx.control.wifi.find(&f.ssid)?.clone();
    // (nothing of it stays in the field)
    *f = Form { sent: true, ..Form::new(f.ssid.clone()) };
    f.field.focus(false);
    join(n, Some(password), cx)
}

fn join(n: Network, password: Option<Secret>, cx: &mut Cx) -> Option<Outcome> {
    cx.control.wifi.join(&n);
    Some(Outcome::Near(Near::Wifi(Ask::Join(n, password))))
}

