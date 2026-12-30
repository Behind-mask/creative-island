//! The pages of the opened notch. A page draws itself with the shared controls (`ui`) and
//! says what they do; the shell (`island`) does the rest: size, header, dots, arrows.
//!
//! A new page is one file here and one line in `all`.

pub mod addon;
pub mod agents;
pub mod ask;
pub mod calendar;
mod cassette;
pub mod control;
pub mod finance;
mod focus;
pub mod home;
mod notes;
mod music;
pub mod mirror;
mod place;
mod prayer;
mod quicklog;
mod reminder;
pub mod shelf;
pub mod tasks;
pub mod transfer;
#[cfg(test)]
mod typing;
mod water;
pub mod weather;

#[cfg(test)]
pub use typing::Typing;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use winit::keyboard::{Key, ModifiersState};

use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo, Meeting};
use crate::days;
use crate::focus::{Countdown, Tab};
use crate::note::Note;
use crate::online::{Answer, Ask};
use crate::pick::What;
use crate::place::{Places, Search};
use crate::remind::{self, Reminders};
use crate::settings_window::Section;
use crate::store::Store;
use crate::tasks::Tasks;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};
use crate::water::Water;
use crate::weather::Weather;

/// A turning ring takes this much room, across.
pub const SPINNER: f32 = 18.0;
pub const PAGE: (f32, f32) = (690.0, 247.0);
const MEETING_AHEAD: f64 = 12.0 * 3600.0; // meetings this far ahead are shown

/// Every page there is going to be, in their usual order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageId {
    Home,
    Music,
    Focus,
    Water,
    Shelf,
    Tasks,
    Calendar,
    Prayer,
    Finance,
    Control,
    Reminder,
    Weather,
    /// Only there when someone has connected an agent.
    Agents,
    AddOn,
    /// What other programs have told.
    Notes,
    /// Not one of the row: it opens with its button, a shortcut or a command.
    Ask,
    /// Nor is this: turning the pages must not turn on the camera.
    Mirror,
}

impl PageId {
    /// Not one of the row.
    pub fn apart(self) -> bool {
        matches!(self, PageId::Ask | PageId::Mirror)
    }

    /// Those with a dot.
    pub const ALL: [PageId; 15] = [
        PageId::Home, PageId::Music, PageId::Focus, PageId::Water, PageId::Shelf, PageId::Tasks,
        PageId::Calendar, PageId::Prayer, PageId::Finance, PageId::Control, PageId::Reminder, PageId::Weather, PageId::Agents,
        PageId::AddOn, PageId::Notes,
    ];

    /// Its name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            PageId::Home => "home",
            PageId::Music => "music",
            PageId::Focus => "focus",
            PageId::Water => "water",
            PageId::Shelf => "shelf",
            PageId::Tasks => "tasks",
            PageId::Calendar => "calendar",
            PageId::Prayer => "prayer",
            PageId::Finance => "finance",
            PageId::Control => "control",
            PageId::Reminder => "reminder",
            PageId::Weather => "weather",
            PageId::Agents => "agents",
            PageId::AddOn => "add-on",
            PageId::Notes => "notifications",
            PageId::Ask => "ask",
            PageId::Mirror => "mirror",
        }
    }

    pub fn from_key(key: &str) -> Option<PageId> {
        PageId::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Its sign in the row of pages.
    pub fn icon(self) -> Icon {
        match self {
            PageId::Home => Icon::House,
            PageId::Music => Icon::NoteLine,
            PageId::Focus => Icon::Stopwatch,
            PageId::Water => Icon::DropLine,
            PageId::Shelf => Icon::Tray,
            PageId::Tasks => Icon::Done,
            PageId::Calendar => Icon::Calendar,
            PageId::Prayer => Icon::Crescent,
            PageId::Finance => Icon::Wallet,
            PageId::Control => Icon::Sliders,
            PageId::Reminder => Icon::BellLine,
            PageId::Weather => Icon::CloudLine,
            PageId::Agents => Icon::Prompt,
            PageId::AddOn => Icon::Clipboard,
            PageId::Notes => Icon::Bubble,
            PageId::Ask => Icon::Search,
            PageId::Mirror => Icon::Camera,
        }
    }

    /// Where its settings are.
    pub fn section(self) -> Section {
        match self {
            PageId::Music => Section::Music,
            PageId::Focus => Section::Timer,
            PageId::Water | PageId::Reminder | PageId::Notes => Section::Reminders,
            PageId::Calendar => Section::Calendar,
            PageId::Prayer => Section::Prayer,
            PageId::Shelf | PageId::Finance => Section::Shelf,
            PageId::Ask | PageId::Agents => Section::Ask,
            PageId::AddOn => Section::Pages,
            _ => Section::General,
        }
    }

    pub fn title(self) -> &'static str {
        if self == PageId::AddOn {
            return crate::addon::called();
        }
        t(match self {
            PageId::Home => "page.home",
            PageId::Music => "page.music",
            PageId::Focus => "page.focus",
            PageId::Water => "page.water",
            PageId::Shelf => "page.shelf",
            PageId::Tasks => "page.tasks",
            PageId::Calendar => "page.calendar",
            PageId::Prayer => "page.prayer",
            PageId::Finance => "page.finance",
            PageId::Control => "page.control",
            PageId::Reminder => "page.reminder",
            PageId::Weather => "page.weather",
            PageId::Agents => "page.agents",
            PageId::AddOn => "page.addon",
            PageId::Notes => "control.notifications",
            PageId::Ask => "ask",
            PageId::Mirror => "mirror",
        })
    }
}

