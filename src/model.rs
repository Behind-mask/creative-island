//! What the backends (media, volume, calendar, tray, other copies of the app) tell the
//! window, and what the window asks of them.

use std::sync::Arc;
use std::time::Instant;

use tiny_skia::Pixmap;

/// What is playing right now, as the island draws it.
#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    /// The program playing it ("spotify", "firefox", "Music"...).
    pub app: String,
    pub playing: bool,
    /// Seconds; 0 when the player does not say.
    pub length: f64,
    /// Seconds into the track at `position_at`.
    pub position: f64,
    pub position_at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    /// The place in the track can be changed.
    pub can_seek: bool,
    /// The cover, square, premultiplied.
    pub art: Option<Arc<Pixmap>>,
    /// The same, as large as it came, up to `COVER`: for where it is the whole picture.
    pub cover: Option<Arc<Pixmap>>,
}

impl MediaInfo {
    /// Where the track is now (moves on by itself while playing).
    pub fn position_now(&self, now: Instant) -> f64 {
        let mut p = self.position;
        if self.playing {
            p += now.saturating_duration_since(self.position_at).as_secs_f64();
        }
        if self.length > 0.0 { p.clamp(0.0, self.length) } else { p.max(0.0) }
    }

    /// Same track, same state: nothing to redraw for.
    pub fn same_as(&self, o: &MediaInfo) -> bool {
        self.title == o.title
            && self.artist == o.artist
            && self.app == o.app
            && self.playing == o.playing
            && (self.length - o.length).abs() < 0.5
            && self.can_next == o.can_next
            && self.can_prev == o.can_prev
            && self.can_seek == o.can_seek
            && self.art.as_ref().map(Arc::as_ptr) == o.art.as_ref().map(Arc::as_ptr)
            && (self.position_now(Instant::now()) - o.position_now(Instant::now())).abs() < 1.5
    }
}

/// How the keyboard is now, after a key for that.
#[cfg_attr(unix, allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Keyboard {
    Caps(bool),
    Num(bool),
    /// Its language, by its own name.
    Language(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaCmd {
    PlayPause,
    Next,
    Previous,
    /// To this place in the track, in seconds.
    Seek(f64),
    /// Ask the player again where it is in the track (the pill has just opened).
    Refresh,
}

#[derive(Clone, Debug)]
pub struct Meeting {
    pub title: String,
    /// Unix seconds.
    pub start: f64,
    pub end: f64,
    /// A video call link, when the event has one.
    pub link: String,
}

impl Meeting {
    /// Its title, or "Busy" when the calendar does not say.
    pub fn title_shown(&self) -> &str {
        if self.title.trim().is_empty() { crate::i18n::t("meeting.busy") } else { &self.title }
    }
}

/// Something in a calendar, for the Calendar page.
#[derive(Clone, Debug)]
pub struct Event {
    /// All day: from midnight to midnight, here.
    pub what: Meeting,
    pub all_day: bool,
}

/// How reading the calendars went.
#[derive(Clone, Debug, Default)]
pub struct CalendarStatus {
    pub calendars: usize,
    pub meetings: usize,
    /// Which calendar (from 0) and why not.
    pub errors: Vec<(usize, String)>,
}

impl CalendarStatus {
    pub fn text(&self) -> String {
        use crate::i18n::{t, tf, tn};
        if self.calendars == 0 {
            t("calendar.no").into()
        } else if self.errors.is_empty() {
            let (c, m) = (tn("calendars", self.calendars as u64), tn("meetings_ahead", self.meetings as u64));
            tf("calendar.status", &[("calendars", &c), ("meetings", &m)])
        } else {
            let one = |(i, e): &(usize, String)| tf("calendar.error", &[("n", &(i + 1).to_string()), ("error", e)]);
            self.errors.iter().map(one).collect::<Vec<_>>().join("; ")
        }
    }
}

/// A command from the tray menu, the command line or a second copy of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Timer(f64),
    CancelTimer,
    /// Pause the timer, or let it go on.
    PauseTimer,
    Pomodoro,
    /// On to the next step of the Pomodoro cycle.
    PomodoroSkip,
    Level { kind: String, value: f64 },
    /// icon: a name for Icon::from_name, colour: "#rrggbb" for the circle behind it (both may be empty)
    Announce { title: String, body: String, icon: String, colour: String },
    OpenSettings,
    /// Open Ask, or close it.
    Ask,
    /// Take a picture of the screen.
    Capture,
    /// Open these, or close them.
    Standby,
    Teleprompter,
    /// Turn Stage Manager on or off.
    Stage,
    /// Open or close Search.
    Search,
    /// The same with what was copied.
    Clipboard,
    /// Open the page with what other programs have told, or close it.
    Notifications,
    /// Keep the notch open, or no longer.
    TogglePin,
    Quit,
    /// Another copy was started and has ended again: is it one that nobody knows of?
    LookForCopies,
}

