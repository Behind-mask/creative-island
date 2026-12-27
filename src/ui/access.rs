//! What is on a window, for those who can't see it or don't use a pointer: the order in which the
//! keyboard goes through the controls, and the tree of names, roles and states that screen readers
//! get (through AccessKit). Made of what the controls note while they are drawn.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use accesskit::{Action, Live, Node, NodeId, Role, TextPosition, TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate};
use unicode_segmentation::UnicodeSegmentation;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::{Hit, HitKind, Rect};
use crate::draw::{Painter, Rgb};

/// What kind of control something is, and how it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Is {
    #[default]
    Button,
    /// On or off.
    Switch(bool),
    /// Done or not.
    Check(bool),
    /// One of several, of which one is chosen.
    Choice(bool),
    /// What is shown below it, or not.
    Tab(bool),
    /// From 0 to 1, in so many steps for the keyboard; the end is called `most`.
    Slider { at: f32, steps: u32, most: f32 },
    /// Only the pointer can do something with it.
    Thing,
}

/// A field to type in, where it was drawn.
#[derive(Clone, Debug)]
pub struct Field {
    pub rect: Rect,
    pub name: String,
    pub focused: bool,
    pub multi: bool,
    pub hidden: bool,
    /// So many controls and texts were drawn before it.
    pub hits: usize,
    pub texts: usize,
    /// Only while someone listens.
    pub written: Option<Written>,
}

#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    /// Line and byte: the caret, and where the selection began.
    pub caret: (usize, usize),
    pub anchor: (usize, usize),
}

/// A text as it was drawn (pixels of the window).
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub rect: Rect,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Hit(usize),
    Field(usize),
}

/// Something the keyboard or a screen reader can go to. It keeps its number from frame to frame,
/// as long as it has the same name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub id: u64,
    pub rect: Rect,
    pub what: What,
}

const ROOT: NodeId = NodeId(0);

/// Numbers for names; the same name again gets another one.
#[derive(Default)]
struct Ids(HashMap<u64, u32>);

impl Ids {
    fn of(&mut self, kind: &str, name: &str) -> u64 {
        let hash = |n: u32| {
            let mut h = DefaultHasher::new();
            (kind, name, n).hash(&mut h);
            h.finish().max(1) // (0 is the window)
        };
        let n = self.0.entry(hash(0)).or_default();
        *n += 1;
        hash(*n)
    }
}

/// Everything one can go to, in reading order. The first `head` controls (a header) come last:
/// what a page is about comes first.
pub fn stops<A>(hits: &[Hit<A>], fields: &[Field], head: usize) -> Vec<Stop> {
    let mut ids = Ids::default();
    let mut all = Vec::with_capacity(hits.len() + fields.len());
    let mut fields = fields.iter().enumerate().peekable();
    for i in 0..=hits.len() {
        while let Some((n, f)) = fields.next_if(|(_, f)| f.hits <= i) {
            all.push(Stop { id: ids.of("field", &f.name), rect: f.rect, what: What::Field(n) });
        }
        if let Some(h) = hits.get(i) {
            let kind = match h.is {
                Is::Button => "button",
                Is::Switch(_) => "switch",
                Is::Check(_) => "check",
                Is::Choice(_) => "choice",
                Is::Tab(_) => "tab",
                Is::Slider { .. } => "slider",
                Is::Thing => "thing",
            };
            all.push(Stop { id: ids.of(kind, &h.name()), rect: h.rect, what: What::Hit(i) });
        }
    }
    let (first, rest): (Vec<Stop>, Vec<Stop>) = all.into_iter().partition(|s| matches!(s.what, What::Hit(i) if i < head));
    rest.into_iter().chain(first).collect()
}

