//! Windows: watching and pairing with `Windows.Devices.Enumeration`. There is no call to connect
//! a paired device; audio devices take the request that the Sound settings also send, through
//! their driver (`KSPROPERTY_ONESHOT_RECONNECT`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::core::{Interface, GUID, HSTRING};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationCustomPairing, DeviceInformationKind, DeviceInformationUpdate, DevicePairingKinds,
    DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceWatcher,
};
use windows::Foundation::{AsyncStatus, IPropertyValue, TypedEventHandler};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
use windows::Win32::Media::Audio::{
    eAll, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATEMASK_ALL,
};
use windows::Win32::Media::KernelStreaming::{
    IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT,
    KSPROPERTY_TYPE_GET, KSPROPSETID_BtAudio,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

use super::{merge, Answer, Ask, Device, Entry, Kind, News, Question, Tell, ANSWER_WITHIN};
use crate::control::fault::Fault;

/// A device that is on and near is connected well before that.
const LINK_WITHIN: Duration = Duration::from_secs(15);
const STEP: Duration = Duration::from_millis(100);
/// The driver of a new audio device comes some seconds after the device.
const READ_EVERY: Duration = Duration::from_secs(5);

const CLASSIC: &str = "{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}";
const LE: &str = "{bb7bb05e-5972-42b5-94fc-76eaa7084d49}";
const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const BODY: &str = "System.Devices.Aep.ContainerId";
const MAJOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const MINOR: &str = "System.Devices.Aep.Bluetooth.Cod.Minor";
const APPEARANCE: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";
/// Where the drivers leave the charge (the Settings app reads it there, too).
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

fn fault(e: windows::core::Error) -> Fault {
    if e.code() == windows::Win32::Foundation::E_ACCESSDENIED { Fault::NotAllowed } else { Fault::Other(e.message().to_string()) }
}

fn names(all: &[&str]) -> windows::Foundation::Collections::IIterable<HSTRING> {
    all.iter().map(|s| HSTRING::from(*s)).collect::<Vec<_>>().into()
}

fn property(d: &DeviceInformation, key: &str) -> Option<IPropertyValue> {
    d.Properties().ok()?.Lookup(&HSTRING::from(key)).ok()?.cast().ok()
}

fn number(d: &DeviceInformation, key: &str) -> Option<u32> {
    let v = property(d, key)?;
    v.GetUInt16().map(u32::from).or_else(|_| v.GetUInt8().map(u32::from)).ok()
}

fn id_text(g: GUID) -> String {
    if g == GUID::zeroed() { String::new() } else { format!("{g:?}").to_lowercase() }
}

/// `new`: also those that are not paired, for which the radio has to search.
fn filter(new: bool) -> HSTRING {
    let more = if new {
        "(System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True OR System.Devices.Aep.Bluetooth.IssueInquiry:=System.StructuredQueryType.Boolean#True)"
    } else {
        "(System.Devices.Aep.IsConnected:=System.StructuredQueryType.Boolean#True OR System.Devices.Aep.Bluetooth.IssueInquiry:=System.StructuredQueryType.Boolean#False)"
    };
    format!("System.Devices.DevObjectType:=5 AND (System.Devices.Aep.ProtocolId:=\"{CLASSIC}\" OR System.Devices.Aep.ProtocolId:=\"{LE}\") AND {more}").into()
}

fn entry(d: &DeviceInformation, linkable: &[String], batteries: &HashMap<String, u8>) -> Option<Entry> {
    let body = property(d, BODY).and_then(|v| v.GetGuid().ok()).map(id_text).unwrap_or_default();
    let mut kind = Kind::of_class(number(d, MAJOR).unwrap_or(0), number(d, MINOR).unwrap_or(0));
    if kind == Kind::Other {
        kind = number(d, APPEARANCE).map_or(Kind::Other, Kind::of_appearance);
    }
    Some(Entry {
        device: Device {
            id: d.Id().ok()?.to_string_lossy(),
            name: d.Name().ok()?.to_string_lossy(),
            kind,
            paired: d.Pairing().and_then(|p| p.IsPaired()).unwrap_or(false),
            connected: property(d, CONNECTED).is_some_and(|v| v.GetBoolean().unwrap_or(false)),
            linkable: linkable.contains(&body),
            battery: batteries.get(&body).copied(),
        },
        address: property(d, ADDRESS).and_then(|v| v.GetString().ok()).map(|a| a.to_string_lossy()).unwrap_or_default(),
        body,
    })
}

/// The names of the devices connected now, from what Windows knows without searching.
pub fn connected() -> Vec<String> {
    let find = || -> windows::core::Result<Vec<Entry>> {
        let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &filter(false), &names(&[ADDRESS, CONNECTED, BODY]), DeviceInformationKind::AssociationEndpoint)?.join()?;
        Ok(all.into_iter().filter_map(|d| entry(&d, &[], &HashMap::new())).collect())
    };
    merge(find().unwrap_or_default()).into_iter().filter(|d| d.connected).map(|d| d.name).collect()
}