/// What a control in the opened notch does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // the shell's own
    GoTo(PageId),
    Turn(i32),
    Unpin,
    // the pages'
    Media(MediaCmd),
    /// The song's place under the pointer, from 0 to 1.
    Seek(f32),
    Volume(f32),
    Mute(bool),
    Join(String),
    /// Another month: this many on.
    Month(i32),
    Day(NaiveDate),
    Today,
    /// More lines of the day's list.
    Lines(i32),
    StartTimer(f64),
    PauseTimer,
    FocusTab(Tab),
    /// How long, as a place on the twelve blocks from 0 to 1.
    FocusLength(f32),
    Stopwatch,
    ClearStopwatch,
    StartPomodoro,
    SkipPhase,
    CancelTimer,
    DismissDone,
    /// One glass more.
    Drink,
    WaterReminders(bool),
    Reminder(reminder::Do),
    Pick(What),
    Settings(Section),
    Tasks(tasks::Do),
    AddOn(addon::Do),
    /// Begin a Pomodoro for this task.
    FocusOn(u64),
    TaskDone(u64, bool),
    Place(place::Do),
    Prayer(prayer::Do),
    /// Home for work, or for every day.
    Work(bool),
    /// With the tiles there.
    Home(home::Do),
    /// Open the system's own list of what runs.
    TaskManager,
    /// Something in the Control Center.
    Control(crate::control::Do),
    /// Yes to what would cut the connection; None: no.
    ControlSure(Option<crate::control::Do>),
    /// In its lists of networks and devices.
    Near(control::Step),
    /// Stop the sound of a reminder.
    Silence,
    /// Show what other programs tell, or be quiet.
    Notifications(bool),
    /// The system's own settings.
    Panel(crate::sys::Panel),
    /// Try the camera once more.
    MirrorAgain,
    /// Take a picture of the screen.
    Capture,
    /// With such a picture, or its text.
    After(crate::capture::After),
    /// Open the program a notification came from.
    OpenApp(String),
    Ask(ask::Do),
    Agents(agents::Do),
    Shelf(shelf::Do),
    Notes(notes::Do),
    Transfer(transfer::Do),
    Finance(finance::Do),
    /// On a widget: for its window.
    Widget(crate::widgets::Do),
    /// On a tool in the Dock.
    Tool(crate::dock::modules::tools::Do),
    /// Where the weather is from.
    WeatherSource,
    /// To the page before, or close the notch.
    Back,
    // on a reminder in the pill
    Snooze(remind::Kind),
    Dismiss,
}