/// Which of the `stops` belong together: from and to (not with it). Choices and tabs of the same
/// thing do; everything else is alone.
fn group<A>(hits: &[Hit<A>], stops: &[Stop], i: usize) -> (usize, usize) {
    let kind = |i: usize| match stops[i].what {
        What::Hit(h) => match hits[h].is {
            Is::Choice(_) => Some((0, hits[h].of.as_str())),
            Is::Tab(_) => Some((1, hits[h].of.as_str())),
            _ => None,
        },
        What::Field(_) => None,
    };
    let Some(is) = kind(i) else { return (i, i + 1) };
    let from = (0..i).rev().take_while(|n| kind(*n) == Some(is)).last().unwrap_or(i);
    let to = (i..stops.len()).take_while(|n| kind(*n) == Some(is)).last().unwrap_or(i);
    (from, to + 1)
}

/// Where Tab goes from `from`. Choices that belong together are one place: the chosen one. Among
/// them the arrows go on (`beside`).
pub fn next<A>(hits: &[Hit<A>], stops: &[Stop], from: Option<u64>, back: bool) -> Option<Stop> {
    let n = stops.len();
    let on = |i: usize| matches!(stops[i].what, What::Hit(h) if matches!(hits[h].is, Is::Choice(true) | Is::Tab(true)));
    let is = |i: usize| goes(hits, &stops[i]);
    let was = from.and_then(|id| stops.iter().position(|s| s.id == id));
    let mut i = match was {
        Some(i) => if back { group(hits, stops, i).0 + n - 1 } else { group(hits, stops, i).1 },
        None => if back { n.checked_sub(1)? } else { 0 },
    };
    for _ in 0..n {
        i %= n;
        let (first, end) = group(hits, stops, i);
        let main = (first..end).find(|i| on(*i)).unwrap_or(first);
        if is(main) {
            return Some(stops[main]);
        }
        i = if back { first + n - 1 } else { end };
    }
    None
}

/// Where an arrow key goes among choices that belong together: the nearest one there. None: `from`
/// is alone.
pub fn beside<A>(hits: &[Hit<A>], stops: &[Stop], from: u64, (dx, dy): (f32, f32)) -> Option<Stop> {
    let i = stops.iter().position(|s| s.id == from)?;
    let (first, end) = group(hits, stops, i);
    if end - first < 2 {
        return None;
    }
    Some(toward(&stops[i], &stops[first..end], (dx, dy)).unwrap_or(stops[i]))
}

/// The nearest of these in a direction, first of all straight on.
fn toward(from: &Stop, among: &[Stop], (dx, dy): (f32, f32)) -> Option<Stop> {
    let mid = |s: &Stop| (s.rect.x + s.rect.w / 2.0, s.rect.y + s.rect.h / 2.0);
    let (x, y) = mid(from);
    let far = |s: &Stop| {
        let (sx, sy) = mid(s);
        let (along, across) = ((sx - x) * dx + (sy - y) * dy, ((sx - x) * dy + (sy - y) * dx).abs());
        (along > 1.0).then_some(along + 4.0 * across)
    };
    among.iter().filter_map(|s| Some((far(s)?, s))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, s)| *s)
}

/// The keyboard on a window where all controls are in sight: a Dock, a widget, its menu.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    /// Someone has asked for it. Nothing else may set this.
    pub on: bool,
    pub at: Option<Stop>,
}

/// What a key asks for, when it was not only to go somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// The control with this number is pressed, or set to this place.
    Press(usize),
    Set(usize, f32),
    /// Its menu.
    Menu,
    /// Esc.
    Leave,
    /// Tab went past the last control, or back past the first.
    Past(bool),
    /// An arrow, and there is nothing in that direction; or with Alt: to move something.
    Arrow((f32, f32)),
    Move((f32, f32)),
}

