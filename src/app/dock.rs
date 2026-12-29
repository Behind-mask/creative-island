//! The Dock's windows: one on each screen, at its edge, beside what the system keeps there.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::App;
use crate::dock::add::Over;
use crate::dock::layout::{Edge, ICON};
use crate::dock::places::Places;
use crate::dock::{members, modules, Act, Dock, Drawn, Hide, Step, Target, ROUND_CARD};
use crate::draw::Painter;
use crate::genie::{Face, Flies, Layout, Look, Spot, Way};
use crate::glass::{self, Behind};
use crate::jumps::Jump;
use crate::launch::{number, Launch};
use crate::model::{AppEvent, Tx};
use crate::pages::{control::Step as Near, Action};
use crate::platform::{self, genie::Genie, reserve::Reserved, thumbs::Picture};
use crate::settings::Settings;
use crate::shell::{self, Area, Art, Do, Program, State, Watch};
use crate::surface::{Place, Surface};
use crate::i18n::t;
use crate::ui::access::Wish;
use crate::ui::{theme, Rect};
use crate::widgets::{motion, Ask, Size, Widget};

/// How often what is behind it is looked at, where something changes.
const BEHIND: Duration = Duration::from_millis(if cfg!(windows) { 1000 } else { 500 });
/// The same while it is hidden: when it comes, it is looked at once.
const BEHIND_HIDDEN: Duration = Duration::from_secs(if cfg!(windows) { 20 } else { 1 });
/// How often to look whether the pointer is at the screen's edge, while the Dock is hidden: when it
/// is close, and when it is not.
const LOOK: Duration = Duration::from_millis(60);
const LOOK_FAR: Duration = Duration::from_millis(200);
/// So near (points) is at the edge, and close to it.
const EDGE: f64 = 3.0;
const CLOSE: f64 = 160.0;
/// So long the pointer is still stopped between two screens once the Dock comes.
const STOPS: Duration = Duration::from_millis(300);
/// So long the pointer rests at the edge of another screen until the one Dock comes there.
const CALLS: Duration = Duration::from_millis(200);
/// How often to look where files are that are held over it.
const HELD: Duration = Duration::from_millis(16);
/// On Linux: the least time from one picture of a Dock to the next. There the X server answers each of
/// them, and that wakes the app: without a limit it would draw again at once for as long as it moves.
const FRAME: Duration = Duration::from_millis(16);
/// Screens come and go.
const SCREENS: Duration = Duration::from_secs(1);
/// What is expected is said again when the pointer still moves there after so long.
const AGAIN: Duration = Duration::from_millis(700);
/// How often the modules are looked at (a little less than a second: the app wakes up once a second
/// anyway); and whether the microphone was muted somewhere else.
const LOOK_AT_MODULES: Duration = Duration::from_millis(900);
const LISTEN: Duration = Duration::from_secs(10);
/// Where a window has its own buttons: from its right upper corner (points).
const BUTTONS: (f64, f64) = (150.0, 40.0);

/// Around what is carried from the gallery, for its shadow (points).
const SHADE: f32 = 22.0;
/// So many pictures for the gallery are drawn at once.
const SHOTS: usize = 3;
/// How often it is looked whether something is still held.
const HOLDS: Duration = Duration::from_millis(400);

/// All of them, and what they share.
pub struct Docks {
    all: Vec<Docked>,
    _watch: Watch,
    /// The system's task bar makes way for them.
    alone: bool,
    /// The last that was heard, for one that is new.
    state: Option<State>,
    background: Option<Vec<Program>>,
    /// They have a folder for programs without a window.
    folder: bool,
    screens: Vec<Screen>,
    /// There is only one, and it comes to where the pointer calls it: where that was, all the screens, the
    /// edges it can be called to, and when to look there again.
    on: Option<Area>,
    known: Vec<Screen>,
    calls: Vec<Call>,
    next_call: Option<Instant>,
    /// All there are, also those without a Dock; and where windows of programs were on them.
    everywhere: Vec<Area>,
    places: Places,
    looked: Option<Instant>,
    /// The battery is to last, or nothing is to be see-through: no glass.
    frugal: bool,
    pinned: Vec<Program>,
    /// Windows pour into their icon; whether that could not be; whether there may be news
    /// of where they are; and what it was told of that.
    genie: Option<Genie>,
    no_genie: bool,
    news: bool,
    told: Option<Layout>,
    placed: Vec<(Area, i32, i32, f64)>,
    /// ... and of icons that are larger just now.
    aims: Vec<(u64, Area)>,
    /// How icons look, counted; for which programs that was asked, by key and own icon; and what came.
    style: (u32, Style),
    asked: HashMap<String, usize>,
    looks: Vec<(String, Arc<Art>)>,
    listened: Option<Instant>,
    /// Something from the gallery is carried: what follows the pointer; whether the desktop has it;
    /// and when the button was last seen down.
    ghost: Option<WindowId>,
    handed: bool,
    held: Option<Instant>,
}

/// A theme, as `Theme::key` has it.
type Key = (theme::Style, bool);

/// The setting, whether the theme is dark, and when the folder with icons changed.
type Style = (String, bool, Option<std::time::SystemTime>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    area: Area,
    scale: f64,
}