/// What is connected and tells how full it is.
pub fn charges() -> Vec<Device> {
    let batteries = batteries();
    if batteries.is_empty() {
        return Vec::new();
    }
    let find = || -> windows::core::Result<Vec<Entry>> {
        let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &filter(false), &names(&[ADDRESS, CONNECTED, BODY, MAJOR, MINOR, APPEARANCE]), DeviceInformationKind::AssociationEndpoint)?.join()?;
        Ok(all.into_iter().filter_map(|d| entry(&d, &[], &batteries)).collect())
    };
    merge(find().unwrap_or_default())
}

/// The charge of each body that tells it.
fn batteries() -> HashMap<String, u8> {
    const CONTAINER: &str = "System.Devices.ContainerId";
    let find = || -> windows::core::Result<HashMap<String, u8>> {
        let what = format!("System.Devices.ClassGuid:=\"{CLASSIC}\" OR System.Devices.ClassGuid:=\"{{4d36e97d-e325-11ce-bfc1-08002be10318}}\"");
        let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &what.into(), &names(&[CONTAINER, BATTERY]), DeviceInformationKind::Device)?.join()?;
        Ok(all.into_iter().filter_map(|d| {
            let body = id_text(property(&d, CONTAINER)?.GetGuid().ok()?);
            Some((body, property(&d, BATTERY)?.GetUInt8().ok().filter(|b| *b <= 100)?))
        }).collect())
    };
    find().unwrap_or_default()
}

// -- searching --------------------------------------------------------------

#[derive(Default)]
struct Found {
    all: HashMap<String, DeviceInformation>,
    searching: bool,
}

type Shared = Arc<Mutex<Found>>;

fn lock(f: &Shared) -> MutexGuard<'_, Found> {
    f.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Searches until it is let go.
struct Watch(DeviceWatcher);

impl Watch {
    fn new(found: &Shared) -> windows::core::Result<Watch> {
        let keys = [ADDRESS, CONNECTED, BODY, MAJOR, MINOR, APPEARANCE];
        let w = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&filter(true), &names(&keys), DeviceInformationKind::AssociationEndpoint)?;
        let f = found.clone();
        w.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, d| {
            let d = d.ok()?;
            lock(&f).all.insert(d.Id()?.to_string_lossy(), d.clone());
            Ok(())
        }))?;
        let f = found.clone();
        w.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, u| {
            let u = u.ok()?;
            if let Some(d) = lock(&f).all.get(&u.Id()?.to_string_lossy()) {
                d.Update(u)?;
            }
            Ok(())
        }))?;
        let f = found.clone();
        w.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, u| {
            lock(&f).all.remove(&u.ok()?.Id()?.to_string_lossy());
            Ok(())
        }))?;
        let f = found.clone();
        w.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            lock(&f).searching = false;
            Ok(())
        }))?;
        lock(found).searching = true;
        w.Start()?;
        Ok(Watch(w))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

// -- audio devices ----------------------------------------------------------

/// What is built into the computer has this one.
const COMPUTER: &str = "00000000-0000-0000-ffff-ffffffffffff";

/// Every sound device that has a body of its own (not the computer's): that, and the driver
/// behind it. Those that are not connected are there, too.
fn sounds(devices: &IMMDeviceEnumerator) -> windows::core::Result<Vec<(String, HSTRING)>> {
    let one = |d: IMMDevice| -> windows::core::Result<(String, HSTRING)> {
        unsafe {
            let body = id_text(PropVariantToGUID(&d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_ContainerId)?)?);
            let id = d.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetDeviceIdConnectedTo()?;
            let driver = id.to_hstring();
            CoTaskMemFree(Some(id.0 as *const _));
            Ok((body, driver))
        }
    };
    let list = unsafe { devices.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL)) }?;
    let all = (0..unsafe { list.GetCount() }?).filter_map(|i| one(unsafe { list.Item(i) }.ok()?).ok());
    Ok(all.filter(|(body, _)| !body.is_empty() && body != COMPUTER).collect())
}

fn sound_system() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// The bodies that can be connected from here.
fn with_sound() -> Vec<String> {
    let all = sound_system().and_then(|s| sounds(&s)).unwrap_or_default();
    all.into_iter().map(|(body, _)| body).collect()
}

