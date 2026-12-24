//! Windows: Media Foundation.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
    MFEnumDeviceSources, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32, MFSTARTUP_LITE, MF_E_END_OF_STREAM, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::CoTaskMemFree;

use super::{mirrored, Fault, Shared, View};

type Result<T> = windows::core::Result<T>;

/// A camera that is on. Media Foundation's sources may be used from any thread.
struct On(IMFMediaSource);
unsafe impl Send for On {}

/// One at a time: a new one waits until the one before it is off.
static ONE: Mutex<()> = Mutex::new(());

/// The thread looks after each picture whether it should go on, but a camera may never send one.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<Option<On>>>);

impl Stop {
    pub fn now(&self) {
        let Some(on) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        // (it can take a while: not on the window's thread)
        let _ = std::thread::Builder::new().name("mirror-off".into()).spawn(move || {
            crate::control::prepare_thread();
            let On(source) = { on };
            let _started = Started::new();
            let _ = unsafe { source.Shutdown() };
        });
    }

    fn keep(&self, source: &IMFMediaSource) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(On(source.clone()));
    }
}

/// Turned off when it goes, whatever happens.
struct Open {
    source: IMFMediaSource,
    reader: IMFSourceReader,
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = self.source.Shutdown();
        }
    }
}

const FIRST: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// The first camera.
fn first() -> Result<Option<IMFActivate>> {
    unsafe {
        let mut what = None;
        MFCreateAttributes(&mut what, 1)?;
        let Some(what) = what else { return Ok(None) };
        what.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut list, mut n) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
        MFEnumDeviceSources(&what, &mut list, &mut n)?;
        // (all of them are taken out, so that none is left behind)
        let all: Vec<_> = (0..n as usize).filter_map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list as *const c_void));
        Ok(all.into_iter().next())
    }
}

fn pair(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// How well a picture of this size and speed suits: large enough, but not much larger.
fn suits((w, h): (u32, u32), (n, d): (u32, u32), want: (u32, u32)) -> i64 {
    let small = w < want.0 || h < want.1;
    let slow = n < 24 * d.max(1);
    let far = (w as i64 * h as i64 - want.0 as i64 * want.1 as i64).abs();
    -far - if small { 1 << 40 } else { 0 } - if slow { 1 << 41 } else { 0 }
}

fn open(camera: &IMFActivate, want: (u32, u32)) -> Result<Open> {
    unsafe {
        let source: IMFMediaSource = camera.ActivateObject()?;
        let made = || -> Result<IMFSourceReader> {
            let mut how = None;
            MFCreateAttributes(&mut how, 1)?;
            if let Some(h) = &how {
                h.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?; // it turns any format into RGB
            }
            MFCreateSourceReaderFromMediaSource(&source, how.as_ref())
        };
        let reader = match made() {
            Ok(r) => r,
            Err(e) => {
                let _ = source.Shutdown();
                return Err(e);
            }
        };
        let open = Open { source, reader };
        let kinds = (0..).map_while(|i| open.reader.GetNativeMediaType(FIRST, i).ok());
        let size = |t: &IMFMediaType| t.GetUINT64(&MF_MT_FRAME_SIZE).map_or((0, 0), pair);
        let best = kinds.max_by_key(|t| suits(size(t), t.GetUINT64(&MF_MT_FRAME_RATE).map_or((0, 1), pair), want));
        let out = MFCreateMediaType()?;
        out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        if let Some(b) = &best {
            open.reader.SetCurrentMediaType(FIRST, None, b)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, b.GetUINT64(&MF_MT_FRAME_SIZE)?)?;
        }
        open.reader.SetCurrentMediaType(FIRST, None, &out)?;
        Ok(open)
    }
}

fn next(r: &IMFSourceReader) -> Result<Option<IMFSample>> {
    let (mut sample, mut flags) = (None, 0);
    unsafe { r.ReadSample(FIRST, 0, None, Some(&mut flags), None, Some(&mut sample)) }?;
    if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
        return Err(MF_E_END_OF_STREAM.into()); // no more will come
    }
    Ok(sample)
}