/// One of them.
struct Docked {
    id: WindowId,
    dock: Dock,
    screen: Screen,
    next_look: Instant,
    /// The pins it was given; None: none yet.
    pins: Option<Vec<String>>,
    /// ... and they are in it: it takes a moment to look them up.
    ready: bool,
    /// The live pictures that are shown, by window.
    pictures: Vec<(u64, Picture)>,
    /// The room other windows leave for it, when it is always there.
    reserved: Option<Reserved>,
    /// Where its window is, and how many pixels are in a point of its own.
    at: Area,
    own: f64,
    /// It has the Recycle Bin.
    bin: bool,
    /// It looks at what is behind it, this part of the desktop; what it saw; and the theme that was
    /// made for.
    glass: Option<glass::Watch>,
    strip: Area,
    behind: Option<Behind>,
    tinted: Option<Key>,
    /// The theme it was drawn in.
    theme: Option<Key>,
    /// Files are held over it; and these were let go.
    files: bool,
    dropped: Vec<PathBuf>,
    /// ... on this one, which was the one that shone.
    onto: Option<Target>,
    /// What the genie was told to expect, and when; the pointer has moved since.
    expected: Option<(Do, Instant)>,
    stirs: bool,
    /// The program whose start it was told to expect, and when.
    primed: Option<(String, Instant)>,
    /// When it last had something new to draw.
    drawn: Option<Instant>,
    /// How the modules looked when they were drawn, by their keys: what they showed, the theme and
    /// the pixels; and when to look at them again.
    faces: HashMap<&'static str, (String, Key, u32, Option<usize>, bool)>,
    /// Which button of a widget the pointer is on, by where they are.
    keys: HashMap<&'static str, Vec<Rect>>,
    shots: HashMap<(&'static str, bool), Shot>,
    next_faces: Option<Instant>,
    card: Option<Card>,
    /// What stops the pointer at the edge to another screen, along this part of its own; and until when.
    stop: Option<(Area, platform::Stop)>,
    stops: Option<Instant>,
}

/// The edge of a screen the Dock is not on.
struct Call {
    screen: Screen,
    /// Since when the pointer has been there.
    since: Option<Instant>,
    /// As in `Docked`.
    stop: Option<(Area, platform::Stop)>,
}

/// A widget in the gallery: what draws it, and how it was drawn.
struct Shot {
    widget: Option<Box<dyn Widget>>,
    made: (String, Key, u32),
}

/// The open card of a module.
struct Card {
    module: &'static modules::Module,
    widget: Box<dyn Widget>,
    size: Size,
    /// How it was drawn: what it showed, the theme and the pixels in a point; and what the pointer
    /// was on.
    made: Option<(String, Key, f32)>,
    over: Option<usize>,
    /// What can be clicked, where.
    places: Vec<Rect>,
    /// When it will look different, if that is known (Unix seconds).
    wake: Option<f64>,
}

/// All programs that are pinned, those in groups too.
pub(super) fn programs(pins: &[String]) -> Vec<String> {
    pins.iter().filter(|p| !modules::is_module(p)).flat_map(|p| members(p)).map(String::from).collect()
}

/// What was let go over the Dock goes where it belongs, without holding up the windows.
fn deliver(files: Vec<PathBuf>, to: Option<Target>, tx: Tx) {
    match to {
        Some(Target::Bin) => crate::drop::to_bin(&files, tx),
        Some(Target::Program(key)) => {
            let _ = std::thread::Builder::new().name("open with".into()).spawn(move || {
                if let Err(e) = crate::drop::open_with(&key, &files) {
                    let _ = tx.send_event(AppEvent::NotOpened(e));
                }
            });
        }
        None => {}
    }
}

/// Where someone puts icons of their own: pictures with the names of the programs.
pub(super) fn icon_folder() -> PathBuf {
    crate::settings::config_dir().join("icons")
}

/// The saved pins, and the new ones after them.
fn with_saved(saved: &[String], new: Vec<String>) -> Vec<String> {
    let more: Vec<String> = new.into_iter().filter(|k| !saved.contains(k)).collect();
    saved.iter().cloned().chain(more).collect()
}

/// The free part of a screen, when at `edge` the Dock may use all up to the edge itself: what it
/// has reserved counts as taken there.
pub(super) fn with_own_room(free: Area, screen: Area, edge: Edge, own: i32) -> Area {
    match edge {
        Edge::Bottom => Area { h: (free.h + own).min(screen.y + screen.h - free.y), ..free },
        Edge::Left => {
            let x = (free.x - own).max(screen.x);
            Area { x, w: free.w + free.x - x, ..free }
        }
        Edge::Right => Area { w: (free.w + own).min(screen.x + screen.w - free.x), ..free },
    }
}

/// How far a point is from this edge of `room`, when it is beside `along` of the Dock (pixels).
fn from_edge((x, y): (f64, f64), room: Area, edge: Edge, along: (i32, i32)) -> Option<f64> {
    let (a, far) = match edge {
        Edge::Bottom => (x, (room.y + room.h) as f64 - y),
        Edge::Left => (y, x - room.x as f64 + 1.0),
        Edge::Right => (y, (room.x + room.w) as f64 - x),
    };
    (a >= along.0 as f64 && a < along.1 as f64 && far > 0.0).then_some(far)
}

/// The part of a screen beside the Dock, when the pointer would leave it for another screen at that edge.
fn shared(screen: Area, room: Area, edge: Edge, rest: Area, everywhere: &[Area]) -> Option<Area> {
    let part = if edge.stands() { Area { y: rest.y, h: rest.h, ..screen } } else { Area { x: rest.x, w: rest.w, ..screen } };
    let (at_end, beyond) = match edge {
        Edge::Bottom => (room.y + room.h == screen.y + screen.h, Area { y: screen.y + screen.h, h: 1, ..part }),
        Edge::Left => (room.x == screen.x, Area { x: screen.x - 1, w: 1, ..part }),
        Edge::Right => (room.x + room.w == screen.x + screen.w, Area { x: screen.x + screen.w, w: 1, ..part }),
    };
    (at_end && everywhere.iter().any(|o| o.meets(&beyond))).then_some(part)
}

/// Where a Dock of this length is at its edge of `room`.
fn middle(room: Area, edge: Edge, long: i32) -> Area {
    if edge.stands() {
        let h = long.min(room.h);
        Area { y: room.y + (room.h - h) / 2, h, ..room }
    } else {
        let w = long.min(room.w);
        Area { x: room.x + (room.w - w) / 2, w, ..room }
    }
}

/// When the next picture is due, if it is too early for one.
fn too_early(drawn: Option<Instant>, now: Instant) -> Option<Instant> {
    drawn.map(|t| t + FRAME).filter(|t| now < *t)
}

/// Whether a point is where a window has its own buttons, with `scale` pixels in a point.
fn at_buttons((x, y): (f64, f64), window: Area, scale: f64) -> bool {
    let (right, top) = ((window.x + window.w) as f64, window.y as f64);
    (right - BUTTONS.0 * scale..right).contains(&x) && (top..top + BUTTONS.1 * scale).contains(&y)
}

/// The windows that fly to a Dock at this place, or from it: the last to set out at the end.
fn own(all: &[Flies], dock: Area) -> Vec<u64> {
    all.iter().filter(|f| dock.meets(&f.icon)).map(|f| f.id).collect()
}

fn draw_card(c: &mut Card, cx: &crate::pages::Cx, th: &theme::Theme, text: &mut crate::draw::TextEngine, scale: f32, at: Option<(f32, f32)>) -> Option<Drawn> {
    let (w, h) = c.module.card_size()?;
    let px = |v: f32| ((v + 2.0 * ROUND_CARD) * scale).ceil() as u32;
    let mut picture = Pixmap::new(px(w), px(h))?;
    text.said = Some(Vec::new());
    let r = Rect::new(ROUND_CARD, ROUND_CARD, w, h);
    let hits = crate::widgets::draw(&mut Painter::new(picture.as_mut(), scale, text), th, cx, c.widget.as_mut(), r, c.size, at, false, None);
    Some(Drawn { picture, hits, said: text.said.take().unwrap_or_default() })
}

impl Docked {
    /// A part of its window, in pixels of the desktop.
    fn on_screen(&self, r: Rect) -> Area {
        let px = |v: f32| (v as f64 * self.own).round() as i32;
        Area { x: self.at.x + px(r.x), y: self.at.y + px(r.y), w: px(r.w), h: px(r.h) }
    }

    /// Let the window that a click would put away or bring back be made ready.
    fn expect(&mut self, genie: &Genie, now: Instant) {
        let what = self.dock.expects(now);
        let again = self.stirs && self.expected.is_some_and(|(_, t)| now >= t + AGAIN);
        if what != self.expected.map(|(d, _)| d) || again {
            (self.expected, self.stirs) = (what.map(|d| (d, now)), false);
            match what {
                Some(Do::Minimise(id)) => genie.expect(id, Way::In),
                Some(Do::Show(id)) => genie.expect(id, Way::Out),
                _ => {}
            }
        }
    }

    /// The same for a program that a click would start.
    fn prime(&mut self, genie: &Genie, places: &Places, everywhere: &[Area], now: Instant) {
        let key = self.dock.would_start(now);
        if self.primed.as_ref().is_some_and(|(k, t)| Some(k.as_str()) == key && now < *t + AGAIN) {
            return;
        }
        // (it is laid out only if it is known where to)
        let l = key.and_then(|k| self.launch(k, places, everywhere)).filter(|l| l.place.is_some());
        self.primed = l.map(|l| {
            let key = l.key.clone();
            genie.prime(l);
            (key, now)
        });
    }

    /// What has to be known for this program to grow out of its icon here. None: it has no icon, or a window.
    fn launch(&self, key: &str, places: &Places, everywhere: &[Area]) -> Option<Launch> {
        let p = self.dock.sleeper(key)?;
        let rests = self.on_screen(self.dock.icon_at_rest(&p.key)?);
        let icon = self.dock.icon_now(&p.key).map_or(rests, |r| self.on_screen(r));
        Some(Launch { id: number(), key: p.key.clone(), icon, rests, face: self.dock.face(p).map(Face), place: places.of(&p.key, everywhere), others: self.dock.others(&p.key) })
    }
}

impl App {
    /// Only the glass theme has any; the others never look at what is behind.
    fn wants_glass(&self) -> bool {
        self.settings.dock_glass && theme::Style::of(&self.settings.style).is_clear()
    }

    /// Follow the setting, and let the Docks do what is due. Returns when they want to be called
    /// again.
    pub(super) fn run_dock(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let wanted = self.settings.dock && !self.no_dock;
        if wanted != self.dock.is_some() {
            if wanted { self.open_docks() } else { self.close_docks() }
        }
        let mut d = self.dock.take()?;
        if d.alone {
            platform::taskbar::keep_hidden();
        }
        if d.looked.is_none_or(|t| now >= t + SCREENS) {
            (d.looked, d.news) = (Some(now), true);
            self.follow_screens(el, &mut d);
            d.frugal = self.wants_glass() && glass::saving_power();
            let still = !platform::genie::allowed();
            d.all.iter_mut().for_each(|o| o.dock.set_still(still));
        }
        if d.folder != self.settings.dock_background {
            d.folder = self.settings.dock_background;
            d.all.iter_mut().for_each(|o| o.dock.set_folder(self.settings.dock_background));
            if d.folder {
                self.ask_background(&d);
            }
        }
        self.dress(&mut d);
        let glass = self.wants_glass() && !d.frugal;
        if !glass || d.all.iter().any(|o| o.glass.is_none()) {
            for one in &mut d.all {
                match glass {
                    true => one.glass = one.glass.take().or_else(|| Some(glass::Watch::start(self.tx.clone()))),
                    false if one.glass.take().is_some() || one.behind.is_some() => {
                        one.behind = None;
                        one.dock.set_glass(None);
                    }
                    false => {}
                }
            }
        }
        let calls = self.follow_calls(&mut d, now);
        let everywhere = &d.everywhere;
        let wake = d.all.iter_mut().filter_map(|one| self.run_one(one, everywhere, now)).min();
        let wake = [wake, calls].into_iter().flatten().min();
        if d.listened.is_none_or(|t| now >= t + LISTEN) && d.all.iter().any(|o| o.faces.contains_key("mic") && self.surfaces.get(&o.id).is_some_and(|s| s.shown)) {
            d.listened = Some(now);
            if let Some(a) = self.island.cx.control.sound.due(now) {
                self.ask_near(crate::control::Near::Sound(a));
            }
        }
        let wake = [wake, self.carry(el, &mut d, now)].into_iter().flatten().min();
        self.look_after_genie(&mut d);
        if let Some(g) = &d.genie {
            let (places, everywhere, card) = (&d.places, &d.everywhere, self.settings.dock_look != "genie");
            for one in &mut d.all {
                one.expect(g, now);
                if card {
                    one.prime(g, places, everywhere, now);
                }
            }
        }
        self.dock = Some(d);
        wake
    }