/// Ask the drivers of this body to connect or disconnect it. One that takes it is enough.
fn request(body: &str, on: bool) -> Result<(), Fault> {
    let what = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
    let property = KSIDENTIFIER {
        Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: what.0 as u32, Flags: KSPROPERTY_TYPE_GET } },
    };
    let system = sound_system().map_err(fault)?;
    let ask = |driver: &HSTRING| unsafe {
        let ks = system.GetDevice(driver)?.Activate::<IKsControl>(CLSCTX_ALL, None)?;
        ks.KsProperty(&property, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut 0)
    };
    // (each of them: music and calls may have a driver each)
    let mut taken = false;
    for (_, driver) in sounds(&system).map_err(fault)?.iter().filter(|(b, _)| b == body) {
        taken |= ask(driver).is_ok();
    }
    if taken { Ok(()) } else { Err(Fault::OutOfReach) }
}

fn is_connected(id: &str) -> windows::core::Result<bool> {
    let h = HSTRING::from(id);
    let s = if id.starts_with("BluetoothLE#") {
        BluetoothLEDevice::FromIdAsync(&h)?.join()?.ConnectionStatus()?
    } else {
        BluetoothDevice::FromIdAsync(&h)?.join()?.ConnectionStatus()?
    };
    Ok(s == BluetoothConnectionStatus::Connected)
}

/// `ids`: all entries of this body.
fn link(body: &str, ids: &[String], on: bool) -> Result<(), Fault> {
    request(body, on)?;
    let until = Instant::now() + LINK_WITHIN;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(300));
        if ids.iter().any(|id| is_connected(id).unwrap_or(false)) == on {
            return Ok(());
        }
    }
    Err(Fault::OutOfReach)
}

// -- pairing ----------------------------------------------------------------

/// How the one who asked calls it off or answers.
struct Asked {
    answer: Sender<Answer>,
    no: Arc<AtomicBool>,
}

fn answer(args: &DevicePairingRequestedEventArgs, id: &str, tell: &Tell, answers: &Mutex<Receiver<Answer>>) -> windows::core::Result<()> {
    let kind = args.PairingKind()?;
    if kind == DevicePairingKinds::ConfirmOnly {
        return args.Accept(); // that was the click on "Pair"
    }
    let pin = args.Pin().map(|p| p.to_string_lossy()).unwrap_or_default();
    if kind == DevicePairingKinds::DisplayPin {
        tell(News::Question(id.into(), Question::Type(pin)));
        return args.Accept();
    }
    let provide = kind == DevicePairingKinds::ProvidePin;
    if !provide && kind != DevicePairingKinds::ConfirmPinMatch {
        return Ok(()); // not accepted
    }
    let wait = args.GetDeferral()?;
    tell(News::Question(id.into(), if provide { Question::Code } else { Question::Same(pin) }));
    let said = answers.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(ANSWER_WITHIN);
    let done = match said {
        Ok(Answer::Code(c)) if provide => args.AcceptWithPin(&HSTRING::from(c.reveal())),
        Ok(Answer::Yes) if !provide => args.Accept(),
        _ => Ok(()),
    };
    wait.Complete()?;
    done
}

fn outcome(s: DevicePairingResultStatus) -> Result<(), Fault> {
    #[allow(non_upper_case_globals)]
    Err(match s {
        DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => return Ok(()),
        DevicePairingResultStatus::NotReadyToPair | DevicePairingResultStatus::NotPaired | DevicePairingResultStatus::TooManyConnections => Fault::NotReady,
        DevicePairingResultStatus::AuthenticationFailure | DevicePairingResultStatus::InvalidCeremonyData => Fault::Code,
        DevicePairingResultStatus::ConnectionRejected | DevicePairingResultStatus::PairingCanceled | DevicePairingResultStatus::RejectedByHandler => Fault::Refused,
        DevicePairingResultStatus::AuthenticationTimeout => Fault::OutOfReach,
        DevicePairingResultStatus::AccessDenied | DevicePairingResultStatus::AuthenticationNotAllowed => Fault::NotAllowed,
        _ => Fault::NotReady,
    })
}