impl Keys {
    /// A key was pressed. `stops` may be only some of those that `hits` have.
    pub fn turn<A>(&mut self, hits: &[Hit<A>], stops: &[Stop], key: &Key, m: ModifiersState) -> Option<Turn> {
        let Key::Named(key) = key else { return None };
        let place = |s: &Stop| stops.iter().position(|o| o.id == s.id);
        let on = self.at.and_then(|s| stops.get(place(&s)?)).copied();
        let hit = on.and_then(|s| if let What::Hit(i) = s.what { Some((i, hits.get(i)?)) } else { None });
        let side = match key {
            NamedKey::ArrowLeft => (-1.0, 0.0),
            NamedKey::ArrowRight => (1.0, 0.0),
            NamedKey::ArrowUp => (0.0, -1.0),
            NamedKey::ArrowDown => (0.0, 1.0),
            NamedKey::Tab if !m.control_key() && !m.alt_key() => {
                let back = m.shift_key();
                let to = next(hits, stops, on.map(|s| s.id), back);
                let on = |s: Option<Stop>| s.and_then(|s| place(&s));
                let past = match (on(self.at), on(to)) {
                    (_, None) => true,
                    (Some(a), Some(b)) => if back { b >= a } else { b <= a },
                    (None, _) => false,
                };
                if past {
                    return Some(Turn::Past(back));
                }
                self.at = to;
                return None;
            }
            NamedKey::Enter | NamedKey::Space => return hit.filter(|(_, h)| !h.is_drag() && h.is != Is::Thing).map(|(i, _)| Turn::Press(i)),
            NamedKey::ContextMenu => return Some(Turn::Menu),
            NamedKey::F10 if m.shift_key() => return Some(Turn::Menu),
            NamedKey::Escape => return Some(Turn::Leave),
            _ => return None,
        };
        if m.alt_key() {
            return Some(Turn::Move(side));
        }
        let Some(s) = on else { return Some(Turn::Arrow(side)) };
        if let Some(to) = beside(hits, stops, s.id, side) {
            self.at = Some(to);
        } else if let Some((i, to)) = hit.and_then(|(i, h)| Some((i, h.stepped((side.0 - side.1) as i32)?))) {
            return Some(Turn::Set(i, to));
        } else {
            let all: Vec<Stop> = stops.iter().filter(|s| goes(hits, s)).copied().collect();
            match toward(&s, &all, side) {
                Some(to) => self.at = Some(to),
                None => return Some(Turn::Arrow(side)),
            }
        }
        None
    }

    /// Go to the first control, or the last.
    pub fn enter<A>(&mut self, hits: &[Hit<A>], stops: &[Stop], back: bool) {
        self.at = next(hits, stops, None, back);
    }

    /// The controls were drawn anew: it stays on the same one, or goes to the nearest when that is gone.
    pub fn settle<A>(&mut self, hits: &[Hit<A>], stops: &[Stop]) {
        let Some(was) = self.at else { return };
        let far = |s: &Stop| {
            let (a, b) = (s.rect, was.rect);
            (a.x + a.w / 2.0 - b.x - b.w / 2.0).hypot(a.y + a.h / 2.0 - b.y - b.h / 2.0)
        };
        let near = || stops.iter().filter(|s| goes(hits, s)).min_by(|a, b| far(a).total_cmp(&far(b)));
        self.at = stops.iter().find(|s| s.id == was.id).or_else(near).copied();
    }
}

/// Whether the keyboard goes there.
fn goes<A>(hits: &[Hit<A>], s: &Stop) -> bool {
    !matches!(s.what, What::Hit(i) if hits[i].is == Is::Thing)
}

/// The line around the control in use, light or dark as it is seen there; `c`: where nothing is behind it.
pub fn frame(p: &mut Painter, r: Rect, c: Rgb) {
    let c = p.against(r.x - 1.0, r.y + r.h / 2.0, c);
    p.frame(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, 11.0_f32.min(r.h / 2.0 + 2.0), 2.0, c, 1.0);
}