    /// Keep telling it where windows and icons are: a window's own button gives no time to ask.
    fn look_after_genie(&self, d: &mut Docks) {
        let alone = (cfg!(windows) && self.settings.dock_genie).then_some(&self.settings.dock_still[..]);
        d.all.iter_mut().for_each(|o| o.dock.set_alone(alone));
        if !self.settings.dock_genie {
            (d.genie, d.no_genie) = (None, false);
            return;
        }
        if d.genie.is_none() && !d.no_genie {
            let tx = self.tx.clone();
            match Genie::start(Box::new(move |f| _ = tx.send_event(AppEvent::Flies(f)))) {
                Ok(g) => (d.genie, d.told, d.news, d.aims) = (Some(g), None, true, Vec::new()),
                Err(e) => {
                    eprintln!("creative-island: no genie effect: {e}");
                    d.no_genie = true;
                }
            }
        }
        let (Some(g), Some(s)) = (&d.genie, &d.state) else { return };
        // (a card is as large as its icon is, wherever that is)
        let aims: Vec<(u64, Area)> = d.all.iter().flat_map(|o| o.dock.places().into_iter().map(|(id, r)| (id, o.on_screen(r)))).collect();
        if aims != d.aims {
            g.aim(aims.clone());
            d.aims = aims;
        }
        let places: Vec<(Area, i32, i32, f64)> = d.all.iter().map(|o| (o.screen.area, o.at.x, o.at.y, o.own)).collect();
        if !d.news && d.placed == places {
            return;
        }
        let card = self.settings.dock_look != "genie";
        d.all.iter_mut().for_each(|o| o.dock.set_one(card));
        let icon = |w: &shell::Win| {
            // (the Dock on its own screen, or the first)
            let one = d.all.iter().find(|o| !w.minimised && o.screen.area.meets(&w.area)).or(d.all.first())?;
            let r = one.dock.icon_at_rest(&w.program)?;
            Some(one.on_screen(r))
        };
        let spots = s.windows.iter().filter_map(|w| Some(Spot { id: w.id, minimised: w.minimised, area: w.area, icon: icon(w)?, alone: self.settings.dock_still.contains(&w.program) })).collect();
        let over = d.all.iter().map(|o| o.id).chain(self.notch).filter_map(|id| Some(platform::genie::id(&self.surfaces.get(&id)?.window))).collect();
        let look = if self.settings.dock_look == "genie" { Look::Genie } else { Look::Card };
        let face = |w: &shell::Win| Some((w.id, Face(d.all.first()?.dock.face(s.programs.iter().find(|p| p.key == w.program)?)?)));
        let faces = if look == Look::Card { s.windows.iter().filter_map(face).collect() } else { Vec::new() };
        let new = Layout { spots, edge: Edge::named(&self.settings.dock_edge), over, look, faces };
        if d.told.as_ref() != Some(&new) {
            g.set(new.clone());
        }
        (d.told, d.news, d.placed) = (Some(new), false, places);
    }

    /// The pointer is at the buttons of the window in use (pixels): that may be put away next.
    /// Returns whether it is, so that one looks more often.
    pub(super) fn at_buttons(&self, (x, y): (f64, f64)) -> bool {
        let Some((g, s)) = self.dock.as_ref().and_then(|d| Some((d.genie.as_ref()?, d.state.as_ref()?))) else { return false };
        let Some(w) = s.windows.iter().find(|w| Some(w.id) == s.front && !w.minimised) else { return false };
        let there = at_buttons((x, y), w.area, self.dock.iter().flat_map(|d| &d.screens).find(|s| s.area.meets(&w.area)).map_or(1.0, |s| s.scale));
        if there {
            g.expect(w.id, Way::In);
        }
        there
    }

    /// With the effect, when there is one.
    fn window_act(&self, what: Do) {
        match (self.dock.as_ref().and_then(|d| d.genie.as_ref()), what) {
            (Some(g), Do::Minimise(id)) => g.minimise(id),
            (Some(g), Do::Show(id)) => g.show(id),
            _ => shell::act(what),
        }
    }

    /// Start a program: it grows out of its icon on this Dock, if it can.
    fn open_program(&mut self, at: usize, key: &str) {
        let card = self.settings.dock_look != "genie" && !self.settings.dock_still.iter().any(|k| k == key) && platform::genie::allowed();
        let begun = self.dock.as_mut().filter(|_| card).and_then(|d| {
            let l = d.all.get(at)?.launch(key, &d.places, &d.everywhere)?;
            let g = d.genie.as_ref()?;
            d.all.iter_mut().for_each(|o| o.dock.launches(l.id, &l.key));
            g.begin(l);
            Some(())
        });
        match begun {
            // (Windows may take a while to start it, and the Dock has to go on meanwhile)
            Some(()) => shell::open_aside(key),
            None => shell::open(key),
        }
    }

    fn open_docks(&mut self) {
        let alone = platform::taskbar::hide();
        if let Err(e) = &alone {
            eprintln!("creative-island: the task bar stays: {e}");
        }
        self.dock = Some(Docks {
            all: Vec::new(), _watch: Watch::start(self.tx.clone()), alone: alone.is_ok(), state: None, background: None, folder: false,
            screens: Vec::new(), on: None, known: Vec::new(), calls: Vec::new(), next_call: None, everywhere: Vec::new(), places: Places::load(), looked: None, frugal: false, pinned: Vec::new(), genie: None, no_genie: false, news: true, told: None, placed: Vec::new(), aims: Vec::new(), style: Default::default(), asked: HashMap::new(), looks: Vec::new(), listened: None, ghost: None, handed: false, held: None,
        });
    }

    fn close_docks(&mut self) {
        if let Some(d) = self.dock.take() {
            if d.handed {
                self.ask_widgets(Ask::Back);
            }
            if let Some(g) = d.ghost {
                self.surfaces.remove(&g);
            }
            for one in d.all {
                self.close_one(one);
            }
            platform::taskbar::restore();
        }
    }

    /// (what belongs to its window goes before that)
    fn close_one(&mut self, one: Docked) {
        let id = one.id;
        drop(one);
        self.surfaces.remove(&id);
    }

    /// The one Dock goes to the screen at whose edge the pointer rests. Returns when to look again.
    fn follow_calls(&mut self, d: &mut Docks, now: Instant) -> Option<Instant> {
        if self.settings.dock_screens != "pointer" || d.known.len() < 2 || d.all.len() != 1 {
            d.calls.clear();
            return None;
        }
        if let Some(t) = d.next_call.filter(|t| now < *t) {
            return Some(t);
        }
        let one = &mut d.all[0];
        let others = |s: &&Screen| **s != one.screen;
        if !d.calls.iter().map(|c| &c.screen).eq(d.known.iter().filter(others)) {
            d.calls = d.known.iter().filter(others).map(|s| Call { screen: *s, since: None, stop: None }).collect();
        }
        let edge = Edge::named(&self.settings.dock_edge);
        let free = !one.files && d.ghost.is_none() && !one.dock.is_held() && !one.dock.is_empty() && self.standby.is_none();
        let r = one.dock.resting();
        let long = if edge.stands() { r.h } else { r.w } as f64 * one.own / one.screen.scale;
        let pointer = platform::cursor_position(one.screen.scale);
        let (mut near, mut to) = (false, None);
        for c in &mut d.calls {
            let s = c.screen;
            let open = free && !(self.filled && one.dock.in_use_on(s.area) && platform::fullscreen_on(None, s.area));
            let room = platform::work_area(s.area);
            let rest = middle(room, edge, (long * s.scale).ceil() as i32);
            let line = shared(s.area, room, edge, rest, &d.everywhere).filter(|_| open);
            if c.stop.as_ref().map(|s| s.0) != line {
                c.stop = None; // (the old one first)
                c.stop = line.and_then(|l| Some((l, platform::Stop::new(l, edge.into())?)));
            }
            // (where the pointer passes to another screen: only at the Dock's own place)
            let part = if line.is_some() { rest } else { room };
            let along = if edge.stands() { (part.y, part.y + part.h) } else { (part.x, part.x + part.w) };
            let far = pointer.filter(|p| open && s.area.meets(&Area { x: p.0 as i32, y: p.1 as i32, w: 1, h: 1 })).and_then(|p| from_edge(p, room, edge, along));
            near |= far.is_some_and(|f| f <= CLOSE * s.scale);
            if far.is_some_and(|f| f <= EDGE * s.scale) {
                if now >= *c.since.get_or_insert(now) + CALLS {
                    to = Some(s);
                }
            } else {
                c.since = None;
            }
        }
        if let Some(s) = to {
            (d.on, d.screens, d.news) = (Some(s.area), vec![s], true);
            d.calls.clear();
            one.screen = s;
            (one.reserved, one.stop, one.stops) = (None, None, Some(now + STOPS));
            (one.behind, one.tinted, one.next_look, one.drawn) = (None, None, now, None);
            one.pictures.clear();
            one.dock.arrive(now);
            if let Some(w) = self.surfaces.get_mut(&one.id) {
                w.again();
            }
        }
        d.next_call = Some(now + if near { LOOK } else { LOOK_FAR });
        d.next_call
    }

