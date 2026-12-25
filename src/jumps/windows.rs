//! Windows: a program's jump list.
//!
//! The shell keeps two files for a program, named by a checksum of its "app user model" name: what
//! the program put into its list itself (groups and tasks), and the documents it had open, with
//! those someone pinned. No interface gives the first one or says what is pinned, and the one for
//! the documents (IApplicationDocumentLists) makes an object of each file, which waits for servers
//! that are gone. So the files are read here, never written, and as what they are: data of other
//! programs that may be broken. Should the second one have a form unknown here, the interface is
//! asked after all.

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{Interface, GUID, HSTRING, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_IsDestListSeparator, PKEY_Link_Arguments, PKEY_Link_TargetParsingPath, PKEY_Title,
};
use windows::Win32::System::Com::StructuredStorage::{CreateILockBytesOnHGlobal, IStorage, StgOpenStorageOnILockBytes};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistStream, IStream, CLSCTX_INPROC_SERVER, STATSTG, STATFLAG_NONAME, STGM_READ, STGM_SHARE_EXCLUSIVE, STREAM_SEEK_CUR,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    ApplicationDocumentLists, BHID_EnumItems, IApplicationDocumentLists, IContextMenu, IEnumShellItems, IShellItem, IShellItem2, IShellLinkW,
    SHCreateMemStream, SHGetKnownFolderPath, SHGetNameFromIDList, SHLoadIndirectString, ShellLink, ADLT_RECENT, CMF_DEFAULTONLY, CMINVOKECOMMANDINFO,
    KDC_FREQUENT, KDC_RECENT, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, GetMenuItemID, SW_SHOWNORMAL};

use super::{Jump, Kind, MOST};
use crate::drop::{is_away, property, text, Apartment};

/// Files larger than this are not read.
const LARGEST: u64 = 16 << 20;
/// A shortcut in them is never as large.
const LARGEST_LINK: usize = 1 << 20;
/// So many groups of the program's own, and entries of a group, are looked at.
const GROUPS: u32 = 8;
const LOOKED_AT: usize = 60;
/// Longer titles are cut.
const LONGEST: usize = 200;
/// A program that was just installed may have to wait so long for its list.
const KEEP: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// A shortcut, as the shell writes it: it knows its program, arguments and folder.
    Link(Vec<u8>),
    /// A document, the key of the program to open it with, and its shortcut should that fail.
    Document(PathBuf, String, Option<Vec<u8>>),
}

pub fn ask(key: &str) -> Vec<Jump> {
    let _apartment = Apartment::new();
    let Some(dir) = std::env::var_os("APPDATA").map(|d| Path::new(&d).join(r"Microsoft\Windows\Recent")) else { return Vec::new() };
    let of = |names: Vec<String>| names.iter().map(|id| list(&dir, id, key)).find(|l| !l.is_empty());
    match key.split_once(':') {
        Some(("id", id)) => of(vec![id.into()]),
        // (the names the shell may know it by; the last way takes longest)
        Some(("file", file)) => of(crate::shell::imp::own_ids(file)).or_else(|| of(by_place(file))).or_else(|| of(from_start_menu(file))),
        _ => None,
    }
    .unwrap_or_default()
}

/// The files that were used lately, the latest first: the shell keeps a shortcut to each.
pub fn files() -> Vec<crate::startmenu::Recent> {
    let Some(dir) = std::env::var_os("APPDATA").map(|d| Path::new(&d).join(r"Microsoft\Windows\Recent")) else { return Vec::new() };
    let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| {
        let path = f.path();
        let link = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        // (a folder's shortcut has a name without an ending, and so have pages of the Settings)
        let title = path.file_stem()?.to_string_lossy().into_owned();
        (link && title.contains('.') && !title.contains("ms-")).then(|| Some((f.metadata().ok()?.modified().ok()?, title, path)))?
    }).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.into_iter().take(super::FILES).map(|(_, title, file)| crate::startmenu::Recent { title, file }).collect()
}

/// Entries of the Start menu that give a program a name of its own: its file, and that name.
type Entries = Vec<(String, String)>;

/// The names under which the Start menu starts this file. All its entries are looked through,
/// which takes a good part of a second, so they are kept for a while.
fn from_start_menu(file: &str) -> Vec<String> {
    static KEPT: Mutex<Option<(Instant, Entries)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().is_none_or(|(when, _)| when.elapsed() > KEEP) {
        *kept = Some((Instant::now(), start_menu().unwrap_or_default()));
    }
    let all = kept.iter().flat_map(|(_, all)| all);
    all.filter(|(f, _)| f.eq_ignore_ascii_case(file)).map(|(_, id)| id.clone()).collect()
}