/// A sample's picture: its bytes, size and stride.
fn with_picture<T>(r: &IMFSourceReader, s: &IMFSample, f: impl FnOnce(&[u8], (usize, usize), isize) -> T) -> Result<T> {
    unsafe {
        let kind = r.GetCurrentMediaType(FIRST)?;
        let (w, h) = pair(kind.GetUINT64(&MF_MT_FRAME_SIZE)?);
        let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w as isize * 4, |s| s as i32 as isize);
        let buffer = s.ConvertToContiguousBuffer()?;
        let (mut data, mut n) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut n))?;
        let done = f(std::slice::from_raw_parts(data, n as usize), (w as usize, h as usize), stride);
        let _ = buffer.Unlock();
        Ok(done)
    }
}

fn fault(e: windows::core::Error) -> Fault {
    match e.code().0 as u32 {
        0x8007_0005 => Fault::NotAllowed,
        // MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, ERROR_SHARING_VIOLATION
        0xC00D_3704 | 0xC00D_3EA3 | 0x8007_0020 => Fault::Busy,
        // MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED: unplugged
        0xC00D_3EA2 => Fault::None,
        _ => Fault::Other(e.message().to_string()),
    }
}

/// Media Foundation, as long as it is needed.
struct Started;

impl Started {
    fn new() -> Result<Started> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.map(|_| Started)
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = unsafe { MFShutdown() };
    }
}

pub(super) fn run(size: (u32, u32), to: &Shared, stop: &Stop) -> std::result::Result<(), Fault> {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if to.over() {
        return Ok(());
    }
    let _started = Started::new().map_err(fault)?;
    let camera = first().map_err(fault)?.ok_or(Fault::None)?;
    let open = open(&camera, size).map_err(fault)?;
    stop.keep(&open.source);
    while !to.over() {
        let Some(s) = next(&open.reader).map_err(fault)? else { continue };
        let picture = with_picture(&open.reader, &s, |data, of, stride| mirrored(data, of, stride, size)).map_err(fault)?;
        if let Some(p) = picture {
            if !to.give(View::Picture(p.into())) {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn try_out(long: std::time::Duration, size: (u32, u32)) -> std::result::Result<String, Fault> {
    let _started = Started::new().map_err(fault)?;
    let camera = first().map_err(fault)?.ok_or(Fault::None)?;
    let t = std::time::Instant::now();
    let open = open(&camera, size).map_err(fault)?;
    let (mut n, mut from, mut of, mut took, mut flat) = (0, None, (0, 0), 0.0, true);
    while t.elapsed() < long {
        let Some(s) = next(&open.reader).map_err(fault)? else { continue };
        from.get_or_insert(t.elapsed());
        let at = std::time::Instant::now();
        let p = with_picture(&open.reader, &s, |data, o, stride| {
            of = o;
            mirrored(data, o, stride, size)
        }).map_err(fault)?.ok_or(Fault::Other("no picture".into()))?;
        took += at.elapsed().as_secs_f64() * 1000.0;
        flat &= p.pixels().iter().all(|c| *c == p.pixels()[0]);
        n += 1;
    }
    // turned off from another thread, while this one waits for pictures
    let (stop, at) = (Stop::default(), std::time::Instant::now());
    stop.keep(&open.source);
    stop.now();
    while next(&open.reader).is_ok() {
        assert!(at.elapsed().as_secs() < 5, "it is still on");
    }
    let off = at.elapsed();
    Ok(format!("{n} pictures of {of:?}, the first after {from:?}, {:.1} ms each, all of one colour: {flat}; off after {off:?}", took / n.max(1) as f64))
}

#[cfg(test)]
#[test]
fn the_size_that_suits_best() {
    let want = (880, 495);
    let all = [((640, 480), (30, 1)), ((1280, 720), (30, 1)), ((1280, 720), (10, 1)), ((1920, 1080), (30, 1)), ((3840, 2160), (30, 1))];
    assert_eq!(all.into_iter().max_by_key(|(s, r)| suits(*s, *r, want)), Some(all[1]));
    let old = [((320, 240), (30, 1)), ((640, 480), (30, 1)), ((1280, 720), (5, 1))];
    assert_eq!(old.into_iter().max_by_key(|(s, r)| suits(*s, *r, want)), Some(old[1]));
}