/// A window, as it was drawn last.
pub struct Scene<'a, A> {
    pub window: &'a str,
    /// What it shows now, as a heading. It is read out when it changes.
    pub title: &'a str,
    /// Its texts are news: they are read out, wherever the reader is.
    pub news: bool,
    pub hits: &'a [Hit<A>],
    pub fields: &'a [Field],
    pub head: usize,
    pub said: &'a [Said],
    /// Pixels in a point of the controls.
    pub scale: f32,
    /// In pixels.
    pub size: (f32, f32),
    /// Where the keyboard is.
    pub at: Option<u64>,
}

fn bounds(r: Rect, s: f32) -> accesskit::Rect {
    accesskit::Rect { x0: (r.x * s) as f64, y0: (r.y * s) as f64, x1: ((r.x + r.w) * s) as f64, y1: ((r.y + r.h) * s) as f64 }
}

/// The text without the mark that has no width (`draw::marked`).
fn plain(s: &str) -> &str {
    s.trim_start_matches('\u{200f}').trim()
}

struct Tree {
    nodes: Vec<(NodeId, Node)>,
    ids: Ids,
    children: Vec<NodeId>,
    /// The group that is open: what it is of, and its members.
    group: Option<(Role, String, Vec<NodeId>)>,
}

impl Tree {
    fn close_group(&mut self) {
        let Some((role, of, members)) = self.group.take() else { return };
        let id = NodeId(self.ids.of("group", &of));
        let mut g = Node::new(role);
        if !of.is_empty() {
            g.set_label(of);
        }
        g.set_children(members);
        self.nodes.push((id, g));
        self.children.push(id);
    }

    fn add(&mut self, id: NodeId, node: Node, group: Option<(Role, &str)>) {
        self.nodes.push((id, node));
        if self.group.as_ref().map(|(r, of, _)| (*r, of.as_str())) != group {
            self.close_group();
            self.group = group.map(|(r, of)| (r, of.to_string(), Vec::new()));
        }
        match &mut self.group {
            Some((.., members)) => members.push(id),
            None => self.children.push(id),
        }
    }

    fn text(&mut self, s: &Said, news: bool) {
        let text = plain(&s.text);
        let id = NodeId(self.ids.of("text", text));
        let mut n = Node::new(Role::Label);
        n.set_value(text);
        n.set_bounds(bounds(s.rect, 1.0));
        if news {
            n.set_live(Live::Polite);
        }
        self.add(id, n, None);
    }
}