/// The programs of the Start menu: how the Dock knows them, and their names.
pub fn installed() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Some(folder) = crate::shell::imp::item("shell:AppsFolder") else { return found };
    let Ok(all) = (unsafe { folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) }) else { return found };
    loop {
        let (mut one, mut n) = ([None], 0);
        if unsafe { all.Next(&mut one, Some(&mut n)) }.is_err() || n == 0 {
            return found;
        }
        let Some(item) = one[0].take().and_then(|i| i.cast::<IShellItem2>().ok()) else { continue };
        let Some(id) = property(&item, &PKEY_AppUserModel_ID) else { continue };
        let Some(name) = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok().and_then(taken).filter(|n| !n.is_empty()) else { continue };
        let file = property(&item, &PKEY_Link_TargetParsingPath).map(|t| crate::shell::imp::in_full(&t));
        let key = match file {
            _ if id.contains('!') => format!("id:{id}"),
            // (help files, web pages and the like are no programs)
            Some(f) if !f.to_lowercase().ends_with(".exe") => continue,
            Some(f) if property(&item, &PKEY_Link_Arguments).is_none() => format!("file:{f}"),
            _ => format!("id:{id}"),
        };
        found.push((key, name));
    }
}

fn start_menu() -> Option<Entries> {
    let mut found = Vec::new();
    let folder: IShellItem = crate::shell::imp::item("shell:AppsFolder")?;
    let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }.ok()?;
    loop {
        let (mut one, mut n) = ([None], 0);
        if unsafe { all.Next(&mut one, Some(&mut n)) }.is_err() || n == 0 {
            return Some(found);
        }
        let Some(item) = one[0].take().and_then(|i| i.cast::<IShellItem2>().ok()) else { continue };
        // (packaged ones are known by their name anyway)
        let Some(id) = property(&item, &PKEY_AppUserModel_ID).filter(|i| !i.contains('!')) else { continue };
        let Some(file) = property(&item, &PKEY_Link_TargetParsingPath).map(|t| crate::shell::imp::in_full(&t)) else { continue };
        // (one that starts it with arguments is for something special)
        let special = || property(&item, &PKEY_Link_Arguments).is_some();
        if !by_place(&file).iter().any(|i| i.eq_ignore_ascii_case(&id)) && !special() {
            found.push((file, id));
        }
    }
}

/// A program that gives itself no name is known by its place, where the number of a folder that
/// Windows knows stands for that folder.
fn by_place(file: &str) -> Vec<String> {
    // Program Files, the same (x86), System32, SysWOW64, Windows
    const FOLDERS: [&str; 5] = [
        "6D809377-6AF0-444B-8957-A3773F02200E", "7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E", "1AC14E77-02E7-4E5D-B744-2EB1AE5198B7",
        "D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27", "F38BF404-1D43-42F2-9305-67DE0B28FC23",
    ];
    let place = |id: &str| unsafe {
        let dir = SHGetKnownFolderPath(&GUID::try_from(id).ok()?, KF_FLAG_DEFAULT, None).ok()?;
        taken(dir)
    };
    let inside = FOLDERS.iter().find_map(|id| {
        let dir = place(id)?;
        let rest = file.get(dir.len()..).filter(|r| r.starts_with('\\') && file[..dir.len()].eq_ignore_ascii_case(&dir))?;
        Some(format!("{{{id}}}{rest}"))
    });
    inside.into_iter().chain([file.to_string()]).collect()
}

/// A text the shell has made, which is given back.
fn taken(s: PWSTR) -> Option<String> {
    unsafe {
        let text = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as *const c_void));
        text
    }
}

/// How the shell's files for a program are named: CRC-64 of its name in capitals.
fn checksum(id: &str) -> String {
    let mut sum = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        sum ^= b as u64;
        for _ in 0..8 {
            sum = if sum & 1 != 0 { (sum >> 1) ^ 0x92C6_4265_D321_39A4 } else { sum >> 1 };
        }
    }
    format!("{sum:x}")
}

fn read(file: PathBuf) -> Option<Vec<u8>> {
    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= LARGEST);
    small.then(|| std::fs::read(file).ok()).flatten()
}