/// What a click asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// For the shell: this page now.
    GoTo(PageId),
    Media(MediaCmd),
    Volume(crate::volume::Set),
    TaskManager,
    Control(crate::control::Do),
    /// For a network or a device.
    Near(crate::control::Near),
    /// The system's own settings.
    Panel(crate::sys::Panel),
    OpenUrl(String),
    /// A new length for the Pomodoro cycle's focus rounds, in minutes.
    PomodoroFocus(f64),
    /// The Control Center's tiles, as they are written down.
    Tiles(Vec<String>),
    WaterReminders(bool),
    Settings(Section),
    Work(bool),
    /// What is there now (for work?), for the settings.
    Home(bool, Vec<String>),
    /// Let someone choose a file.
    Pick(What),
    /// Stop the sound of a reminder.
    Silence,
    Notifications(bool),
    Capture,
    MirrorAgain,
    After(crate::capture::After),
    OpenApp(String),
    /// These notifications were cleared; and perhaps the program of one is to be opened.
    NotesGone(Vec<u32>, Option<String>),
    /// The pill does not tell of these programs: until when.
    Quiet(std::collections::BTreeMap<String, f64>),
    /// For the shell: as with Esc.
    Back,
    Start(crate::apps::App),
    /// Into the clipboard.
    Copy(String),
    CopyPicture(std::sync::Arc<crate::clipboard::Picture>),
    /// Open a file or folder with the program for it.
    OpenPath(PathBuf),
    /// These files are dragged to another program.
    DragOut(Vec<PathBuf>),
    ClipboardHistory(bool),
    /// Open the door for a phone.
    Transfer,
    /// Listen to what someone says.
    Listen,
    AddEvent(crate::ask::Plan),
    /// An agent may run this from now on.
    AllowAlways(crate::agents::Always),
    /// What was chosen in the add-on, for good.
    AddOnKeeps(String, String),
    /// These of its pages are in front.
    AddOnFront(Vec<String>),
    /// New tasks are made on this one, and it is to be shown.
    AddOnTasks(String),
    /// Something went wrong.
    Say(String),
}

/// What the pages show: shared, so that two pages never disagree.
pub struct Cx {
    pub now: Instant,
    /// A page that is `apart` is to leave out what moves.
    pub only_still: bool,
    /// Someone has turned off what the system animates: nothing is to move that need not.
    pub calm: bool,
    /// The battery is to last: what moves by itself does so less often.
    pub frugal: bool,
    /// Unix seconds.
    pub time: f64,
    pub media: Option<MediaInfo>,
    pub meetings: Vec<Meeting>,
    pub calendar: calendar::View,
    /// The pages that are shown.
    pub pages: Vec<PageId>,
    pub timer: Countdown,
    pub water: Water,
    pub note: Note,
    pub tasks: Tasks,
    pub remind: Reminders,
    pub places: Places,
    pub weather: Weather,
    pub prayer: crate::prayer::Prayer,
    /// Questions for web services; the app takes them on.
    pub asks: Vec<Ask>,
    /// Charge from 0 to 1 and whether it is charging; None without a battery.
    pub battery: Option<(f32, bool)>,
    /// Some program uses the camera now, or the microphone.
    pub camera: bool,
    pub microphone: bool,
    /// What other programs tell is shown.
    pub notifications: bool,
    /// What they have told and nobody has cleared, the latest first.
    pub notes: Vec<crate::notify::Kept>,
    /// The programs the pill does not tell of, and until when (Unix seconds; 0: for good).
    pub quiet: std::collections::BTreeMap<String, f64>,
    /// The camera's picture.
    pub mirror: crate::mirror::View,
    /// From 0 to 1 and whether it is muted; None when the system does not say.
    pub volume: Option<(f32, bool)>,
    pub load: crate::sysinfo::Load,
    pub control: crate::control::Controls,
    /// Home shows what is for work.
    pub work: bool,
    /// What is on Home, every day and for work.
    pub home: home::Rows,
    /// Music shows a record, not only the cover.
    pub vinyl: bool,
    /// ... or a cassette.
    pub cassette: bool,
    pub lyrics: crate::lyrics::Shelf,
    /// A question for the lyrics' services; the app takes it on.
    pub lyrics_ask: Option<crate::lyrics::Song>,
    pub talk: crate::ask::Talk,
    pub agents: crate::agents::Agents,
    pub addon: crate::addon::AddOn,
    pub finance: crate::finance::Finance,
    pub shelf: crate::shelf::Shelf,
    pub clips: crate::clipboard::History,
    /// The exchange with a phone, or why there is none.
    pub transfer: Option<Result<crate::transfer::Session, String>>,
    /// Someone holds files over the notch.
    pub dropping: bool,
    /// A page waits for what someone says.
    pub listening: bool,
    /// The programs in the Dock, for the widget with shortcuts.
    pub pins: Vec<crate::shell::Program>,
    /// The Control Center's tiles.
    pub tiles: Vec<control::Placed>,
    /// Where a button is held down on the page (its own measures).
    pub press: Option<(f32, f32)>,
    /// A program fills the screen.
    pub full: bool,
    /// How far a page is from the notch's left and right edge.
    pub side: f32,
    /// The row of pages is above it, over the whole width.
    pub tabs: bool,
    /// The theme is of glass.
    pub glass: bool,
    /// The tools in the Dock.
    pub tools: crate::dock::modules::tools::Tools,
}