pub fn tree<A>(s: &Scene<A>) -> TreeUpdate {
    let stops = stops(s.hits, s.fields, s.head);
    // a text on a control belongs to it: the innermost one
    let mut about: HashMap<u64, Vec<&str>> = HashMap::new();
    let mut free: Vec<(usize, &Said)> = Vec::new();
    for (i, said) in s.said.iter().enumerate() {
        let (text, r) = (plain(&said.text), said.rect);
        // (what is dark on light and light on dark is written twice)
        if !text.chars().any(char::is_alphanumeric) || s.said[..i].contains(said) || text == s.title {
            continue;
        }
        let (x, y) = ((r.x + r.w / 2.0) / s.scale, (r.y + r.h / 2.0) / s.scale);
        let on = stops.iter().filter(|t| t.rect.contains(x, y)).min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)));
        match on {
            Some(Stop { what: What::Field(_), .. }) => {}
            Some(t) => {
                let all = about.entry(t.id).or_default();
                if !all.contains(&text) {
                    all.push(text);
                }
            }
            None => free.push((i, said)),
        }
    }
    let mut tree = Tree { nodes: Vec::new(), ids: Ids::default(), children: Vec::new(), group: None };
    if !s.title.is_empty() {
        let id = NodeId(tree.ids.of("title", s.title));
        let mut n = Node::new(Role::Heading);
        n.set_label(s.title);
        n.set_live(Live::Polite);
        tree.add(id, n, None);
    }
    // a name beside a control that has it, too, need not be read twice
    let known = |text: &str, stop: Option<&Stop>| match stop.map(|s| s.what) {
        Some(What::Hit(i)) => s.hits[i].of.contains(text) || s.hits[i].label == text || s.hits[i].about.contains(text),
        Some(What::Field(i)) => s.fields[i].name == text,
        None => false,
    };
    let mut free = free.into_iter().peekable();
    let mut before: Option<&Stop> = None;
    for stop in &stops {
        let (texts, header) = match stop.what {
            What::Hit(i) => (s.hits[i].texts, i < s.head),
            What::Field(i) => (s.fields[i].texts, false),
        };
        while let Some((_, said)) = free.next_if(|(i, _)| header || *i < texts) {
            if !known(plain(&said.text), Some(stop)) && !known(plain(&said.text), before) {
                tree.text(said, s.news);
            }
        }
        before = Some(stop);
        let id = NodeId(stop.id);
        match stop.what {
            What::Hit(i) => {
                let h = &s.hits[i];
                let texts = about.remove(&stop.id).unwrap_or_default();
                let (n, group) = control(h, texts, bounds(h.rect, s.scale));
                tree.add(id, n, group);
            }
            What::Field(i) => {
                let n = field(&s.fields[i], stop.id, bounds(stop.rect, s.scale), &mut tree.nodes);
                tree.add(id, n, None);
            }
        }
    }
    for (_, said) in free {
        if !known(plain(&said.text), before) {
            tree.text(said, s.news);
        }
    }
    tree.close_group();
    let mut root = Node::new(Role::Window);
    root.set_label(s.window);
    root.set_bounds(accesskit::Rect { x0: 0.0, y0: 0.0, x1: s.size.0 as f64, y1: s.size.1 as f64 });
    root.set_children(tree.children);
    tree.nodes.push((ROOT, root));
    let at = s.at.filter(|at| stops.iter().any(|t| t.id == *at)).map_or(ROOT, NodeId);
    TreeUpdate { nodes: tree.nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus: at }
}