    /// One on each screen, only on the main one, or one that comes where it is called.
    fn follow_screens(&mut self, el: &ActiveEventLoop, d: &mut Docks) {
        let all = platform::screens::all(el);
        d.everywhere = all.iter().map(|s| s.area).collect();
        d.known = all.iter().map(|s| Screen { area: s.area, scale: s.scale }).collect();
        let screens: Vec<Screen> = match self.settings.dock_screens.as_str() {
            "main" => d.known.iter().take(1).copied().collect(),
            // (its screen may be gone)
            "pointer" => d.known.iter().find(|s| Some(s.area) == d.on).or(d.known.first()).into_iter().copied().collect(),
            _ => d.known.clone(),
        };
        if screens == d.screens || screens.is_empty() {
            return;
        }
        d.screens = screens;
        for one in std::mem::take(&mut d.all) {
            if d.screens.contains(&one.screen) { d.all.push(one) } else { self.close_one(one) }
        }
        for s in d.screens.clone() {
            if d.all.iter().any(|o| o.screen == s) {
                continue;
            }
            match Surface::overlay(el, "creative-island dock", None) {
                Ok(mut w) => {
                    w.accessible(el, &self.tx);
                    let mut dock = Dock::new();
                    dock.set_folder(d.folder);
                    dock.set_looks(&d.looks, true);
                    d.state.iter().for_each(|s| dock.set(s.clone()));
                    d.background.iter().for_each(|b| dock.set_background(b.clone()));
                    let id = w.id();
                    self.surfaces.insert(id, w);
                    d.all.push(Docked { id, dock, screen: s, next_look: Instant::now(), pins: None, ready: false, pictures: Vec::new(), reserved: None, at: Area::default(), own: 1.0, bin: false, glass: None, strip: Area::default(), behind: None, tinted: None, theme: None, files: false, dropped: Vec::new(), onto: None, expected: None, stirs: false, primed: None, drawn: None, faces: HashMap::new(), keys: HashMap::new(), shots: HashMap::new(), next_faces: None, card: None, stop: None, stops: None });
                }
                Err(e) => eprintln!("creative-island: could not open the Dock: {e}"),
            }
        }
        self.no_dock = d.all.is_empty(); // (not again and again)
    }

    fn run_one(&mut self, d: &mut Docked, everywhere: &[Area], now: Instant) -> Option<Instant> {
        let s = &self.settings;
        let (edge, hide) = (Edge::named(&s.dock_edge), Hide::named(&s.dock_hide));
        let size = s.dock_size.clamp(24.0, 96.0) as f32 / ICON;
        let scale = d.screen.scale;
        // (as thick as with a few icons: windows must not change with each program that opens)
        let thick = if hide == Hide::Never && !d.dock.is_empty() { (Dock::thickness() as f64 * size as f64 * scale).ceil() as i32 } else { 0 };
        if thick == 0 {
            d.reserved = None;
        } else {
            let w = self.surfaces.get(&d.id)?;
            if d.reserved.is_none() {
                d.reserved = Reserved::new(&w.window);
            }
            if let Some(r) = &mut d.reserved {
                r.set(d.screen.area, edge, thick, now);
            }
        }
        let free = platform::work_area(d.screen.area);
        let room = with_own_room(free, d.screen.area, edge, if d.reserved.is_some() { thick } else { 0 });
        let points = ((room.w as f64 / scale) as f32, (room.h as f64 / scale) as f32);
        let zoom = d.dock.fits(size, if edge.stands() { points.1 } else { points.0 });
        let own = scale * zoom as f64;
        let px = |v: f32| (v as f64 * own).ceil() as i32;
        d.dock.set_place(edge, zoom, hide, points, free);
        d.dock.set_previews(s.dock_previews, points.0);
        if d.bin != s.dock_bin {
            d.bin = s.dock_bin;
            d.dock.set_bin(d.bin);
        }
        // (a film on one screen leaves the Docks of the others alone)
        d.dock.set_full(self.standby.is_some() || self.filled && d.dock.in_use_on(d.screen.area) && platform::fullscreen_on(None, d.screen.area));
        d.dock.set_order(&s.dock_order);
        if d.pins.as_ref() != Some(&s.dock_pins) {
            (d.pins, d.ready) = (Some(s.dock_pins.clone()), false);
            shell::ask_programs(programs(&s.dock_pins), self.tx.clone());
        }
        let place = |dock: &Dock| {
            let (w, h) = dock.window_size();
            // an even difference, so that the middle stays the middle
            let even = |v: i32, all: i32| v + (v + all) % 2;
            match edge {
                Edge::Bottom => {
                    let (w, h) = (even(px(w), room.w), px(h));
                    Area { x: room.x + (room.w - w) / 2, y: room.y + room.h - h, w, h }
                }
                _ => {
                    let (w, h) = (px(w), even(px(h), room.h));
                    let x = if edge == Edge::Left { room.x } else { room.x + room.w - w };
                    Area { x, y: room.y + (room.h - h) / 2, w, h }
                }
            }
        };
        let (at, r) = (place(&d.dock), d.dock.resting());
        let rest = Area { x: at.x + px(r.x), y: at.y + px(r.y), w: px(r.w), h: px(r.h) };
        d.dock.covered_at(rest, d.screen.area);
        let mut wake = None;
        if d.files {
            // (while something is dragged, no other movements are told)
            let on = |(x, y): (f64, f64)| (((x - at.x as f64) / own) as f32, ((y - at.y as f64) / own) as f32);
            let p = platform::cursor_position(scale);
            let here = p.is_some_and(|(x, y)| at.meets(&Area { x: x as i32, y: y as i32, w: 1, h: 1 }));
            if !d.dropped.is_empty() {
                deliver(std::mem::take(&mut d.dropped), d.onto.take(), self.tx.clone());
                d.files = false;
            }
            // (whoever drags them may have crashed: then nobody says that they are gone)
            d.files &= here;
            d.dock.files_at(p.filter(|_| d.files).map(on), now);
            wake = d.files.then_some(now + HELD);
        }
        if d.dock.waits_at_edge() {
            if now >= d.next_look {
                let along = if edge.stands() { (rest.y, rest.y + rest.h) } else { (rest.x, rest.x + rest.w) };
                let far = platform::cursor_position(scale).and_then(|p| from_edge(p, room, edge, along));
                d.dock.at_edge(far.is_some_and(|f| f <= EDGE * scale), now);
                d.next_look = now + if far.is_some_and(|f| f <= CLOSE * scale) { LOOK } else { LOOK_FAR };
            }
            wake = wake.min(Some(d.next_look)).or(Some(d.next_look));
        }
        // where another screen begins the pointer would only pass by: it stops there, until the Dock came
        let waits = d.dock.waits_at_edge();
        if waits {
            d.stops = Some(now + STOPS);
        }
        d.stops = d.stops.filter(|t| now < *t);
        let line = d.stops.and_then(|_| shared(d.screen.area, room, edge, rest, everywhere));
        if d.stop.as_ref().map(|s| s.0) != line {
            d.stop = None; // (the old one first)
            d.stop = line.and_then(|l| Some((l, platform::Stop::new(l, edge.into())?)));
        }
        if !waits {
            wake = [wake, d.stops].into_iter().flatten().min();
        }
        if let Some(g) = &d.glass {
            // (all along the edge: it stays the same whatever comes and goes)
            d.strip = edge.strip(room, px(Dock::thickness()));
            g.live(Some(if d.dock.waits_at_edge() { BEHIND_HIDDEN } else { BEHIND }));
            g.ask(d.strip);
            let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            if let Some(b) = d.behind.as_ref().filter(|_| d.tinted != Some(theme.key())) {
                d.dock.set_glass(glass::clear(b, &theme).map(Arc::new));
                d.tinted = Some(theme.key());
            }
        }
        let look = Some(theme::choose(&self.settings.style, &self.settings.theme, self.system_dark).key());
        // (a hidden one, too: it must not come back in the old colours)
        let anew = d.theme != look;
        if anew {
            d.dock.repaint();
        }
        if anew || self.surfaces.get(&d.id)?.shown {
            wake = [wake, self.run_modules(d, now)].into_iter().flatten().min();
        }
        // (on Windows the app waits for the screen instead)
        let step = match too_early(d.drawn, now).filter(|_| cfg!(unix)) {
            Some(due) => Step { redraw: false, visible: self.surfaces.get(&d.id)?.shown, wake: Some(due) },
            None => d.dock.step(now),
        };
        if step.redraw {
            d.drawn = Some(now);
        }
        let ask = d.dock.untitled();
        if !ask.is_empty() {
            d.dock.set_titles(&ask.into_iter().map(|id| (id, shell::title(id))).collect::<Vec<_>>());
        }
        // (before the window changes: a picture stays where it is on it)
        let keep = d.dock.pictures();
        d.pictures.retain(|(id, _)| keep.iter().any(|(i, _)| i == id));
        let at = place(&d.dock); // (it may have become wider)
        (d.at, d.own) = (at, own);
        let areas = d.dock.click_areas();
        if let Some(b) = &d.behind {
            d.dock.set_glass_at((b.part.x - at.x, b.part.y - at.y));
        }
        let w = self.surfaces.get_mut(&d.id)?;
        w.scale = own;
        w.place(Place { x: at.x, y: at.y, w: at.w as u32, h: at.h as u32 });
        w.keep_place();
        w.click_areas(&areas, false);
        let shown = w.shown;
        if step.redraw || (shown && w.is_due()) {
            self.moves |= step.redraw;
            self.paint_dock(d, false);
        }
        if step.visible != shown {
            if step.visible {
                // (they have not been looked at while it was away)
                d.next_faces = None;
                self.run_modules(d, now);
                wake = Some(now);
            }
            let s = self.surfaces.get_mut(&d.id)?;
            s.show(step.visible);
            if !step.visible {
                s.tell(|| crate::ui::access::nothing(t("dock")));
            }
            // (there a window that is not on the screen can't be painted on)
            if step.visible && cfg!(unix) {
                self.paint_dock(d, true);
            }
        }
        self.show_pictures(d, own);
        [wake, step.wake].into_iter().flatten().min()
    }