impl Cx {
    pub fn new(now: Instant, time: f64) -> Cx {
        Cx {
            now, only_still: false, calm: false, frugal: false, time, media: None, meetings: Vec::new(), calendar: calendar::View::default(), pages: Vec::new(), timer: Countdown::default(), water: Water::new(time), note: Note::default(), tasks: Tasks::default(),
            remind: Reminders::default(), places: Places::default(), weather: Weather::default(), prayer: crate::prayer::Prayer::default(), asks: Vec::new(), battery: None, camera: false, microphone: false, notifications: true, notes: Vec::new(), quiet: Default::default(), mirror: Default::default(), volume: None, load: crate::sysinfo::Load::default(), control: crate::control::Controls::default(), work: false, home: home::read(&[], &[]), vinyl: true,
            cassette: false, lyrics: Default::default(), lyrics_ask: None, talk: Default::default(), agents: Default::default(), addon: Default::default(), finance: Default::default(), shelf: Default::default(), clips: Default::default(),
            transfer: None, dropping: false, listening: false, pins: Vec::new(), tiles: control::tiles(&[]), press: None, full: false, side: 44.0, glass: false, tabs: false, tools: Default::default(),
        }
    }

    /// Take up what the files in the data folder hold. Returns what is wrong with them.
    pub fn load(&mut self) -> Vec<String> {
        let (focus, a) = Store::load("focus", 1);
        self.timer.load(focus, self.now, self.time);
        let (water, b) = Store::load("water", 1);
        self.water.load(water);
        let (note, c) = Store::load("reminder", 1);
        self.note.load(note);
        let (tasks, d) = Store::load("tasks", 1);
        self.tasks.load(tasks);
        let (places, e) = Store::load("places", 1);
        self.places.load(places);
        let (weather, f) = Store::load("weather", 1);
        self.weather.load(weather);
        let (prayer, g) = Store::load("prayer", 1);
        self.prayer.load(prayer);
        let (finance, h) = Store::load("finance", 1);
        self.finance.load(finance);
        let (shelf, i) = Store::load("shelf", 1);
        self.shelf.load(shelf);
        let (tools, j) = Store::load("dock-tools", 1);
        self.tools.load(tools);
        let (clips, k) = Store::load("clips", 1);
        self.clips.load(clips, crate::store::data_dir().join("clips"));
        [a, b, c, d, e, f, g, h, i, j, k].into_iter().flatten().collect()
    }

    /// Bring the files up to date (each at most once a second). Returns what went wrong.
    pub fn keep(&mut self) -> Vec<String> {
        self.timer.remember(self.now, self.time);
        let now = self.now;
        [self.timer.file().flush(now), self.water.file().flush(now), self.note.file().flush(now), self.tasks.file().flush(now),
         self.places.file().flush(now), self.weather.file().flush(now), self.prayer.file().flush(now),
         self.finance.file().flush(now), self.shelf.file().flush(now), self.tools.file().flush(now), self.clips.file().flush(now)].into_iter().filter_map(Result::err).collect()
    }

    /// Ask for what the open page needs and is too old.
    pub fn refresh(&mut self, page: PageId) {
        if page == PageId::Music {
            self.ask_words();
        }
        let city = match page {
            PageId::Weather => self.places.shown(),
            _ => None,
        };
        if let Some(p) = city.cloned() {
            self.ask_weather(p);
        }
    }