/// The list of the program with this name.
fn list(dir: &Path, id: &str, key: &str) -> Vec<Jump> {
    let sum = checksum(id);
    let own = read(dir.join(format!(r"CustomDestinations\{sum}.customDestinations-ms"))).map(|d| groups(&d)).unwrap_or_default();
    let documents = read(dir.join(format!(r"AutomaticDestinations\{sum}.automaticDestinations-ms"))).map(|d| (Documents::new(&d), d.len()));
    let unknown = matches!(documents, Some((None, 1..)));
    let documents = documents.and_then(|(d, _)| d).unwrap_or_default();

    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |all: &mut Vec<Jump>, kind: Kind, from: &mut dyn Iterator<Item = (String, String, What)>| {
        let fresh = from.filter(|(_, same, _)| seen.insert(same.to_lowercase())).take(MOST);
        all.extend(fresh.map(|(title, _, what)| Jump { title, kind: kind.clone(), what }));
    };
    let mut pinned: Vec<&Entry> = documents.entries.iter().filter(|e| e.pin.is_some()).collect();
    pinned.sort_by_key(|e| e.pin);
    add(&mut all, Kind::Pinned, &mut pinned.iter().filter_map(|e| documents.entry(e, key)));

    let mut known = |all: &mut Vec<Jump>, kind: Kind| {
        let mut rest: Vec<&Entry> = documents.entries.iter().filter(|e| e.pin.is_none()).collect();
        match kind {
            Kind::Frequent => rest.sort_by(|a, b| b.often.total_cmp(&a.often)),
            _ => rest.sort_by_key(|e| std::cmp::Reverse(e.when)),
        }
        add(all, kind, &mut rest.iter().take(LOOKED_AT).filter_map(|e| documents.entry(e, key)));
        if unknown {
            add(all, Kind::Recent, &mut asked(id).into_iter().filter_map(|f| document(f, key, None)));
        }
    };
    // (a program that made its own list has recent files in it only when it wants them there)
    if own.is_empty() {
        known(&mut all, Kind::Recent);
    }
    let mut left = Vec::new();
    for g in own {
        match g {
            Group::Known(k) if k == KDC_FREQUENT.0 => known(&mut all, Kind::Frequent),
            Group::Known(k) if k == KDC_RECENT.0 => known(&mut all, Kind::Recent),
            Group::Known(_) => {}
            Group::Links(kind, links) => left.push((all.len(), kind, links)),
        }
    }
    // (put where they belong, from the back, so that the places before stay right)
    let mut parts = Vec::new();
    for (at, kind, links) in left {
        let mut part = Vec::new();
        add(&mut part, kind, &mut links.into_iter().filter_map(entry_of));
        parts.push((at, part));
    }
    for (at, part) in parts.into_iter().rev() {
        all.splice(at..at, part);
    }
    all
}

/// What the program put into its list itself.
enum Group {
    /// The recent files, or those opened often, belong here.
    Known(i32),
    Links(Kind, Vec<Vec<u8>>),
}

/// Reads numbers and texts from the beginning of some data; None when there is not enough.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(a)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.bytes(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn text(&mut self, letters: usize) -> Option<String> {
        let b = self.bytes(letters.checked_mul(2)?)?;
        let all: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&all))
    }
}

/// Each group ends so.
const END: [u8; 4] = 0xBABF_FBABu32.to_le_bytes();

/// A customDestinations-ms file: a version, how many groups, a number nobody knows; then the
/// groups with their shortcuts one after the other. What was read before something strange counts.
fn groups(d: &[u8]) -> Vec<Group> {
    let mut all = Vec::new();
    let mut r = Reader(d);
    let mut read = || {
        let (_version, count, _) = (r.u32()?, r.u32()?, r.u32()?);
        for _ in 0..count.min(GROUPS) {
            let (kind, links) = match r.u32()? {
                0 => {
                    let letters = r.u16()? as usize;
                    (Kind::Own(clean(&r.text(letters)?)), r.u32()?)
                }
                1 => {
                    all.push(Group::Known(r.u32()? as i32));
                    (Kind::Task, 0)
                }
                2 => (Kind::Task, r.u32()?),
                _ => return None,
            };
            let mut found = Vec::new();
            for _ in 0..links {
                // (other kinds of entries say nowhere how long they are)
                if found.len() == LOOKED_AT || r.0.get(..16) != Some(&link_mark()) {
                    break;
                }
                r.bytes(16)?;
                let Some(n) = load(&r.0[..r.0.len().min(LARGEST_LINK)]).map(|(_, n)| n) else { break };
                found.push(r.bytes(n)?.to_vec());
            }
            if links > 0 {
                all.push(Group::Links(kind, found));
            }
            let end = r.0.windows(4).position(|w| w == END)?;
            r.bytes(end + 4)?;
        }
        Some(())
    };
    let _ = read();
    all
}