    /// Draw the modules that look different now, and the open card. Returns when to look again.
    fn run_modules(&mut self, d: &mut Docked, now: Instant) -> Option<Instant> {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let (key, time) = (theme.key(), self.island.cx.time);
        let anew = d.theme.replace(key) != Some(key);
        // (a new one, or it is time)
        let here: Vec<&modules::Module> = d.dock.modules().collect();
        let look = d.next_faces.is_none_or(|t| now >= t) || here.iter().any(|m| !d.faces.contains_key(m.key));
        d.faces.retain(|k, _| here.iter().any(|m| m.key == *k));
        let pixels = (d.own * 1000.0).round() as u32;
        let on = d.dock.on_tile();
        let over = |m: &modules::Module, keys: &HashMap<&'static str, Vec<Rect>>| on.filter(|(o, _)| *o == m).and_then(|(_, (x, y))| keys.get(m.key)?.iter().rposition(|r| r.contains(x, y)));
        // (a button lights up at once)
        // (and so does another form or size)
        let lights = here.iter().any(|m| d.faces.get(m.key).is_some_and(|f| f.3 != over(m, &d.keys) || f.2 != pixels || f.4 != d.dock.is_long(m)));
        if look || lights || anew {
            self.island.cx.now = now;
            for m in &here {
                if look {
                    m.refresh(&mut self.island.cx);
                }
                let lies = d.dock.is_long(m);
                let made = (m.looks(&self.island.cx, lies), key, pixels, over(m, &d.keys), lies);
                if d.faces.get(m.key) != Some(&made) {
                    let at = made.3.and(on.map(|(_, at)| at));
                    if let Some(f) = modules::picture(m, &self.island.cx, &theme, &mut self.text, d.own as f32, lies, at) {
                        d.keys.insert(m.key, f.hits.iter().map(|h| h.rect).collect());
                        d.dock.set_face(m, f);
                    }
                    d.faces.insert(m.key, made);
                }
            }
            if look {
                // (a clock changes when the second does)
                let whole = Duration::from_secs_f64(1.0 - time.rem_euclid(1.0)) + Duration::from_millis(5);
                let soon = here.iter().any(|m| m.key == "system") && self.island.cx.load.waits();
                let clock = here.iter().any(|m| m.key == "clock");
                d.next_faces = Some(now + match () {
                    _ if soon => crate::sysinfo::SOON.min(whole) + Duration::from_millis(5),
                    _ if clock => whole,
                    _ => LOOK_AT_MODULES,
                });
            }
        }
        let more = self.run_shots(d, &theme, now);
        let open = d.dock.open_card();
        if d.card.as_ref().map(|c| c.module) != open.map(|(m, _)| m) {
            d.card = open.and_then(|(module, _)| {
                let (widget, size) = module.card()?;
                Some(Card { module, widget, size, made: None, over: None, places: Vec::new(), wake: None })
            });
        }
        if let (Some(c), Some((_, at))) = (&mut d.card, open) {
            if look || c.made.is_none() {
                c.widget.refresh(&mut self.island.cx);
            }
            let cx = &self.island.cx;
            let over = at.and_then(|(x, y)| c.places.iter().rposition(|r| r.contains(x, y)));
            // (the Calendar page may show another month: then this one's events are not here)
            let other = c.widget.wants_month() && cx.calendar.loaded.is_some_and(|m| m != crate::days::month(crate::days::date(time), 0));
            let scale = d.screen.scale as f32;
            let due = look || c.wake.is_some_and(|w| time >= w);
            let looks = match &c.made {
                Some((l, ..)) if !due || other => l.clone(),
                _ => c.widget.looks(cx, c.size),
            };
            let made = Some((looks, key, scale));
            if c.made != made || c.over != over {
                if let Some(drawn) = draw_card(c, cx, &theme, &mut self.text, scale, at) {
                    c.places = drawn.hits.iter().map(|h| h.rect).collect();
                    d.dock.set_card(drawn);
                }
                (c.made, c.over) = (made, over);
            }
            if due {
                c.wake = c.widget.wake(cx).filter(|w| *w > time);
            }
            let soon = c.wake.map(|w| now + Duration::from_secs_f64((w - time).clamp(0.0, 3600.0)));
            return [soon, d.next_faces, more].into_iter().flatten().min();
        }
        [d.next_faces.filter(|_| !here.is_empty()), more].into_iter().flatten().min()
    }

    /// Draw the widgets in the gallery that look different now, a few at a time. Returns when to go on.
    fn run_shots(&mut self, d: &mut Docked, theme: &theme::Theme, now: Instant) -> Option<Instant> {
        let all = d.dock.shots();
        if all.is_empty() {
            d.shots.clear();
            return None;
        }
        let (key, scale, mut n) = (theme.key(), d.screen.scale as f32, 0);
        for (o, dock) in all {
            let shot = d.shots.entry((o.key, dock)).or_insert_with(|| Shot { widget: o.kind.filter(|_| !dock).map(|k| (k.make)()), made: Default::default() });
            let cx = &mut self.island.cx;
            let looks = match (&mut shot.widget, o.kind, o.module) {
                (Some(w), Some(k), _) => {
                    if k.key == "system" {
                        w.refresh(cx);
                    }
                    w.looks(cx, k.sizes[0])
                }
                (_, _, Some(m)) => m.looks(cx, true),
                _ => continue,
            };
            let (k, made) = (o.zoom(dock) * scale, (format!("{looks} "), key, (scale * 1000.0) as u32));
            if shot.made == made {
                continue;
            }
            if n == SHOTS {
                return Some(now);
            }
            n += 1;
            let picture = match (&mut shot.widget, o.kind, o.module) {
                (Some(w), Some(kind), _) => crate::widgets::shot(&mut self.text, theme, cx, w.as_mut(), kind.sizes[0], k),
                (_, _, Some(m)) => modules::picture(m, cx, theme, &mut self.text, k, true, None).map(|f| f.picture),
                _ => None,
            };
            if let Some(p) = picture {
                d.dock.set_shot(o.key, dock, p);
            }
            shot.made = made;
        }
        Some(now + LOOK_AT_MODULES)
    }