fn control<'a, A>(h: &'a Hit<A>, texts: Vec<&str>, place: accesskit::Rect) -> (Node, Option<(Role, &'a str)>) {
    let on = |on: bool| if on { Toggled::True } else { Toggled::False };
    let (role, group) = match h.is {
        Is::Button => (Role::Button, None),
        Is::Switch(_) => (Role::Switch, None),
        Is::Check(_) => (Role::CheckBox, None),
        Is::Choice(_) => (Role::RadioButton, Some(Role::RadioGroup)),
        Is::Tab(_) => (Role::Tab, Some(Role::TabList)),
        Is::Slider { .. } => (Role::Slider, None),
        Is::Thing => (Role::ListItem, None),
    };
    let mut n = Node::new(role);
    n.set_bounds(place);
    // (a group says what it is of, itself)
    let name = if group.is_some() { h.label.clone() } else { h.name() };
    match h.is {
        Is::Switch(b) | Is::Check(b) | Is::Choice(b) => n.set_toggled(on(b)),
        Is::Tab(b) => n.set_selected(b),
        Is::Slider { at, steps, most } => {
            n.set_numeric_value((at * most).round() as f64);
            n.set_min_numeric_value(0.0);
            n.set_max_numeric_value(most as f64);
            n.set_numeric_value_step((most / steps.max(1) as f32) as f64);
            for a in [Action::Increment, Action::Decrement, Action::SetValue] {
                n.add_action(a);
            }
        }
        Is::Button | Is::Thing => {}
    }
    if matches!(h.kind, HitKind::Click(_)) {
        n.add_action(Action::Click);
    }
    if h.is != Is::Thing {
        n.add_action(Action::Focus);
    }
    let number = if let Is::Slider { at, most, .. } = h.is { format!("{}", (at * most).round()) } else { String::new() };
    let mut more: Vec<&str> = Vec::new();
    if !h.about.is_empty() {
        more.push(&h.about);
    }
    more.extend(texts.into_iter().filter(|t| !name.contains(t) && !h.about.contains(t) && (number.is_empty() || !t.contains(&number))));
    if !more.is_empty() {
        n.set_description(more.join(", "));
    }
    n.set_label(name);
    (n, group.map(|g| (g, h.of.as_str())))
}

/// Its lines are added to `nodes`.
fn field(f: &Field, id: u64, place: accesskit::Rect, nodes: &mut Vec<(NodeId, Node)>) -> Node {
    let mut n = Node::new(match () {
        _ if f.hidden => Role::PasswordInput,
        _ if f.multi => Role::MultilineTextInput,
        _ => Role::TextInput,
    });
    n.set_label(f.name.as_str());
    n.set_bounds(place);
    n.add_action(Action::Focus);
    n.add_action(Action::SetValue);
    let Some(w) = &f.written else { return n };
    let run = |i: usize| {
        let mut h = DefaultHasher::new();
        ("line", id, i).hash(&mut h);
        NodeId(h.finish().max(1))
    };
    let lines: Vec<&str> = w.text.split('\n').collect();
    let mut children = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        // (a password: how long it is may be known, as everyone sees)
        let mut text = if f.hidden { "•".repeat(line.graphemes(true).count()) } else { line.to_string() };
        if i + 1 < lines.len() {
            text.push('\n');
        }
        let letters: Vec<&str> = text.graphemes(true).collect();
        let mut r = Node::new(Role::TextRun);
        r.set_bounds(place);
        r.set_character_lengths(letters.iter().map(|l| l.len() as u8).collect::<Vec<u8>>());
        let blank = |l: &str| l.chars().all(char::is_whitespace);
        let words = letters.iter().enumerate().filter(|(i, l)| !blank(l) && (*i == 0 || blank(letters[i - 1])));
        if !f.hidden {
            r.set_word_starts(words.map_while(|(i, _)| u8::try_from(i).ok()).collect::<Vec<u8>>());
        }
        r.set_value(text);
        nodes.push((run(i), r));
        children.push(run(i));
    }
    let place = |(line, byte): (usize, usize)| {
        let line = line.min(lines.len() - 1);
        let character_index = lines[line].grapheme_indices(true).take_while(|(at, _)| *at < byte).count();
        TextPosition { node: run(line), character_index }
    };
    n.set_text_selection(TextSelection { anchor: place(w.anchor), focus: place(w.caret) });
    n.set_children(children);
    n
}

/// What a screen reader asks for, in our words.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Press,
    /// The keyboard is to go there.
    Go,
    /// A slider: so many steps on or back.
    Step(i32),
    /// ... or to this place, from 0 to 1.
    To(f64),
    Write(String),
}

impl Wish {
    pub fn of(r: &accesskit::ActionRequest) -> Option<Wish> {
        use accesskit::ActionData::{NumericValue, Value};
        Some(match (r.action, &r.data) {
            (Action::Click, _) => Wish::Press,
            (Action::Focus | Action::ScrollIntoView, _) => Wish::Go,
            (Action::Increment, _) => Wish::Step(1),
            (Action::Decrement, _) => Wish::Step(-1),
            (Action::SetValue, Some(NumericValue(v))) => Wish::To(*v),
            (Action::SetValue, Some(Value(s))) => Wish::Write(s.to_string()),
            _ => return None,
        })
    }
}

/// An empty window: nothing is shown.
pub fn nothing(window: &str) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_label(window);
    TreeUpdate { nodes: vec![(ROOT, root)], tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus: ROOT }
}