    /// ... if it is too old.
    pub fn ask_weather(&mut self, p: crate::place::Place) {
        if self.weather.due(&p, self.time) {
            self.asks.push(Ask::Weather(p));
        }
    }

    /// Exchange rates, if they are too old.
    pub fn ask_rates(&mut self) {
        if crate::dock::modules::currency::due(&mut self.tools, self.time) {
            self.asks.push(Ask::Rates);
        }
    }

    /// Ask for the song's words, once.
    pub fn ask_words(&mut self) {
        self.lyrics_ask = self.lyrics.due(self.media.as_ref()).or(self.lyrics_ask.take());
    }

    /// The song's words, when they are here.
    pub fn words(&self) -> Option<&crate::lyrics::State> {
        self.lyrics.of(self.media.as_ref()?)
    }

    /// Prayer times are needed also for the reminders, whatever page is open.
    pub fn refresh_prayer(&mut self) {
        if self.pages.contains(&PageId::Prayer) {
            self.ask_prayer();
        }
    }

    pub fn ask_prayer(&mut self) {
        if let Some(q) = self.places.home().and_then(|p| self.prayer.due(p, self.time)) {
            self.asks.push(Ask::Prayer(q));
        }
    }

    /// A web service has answered.
    pub fn answer(&mut self, a: Answer) {
        match a {
            Answer::Found(name, found) => {
                if self.places.search == Search::Busy && self.places.text == name {
                    self.places.search = found.map_or_else(Search::Failed, Search::Found);
                }
            }
            Answer::Here(p) => {
                if self.places.search == Search::Busy && self.places.text.is_empty() {
                    self.places.search = p.map_or_else(Search::Failed, |p| Search::Found(vec![p]));
                }
            }
            Answer::Prayer(q, table) => self.prayer.answer(self.now, self.time, &q, table),
            Answer::Rates(r) => crate::dock::modules::currency::answer(&mut self.tools, self.now, self.time, r),
            Answer::Weather(p, f) => self.weather.answer(self.now, self.time, &p, f),
        }
    }

    /// What means the same on every page and on reminders. False: something else.
    pub fn act(&mut self, a: &Action) -> bool {
        match a {
            Action::Drink => {
                self.water.drink(self.now, self.time);
                self.remind.forget(remind::Kind::Water);
            }
            Action::FocusOn(id) => {
                let name = self.tasks.get(*id).map(|t| t.text.clone()).unwrap_or_default();
                self.timer.start_pomodoro(self.now, &name);
            }
            Action::AddOn(addon::Do::Focus) => {
                if let Some(name) = self.addon.focus() {
                    self.timer.start_pomodoro(self.now, &name);
                }
            }
            Action::TaskDone(id, on) => self.tasks.set_done(self.now, self.time, *id, *on),
            Action::Snooze(k) => self.remind.snooze(*k, self.time),
            Action::Dismiss => {}
            Action::Agents(agents::Do::Answer(id, v)) => _ = self.agents.answer(self.now, *id, *v),
            Action::Tool(d) => self.tools.act(self.now, self.time, d),
            _ => return false,
        }
        true
    }

    pub fn playing(&self) -> bool {
        self.media.as_ref().is_some_and(|m| m.playing)
    }

    /// Meetings that are on now or come soon, the first one first.
    pub fn upcoming(&self) -> impl Iterator<Item = &Meeting> {
        self.meetings.iter().filter(|e| e.end > self.time && e.start - self.time < MEETING_AHEAD)
    }
}