    /// Something from the gallery follows the pointer: to the Dock, or onto the desktop, where it is
    /// a widget from then on. Returns when to look again.
    fn carry(&mut self, el: &ActiveEventLoop, d: &mut Docks, now: Instant) -> Option<Instant> {
        let Some(i) = d.all.iter().position(|o| o.dock.carried().is_some()) else {
            if let Some(g) = d.ghost.take() {
                self.surfaces.remove(&g);
            }
            // (let go over the desktop, that has been told already; otherwise it goes back)
            if std::mem::take(&mut d.handed) {
                self.ask_widgets(Ask::Back);
            }
            d.held = None;
            return None;
        };
        let one = &mut d.all[i];
        // (its release may be lost, when another program takes the pointer away)
        if platform::button_held() || d.held.is_none() {
            d.held = Some(now);
        } else if d.held.is_some_and(|t| now >= t + HOLDS) {
            one.dock.let_carried_go();
            if std::mem::take(&mut d.handed) {
                self.ask_widgets(Ask::Back);
            }
            return Some(now);
        }
        let to = platform::cursor_position(one.screen.scale)?;
        one.dock.carry_to((((to.0 - one.at.x as f64) / one.own) as f32, ((to.1 - one.at.y as f64) / one.own) as f32), now);
        let c = one.dock.carried()?.clone();
        // the desktop takes it, or gives it back
        let hands = c.over == Over::Elsewhere && c.kind.is_some();
        if hands != d.handed {
            d.handed = hands;
            self.ask_widgets(match c.kind.filter(|_| hands) {
                Some(k) => Ask::Carry(k),
                None => Ask::Back,
            });
        }
        if hands {
            self.ask_widgets(Ask::To(to.0, to.1));
        }
        // elsewhere its picture goes with the pointer
        let scale = one.screen.scale;
        match &c.picture {
            // (on Linux a widget stays below the windows also while it is held)
            Some(p) if (!hands || cfg!(unix)) && c.over != Over::Dock => {
                let (w, h) = ((c.size.0 + 2.0 * SHADE) as f64 * scale, (c.size.1 + 2.0 * SHADE) as f64 * scale);
                let from = |v: f64, grip: f32| (v - (grip + SHADE) as f64 * scale).round() as i32;
                let at = Place { x: from(to.0, c.grip.0), y: from(to.1, c.grip.1), w: w.ceil() as u32, h: h.ceil() as u32 };
                if d.ghost.is_none() {
                    match Surface::overlay(el, "creative-island carried", Some(at)) {
                        Ok(mut s) => {
                            s.scale = scale;
                            s.keep_place();
                            d.ghost = Some(s.id());
                            self.surfaces.insert(s.id(), s);
                        }
                        Err(e) => eprintln!("creative-island: could not show what is carried: {e}"),
                    }
                }
                if let Some(s) = d.ghost.and_then(|g| self.surfaces.get_mut(&g)) {
                    s.scale = scale;
                    s.place(at);
                    s.paint(true, &mut self.text, |q, _, (w, h)| {
                        q.clear((0.0, 0.0, w, h));
                        q.picture(p, SHADE, SHADE, c.size.0, c.size.1, 0.0, 0.96);
                        let k = q.scale;
                        motion::shade(&mut q.pm, motion::Shape { x: SHADE * k, y: (SHADE + 4.0) * k, w: c.size.0 * k, h: c.size.1 * k, r: 14.0 * k }, 14.0 * k, 0.4);
                        (0.0, 0.0, w, h)
                    });
                    if !s.shown {
                        s.show(true);
                        s.click_areas(&[], false);
                        platform::raise(&s.window);
                    }
                }
            }
            _ => {
                if let Some(g) = d.ghost.take() {
                    self.surfaces.remove(&g);
                }
            }
        }
        self.moves = true;
        Some(now + HELD)
    }

    /// The gallery of widgets, on the Dock of the screen that this place is on. False: there is none.
    pub(super) fn open_gallery(&mut self, at: (f64, f64), keys: bool) -> bool {
        let Some(d) = &mut self.dock else { return false };
        let on = |o: &Docked| o.screen.area.meets(&Area { x: at.0 as i32, y: at.1 as i32, w: 1, h: 1 });
        let i = d.all.iter().position(on).unwrap_or(0);
        let Some(one) = d.all.get_mut(i).filter(|o| !o.dock.is_empty()) else { return false };
        one.dock.show_gallery(Instant::now());
        if keys {
            one.dock.take_keys();
        }
        true
    }

    /// The Docks' windows, and what is carried: those that stay above everything.
    pub(super) fn dock_windows(&self) -> Vec<WindowId> {
        self.dock.iter().flat_map(|d| d.all.iter().map(|o| o.id).chain(d.ghost)).collect()
    }

    /// The open card shows this month's events.
    pub(super) fn dock_wants_month(&self) -> bool {
        self.dock.iter().flat_map(|d| &d.all).filter_map(|o| o.card.as_ref()).any(|c| c.widget.wants_month())
    }

    /// The live pictures of the windows in the preview: new ones, and the places of all.
    fn show_pictures(&self, d: &mut Docked, own: f64) {
        let Some(w) = self.surfaces.get(&d.id) else { return };
        let px = |v: f32| (v as f64 * own).round() as i32;
        for (id, r) in d.dock.pictures() {
            if !d.pictures.iter().any(|(i, _)| *i == id) {
                d.pictures.extend(Picture::new(&w.window, id, &self.tx).map(|p| (id, p)));
            }
            if let Some((_, p)) = d.pictures.iter_mut().find(|(i, _)| *i == id) {
                p.place(px(r.x), px(r.y), px(r.w), px(r.h));
            }
        }
    }

    /// Whether this is the window of a Dock.
    pub(super) fn is_dock(&self, id: WindowId) -> bool {
        self.dock.as_ref().is_some_and(|d| d.all.iter().any(|o| o.id == id))
    }

    pub(super) fn shell_is(&mut self, s: State) {
        if let Some(d) = &mut self.dock {
            for one in &mut d.all {
                one.dock.set(s.clone());
                one.dock.warm_up(&mut self.text);
            }
            // (only a card has a use for that)
            if d.genie.is_some() {
                d.places.look(&s, &programs(&self.settings.dock_pins), &d.everywhere);
            }
            d.places.forget(&programs(&self.settings.dock_pins));
            (d.state, d.news) = (Some(s), true);
        }
    }

    /// These windows fly now: each Dock is there for its own, and all know what a click on one means.
    pub(super) fn flies(&mut self, all: Vec<Flies>) {
        let ways: Vec<(u64, Way)> = all.iter().map(|f| (f.id, f.way)).collect();
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all) {
            let own = own(&all, one.at);
            one.dock.flies(&ways, &own, Instant::now());
            let brings: Vec<u64> = all.iter().filter(|f| f.brings).map(|f| f.id).filter(|id| own.contains(id)).collect();
            one.dock.lend(&brings);
        }
    }