#[derive(Debug)]
pub enum AppEvent {
    /// What an agent that writes code is doing.
    Agent(crate::agents::Heard),
    Update(crate::update::News),
    Media(Option<MediaInfo>),
    /// `changed`: false for the first reading.
    Volume { level: f64, muted: bool, changed: bool },
    Brightness(f64),
    /// How the Control Center's switches stand, and what went wrong with the last change.
    Control(crate::control::State, Option<String>),
    Wifi(crate::control::wifi::News),
    Bluetooth(crate::control::bluetooth::News),
    Sound(crate::control::sound::News),
    /// What another program tells, or why that can't be read.
    Notify(Result<crate::notify::Note, String>),
    /// All that nobody has cleared yet, the latest first. None: the system does not let us read them any more.
    #[cfg_attr(unix, allow(dead_code))]
    Notes(Option<Vec<crate::notify::Kept>>),
    /// The camera has something new.
    Mirror,
    /// Which windows there are, and which is in use.
    Shell(crate::shell::State),
    /// The windows that fly into their icon now, or out of it.
    Flies(Vec<crate::genie::Flies>),
    /// The programs pinned to the Dock.
    Pinned(Vec<crate::shell::Program>),
    /// A photo for a widget: which one was chosen.
    Photo(Result<std::path::PathBuf, String>),
    /// ... and what it looks like in this size; None: it can't be read.
    PhotoRead(std::path::PathBuf, (u32, u32), Option<Pixmap>),
    /// For the tools in the Dock.
    Tool(crate::dock::modules::tools::News),
    /// Programs that run without a window.
    Background(Vec<crate::shell::Program>),
    /// All programs on this computer, for the Dock's gallery.
    Apps(Vec<crate::shell::Program>),
    /// What a right-click on this program (its key) offers.
    Jumps(String, Vec<crate::jumps::Jump>),
    /// How throwing files away went.
    Binned(crate::drop::Binned),
    /// A program could not open the files dropped on it, and why.
    NotOpened(String),
    /// The files used lately, for Search: the latest first.
    RecentFiles(Vec<crate::search::Recent>),
    /// For Search: the programs without their icons, the open windows, files for this question by its
    /// number, and the icon of a program or file.
    Names(Vec<crate::shell::Program>),
    OpenWindows(Vec<crate::search::Window>),
    /// (true: the words are in their texts, not in their names)
    Files(u64, Vec<std::path::PathBuf>, bool),
    /// How a file looks; what uninstalling a program would be; and how that went (its name).
    Peek(std::path::PathBuf, Box<crate::search::peek::Peek>),
    #[cfg_attr(unix, allow(dead_code))]
    Removable(String, Option<crate::search::remove::Found>),
    #[cfg_attr(unix, allow(dead_code))]
    Removed(String, Result<(), String>),
    IconIs(String, Option<std::sync::Arc<crate::shell::Art>>),
    /// Something the system was asked for did not work.
    Failed(String),
    /// What is behind the part of the screen that `glass::Watch` was asked for, and whether with the windows
    /// on the wallpaper (several may look at the same part, for one or the other); None: nobody knows.
    Behind(crate::shell::Area, bool, Option<crate::glass::Behind>),
    /// The notch's next glass: for this place and theme, and what it was made of.
    Glazed(crate::shell::Area, crate::glass::Behind, (crate::ui::theme::Style, bool), Option<crate::island::Glass>),
    /// How the window with this number looks now, for the preview (Linux).
    #[cfg_attr(windows, allow(dead_code))]
    Thumb(u64, std::sync::Arc<tiny_skia::Pixmap>),
    /// Other icons for programs (their keys), in the style with this number.
    Dressed(u32, Vec<(String, std::sync::Arc<crate::shell::Art>)>),
    /// A picture of the screen was saved, or could not be.
    Captured(Result<crate::capture::Picture, String>),
    /// The text in one.
    TextRead(Result<String, String>),
    Battery(crate::battery::Reading),
    /// Who uses the microphone or the camera now.
    Sensors(Vec<crate::sensors::User>),
    Meetings(Vec<Meeting>),
    /// What is in the calendars in the weeks around this month.
    Month(chrono::NaiveDate, Vec<Event>),
    Online(crate::online::Answer),
    /// A sound file someone chose for prayers.
    SoundFile(Result<String, String>),
    /// The sound that was playing has ended, or could not be played.
    SoundOver(Result<(), String>),
    /// A calendar file was taken over; its entry for the settings.
    CalendarFile(Result<String, String>),
    CalendarStatus(CalendarStatus),
    Menu(String),
    Command(Command),
    /// The desktop is dark, or light (now).
    #[cfg_attr(windows, allow(dead_code))] // the window hears it there
    SystemTheme { dark: bool },
    /// Pressed with the Windows key while the Settings wait for a shortcut: "Super+Q", or "Super" alone.
    #[cfg_attr(unix, allow(dead_code))]
    Caught(String),
    /// A shortcut was pressed (its id).
    Hotkey(u32),
    /// Win+A was pressed, which is ours.
    #[cfg_attr(unix, allow(dead_code))]
    ControlCenter,
    /// The batteries of what is connected.
    Accessories(Vec<crate::accessories::Charge>),
    #[cfg_attr(unix, allow(dead_code))]
    Keyboard(Keyboard),
    /// The picture chosen for the reminder.
    Picture(Result<Arc<Pixmap>, String>),
    Lyrics(crate::lyrics::Answer),
    /// A part of an answer, or its end.
    Ask(crate::ask::Reply),
    /// Whether there is a key for this service.
    AskKey(&'static str, crate::ask::Kept),
    AddOn(crate::addon::Answer),
    /// Someone copied this text.
    Copied(String),
    /// Or this picture.
    CopiedPicture(Arc<crate::clipboard::Picture>),
    /// A favourite from the last time.
    KeptPicture(Arc<crate::clipboard::Picture>),
    /// What someone said, or why nobody could listen.
    #[cfg_attr(unix, allow(dead_code))] // nothing listens there
    Heard(Result<String, String>),
    /// Something is new in the exchange with a phone.
    Transfer,
    /// From a screen reader.
    Access(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for AppEvent {
    fn from(e: accesskit_winit::Event) -> AppEvent {
        AppEvent::Access(e)
    }
}

/// Sends to the window's event loop from any thread.
pub type Tx = winit::event_loop::EventLoopProxy<AppEvent>;

/// After a seek: look where the track really is. Players take a moment, and some don't do it.
pub const SEEK_CHECK: std::time::Duration = std::time::Duration::from_millis(1000);

/// A place to seek to that exists in a track of `length` seconds.
pub fn seek_target(to: f64, length: f64) -> f64 {
    if to.is_finite() { to.clamp(0.0, length.max(0.0)) } else { 0.0 }
}

/// Decode a cover picture (PNG, JPEG, WebP) into a small square pixmap.
#[cfg_attr(windows, allow(dead_code))]
pub fn decode_art(bytes: &[u8]) -> Option<Arc<Pixmap>> {
    decode_picture(bytes, 128, 128).map(Arc::new)
}

/// The longest side of a large cover (pixels).
const COVER: u32 = 640;

/// A cover, small and large.
pub type Covers = (Arc<Pixmap>, Arc<Pixmap>);

pub fn decode_covers(bytes: &[u8]) -> Option<Covers> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    // (made larger here it would only take more room)
    let side = img.width().min(img.height()).clamp(1, COVER);
    Some((Arc::new(picture_of(&img, 128, 128)?), Arc::new(picture_of(&img, side, side)?)))
}

/// The middle of a picture, as large as it fits, in `tw` by `th` pixels.
pub fn decode_picture(bytes: &[u8], tw: u32, th: u32) -> Option<Pixmap> {
    picture_of(&image::load_from_memory(bytes).ok()?.to_rgba8(), tw, th)
}

pub fn picture_of(img: &image::RgbaImage, tw: u32, th: u32) -> Option<Pixmap> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let part = (w as f64 / tw as f64).min(h as f64 / th as f64);
    let side = |t: u32, all: u32| ((t as f64 * part).round() as u32).clamp(1, all);
    let (cw, ch) = (side(tw, w), side(th, h));
    let cut = image::imageops::crop_imm(img, (w - cw) / 2, (h - ch) / 2, cw, ch).to_image();
    let small = image::imageops::resize(&cut, tw, th, image::imageops::FilterType::Triangle);
    let mut pm = Pixmap::new(tw, th)?;
    for (dst, src) in pm.pixels_mut().iter_mut().zip(small.pixels()) {
        let [r, g, b, a] = src.0;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(pm)
}