fn pair(d: &DeviceInformation, id: &str, tell: Arc<Tell>, answers: Receiver<Answer>, no: &AtomicBool) -> Result<(), Fault> {
    let go = || -> windows::core::Result<DevicePairingResultStatus> {
        let custom = d.Pairing()?.Custom()?;
        let (answers, who) = (Mutex::new(answers), id.to_string());
        let token = custom.PairingRequested(&TypedEventHandler::<DeviceInformationCustomPairing, DevicePairingRequestedEventArgs>::new(
            move |_, args| answer(args.ok()?, &who, &tell, &answers)))?;
        let kinds = DevicePairingKinds::ConfirmOnly | DevicePairingKinds::DisplayPin | DevicePairingKinds::ProvidePin | DevicePairingKinds::ConfirmPinMatch;
        let work = custom.PairAsync(kinds)?;
        while work.Status()? == AsyncStatus::Started && !no.load(Ordering::Relaxed) {
            std::thread::sleep(STEP);
        }
        if no.load(Ordering::Relaxed) {
            let _ = work.Cancel();
            let _ = custom.RemovePairingRequested(token);
            return Ok(DevicePairingResultStatus::PairingCanceled);
        }
        let status = work.join()?.Status();
        let _ = custom.RemovePairingRequested(token);
        status
    };
    let done = go().map_err(fault).and_then(outcome);
    if no.load(Ordering::Relaxed) && done.is_err() { Err(Fault::Cancelled) } else { done }
}

// -- all of it --------------------------------------------------------------

pub struct Radio {
    tell: Arc<Tell>,
    found: Shared,
    watch: Option<Watch>,
    failed: Option<Fault>,
    asked: Option<Asked>,
    linkable: Vec<String>,
    batteries: HashMap<String, u8>,
    /// How many devices were connected when the two above were read, and when that was.
    read_at: Option<(usize, Instant)>,
}

impl Radio {
    pub fn new(tell: Tell) -> Radio {
        Radio {
            tell: Arc::new(tell), found: Shared::default(), watch: None, failed: None, asked: None, linkable: Vec::new(), batteries: HashMap::new(), read_at: None,
        }
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Search => {
                self.watch = None; // (stops the one before)
                self.found = Shared::default();
                self.read_at = None;
                match Watch::new(&self.found) {
                    Ok(w) => (self.watch, self.failed) = (Some(w), None),
                    Err(e) => self.failed = Some(fault(e)),
                }
            }
            Ask::Stop => {
                self.watch = None;
                self.found = Shared::default();
                self.call_off();
            }
            Ask::Look => {}
            Ask::Link(id, on) => {
                let (tell, entries) = (self.tell.clone(), self.entries());
                let body = entries.iter().find(|e| e.device.id == id).map(|e| e.body.clone()).unwrap_or_default();
                let ids: Vec<String> = entries.into_iter().filter(|e| e.body == body && e.device.paired).map(|e| e.device.id).collect();
                self.beside(move || {
                    let done = link(&body, &ids, on);
                    tell(News::Done(id, done));
                });
            }
            Ask::Pair(id) => {
                self.call_off();
                let Some(d) = lock(&self.found).all.get(&id).cloned() else {
                    (self.tell)(News::Done(id, Err(Fault::OutOfReach)));
                    return;
                };
                let (send, answers) = channel();
                let no = Arc::new(AtomicBool::new(false));
                self.asked = Some(Asked { answer: send, no: no.clone() });
                let tell = self.tell.clone();
                self.beside(move || {
                    let done = pair(&d, &id, tell.clone(), answers, &no);
                    tell(News::Done(id, done));
                });
            }
            Ask::Answer(Answer::No) => self.call_off(),
            Ask::Answer(a) => {
                if let Some(p) = &self.asked {
                    let _ = p.answer.send(a);
                }
            }
        }
    }

    /// The pairing that is going on, if any: no.
    fn call_off(&mut self) {
        if let Some(p) = self.asked.take() {
            p.no.store(true, Ordering::Relaxed);
            let _ = p.answer.send(Answer::No);
        }
    }

    /// On a thread of its own, so that the list goes on.
    fn beside(&self, f: impl FnOnce() + Send + 'static) {
        let _ = std::thread::Builder::new().name("bluetooth-one".into()).spawn(move || {
            crate::control::prepare_thread();
            f();
        });
    }

    fn entries(&self) -> Vec<Entry> {
        lock(&self.found).all.values().filter_map(|d| entry(d, &self.linkable, &self.batteries)).collect()
    }

    pub fn look(&mut self) -> Result<News, Fault> {
        if let Some(f) = &self.failed {
            return Err(f.clone());
        }
        // (these take longer: again when something was connected or paired, else now and then)
        let entries = self.entries();
        let state = entries.iter().map(|e| e.device.paired as usize * 1000 + e.device.connected as usize).sum();
        if self.read_at.is_none_or(|(s, t)| s != state || t.elapsed() >= READ_EVERY) {
            self.read_at = Some((state, Instant::now()));
            self.linkable = with_sound();
            self.batteries = batteries();
        }
        let searching = lock(&self.found).searching;
        Ok(News::Seen { devices: merge(self.entries()), searching })
    }
}