/// For tests: every control and text as a line, "role name [state] (more)", in reading order.
#[cfg(test)]
pub fn read(t: &TreeUpdate) -> Vec<String> {
    let nodes: HashMap<NodeId, &Node> = t.nodes.iter().map(|(id, n)| (*id, n)).collect();
    assert_eq!(nodes.len(), t.nodes.len(), "a number is there twice");
    assert!(nodes.contains_key(&t.focus), "the keyboard is on something that is there");
    fn go(id: NodeId, nodes: &HashMap<NodeId, &Node>, seen: &mut usize, out: &mut Vec<String>) {
        let n = nodes[&id];
        *seen += 1;
        let mut s = format!("{:?} {}", n.role(), n.label().or(n.value()).unwrap_or_default());
        match n.toggled() {
            Some(Toggled::True) => s.push_str(" [on]"),
            Some(_) => s.push_str(" [off]"),
            None => {}
        }
        if let Some(on) = n.is_selected() {
            s.push_str(if on { " [on]" } else { " [off]" });
        }
        if let Some(v) = n.numeric_value() {
            s.push_str(&format!(" [{v}]"));
        }
        if let Some(d) = n.description() {
            s.push_str(&format!(" ({d})"));
        }
        out.push(s);
        for c in n.children() {
            go(*c, nodes, seen, out);
        }
    }
    let (mut out, mut seen) = (Vec::new(), 0);
    go(ROOT, &nodes, &mut seen, &mut out);
    assert_eq!(seen, t.nodes.len(), "everything has a place in the tree");
    out
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::ui::Axis;

    fn hit(label: &str, is: Is, x: f32, y: f32, w: f32) -> Hit<u32> {
        Hit { is, ..Hit::new(Rect::new(x, y, w, 20.0), HitKind::Click(1), label) }
    }

    fn said(text: &str, x: f32, y: f32) -> Said {
        Said { rect: Rect::new(x, y, 10.0, 10.0), text: text.into() }
    }

    fn scene<'a>(hits: &'a [Hit<u32>], fields: &'a [Field], said: &'a [Said]) -> Scene<'a, u32> {
        Scene { window: "Window", title: "", news: false, hits, fields, head: 0, said, scale: 1.0, size: (100.0, 100.0), at: None }
    }

    #[test]
    fn names_roles_and_states() {
        let mut hits = vec![
            hit("OK", Is::Button, 0.0, 0.0, 50.0), hit("Sound", Is::Switch(true), 0.0, 30.0, 50.0), hit("Buy milk", Is::Check(false), 0.0, 60.0, 50.0),
            hit("Left", Is::Choice(false), 0.0, 90.0, 50.0), hit("Right", Is::Choice(true), 50.0, 90.0, 50.0), hit("Home", Is::Tab(true), 0.0, 120.0, 50.0),
        ];
        for h in &mut hits[3..5] {
            h.of = "Side".into();
        }
        let to: Rc<dyn Fn(f32) -> u32> = Rc::new(|v| (v * 100.0) as u32);
        hits.push(Hit { is: Is::Slider { at: 0.35, steps: 20, most: 100.0 }, ..Hit::new(Rect::new(0.0, 150.0, 90.0, 20.0), HitKind::Drag(Axis::Horizontal, to), "Volume") });
        let t = tree(&scene(&hits, &[], &[said("OK", 10.0, 5.0), said("today", 20.0, 65.0), said("35 %", 10.0, 155.0)]));
        assert_eq!(read(&t), [
            "Window Window", "Button OK", "Switch Sound [on]", "CheckBox Buy milk [off] (today)", "RadioGroup Side", "RadioButton Left [off]",
            "RadioButton Right [on]", "TabList ", "Tab Home [on]", "Slider Volume [35]",
        ]);
        assert_eq!(t.focus, ROOT);
    }

    #[test]
    fn texts_stand_where_they_are_read() {
        let mut hits = vec![hit("Close", Is::Button, 90.0, 0.0, 10.0), hit("Add", Is::Button, 0.0, 50.0, 30.0)];
        (hits[0].texts, hits[1].texts) = (1, 2);
        let all = [said("Tue 22 Dec", 0.0, 0.0), said("Nothing yet", 0.0, 30.0), said("Below", 0.0, 80.0), said("Below", 0.0, 80.0), said("·", 0.0, 95.0)];
        let mut s = scene(&hits, &[], &all);
        s.head = 1;
        s.title = "Tasks";
        assert_eq!(read(&tree(&s)), ["Window Window", "Heading Tasks", "Label Tue 22 Dec", "Label Nothing yet", "Button Add", "Label Below", "Button Close"]);
    }

    #[test]
    fn the_same_name_twice_and_the_same_number_again() {
        let hits = [hit("Remove", Is::Button, 0.0, 0.0, 10.0), hit("Remove", Is::Button, 0.0, 30.0, 10.0)];
        let (a, b) = (stops(&hits, &[], 0), stops(&hits, &[], 0));
        assert_eq!(a, b);
        assert_ne!(a[0].id, a[1].id);
        let on = [Hit { is: Is::Switch(true), ..hits[0].clone() }];
        let off = [Hit { is: Is::Switch(false), ..hits[0].clone() }];
        assert_eq!(stops(&on, &[], 0)[0].id, stops(&off, &[], 0)[0].id, "it is still the same switch");
    }

    #[test]
    fn tab_goes_round_and_the_arrows_go_among_choices() {
        let mut hits = vec![hit("Close", Is::Button, 90.0, 0.0, 10.0), hit("Tile", Is::Thing, 0.0, 0.0, 10.0), hit("Log", Is::Button, 0.0, 20.0, 10.0)];
        for i in 0..6 {
            hits.push(hit(&i.to_string(), Is::Choice(i == 4), 30.0 * (i % 3) as f32, 50.0 + 30.0 * (i / 3) as f32, 20.0));
        }
        hits.push(hit("Save", Is::Button, 0.0, 200.0, 20.0));
        let all = stops(&hits, &[], 1);
        let label = |s: Stop| match s.what { What::Hit(i) => hits[i].label.clone(), What::Field(_) => unreachable!() };
        let walk = |back: bool| {
            let mut at = None;
            (0..5).map(|_| {
                let s = next(&hits, &all, at, back).unwrap();
                at = Some(s.id);
                label(s)
            }).collect::<Vec<_>>()
        };
        assert_eq!(walk(false), ["Log", "4", "Save", "Close", "Log"]);
        assert_eq!(walk(true), ["Close", "Save", "4", "Log", "Close"]);
        let four = next(&hits, &all, next(&hits, &all, None, false).map(|s| s.id), false).unwrap().id;
        let go = |to| beside(&hits, &all, four, to).map(label);
        assert_eq!([go((1.0, 0.0)), go((-1.0, 0.0)), go((0.0, -1.0)), go((0.0, 1.0))].map(Option::unwrap), ["5", "3", "1", "4"]);
        assert!(beside(&hits, &all, all[1].id, (1.0, 0.0)).is_none());
        assert!(next::<u32>(&[], &[], None, false).is_none());
    }

    #[test]
    fn what_is_typed_and_where_the_caret_is() {
        let written = Written { text: "añb c\nd".into(), caret: (0, 3), anchor: (0, 0) };
        let mut f = Field { rect: Rect::new(0.0, 0.0, 50.0, 20.0), name: "Note".into(), focused: true, multi: true, hidden: false, hits: 0, texts: 0, written: Some(written) };
        let t = tree(&scene(&[], std::slice::from_ref(&f), &[said("Note", 5.0, 5.0)]));
        assert_eq!(read(&t), ["Window Window", "MultilineTextInput Note", "TextRun añb c\n", "TextRun d"]);
        let n = &t.nodes.iter().find(|(_, n)| n.role() == Role::MultilineTextInput).unwrap().1;
        let sel = n.text_selection().unwrap();
        assert_eq!((sel.anchor.character_index, sel.focus.character_index), (0, 2));
        assert_eq!(sel.focus.node, n.children()[0]);
        f.hidden = true;
        let t = tree(&scene(&[], &[f], &[]));
        assert!(read(&t).iter().all(|l| !l.contains('ñ')), "never what a password is");
    }
}