pub trait Page {
    fn id(&self) -> PageId;

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        PAGE
    }

    /// The largest it gets. (Where a window can't change its size without showing it, it has this
    /// size from the start.)
    fn largest(&self, cx: &Cx) -> (f32, f32) {
        self.size(cx)
    }

    /// When it changes its size, it stays as it is and only shows more or less of itself. Otherwise
    /// it fades out and in again.
    fn flows(&self, _cx: &Cx) -> bool {
        false
    }

    /// Without header, arrows and dots.
    fn bare(&self) -> bool {
        false
    }

    /// A colour that shines through the background.
    fn tint(&mut self, _cx: &Cx) -> Option<Rgb> {
        None
    }

    /// A picture whose colours are in the glass of the notch.
    fn cover(&self, _cx: &Cx) -> Option<std::sync::Arc<tiny_skia::Pixmap>> {
        None
    }

    /// Draw inside `area`: what header, dots and arrows leave free.
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect);

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome>;

    /// The slider that was held is let go (`done`), or the touch was called off.
    fn let_go(&mut self, _done: bool, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    /// The page draws where the header begins: battery, date and time start this far from
    /// the notch's left edge, and its name is left out.
    fn header_from(&self, _cx: &Cx) -> Option<f32> {
        None
    }

    /// Buttons of its own in the header: a sign, a name, whether it is the thing to do next, and
    /// what it does.
    fn header_buttons(&self, _cx: &Cx) -> Vec<(Icon, &'static str, bool, Action)> {
        Vec::new()
    }

    /// Something of its own at the header's left end, where its name would be, from `x` on. Returns how wide that is.
    fn header_left(&self, _ui: &mut Ui<Action>, _cx: &Cx, _x: f32, _cy: f32) -> f32 {
        0.0
    }

    /// While it is open, from time to time: see to it that what it shows is not too old.
    fn refresh(&mut self, _cx: &mut Cx) {}

    /// Another page is shown now, or the notch has closed.
    fn left(&mut self, _cx: &mut Cx) {}

    /// Fields to type in. The one that is `focused` gets the keyboard.
    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        Vec::new()
    }

    /// Enter was pressed in the focused field.
    fn submitted(&mut self, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    /// A key before the focused field gets it. True: it was for the page.
    fn key(&mut self, _key: &Key, _m: ModifiersState, _cx: &mut Cx) -> bool {
        false
    }

    /// While the caret stays in the field, the keys are on this choice: what its controls belong to.
    fn chooses(&self) -> Option<&'static str> {
        None
    }

    /// Esc was pressed in the focused field.
    fn escaped(&mut self, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    /// Move the list under `at` by so many points. None: there is none, or it is all in view.
    /// Otherwise whether it moved: at its ends it does not.
    fn scroll(&mut self, _at: (f32, f32), _by: f32) -> Option<bool> {
        None
    }

    /// The wheel was turned (one notch is 1, down is more). False: it turns the pages.
    fn wheel(&mut self, _turns: f32) -> bool {
        false
    }

    /// Something was pressed at this place. True: it wants to know where the pointer goes, as it can be pulled or held.
    fn grip(&mut self, _at: (f32, f32), _now: Instant) -> bool {
        false
    }

    /// The pointer is there now. True: that is no click any more.
    fn pulled(&mut self, _at: (f32, f32)) -> bool {
        false
    }

    /// It is let go (`done`), or that was called off. With whether it was no click.
    fn let_loose(&mut self, _done: bool, _cx: &mut Cx) -> (bool, Option<Outcome>) {
        (false, None)
    }

    /// Two fingers on the touchpad go to the side over this place, by so many points. False: that turns the page.
    fn pan(&mut self, _at: (f32, f32), _by: f32, _now: Instant) -> bool {
        false
    }

    /// Asked again and again while it moves: what has come of that.
    fn rests(&mut self, _now: Instant, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    /// It stays open without the pointer.
    fn holds(&self, _cx: &Cx) -> bool {
        false
    }

    /// What changes in the frames it draws on its own. Empty: everything; for a page that is `apart`:
    /// nothing, this time.
    fn moving_parts(&self, _cx: &Cx, _area: Rect) -> Vec<Rect> {
        Vec::new()
    }

    /// For a page that is `apart`: the places in which smaller parts move about. What is behind them is
    /// kept for the whole place, as each frame shows another bit of it.
    fn grounds(&self, _cx: &Cx, _area: Rect) -> Vec<Rect> {
        Vec::new()
    }

    /// Its `draw` leaves out what moves when `cx.only_still` is set, and `draw_moving` draws just
    /// that. The shell then keeps a picture of the rest, instead of painting it for every frame.
    fn apart(&self) -> bool {
        false
    }

    /// Another number when what is behind its moving parts looks different by now.
    fn behind(&self, _cx: &Cx) -> u32 {
        0
    }

    fn draw_moving(&mut self, _ui: &mut Ui<Action>, _cx: &Cx, _area: Rect) {}

    /// The middles of the turning rings that say it is busy. The shell draws them on top, and
    /// between two frames repaints nothing else.
    fn spinners(&self, _cx: &Cx) -> Vec<(f32, f32)> {
        Vec::new()
    }

    /// How often it needs drawing on its own. None: nothing moves.
    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        None
    }
}