    /// What is behind one of the Docks.
    pub(super) fn behind_is(&mut self, part: Area, b: Option<Behind>) {
        // (each has a watch of its own, and may have asked for something else meanwhile)
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all).filter(|o| o.glass.is_some() && o.strip == part) {
            (one.behind, one.tinted) = (b.clone(), None);
            if b.is_none() {
                one.dock.set_glass(None);
            }
        }
    }

    /// How a window looks now: on Linux we paint that ourselves.
    pub(super) fn thumb_is(&mut self, id: u64, p: Arc<tiny_skia::Pixmap>) {
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all) {
            one.dock.set_picture(id, &p);
        }
    }

    /// Icons in the style that was chosen, for the programs that are new.
    fn dress(&mut self, d: &mut Docks) {
        let s = &self.settings;
        let (how, dark) = (s.dock_icons.as_str(), theme::choose(&s.style, &s.theme, self.system_dark).is_dark());
        let folder = icon_folder();
        // (looked at once a second, with the screens)
        let changed = match how {
            "folder" if d.style.1.0 == how && d.looked == self.dock_looked => d.style.1.2,
            "folder" => std::fs::metadata(&folder).and_then(|m| m.modified()).ok(),
            _ => None,
        };
        self.dock_looked = d.looked;
        let style = (how.to_string(), how == "even" && dark, changed);
        if style != d.style.1 {
            // (another theme: the old ones stay until the new ones are there)
            if style.0 != d.style.1.0 || style.2 != d.style.1.2 {
                d.looks.clear();
                d.all.iter_mut().for_each(|o| o.dock.set_looks(&[], true));
            }
            (d.style, d.asked) = ((d.style.0 + 1, style), HashMap::new());
        }
        if !matches!(how, "even" | "folder") {
            return;
        }
        let mut new: Vec<Program> = Vec::new();
        for p in d.state.iter().flat_map(|s| &s.programs).chain(&d.pinned).chain(d.background.iter().flatten()) {
            // (the same program may come with another icon)
            let own = p.icon.as_ref().map_or(0, |i| Arc::as_ptr(i) as usize);
            if !d.asked.contains_key(&p.key) || (d.asked[&p.key] == 0 && own != 0) {
                d.asked.insert(p.key.clone(), own);
                new.push(p.clone());
            }
        }
        if new.is_empty() {
            return;
        }
        let (tx, number, pack) = (self.tx.clone(), d.style.0, (how == "folder").then_some(folder));
        let _ = std::thread::Builder::new().name("icons".into()).spawn(move || {
            let pack = pack.map(|f| crate::icons::Pack::load(&f));
            let one = |p: Program| match &pack {
                Some(all) => Some((all.find(&p.name, &p.key)?, p.key)),
                None => Some((crate::icons::plate(p.icon.as_ref()?, dark), p.key)),
            };
            let all: Vec<_> = new.into_iter().filter_map(one).map(|(a, k)| (k, a)).collect();
            if !all.is_empty() {
                let _ = tx.send_event(AppEvent::Dressed(number, all));
            }
        });
    }

    pub(super) fn dressed_are(&mut self, style: u32, all: Vec<(String, Arc<Art>)>) {
        let Some(d) = self.dock.as_mut().filter(|d| d.style.0 == style) else { return };
        d.all.iter_mut().for_each(|o| o.dock.set_looks(&all, false));
        d.looks.retain(|(k, _)| !all.iter().any(|(n, _)| n == k));
        d.looks.extend(all);
    }

    pub(super) fn pinned_are(&mut self, all: Vec<Program>) {
        if let Some(d) = &mut self.dock {
            (d.pinned, d.news) = (all.clone(), true);
        }
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all) {
            // (they may have changed meanwhile)
            if !one.ready && one.pins.as_ref().is_some_and(|p| programs(p).iter().eq(all.iter().map(|a| &a.key))) {
                one.dock.set_pins(one.pins.as_deref().unwrap_or_default(), &all);
                one.dock.warm_up(&mut self.text);
                one.ready = true;
            }
        }
    }

    pub(super) fn jumps_are(&mut self, key: &str, all: Vec<Jump>) {
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all) {
            one.dock.set_jumps(key, all.clone(), &mut self.text);
        }
    }

    pub(super) fn background_is(&mut self, all: Vec<Program>) {
        if let Some(d) = &mut self.dock {
            d.all.iter_mut().for_each(|o| o.dock.set_background(all.clone()));
            d.background = Some(all);
        }
    }

    pub(super) fn apps_are(&mut self, all: Vec<Program>) {
        for one in self.dock.iter_mut().flat_map(|d| &mut d.all) {
            one.dock.set_apps(all.clone());
        }
    }

    /// Do what a module is for.
    /// Their cards and lists go.
    pub(super) fn close_dock_panels(&mut self) {
        self.dock.iter_mut().flat_map(|d| &mut d.all).for_each(|o| o.dock.close_panel());
    }

    /// The modules may look different: draw them at once.
    pub(super) fn dock_modules_again(&mut self) {
        self.dock.iter_mut().flat_map(|d| &mut d.all).for_each(|o| o.next_faces = None);
    }

    fn module_do(&mut self, a: Action) {
        let now = Instant::now();
        match a {
            Action::Near(Near::Sound(what)) => {
                self.island.cx.control.sound.expect(now, &what);
                self.ask_near(crate::control::Near::Sound(crate::control::sound::Ask::Do(what)));
            }
            a => {
                let out = self.island.from_widget(a);
                self.outcome(out);
            }
        }
        self.dock_modules_again();
    }

    fn ask_background(&self, d: &Docks) {
        let open = d.state.as_ref().map(|s| s.programs.iter().map(|p| p.key.clone()).collect()).unwrap_or_default();
        shell::ask_background(open, self.tx.clone());
    }

    /// `at`: which of the Docks it was.
    fn dock_act(&mut self, at: usize, a: Act) {
        match a {
            Act::Window(d) => self.window_act(d),
            Act::Open(key) => self.open_program(at, &key),
            Act::Recall(id) => self.dock.iter().filter_map(|d| d.genie.as_ref()).for_each(|g| g.recall(id)),
            Act::Close(all) => all.into_iter().for_each(shell::act),
            Act::Settings => self.show_section = Some(crate::settings_window::Section::Dock),
            Act::Pins => {
                let Some(d) = self.dock.as_mut().and_then(|d| d.all.get_mut(at)) else { return };
                let (mut pins, order) = (d.dock.pins(), d.dock.order().to_vec());
                if d.ready {
                    d.pins = Some(pins.clone()); // (the others look them up)
                } else {
                    // (it does not know the saved ones yet: keep them, and look all of them up again)
                    pins = with_saved(&self.settings.dock_pins, pins);
                }
                // (one from the gallery has not been looked up yet)
                if let Some(d) = self.dock.as_ref().filter(|d| programs(&pins).iter().any(|k| !d.pinned.iter().any(|p| p.key == *k))) {
                    if d.all.iter().all(|o| o.ready) {
                        shell::ask_programs(programs(&pins), self.tx.clone());
                    }
                }
                if let Some(d) = &mut self.dock {
                    d.places.forget(&programs(&pins));
                }
                self.change_settings(Settings { dock_pins: pins, dock_order: order, ..self.settings.clone() });
            }
            Act::Jumps(key) => crate::jumps::ask(key, self.tx.clone()),
            Act::Jump(j) => crate::jumps::run(&j),
            Act::Still(key, on) => {
                let mut dock_still = self.settings.dock_still.clone();
                dock_still.retain(|k| *k != key);
                if on {
                    dock_still.push(key);
                }
                if let Some(d) = &mut self.dock {
                    d.news = true; // (the genie is told at once)
                }
                self.change_settings(Settings { dock_still, ..self.settings.clone() });
            }
            Act::Bin => crate::drop::open_bin(),
            Act::Apps => shell::ask_apps(self.tx.clone()),
            Act::Widget(kind) => self.ask_widgets(Ask::Add(kind)),
            Act::Drop => self.ask_widgets(Ask::Release),
            Act::Tap(m) => {
                if let Some(a) = m.tap(&self.island.cx) {
                    self.module_do(a);
                }
            }
            Act::Do(a) => self.module_do(a),
            Act::Look => {
                if let Some(d) = &self.dock {
                    self.ask_background(d);
                }
            }
        }
    }

    /// `full`: also what has not changed (it was just shown or exposed).
    fn paint_dock(&mut self, d: &mut Docked, full: bool) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(s) = self.surfaces.get_mut(&d.id) else { return };
        let took = s.paint(full, &mut self.text, |p, full, _| d.dock.draw(p, &theme, full));
        s.tell(|| d.dock.tree(d.screen.scale as f32));
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    // -- the keyboard, and screen readers -------------------------------------

    /// A shortcut: the Dock where the pointer is gets the keyboard, or gives it back.
    pub(super) fn toggle_dock_keys(&mut self, el: &ActiveEventLoop) {
        let screen = self.pointers_screen(el).map(|m| m.area);
        self.give_widget_keys();
        let Some(d) = &mut self.dock else { return };
        let i = d.all.iter().position(|o| o.dock.wants_keyboard()).or_else(|| d.all.iter().position(|o| screen.is_some_and(|a| o.screen.area == a)));
        if let Some(o) = d.all.get_mut(i.unwrap_or(0)) {
            o.dock.toggle_keys(Instant::now());
        }
    }

    /// The window of the Dock that is to have the keyboard.
    pub(super) fn dock_keys(&self) -> Option<WindowId> {
        let one = self.dock.iter().flat_map(|d| &d.all).find(|o| o.dock.wants_keyboard())?;
        // (it comes first)
        self.surfaces.get(&one.id).filter(|s| s.shown).map(|_| one.id)
    }

    pub(super) fn dock_lost_keys(&mut self, now: Instant) {
        self.dock.iter_mut().flat_map(|d| &mut d.all).for_each(|o| o.dock.give_keys_back(now));
    }

    pub(super) fn dock_access(&mut self, e: accesskit_winit::Event) {
        use accesskit_winit::WindowEvent::{AccessibilityDeactivated, ActionRequested, InitialTreeRequested};
        let now = Instant::now();
        let Some(s) = self.surfaces.get_mut(&e.window_id) else { return };
        let Some(i) = self.dock.as_ref().and_then(|d| d.all.iter().position(|o| o.id == e.window_id)) else { return };
        let Some(one) = self.dock.as_mut().and_then(|d| d.all.get_mut(i)) else { return };
        match e.window_event {
            InitialTreeRequested => {
                s.listen(true);
                s.tell(|| crate::ui::access::nothing(t("dock")));
                one.dock.touch(); // (what is on it comes with the next picture)
            }
            AccessibilityDeactivated => s.listen(false),
            ActionRequested(r) => {
                let act = Wish::of(&r).and_then(|w| one.dock.wish(r.target_node.0, w, now));
                if let Some(a) = act {
                    self.dock_act_by_keys(i, a);
                }
            }
        }
    }

    /// The same as with a click; but when that opens the notch, the keyboard goes there.
    fn dock_act_by_keys(&mut self, at: usize, a: Act) {
        let opens = matches!(a, Act::Do(Action::GoTo(_)));
        self.dock_act(at, a);
        if opens {
            self.island.take_keys();
        }
    }

    pub(super) fn dock_event(&mut self, id: WindowId, ev: WindowEvent) {
        let now = Instant::now();
        let Some(mut all) = self.dock.take() else { return };
        let at = all.all.iter().position(|o| o.id == id);
        let what = match &ev {
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                let act = self.pressed_key(event).and_then(|k| all.all.get_mut(at?)?.dock.key(&k, self.mods, now));
                self.dock = Some(all);
                if let (Some(at), Some(a)) = (at, act) {
                    self.dock_act_by_keys(at, a);
                }
                return;
            }
            WindowEvent::Focused(false) => {
                self.keys_maybe_lost(id, now);
                None
            }
            _ => at.and_then(|i| self.event_of_one(&mut all.all[i], ev, now)),
        };
        self.dock = Some(all);
        if let (Some(at), Some(what)) = (at, what) {
            self.dock_act(at, what);
        }
    }

    fn event_of_one(&mut self, d: &mut Docked, ev: WindowEvent, now: Instant) -> Option<Act> {
        let s = self.surfaces.get_mut(&d.id)?;
        let points = |x: f64, y: f64| ((x / s.scale) as f32, (y / s.scale) as f32);
        match ev {
            WindowEvent::Resized(_) if s.as_painted() => {}
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                s.click_areas_again();
                self.paint_dock(d, true);
            }
            WindowEvent::CursorMoved { position: p, .. } => {
                d.stirs = true;
                d.dock.set_finger(false);
                d.files &= !d.dropped.is_empty(); // (it does not come while something is dragged)
                d.dock.set_pointer(Some(points(p.x, p.y)), now);
            }
            WindowEvent::CursorLeft { .. } => d.dock.set_pointer(None, now),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => d.dock.press(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => return d.dock.release(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => return d.dock.menu(),
            WindowEvent::MouseWheel { delta, .. } => _ = d.dock.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y,
                MouseScrollDelta::PixelDelta(p) => -(p.y / s.scale / 40.0) as f32,
            }),
            WindowEvent::Touch(t) => {
                d.dock.set_finger(true);
                d.dock.set_pointer(Some(points(t.location.x, t.location.y)), now);
                match t.phase {
                    TouchPhase::Started => d.dock.press(),
                    TouchPhase::Moved => {}
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let what = d.dock.release().filter(|_| t.phase == TouchPhase::Ended);
                        d.dock.set_pointer(None, now);
                        return what;
                    }
                }
            }
            WindowEvent::HoveredFile(_) => d.files = true,
            WindowEvent::DroppedFile(f) => {
                if d.dropped.is_empty() {
                    d.onto = d.dock.target();
                }
                d.dropped.push(f);
                d.files = true;
            }
            WindowEvent::HoveredFileCancelled => {
                d.files = false;
                d.dock.files_at(None, now);
            }
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_pins_are_kept() {
        let all = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(with_saved(&all(&["a", "b"]), all(&["c", "a"])), all(&["a", "b", "c"]));
    }

    #[test]
    fn no_more_pictures_than_the_screen_shows() {
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        assert_eq!(too_early(None, t), None, "the first one at once");
        // woken every millisecond while it moves
        let (mut drawn, mut all) = (None, 0);
        for n in 0..160 {
            match too_early(drawn, ms(n)) {
                Some(due) => assert!(due > ms(n) && due <= ms(n) + FRAME),
                None => (drawn, all) = (Some(ms(n)), all + 1),
            }
        }
        assert_eq!(all, 10);
        assert_eq!(too_early(drawn, ms(500)), None);
    }

    #[test]
    fn its_own_room_is_not_taken_twice() {
        let screen = Area { x: 0, y: 0, w: 1000, h: 800 };
        // 90 pixels are reserved: up to the edge again
        assert_eq!(with_own_room(Area { h: 710, ..screen }, screen, Edge::Bottom, 90), screen);
        assert_eq!(with_own_room(Area { x: 90, w: 910, ..screen }, screen, Edge::Left, 90), screen);
        assert_eq!(with_own_room(Area { w: 910, ..screen }, screen, Edge::Right, 90), screen);
        // a bar of the system's at the top stays free, and the system has not made room yet
        let below = Area { y: 40, h: 760, ..screen };
        assert_eq!(with_own_room(below, screen, Edge::Bottom, 90), below);
        assert_eq!(with_own_room(screen, screen, Edge::Left, 90), screen);
    }

    /// Two windows on two screens: each Dock is told of its own as long as that flies.
    #[test]
    fn each_dock_has_its_own_flights() {
        let icon = |x| Area { x, y: 1100, w: 69, h: 69 };
        let (one, two) = (Area { x: 600, y: 990, w: 720, h: 210 }, Area { x: 2520, y: 990, w: 720, h: 210 });
        let (a, b, c) = (Flies { id: 1, way: Way::In, icon: icon(700), brings: false }, Flies { id: 2, way: Way::Out, icon: icon(2600), brings: false }, Flies { id: 3, way: Way::In, icon: icon(800), brings: false });
        assert_eq!([own(&[a], one), own(&[a], two)], [vec![1], vec![]]);
        assert_eq!([own(&[a, b], one), own(&[a, b], two)], [vec![1], vec![2]], "the first is not let go for the second");
        assert_eq!([own(&[a, b, c], one), own(&[b, c], one), own(&[b], one), own(&[], two)], [vec![1, 3], vec![3], vec![], vec![]]);
    }

    #[test]
    fn where_a_window_has_its_buttons() {
        let w = Area { x: -11, y: -11, w: 1942, h: 1222 };
        assert!(at_buttons((1800.0, 10.0), w, 1.5) && at_buttons((1925.0, -5.0), w, 1.5));
        assert!(!at_buttons((1600.0, 10.0), w, 1.5) && !at_buttons((1800.0, 60.0), w, 1.5) && !at_buttons((1940.0, 10.0), w, 1.5));
    }

    #[test]
    fn stops_only_where_another_screen_begins() {
        let (up, down, beside) = (Area { x: 0, y: 0, w: 1920, h: 1080 }, Area { x: 0, y: 1080, w: 1920, h: 1080 }, Area { x: 1920, y: 200, w: 1080, h: 1920 });
        let all = [up, down, beside];
        let low = |s: Area| Area { x: s.x + 500, y: s.y + s.h - 70, w: 500, h: 60 };
        assert_eq!(shared(up, up, Edge::Bottom, low(up), &all), Some(Area { x: 500, w: 500, ..up }));
        assert_eq!(shared(down, down, Edge::Bottom, low(down), &all), None, "nothing below");
        assert_eq!(shared(up, up, Edge::Bottom, low(up), &[up, beside]), None);
        assert_eq!(shared(up, Area { h: 1040, ..up }, Edge::Bottom, low(up), &all), None, "a panel is there");
        let side = |s: Area, y| Area { x: s.x, y, w: 60, h: 300 };
        assert_eq!(shared(beside, beside, Edge::Left, side(beside, 700), &all), Some(Area { y: 700, h: 300, ..beside }));
        assert_eq!(shared(up, up, Edge::Right, side(up, 300), &all), Some(Area { y: 300, h: 300, ..up }));
        assert_eq!(shared(up, up, Edge::Left, side(up, 300), &all), None);
    }

    #[test]
    fn called_at_its_own_place() {
        let up = Area { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(middle(up, Edge::Bottom, 600), Area { x: 660, w: 600, ..up });
        assert_eq!(middle(up, Edge::Left, 300), Area { y: 390, h: 300, ..up });
        assert_eq!(middle(up, Edge::Bottom, 5000), up);
    }

    #[test]
    fn at_which_edge() {
        let room = Area { x: 100, y: 0, w: 1000, h: 800 };
        assert_eq!(from_edge((600.0, 798.0), room, Edge::Bottom, (400, 800)), Some(2.0));
        assert_eq!(from_edge((300.0, 798.0), room, Edge::Bottom, (400, 800)), None, "beside it");
        assert_eq!(from_edge((600.0, 805.0), room, Edge::Bottom, (400, 800)), None, "on the system's bar");
        assert_eq!(from_edge((100.0, 300.0), room, Edge::Left, (200, 600)), Some(1.0));
        assert_eq!(from_edge((1099.0, 300.0), room, Edge::Right, (200, 600)), Some(1.0));
    }
}