/// The number of the class of shortcuts, as it stands in files.
fn link_mark() -> [u8; 16] {
    let g = ShellLink;
    let mut b = [0; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    b
}

/// The shortcut at the beginning of some data, and how long it is there. (Loading looks for
/// nothing: neither the file nor its server.)
fn load(d: &[u8]) -> Option<(IShellLinkW, usize)> {
    unsafe {
        let from = SHCreateMemStream(Some(d))?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistStream>().ok()?.Load(&from).ok()?;
        let mut at = 0;
        from.Seek(0, STREAM_SEEK_CUR, Some(&mut at)).ok()?;
        (at > 0 && at <= d.len() as u64).then_some((link, at as usize))
    }
}

/// The title of a shortcut from a list, what tells it from others, and itself; None when it is a
/// line between others, has no title, or its file is gone.
fn entry_of(link: Vec<u8>) -> Option<(String, String, What)> {
    let (l, _) = load(&link)?;
    let store: IPropertyStore = l.cast().ok()?;
    let value = |key: &PROPERTYKEY| unsafe { store.GetValue(key) }.ok().filter(|v| !v.is_empty());
    if value(&PKEY_AppUserModel_IsDestListSeparator).and_then(|v| bool::try_from(&v).ok()) == Some(true) {
        return None;
    }
    // (a packaged program has its name in place of a file)
    let id = value(&PKEY_AppUserModel_ID).map(|v| v.to_string());
    let target = target(&l).filter(|t| t.file_name().map(|n| n.to_string_lossy().into_owned()) != id);
    if target.as_ref().is_some_and(|t| is_gone(t)) {
        return None;
    }
    let file = || Some(target.as_ref()?.file_name()?.to_string_lossy().into_owned());
    let title = value(&PKEY_Title).and_then(|v| in_words(&v.to_string())).or_else(file).or_else(|| shown(&l))?;
    let title = clean(&title);
    let mut args = vec![0u16; 4096];
    let _ = unsafe { l.GetArguments(&mut args) };
    let place = target.map(|t| t.to_string_lossy().into_owned()).or(id).or_else(|| shown(&l)).unwrap_or_default();
    // (some give every task the same arguments and tell them apart in another way)
    (!title.is_empty()).then(|| (title.clone(), format!("{place}\n{}\n{title}", until_zero(&args)), What::Link(link)))
}

/// The file a shortcut leads to, as it was written down.
fn target(l: &IShellLinkW) -> Option<PathBuf> {
    let (mut raw, mut full) = ([0u16; 1024], [0u16; 1024]);
    unsafe {
        l.GetPath(&mut raw, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        if raw[0] == 0 {
            return None;
        }
        raw[raw.len() - 1] = 0;
        let n = ExpandEnvironmentStringsW(PCWSTR(raw.as_ptr()), Some(&mut full)) as usize;
        Some(PathBuf::from(until_zero(if n > 0 && n <= full.len() { &full } else { &raw })))
    }
}

/// What the shell calls the thing a shortcut leads to, when that is no file.
fn shown(l: &IShellLinkW) -> Option<String> {
    unsafe {
        let ids = l.GetIDList().ok().filter(|i| !i.is_null())?;
        let name = SHGetNameFromIDList(ids, SIGDN_NORMALDISPLAY).ok().and_then(taken);
        CoTaskMemFree(Some(ids as *const c_void));
        name
    }
}

fn until_zero(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

/// A title may stand in a program's file, and is only named here: "@file,-number".
fn in_words(title: &str) -> Option<String> {
    if !title.starts_with('@') {
        return Some(title.to_string()).filter(|t| !t.starts_with("ms-resource:"));
    }
    let mut text = [0u16; 512];
    unsafe { SHLoadIndirectString(&HSTRING::from(title), &mut text, None) }.ok()?;
    Some(until_zero(&text))
}

/// On one line, and not too long.
fn clean(title: &str) -> String {
    let line: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).take(LONGEST).collect();
    line.trim().to_string()
}

/// Whether a file does not exist any more. What is on another computer is not looked for.
fn is_gone(file: &Path) -> bool {
    file.is_absolute() && !is_away(file) && !file.exists()
}

fn document(file: PathBuf, key: &str, link: Option<Vec<u8>>) -> Option<(String, String, What)> {
    if is_gone(&file) {
        return None;
    }
    let title = clean(&file.file_name().unwrap_or(file.as_os_str()).to_string_lossy());
    Some((title, file.to_string_lossy().into_owned(), What::Document(file, key.into(), link)))
}

/// One line of the list of documents.
#[derive(Debug, PartialEq)]
struct Entry {
    /// Its shortcut is in the part with this name.
    number: u32,
    place: String,
    /// Where among the pinned ones.
    pin: Option<i32>,
    often: f32,
    /// As Windows counts time.
    when: u64,
}

/// An automaticDestinations-ms file: an OLE file with a numbered shortcut for each document, and a
/// "DestList" that says when they were used and which are pinned.
#[derive(Default)]
struct Documents {
    entries: Vec<Entry>,
    file: Option<IStorage>,
}

impl Documents {
    fn new(d: &[u8]) -> Option<Documents> {
        // (the shell's own reader wants whole sectors)
        if d.len() < 1536 || !d.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            return None;
        }
        let file = unsafe {
            let bytes = CreateILockBytesOnHGlobal(None, true).ok()?;
            bytes.SetSize(d.len() as u64).ok()?;
            let mut n = 0;
            bytes.WriteAt(0, d.as_ptr() as *const c_void, d.len() as u32, Some(&mut n)).ok()?;
            StgOpenStorageOnILockBytes(&bytes, None, STGM_READ | STGM_SHARE_EXCLUSIVE, None, None).ok()?
        };
        // (a new list has no such part yet)
        let entries = match part(&file, "DestList", LARGEST as usize) {
            Some(d) => entries(&d)?,
            None => Vec::new(),
        };
        Some(Documents { entries, file: Some(file) })
    }

    fn entry(&self, e: &Entry, key: &str) -> Option<(String, String, What)> {
        let link = part(self.file.as_ref()?, &format!("{:x}", e.number), LARGEST_LINK);
        let file = Path::new(&e.place);
        if file.is_absolute() {
            return document(file.into(), key, link);
        }
        // (a page, a folder that is no place, or a task someone pinned)
        entry_of(link?)
    }
}

/// A part of an OLE file, if it is not too large.
fn part(file: &IStorage, name: &str, most: usize) -> Option<Vec<u8>> {
    unsafe {
        let s: IStream = file.OpenStream(&HSTRING::from(name), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).ok()?;
        let mut about = STATSTG::default();
        s.Stat(&mut about, STATFLAG_NONAME).ok()?;
        let size = usize::try_from(about.cbSize).ok().filter(|n| *n <= most)?;
        let (mut d, mut at) = (vec![0u8; size], 0);
        while at < size {
            let mut n = 0;
            s.Read(d[at..].as_mut_ptr() as *mut c_void, (size - at) as u32, Some(&mut n)).ok().ok()?;
            if n == 0 {
                return None;
            }
            at += n as usize;
        }
        Some(d)
    }
}

/// The "DestList": 32 bytes about all, then the entries. None when its form is unknown here.
fn entries(d: &[u8]) -> Option<Vec<Entry>> {
    let mut r = Reader(d);
    let version = r.u32()?;
    let count = r.u32()?;
    r.bytes(24)?;
    // Windows 7 and 8 have 1, later ones more, with room for two more numbers
    if !(1..=6).contains(&version) {
        return None;
    }
    let mut all = Vec::new();
    for _ in 0..count.min(5000) {
        let mut one = || {
            r.bytes(88)?; // (a checksum, and which computer it was)
            let number = r.u32()?;
            r.bytes(4)?;
            let often = f32::from_bits(r.u32()?);
            let when = r.u32()? as u64 | (r.u32()? as u64) << 32;
            let pin = r.u32()? as i32;
            if version > 1 {
                r.bytes(16)?;
            }
            let letters = r.u16()? as usize;
            let place = r.text(letters)?;
            if version > 1 {
                r.bytes(4)?;
            }
            Some(Entry { number, place, pin: (pin >= 0).then_some(pin), often, when })
        };
        // (the last one may be cut off)
        let Some(e) = one() else { break };
        all.push(e);
    }
    (count == 0 || !all.is_empty()).then_some(all)
}

/// The recent files, from the documented interface: without those that are pinned, or how.
fn asked(id: &str) -> Vec<PathBuf> {
    let ask = || unsafe {
        let lists: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER).ok()?;
        lists.SetAppID(&HSTRING::from(id)).ok()?;
        let all: IObjectArray = lists.GetList(ADLT_RECENT, LOOKED_AT as u32).ok()?;
        let one = |i| taken(all.GetAt::<IShellItem>(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?).map(PathBuf::from);
        Some((0..all.GetCount().ok()?).filter_map(one).collect())
    };
    ask().unwrap_or_default()
}

pub fn run(what: &What) -> Result<(), String> {
    match what {
        What::Link(l) => run_link(l),
        What::Document(file, key, link) => crate::drop::open_with(key, std::slice::from_ref(file)).or_else(|e| match link {
            // (then with the program that Windows takes for it)
            Some(l) => run_link(l),
            None => Err(e),
        }),
    }
}

/// As a click on the shortcut does: only the shell knows all that can stand in one.
fn run_link(link: &[u8]) -> Result<(), String> {
    let _apartment = Apartment::new();
    let (l, _) = load(link).ok_or("it is broken")?;
    let go = || unsafe {
        let menu: IContextMenu = l.cast()?;
        let list = CreatePopupMenu()?;
        const FIRST: u32 = 1;
        let filled = menu.QueryContextMenu(list, 0, FIRST, 0x7FFF, CMF_DEFAULTONLY);
        let chosen = GetMenuItemID(list, 0);
        let _ = DestroyMenu(list);
        filled.ok()?;
        // (a number in place of a name; "open" is the first one)
        let verb = if (FIRST..0x7FFF).contains(&chosen) { chosen - FIRST } else { 0 };
        menu.InvokeCommand(&CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: PCSTR(verb as usize as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        })
    };
    go().map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

    /// A shortcut to this file, as it stands in a list (without the number of its class).
    fn link(file: &Path, args: &str, title: Option<&str>) -> Vec<u8> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(file.as_os_str())).unwrap();
            l.SetArguments(&HSTRING::from(args)).unwrap();
            if let Some(t) = title {
                let store: IPropertyStore = l.cast().unwrap();
                store.SetValue(&PKEY_Title, &PROPVARIANT::from(t)).unwrap();
                store.Commit().unwrap();
            }
            let to = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&to, true).unwrap();
            let mut n = 0;
            to.Seek(0, STREAM_SEEK_CUR, Some(&mut n)).unwrap();
            to.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None).unwrap();
            let mut d = vec![0u8; n as usize];
            to.Read(d.as_mut_ptr() as *mut c_void, n as u32, None).ok().unwrap();
            d
        }
    }

    fn number(n: u32, to: &mut Vec<u8>) {
        to.extend(n.to_le_bytes());
    }

    /// A group's shortcuts, and its end.
    fn links(all: &[Vec<u8>], to: &mut Vec<u8>) {
        number(all.len() as u32, to);
        for l in all {
            to.extend(link_mark());
            to.extend(l);
        }
        to.extend(END);
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("creative-island-{name}-{}", std::process::id()));
            for d in ["CustomDestinations", "AutomaticDestinations"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_of_files() {
        // (known from the literature on these files)
        assert_eq!(checksum(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"), "9b9cdc69c1c24e2b");
        assert_eq!(checksum("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a");
        let system = std::env::var("SystemRoot").unwrap() + r"\System32\notepad.exe";
        assert_eq!(by_place(&system)[0].to_lowercase(), r"{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\notepad.exe");
        assert_eq!(by_place(r"Q:\x\y.exe"), [r"Q:\x\y.exe"]);
        assert_eq!(by_place("\u{e9}\u{e9}").len(), 1);
    }

    #[test]
    fn a_list_of_a_program() {
        let _apartment = Apartment::new();
        let dir = Folder::new("list");
        let me = std::env::current_exe().unwrap();
        let (there, gone) = (dir.0.join("a page.txt"), dir.0.join("gone.txt"));
        std::fs::write(&there, "x").unwrap();
        let mut d = Vec::new();
        [2, 3, 0].into_iter().for_each(|n| number(n, &mut d));
        number(0, &mut d); // a group with a name
        let name: Vec<u16> = "My pages".encode_utf16().collect();
        d.extend((name.len() as u16).to_le_bytes());
        d.extend(name.iter().flat_map(|c| c.to_le_bytes()));
        links(&[link(&there, "", None), link(&gone, "", None), link(&there, "", None)], &mut d);
        number(1, &mut d); // the recent files
        number(KDC_RECENT.0 as u32, &mut d);
        d.extend(END);
        number(2, &mut d); // tasks
        links(&[link(&me, "--new", Some("New window")), link(&me, "--private", Some("Private\nwindow")), link(&me, "--new", Some("New window"))], &mut d);
        std::fs::write(dir.0.join(format!(r"CustomDestinations\{}.customDestinations-ms", checksum("Test.App"))), &d).unwrap();

        let all = list(&dir.0, "test.app", "id:Test.App");
        let got: Vec<(&str, Kind)> = all.iter().map(|j| (j.title.as_str(), j.kind.clone())).collect();
        assert_eq!(got, [("a page.txt", Kind::Own("My pages".into())), ("New window", Kind::Task), ("Private window", Kind::Task)]);
        assert!(list(&dir.0, "another", "id:another").is_empty());

        // cut off or changed anywhere: less comes, and nothing breaks
        for n in (0..d.len()).step_by(61) {
           
            groups(&d[..n]);
            let mut other = d.clone();
            other[n] ^= 0xFF;
            for g in groups(&other) {
                if let Group::Links(_, l) = g {
                    l.into_iter().for_each(|l| _ = entry_of(l));
                }
            }
        }
    }

    /// Runs the ignored test in `drop` that writes down what it was started with.
    #[test]
    fn a_task_is_run_with_its_arguments() {
        let _apartment = Apartment::new();
        let dir = Folder::new("task");
        let to = dir.0.join("told");
        let args = format!("--exact drop::windows::tests::told --ignored -- \"{}\" \"a b\" 50%", to.display());
        run(&What::Link(link(&std::env::current_exe().unwrap(), &args, Some("x")))).unwrap();
        let got = (0..200).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::read_to_string(&to).ok().filter(|t| t.ends_with('.'))
        });
        assert_eq!(got.as_deref(), Some("a b\n50%."));
        assert!(run(&What::Link(vec![1, 2, 3])).is_err());
    }

    fn dest_list(version: u32, all: &[(&str, i32, u64)]) -> Vec<u8> {
        let mut d = Vec::new();
        [version, all.len() as u32].into_iter().for_each(|n| number(n, &mut d));
        d.extend([0; 24]);
        for (i, (place, pin, when)) in all.iter().enumerate() {
            d.extend([0; 88]);
            [i as u32 + 1, 0, (i as f32).to_bits(), *when as u32, (*when >> 32) as u32, *pin as u32].into_iter().for_each(|n| number(n, &mut d));
            if version > 1 {
                d.extend([0; 16]);
            }
            let name: Vec<u16> = place.encode_utf16().collect();
            d.extend((name.len() as u16).to_le_bytes());
            d.extend(name.iter().flat_map(|c| c.to_le_bytes()));
            if version > 1 {
                d.extend([0; 4]);
            }
        }
        d
    }

    #[test]
    fn documents_in_a_list() {
        let _apartment = Apartment::new();
        let dir = Folder::new("documents");
        let path = |n: &str| {
            let p = dir.0.join(n);
            std::fs::write(&p, "x").unwrap();
            p.to_str().unwrap().to_string()
        };
        let (old, new, pinned, gone) = (path("old.txt"), path("new.txt"), path("pinned.txt"), dir.0.join("gone.txt"));
        let away = r"\\creative-island.invalid\x\far.txt";
        let all = [(old.as_str(), -1, 1), (&new, -1, 1 << 40), (&pinned, 0, 3), (gone.to_str().unwrap(), -1, 9), (away, -1, 2)];
        for v in [1, 4] {
            let e = entries(&dest_list(v, &all)).unwrap();
            assert_eq!(e.len(), 5);
            assert_eq!((e[1].number, e[1].when, e[1].pin, e[2].pin), (2, 1 << 40, None, Some(0)));
        }
        assert_eq!(entries(&dest_list(99, &all)), None);
        assert_eq!(entries(&dest_list(4, &[])), Some(vec![]));

        // the same in an OLE file
        let file = dir.0.join(format!(r"AutomaticDestinations\{}.automaticDestinations-ms", checksum("Test.App")));
        write_ole(&file, &dest_list(4, &all));
        let t = std::time::Instant::now();
        let got = list(&dir.0, "Test.App", "id:Test.App");
        assert!(t.elapsed().as_secs() < 10, "it waits for no server");
        let got: Vec<(&str, Kind)> = got.iter().map(|j| (j.title.as_str(), j.kind.clone())).collect();
        assert_eq!(got, [("pinned.txt", Kind::Pinned), ("new.txt", Kind::Recent), ("far.txt", Kind::Recent), ("old.txt", Kind::Recent)]);

        let whole = std::fs::read(&file).unwrap();
        for n in (0..whole.len()).step_by(41) {
            let mut other = whole.clone();
            other[n] ^= 0xFF;
            for d in [&whole[..n], &other[..]].into_iter().filter_map(Documents::new) {
                d.entries.iter().for_each(|e| _ = d.entry(e, "x"));
            }
        }
    }

    fn write_ole(file: &Path, dest_list: &[u8]) {
        use windows::Win32::System::Com::StructuredStorage::StgCreateDocfile;
        // (to write, for nobody else, in place of what is there)
        unsafe {
            let s = StgCreateDocfile(&HSTRING::from(file.as_os_str()), windows::Win32::System::Com::STGM(0x1012), None).unwrap();
            let p = s.CreateStream(w!("DestList"), windows::Win32::System::Com::STGM(0x1012), 0, 0).unwrap();
            p.Write(dest_list.as_ptr() as *const c_void, dest_list.len() as u32, None).ok().unwrap();
        }
    }

    /// Prints for the programs that run now how many entries there are of each kind, and how long
    /// it took; no titles.
    #[test]
    #[ignore]
    fn real_lists() {
        crate::control::prepare_thread();
        let programs = crate::shell::tests::real().programs;
        let extra = ["id:Microsoft.Windows.Explorer", "id:Chrome", "id:MSEdge"].iter().map(|k| k.to_string());
        let keys: Vec<String> = programs.into_iter().map(|p| p.key).chain(extra).collect();
        // (another kind of thread, as in the app)
        std::thread::spawn(move || {
            for k in keys {
                let t = std::time::Instant::now();
                let all = ask(&k);
                let took = t.elapsed();
                let of = |f: &dyn Fn(&Kind) -> bool| all.iter().filter(|j| f(&j.kind)).count();
                let name = k.rsplit(['\\', ':']).next().unwrap_or("").to_string();
                println!("{name} ({}): pinned {}, recent {}, frequent {}, own {}, tasks {}; {took:?}", k.split(':').next().unwrap_or(""),
                    of(&|k| *k == Kind::Pinned), of(&|k| *k == Kind::Recent), of(&|k| *k == Kind::Frequent), of(&|k| matches!(k, Kind::Own(_))), of(&|k| *k == Kind::Task));
            }
        }).join().unwrap();
    }

    /// Prints how many of the files on this computer can be read, and how the interface compares.
    #[test]
    #[ignore]
    fn real_files() {
        let _apartment = Apartment::new();
        let dir = Path::new(&std::env::var_os("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent");
        let files = |d: &str| std::fs::read_dir(dir.join(d)).unwrap().flatten().filter_map(|f| read(f.path())).collect::<Vec<_>>();
        let (mut whole, mut links, mut titled, custom) = (0, 0, 0, files("CustomDestinations"));
        for d in &custom {
            let ends = d.windows(4).filter(|w| *w == END).count();
            let g = groups(d);
            whole += (g.len() == ends) as u32;
            for g in g {
                if let Group::Links(_, l) = g {
                    links += l.len();
                    titled += l.into_iter().filter_map(entry_of).count();
                }
            }
        }
        println!("own lists: {} files, {whole} read whole, {links} links, {titled} of use (the others: their file or package is gone)", custom.len());
        let automatic = files("AutomaticDestinations");
        let read: Vec<Documents> = automatic.iter().filter_map(|d| Documents::new(d)).collect();
        let all: usize = read.iter().map(|d| d.entries.len()).sum();
        let pins = read.iter().flat_map(|d| &d.entries).filter(|e| e.pin.is_some()).count();
        let places = read.iter().flat_map(|d| &d.entries).filter(|e| Path::new(&e.place).is_absolute()).count();
        let linked = read.iter().flat_map(|d| d.entries.iter().map(move |e| part(d.file.as_ref().unwrap(), &format!("{:x}", e.number), LARGEST_LINK))).flatten().filter(|l| load(l).is_some()).count();
        println!("documents: {} files, {} read, {all} entries, {pins} pinned, {places} with a place, {linked} with a link", automatic.len(), read.len());
        for id in ["Microsoft.Windows.Explorer", "Chrome", "MSEdge"] {
            let t = std::time::Instant::now();
            let n = asked(id).len();
            println!("{id}: the interface has {n}, {:?}", t.elapsed());
        }
        // how the shell names programs by their place
        let folder = crate::shell::imp::item("shell:AppsFolder").unwrap();
        let (mut numbers, mut plain) = (std::collections::BTreeMap::new(), 0);
        unsafe {
            let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems).unwrap();
            loop {
                let mut one = [None];
                let mut n = 0;
                if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let id = property(&one[0].take().unwrap().cast().unwrap(), &PKEY_AppUserModel_ID).unwrap_or_default();
                match id.split_once('}') {
                    Some((g, _)) if g.starts_with('{') => *numbers.entry(g.to_string()).or_insert(0) += 1,
                    _ => plain += id.contains(":\\") as u32,
                }
            }
        }
        println!("by a folder's number: {numbers:?}; by the whole path: {plain}");
    }
}