/// The pages that exist.
pub fn all() -> Vec<Box<dyn Page>> {
    vec![
        Box::<home::Home>::default(), Box::new(music::Music::default()), Box::new(focus::Focus::default()), Box::new(water::Water), Box::new(calendar::Calendar::default()),
        Box::new(reminder::Reminder::new()), Box::new(tasks::Tasks::new()), Box::new(weather::Weather::new()), Box::new(prayer::Prayer::new()),
        Box::new(control::Control::default()),
        Box::new(shelf::Shelf::default()), Box::new(finance::Finance::default()), Box::new(ask::Ask::new()),
        Box::new(agents::Agents::default()),
        Box::new(addon::AddOn::default()),
        Box::new(notes::Notes::default()),
        Box::new(mirror::Mirror),
    ]
}

/// The pages to show: `order` first, then the ones it does not name, without `hidden`.
/// Names of pages that don't exist (yet) are passed over. One page always stays.
pub fn arrange(have: &[PageId], order: &[String], hidden: &[String]) -> Vec<PageId> {
    let mut out: Vec<PageId> = Vec::new();
    let listed = order.iter().filter_map(|k| PageId::from_key(k));
    for p in listed.chain(PageId::ALL) {
        if have.contains(&p) && !out.contains(&p) {
            out.push(p);
        }
    }
    let shown: Vec<PageId> = out.iter().copied().filter(|p| !hidden.iter().any(|h| h == p.key())).collect();
    if shown.is_empty() {
        let keep = out.iter().copied().find(|p| *p == PageId::Home).or(out.first().copied());
        return keep.into_iter().collect();
    }
    shown
}

/// The volume slider and the button that mutes.
fn set_volume(a: Action, cx: &mut Cx) -> Option<Outcome> {
    use crate::volume::Set;
    let set = match a {
        Action::Volume(v) => {
            let muted = cx.volume.is_some_and(|v| v.1);
            cx.volume = Some((v, false));
            Set { level: Some(v as f64 * 100.0), muted: muted.then_some(false) }
        }
        Action::Mute(m) => {
            cx.volume = cx.volume.map(|v| (v.0, m));
            Set { level: None, muted: Some(m) }
        }
        _ => return None,
    };
    Some(Outcome::Volume(set))
}

/// A page with nothing to show: a picture and a line or two in the middle.
fn empty(ui: &mut Ui<Action>, area: Rect, icon: Icon, rgb: Rgb, title: &str, text: &str) {
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let (fg, dim) = (ui.theme.text, ui.theme.dim);
    ui.p.icon(icon, cx - 16.0, cy - 50.0, 32.0, rgb, ui.a);
    ui.label(title, cx, cy + 6.0, 12.0, true, fg, Some(area.w), Align::Center);
    ui.label(text, cx, cy + 28.0, 9.5, false, dim, Some(area.w), Align::Center);
}

/// The time of day of a Unix time, here, as the system writes it: "14:05" or "2:05 PM".
pub fn clock_time(t: f64) -> String {
    days::local(t).map(|_| crate::clock::show(days::minute(t))).unwrap_or_default()
}

/// The day of a Unix time, here: "Tue 22 Dec 2026".
pub fn day(t: f64) -> String {
    days::local(t).map(|d| crate::i18n::date(&d)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_hiding() {
        use PageId::*;
        let have = [Music, Focus, Calendar];
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(arrange(&have, &[], &[]), [Music, Focus, Calendar]);
        assert_eq!(arrange(&have, &s(&["calendar", "weather", "nonsense", "calendar"]), &[]), [Calendar, Music, Focus]);
        assert_eq!(arrange(&have, &[], &s(&["music", "water"])), [Focus, Calendar]);
        assert_eq!(arrange(&have, &s(&["focus"]), &s(&["music", "focus", "calendar"])), [Focus], "one always stays");
        assert_eq!(arrange(&[Music, Home], &s(&["music"]), &s(&["music", "home"])), [Home]);
        for p in PageId::ALL {
            assert_eq!(PageId::from_key(p.key()), Some(p));
        }
    }
}
