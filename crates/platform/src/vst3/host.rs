//! Loading VST3 files, asking what is in them, and running their effects.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use vst3::Steinberg::Vst::{
    AudioBusBuffers, AudioBusBuffers__type0, BusDirections_, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
    IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait, IEventList, IHostApplication, IParameterChanges, MediaTypes_,
    ParameterInfo, ParameterInfo_, ProcessContext, ProcessContext_, ProcessData, ProcessModes_, ProcessSetup, SpeakerArr, SpeakerArrangement, String128,
    SymbolicSampleSizes_,
};
use vst3::Steinberg::{
    FUnknown, IBStream, IPluginBaseTrait, IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2, TBool, TUID,
    char8, kResultOk,
};
use vst3::{ComPtr, ComWrapper, Interface};

use super::editor;
use super::com::{App, Changes, NoEvents, Stream, wide};
use crate::ofx::lock;

/// The longest block a plug-in is given.
pub const BLOCK: usize = 1024;
/// More settings than this can't be shown usefully; some plug-ins list thousands for MIDI.
const MAX_PARAMS: usize = 256;

type Job = Box<dyn FnOnce() + Send>;

thread_local! {
    static AT_HOME: Cell<bool> = const { Cell::new(false) };
    static JOBS: RefCell<Option<Receiver<Job>>> = const { RefCell::new(None) };
    /// A job or the window's work is running, so a message handled meanwhile must not start another.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Do what waits for the plug-in thread, for at most one job; `false` when there will be no more.
/// Also called from a window's timer, because dragging a window or opening a menu in it keeps the
/// thread in Windows' own loop.
pub fn turn(wait: Duration) -> bool {
    if BUSY.replace(true) {
        return true;
    }
    let job = JOBS.with_borrow(|jobs| jobs.as_ref().map_or(Err(RecvTimeoutError::Disconnected), |j| j.recv_timeout(wait)));
    let more = !matches!(job, Err(RecvTimeoutError::Disconnected));
    if let Ok(job) = job {
        job();
    }
    editor::tick();
    BUSY.set(false);
    more
}

/// Run `job` on the thread where plug-ins are made, set up and let go. Many count on that being one
/// thread, and on Windows on it handling window messages. Only `process` is called elsewhere, as the
/// standard has it.
pub fn at_home<R: Send + 'static>(job: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    if AT_HOME.get() {
        return Some(job());
    }
    static HOME: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    let home = HOME.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Job>();
        let run = move || {
            AT_HOME.set(true);
            JOBS.set(Some(receive));
            start_messages();
            // A shorter wait while a window is open, for the mouse.
            while turn(Duration::from_millis(if editor::is_open() { 4 } else { 30 })) {
                handle_messages();
            }
        };
        if let Err(e) = std::thread::Builder::new().name("vst3".into()).spawn(run) {
            log::warn!("no thread for sound plug-ins: {e}");
        }
        Mutex::new(send)
    });
    let (send, receive) = mpsc::channel();
    let job: Job = Box::new(move || {
        if send.send(job()).is_err() {
            log::debug!("nobody waits for the plug-in's answer");
        }
    });
    lock(home).send(job).ok()?;
    receive.recv().ok()
}

#[cfg(windows)]
fn start_messages() {
    // SAFETY: once, at the start of this thread.
    if let Err(e) = unsafe { windows::Win32::System::Ole::OleInitialize(None) } {
        log::warn!("plug-in thread: {e}");
    }
}

#[cfg(windows)]
fn handle_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
    let mut msg = MSG::default();
    // SAFETY: messages of this thread, into a local.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn start_messages() {}
#[cfg(not(windows))]
fn handle_messages() {}

/// How a setting is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Scale {
    /// The plug-in gives no numbers for it: 0 to 100.
    Percent,
    /// The number the plug-in shows at evenly spaced positions, rising or falling.
    Table(Vec<f64>),
    Names(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamInfo {
    pub id: u32,
    pub label: String,
    pub unit: String,
    /// Where it stands in a new instance, 0 to 1, and how that is shown.
    pub default: f64,
    pub shown: f64,
    pub scale: Scale,
}

impl ParamInfo {
    /// The position, 0 to 1, for a value as it is shown.
    pub fn position(&self, shown: f64) -> f64 {
        if shown as f32 == self.shown as f32 {
            return self.default;
        }
        let at = match &self.scale {
            Scale::Percent => shown / 100.0,
            Scale::Names(names) => shown.round() / (names.len().max(2) - 1) as f64,
            Scale::Table(t) => {
                let falling = t.first() > t.last();
                let v = |i: usize| if falling { -t[i] } else { t[i] };
                let x = if falling { -shown } else { shown };
                let i = (1..t.len()).find(|i| v(*i) >= x).unwrap_or(t.len().max(2) - 1);
                let (a, b) = (v(i - 1), v(i));
                (i as f64 - 1.0 + if b > a { ((x - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 }) / (t.len() - 1) as f64
            }
        };
        if at.is_finite() { at.clamp(0.0, 1.0) } else { self.default }
    }
}

/// Undoes [`ParamInfo::position`].
impl ParamInfo {
    pub fn shown_at(&self, position: f64) -> f64 {
        let at = position.clamp(0.0, 1.0);
        if (at - self.default).abs() < 1e-9 {
            return self.shown;
        }
        match &self.scale {
            Scale::Percent => at * 100.0,
            Scale::Names(names) => (at * (names.len().max(2) - 1) as f64).round(),
            Scale::Table(t) => {
                let x = at * (t.len().max(2) - 1) as f64;
                let i = (x as usize).min(t.len().saturating_sub(2));
                let (Some(a), Some(b)) = (t.get(i), t.get(i + 1)) else { return self.shown };
                a + (b - a) * (x - i as f64)
            }
        }
    }
}

/// The number in a setting's text, in Hz for kHz and ms for s, and its unit.
pub fn number(text: &str) -> Option<(f64, String)> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    let low = text.to_ascii_lowercase();
    if low.starts_with("-inf") || low.starts_with("-\u{221e}") {
        return Some((f64::NEG_INFINITY, String::new()));
    }
    let end = text.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || (*i == 0 && matches!(c, '-' | '+')))).map_or(text.len(), |(i, _)| i);
    let value: f64 = text[..end].parse().ok()?;
    let unit = text[end..].trim();
    Some(match unit {
        "k" => (value * 1000.0, String::new()),
        "kHz" | "khz" => (value * 1000.0, "Hz".into()),
        "s" | "sec" => (value * 1000.0, "ms".into()),
        _ => (value, unit.to_owned()),
    })
}

/// The table for texts at evenly spaced positions, when they are numbers that only rise or only fall.
pub fn table(texts: &[String]) -> Option<(Vec<f64>, String)> {
    let mut values: Vec<(f64, String)> = texts.iter().map(|t| number(t)).collect::<Option<_>>()?;
    // "-inf dB" at the silent end.
    let floor = values.iter().map(|v| v.0).filter(|v| v.is_finite()).fold(f64::INFINITY, f64::min).min(0.0) - 20.0;
    for v in &mut values {
        if v.0 == f64::NEG_INFINITY {
            v.0 = floor;
        }
    }
    let unit = values.iter().map(|v| v.1.clone()).find(|u| !u.is_empty()).unwrap_or_default();
    if values.iter().any(|v| !v.1.is_empty() && v.1 != unit) {
        return None;
    }
    let v: Vec<f64> = values.into_iter().map(|v| v.0).collect();
    let (first, last) = (v.first()?, v.last()?);
    let ordered = if first < last { v.windows(2).all(|w| w[0] <= w[1]) } else { v.windows(2).all(|w| w[0] >= w[1]) };
    (ordered && first != last).then_some((v, unit))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// The class id, as 32 hexadecimal digits.
    pub identifier: String,
    pub name: String,
    pub vendor: String,
    /// How many channels it takes at once: 1 or 2.
    pub channels: usize,
    /// Seconds its sound rings on.
    pub tail: f64,
    pub params: Vec<ParamInfo>,
}

fn text(field: &[char8]) -> String {
    let bytes: Vec<u8> = field.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn hex(id: &TUID) -> String {
    id.iter().map(|b| format!("{:02x}", *b as u8)).collect()
}

type GetFactory = unsafe extern "system" fn() -> *mut IPluginFactory;

/// A loaded file; never unloaded, since plug-ins may leave threads and exit handlers behind.
#[derive(Clone)]
pub struct Module {
    factory: ComPtr<IPluginFactory>,
}

// SAFETY: used on the plug-in thread only, see `at_home`.
unsafe impl Send for Module {}

struct Class {
    id: TUID,
    name: String,
    vendor: String,
    kinds: String,
}

#[cfg(windows)]
fn load(path: &Path) -> Result<GetFactory, String> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
    // SAFETY: running a plug-in's code is what the person installed it for. The plug-in's own folder
    // is searched for the DLLs it needs.
    let library = Box::leak(Box::new(unsafe { Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }.map_err(|e| e.to_string())?));
    // SAFETY: the standard's signature; the function is optional.
    if let Ok(init) = unsafe { library.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0") } {
        // SAFETY: called once, right after loading.
        if !unsafe { init() } {
            return Err("the plug-in refused to start".into());
        }
    }
    // SAFETY: the standard's signature.
    unsafe { library.get::<GetFactory>(b"GetPluginFactory\0") }.map(|f| *f).map_err(|e| e.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn load(path: &Path) -> Result<GetFactory, String> {
    use libloading::os::unix::Library;
    // SAFETY: running a plug-in's code is what the person installed it for.
    let handle = unsafe { Library::new(path) }.map_err(|e| e.to_string())?.into_raw();
    // SAFETY: the handle just taken out of its library.
    let library = Box::leak(Box::new(unsafe { Library::from_raw(handle) }));
    // SAFETY: the standard's signature.
    let entry = unsafe { library.get::<unsafe extern "system" fn(*mut c_void) -> bool>(b"ModuleEntry\0") }.map_err(|e| e.to_string())?;
    // SAFETY: called once, right after loading, with the library's own handle.
    if !unsafe { entry(handle) } {
        return Err("the plug-in refused to start".into());
    }
    // SAFETY: the standard's signature.
    unsafe { library.get::<GetFactory>(b"GetPluginFactory\0") }.map(|f| *f).map_err(|e| e.to_string())
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn load(_path: &Path) -> Result<GetFactory, String> {
    Err("YeluFilm can't use sound plug-ins on this system yet".into())
}

static LOADED: Mutex<BTreeMap<PathBuf, Result<Module, String>>> = Mutex::new(BTreeMap::new());

impl Module {
    #[cfg(all(test, windows))]
    pub fn keep(path: &Path, module: Self) {
        lock(&LOADED).insert(path.to_owned(), Ok(module));
    }

    /// Load `path`, or take it from the ones loaded before. On the plug-in thread.
    pub fn open(path: &Path) -> Result<Self, String> {
        lock(&LOADED).entry(path.to_owned()).or_insert_with(|| Self::of(load(path)?)).clone()
    }

    pub fn of(get: GetFactory) -> Result<Self, String> {
        // SAFETY: the function every VST3 module exports; the caller owns what it gives.
        let factory = unsafe { ComPtr::from_raw(get()) }.ok_or("the file gave no plug-in")?;
        Ok(Self { factory })
    }

    fn classes(&self) -> Vec<Class> {
        let mut out = vec![];
        let second = self.factory.cast::<IPluginFactory2>();
        // SAFETY: a valid factory.
        for i in 0..unsafe { self.factory.countClasses() }.clamp(0, 4096) {
            // SAFETY: plain data, for which zero is a value.
            let (mut info, mut more) = unsafe { (std::mem::zeroed::<PClassInfo>(), std::mem::zeroed::<PClassInfo2>()) };
            // SAFETY: `i` is below the count, and the result a local.
            if unsafe { self.factory.getClassInfo(i, &mut info) } != kResultOk || text(&info.category) != "Audio Module Class" {
                continue;
            }
            // SAFETY: as above.
            let extra = second.as_ref().is_some_and(|f| unsafe { f.getClassInfo2(i, &mut more) } == kResultOk);
            let (vendor, kinds) = if extra { (text(&more.vendor), text(&more.subCategories)) } else { Default::default() };
            out.push(Class { id: info.cid, name: text(&info.name), vendor, kinds });
        }
        out
    }

    fn make<I: Interface>(&self, id: &TUID) -> Option<ComPtr<I>> {
        let mut made: *mut c_void = std::ptr::null_mut();
        // SAFETY: two ids of 16 bytes, and a local for the result, which is an `I` when it is `kResultOk`.
        unsafe {
            let status = self.factory.createInstance(id.as_ptr().cast(), std::ptr::from_ref(&I::IID).cast(), &mut made);
            if status == kResultOk { ComPtr::from_raw(made.cast()) } else { None }
        }
    }

    /// Describe every effect in the file; the second list says why others don't work here.
    pub fn describe(&self) -> (Vec<PluginInfo>, Vec<String>) {
        let (mut good, mut bad) = (vec![], vec![]);
        for class in self.classes() {
            let kinds: Vec<_> = class.kinds.split('|').collect();
            if kinds.contains(&"Instrument") && !kinds.contains(&"Fx") {
                bad.push(format!("{}: It is an instrument, not an effect.", class.name));
                continue;
            }
            match Instance::start(self, &class.id, 48_000.0) {
                Ok(instance) => good.push(PluginInfo {
                    identifier: hex(&class.id),
                    channels: instance.channels,
                    tail: instance.tail(),
                    params: instance.params(),
                    name: class.name,
                    vendor: class.vendor,
                }),
                Err(why) => bad.push(format!("{}: {why}", class.name)),
            }
        }
        (good, bad)
    }

    pub fn start(&self, identifier: &str, rate: f64) -> Result<Instance, String> {
        let class = self.classes().into_iter().find(|c| hex(&c.id) == identifier).ok_or("the file changed; start YeluFilm again")?;
        Instance::start(self, &class.id, rate)
    }
}

/// The sound of one direction's buses.
struct Side {
    /// Every bus's channels, one after the other.
    data: Vec<Vec<f32>>,
    pointers: Vec<*mut f32>,
    /// How many channels each bus has.
    buses: Vec<usize>,
}

impl Side {
    fn new(buses: Vec<usize>) -> Self {
        let n = buses.iter().sum();
        Self { data: vec![vec![0.0; BLOCK]; n], pointers: vec![std::ptr::null_mut(); n], buses }
    }

    /// The structs the plug-in reads. They point into `self`, so they are made for each block.
    fn buffers(&mut self) -> Vec<AudioBusBuffers> {
        for (p, d) in self.pointers.iter_mut().zip(&mut self.data) {
            *p = d.as_mut_ptr();
        }
        let start = self.pointers.as_mut_ptr();
        let mut at = 0;
        let mut out = Vec::with_capacity(self.buses.len());
        for &n in &self.buses {
            // SAFETY: `at` stays within the pointers: they are as many as the buses' channels.
            let channels = unsafe { start.add(at) };
            out.push(AudioBusBuffers { numChannels: n as i32, silenceFlags: 0, __field0: AudioBusBuffers__type0 { channelBuffers32: channels } });
            at += n;
        }
        out
    }
}

struct Parts {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: ComPtr<IEditController>,
    /// The controller is an object of its own, to be ended by itself.
    separate: bool,
    points: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    app: ComWrapper<App>,
}

// SAFETY: made and ended on the plug-in thread; in between, one owner at a time calls `process`.
unsafe impl Send for Parts {}

/// Lets a value cross to the plug-in thread, which is waited for.
struct Carry<T>(T);
// SAFETY: the sending thread waits, so the value is used by one thread at a time.
unsafe impl<T> Send for Carry<T> {}
impl<T> Carry<T> {
    /// Takes the whole carrier into a closure, not only the field.
    fn open(self) -> T {
        self.0
    }
}

/// A running plug-in.
pub struct Instance {
    parts: Option<Parts>,
    pub channels: usize,
    input: Side,
    output: Side,
    changes: ComWrapper<Changes>,
    replies: ComWrapper<Changes>,
    events: ComWrapper<NoEvents>,
    rate: f64,
    position: i64,
    latency: usize,
}

// SAFETY: as for `Parts`; the pointers in `Side` point into this struct's own heap.
unsafe impl Send for Instance {}

fn channel_count(arrangement: SpeakerArrangement) -> usize {
    arrangement.count_ones() as usize
}

impl Instance {
    fn start(module: &Module, id: &TUID, rate: f64) -> Result<Self, String> {
        let app = ComWrapper::new(App::default());
        let context = app.to_com_ptr::<IHostApplication>().ok_or("no host")?.upcast::<FUnknown>();
        let component = module.make::<IComponent>(id).ok_or("it could not be made")?;
        // SAFETY: valid objects of the plug-in's, called in the standard's order, with
        // locals for results.
        if unsafe { component.initialize(context.as_ptr()) } != kResultOk {
            return Err("it did not start".into());
        }
        let own = component.cast::<IEditController>();
        let separate = own.is_none();
        let ended = |why: &str| {
            // SAFETY: as above.
            unsafe { component.terminate() };
            why.to_owned()
        };
        let controller = own.or_else(|| {
            // SAFETY: zero is an id.
            let mut class = unsafe { std::mem::zeroed::<TUID>() };
            // SAFETY: as above.
            if unsafe { component.getControllerClassId(&mut class) } != kResultOk {
                return None;
            }
            // SAFETY: as above.
            module.make::<IEditController>(&class).filter(|c| unsafe { c.initialize(context.as_ptr()) } == kResultOk)
        });
        let controller = controller.ok_or_else(|| ended("it has no settings YeluFilm can read"))?;
        let processor = component.cast::<IAudioProcessor>().ok_or_else(|| ended("it doesn't process sound"))?;
        let points = if separate { component.cast::<IConnectionPoint>().zip(controller.cast::<IConnectionPoint>()) } else { None };
        // SAFETY: as above.
        unsafe {
            if let Some(handler) = app.as_com_ref::<IComponentHandler>() {
                controller.setComponentHandler(handler.as_ptr());
            }
            if let Some((a, b)) = &points {
                a.connect(b.as_ptr());
                b.connect(a.as_ptr());
            }
            if separate {
                let state = ComWrapper::new(Stream::default());
                if let Some(stream) = state.as_com_ref::<IBStream>()
                    && component.getState(stream.as_ptr()) == kResultOk
                {
                    state.rewind();
                    controller.setComponentState(stream.as_ptr());
                }
            }
        }
        let parts = Parts { component, processor, controller, separate, points, app };
        let mut instance = Self {
            parts: Some(parts),
            channels: 0,
            input: Side::new(vec![]),
            output: Side::new(vec![]),
            changes: ComWrapper::new(Changes::default()),
            replies: ComWrapper::new(Changes::default()),
            events: ComWrapper::new(NoEvents),
            rate,
            position: 0,
            latency: 0,
        };
        instance.set_up()?;
        Ok(instance)
    }

    /// Agree on the channels, and make it ready for sound.
    fn set_up(&mut self) -> Result<(), String> {
        let Some(p) = &self.parts else { return Err("it has ended".into()) };
        let (audio, input, output) = (MediaTypes_::kAudio as i32, BusDirections_::kInput as i32, BusDirections_::kOutput as i32);
        // SAFETY: a plug-in that has been initialized and isn't active, called in the
        // standard's order, with locals for results.
        let count = |direction| unsafe { p.component.getBusCount(audio, direction) }.clamp(0, 64) as usize;
        let (ins, outs) = (count(input), count(output));
        if ins == 0 || outs == 0 {
            return Err("It doesn't change sound that it is given.".into());
        }
        // SAFETY: as above.
        if unsafe { p.processor.canProcessSampleSize(SymbolicSampleSizes_::kSample32 as i32) } != kResultOk {
            return Err("it doesn't take the kind of sound YeluFilm has".into());
        }
        let arrangement = |direction, i: usize| {
            let mut a: SpeakerArrangement = 0;
            // SAFETY: as above.
            if unsafe { p.processor.getBusArrangement(direction, i as i32, &mut a) } == kResultOk { a } else { 0 }
        };
        let mut agreed = 0;
        for wanted in [SpeakerArr::kStereo, SpeakerArr::kMono] {
            let mut a: Vec<_> = (0..ins).map(|i| if i == 0 { wanted } else { arrangement(input, i) }).collect();
            let mut b: Vec<_> = (0..outs).map(|i| if i == 0 { wanted } else { arrangement(output, i) }).collect();
            // It may refuse and still have what was wanted, so its own answer counts.
            // SAFETY: as above; the arrays are as long as said.
            unsafe { p.processor.setBusArrangements(a.as_mut_ptr(), ins as i32, b.as_mut_ptr(), outs as i32) };
            let n = channel_count(arrangement(input, 0));
            if n == channel_count(wanted) && n == channel_count(arrangement(output, 0)) {
                agreed = n;
                break;
            }
        }
        if agreed == 0 {
            return Err("It takes neither stereo nor mono sound.".into());
        }
        let (a, b): (Vec<_>, Vec<_>) =
            ((0..ins).map(|i| channel_count(arrangement(input, i))).collect(), (0..outs).map(|i| channel_count(arrangement(output, i))).collect());
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: BLOCK as i32,
            sampleRate: self.rate,
        };
        // SAFETY: as above.
        unsafe {
            for (direction, n) in [(input, ins), (output, outs)] {
                for i in 0..n {
                    // Side chains stay off.
                    p.component.activateBus(audio, direction, i as i32, TBool::from(i == 0));
                }
            }
            if p.processor.setupProcessing(&mut setup) != kResultOk {
                return Err("it doesn't work at this sample rate".into());
            }
        }
        self.channels = agreed;
        self.input = Side::new(a);
        self.output = Side::new(b);
        self.activate(true);
        Ok(())
    }

    /// On the plug-in thread.
    fn activate(&mut self, on: bool) {
        let Some(p) = &self.parts else { return };
        // SAFETY: a plug-in that has been set up; the standard's order both ways.
        unsafe {
            if on {
                p.component.setActive(1);
                p.processor.setProcessing(1);
                self.latency = p.processor.getLatencySamples() as usize;
            } else {
                p.processor.setProcessing(0);
                p.component.setActive(0);
            }
        }
    }

    /// Forget the sound so far; the settings stay.
    pub fn reset(&mut self) {
        self.position = 0;
        let this = Carry(std::ptr::from_mut(self));
        at_home(move || {
            let this = this.open();
            // SAFETY: `at_home` returns when this is done, and `self` is borrowed until then.
            let this = unsafe { &mut *this };
            this.activate(false);
            this.activate(true);
        });
    }

    pub fn app(&self) -> Option<&App> {
        self.parts.as_ref().map(|p| &*p.app)
    }

    pub fn controller(&self) -> Option<&ComPtr<IEditController>> {
        self.parts.as_ref().map(|p| &p.controller)
    }

    /// Everything the plug-in remembers, as text: what the sound half gave, a point, and what the
    /// settings half gave. On the plug-in thread.
    pub fn state(&self) -> Option<String> {
        let p = self.parts.as_ref()?;
        let sound = ComWrapper::new(Stream::default());
        // SAFETY: a plug-in that is set up, on its thread, and a stream that outlives the call.
        if unsafe { p.component.getState(sound.as_com_ref::<IBStream>()?.as_ptr()) } != kResultOk {
            return None;
        }
        let mut text = BASE64.encode(sound.take_bytes());
        if p.separate {
            let own = ComWrapper::new(Stream::default());
            // SAFETY: as above.
            if unsafe { p.controller.getState(own.as_com_ref::<IBStream>()?.as_ptr()) } == kResultOk {
                text = format!("{text}.{}", BASE64.encode(own.take_bytes()));
            }
        }
        Some(text)
    }

    pub fn state_at_home(&self) -> Option<String> {
        let this = Carry(std::ptr::from_ref(self));
        // SAFETY: `at_home` returns when this is done, and `self` is borrowed until then.
        at_home(move || unsafe { &*this.open() }.state()).flatten()
    }

    /// Bring back what [`Self::state`] gave.
    pub fn load(&mut self, state: &str) {
        let (this, state) = (Carry(std::ptr::from_mut(self)), state.to_owned());
        at_home(move || {
            let this = this.open();
            // SAFETY: `at_home` returns when this is done, and `self` is borrowed until then.
            let Some(p) = (unsafe { &*this }).parts.as_ref() else { return };
            let mut parts = state.split('.').map(|part| BASE64.decode(part).ok());
            let Some(sound) = parts.next().flatten() else { return };
            let stream = ComWrapper::new(Stream::of(sound));
            let Some(sound) = stream.as_com_ref::<IBStream>() else { return };
            // SAFETY: a plug-in that is set up, on its thread, and streams that outlive the calls.
            unsafe {
                p.component.setState(sound.as_ptr());
                if p.separate {
                    stream.rewind();
                    p.controller.setComponentState(sound.as_ptr());
                }
            }
            if let Some(own) = parts.next().flatten().filter(|_| p.separate) {
                let stream = ComWrapper::new(Stream::of(own));
                if let Some(own) = stream.as_com_ref::<IBStream>() {
                    // SAFETY: as above.
                    unsafe { p.controller.setState(own.as_ptr()) };
                }
            }
        });
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    fn tail(&self) -> f64 {
        // SAFETY: a plug-in that is set up.
        let samples = self.parts.as_ref().map_or(0, |p| unsafe { p.processor.getTailSamples() });
        if samples == u32::MAX { 2.0 } else { f64::from(samples) / self.rate }
    }

    fn params(&self) -> Vec<ParamInfo> {
        let Some(p) = &self.parts else { return vec![] };
        let c = &p.controller;
        let mut out: Vec<ParamInfo> = vec![];
        // SAFETY: a controller that has been initialized, on its thread, with locals for
        // results.
        for i in 0..unsafe { c.getParameterCount() }.clamp(0, 100_000) {
            // SAFETY: plain data, for which zero is a value.
            let mut info = unsafe { std::mem::zeroed::<ParameterInfo>() };
            // SAFETY: as above.
            if unsafe { c.getParameterInfo(i, &mut info) } != kResultOk {
                continue;
            }
            use ParameterInfo_::ParameterFlags_ as F;
            let has = |flag: ParameterInfo_::ParameterFlags| info.flags & flag != 0;
            if !has(F::kCanAutomate) || has(F::kIsReadOnly) || has(F::kIsHidden) || has(F::kIsProgramChange) || has(F::kIsBypass) {
                continue;
            }
            let shown = |at: f64| {
                // SAFETY: zero is text.
                let mut s = unsafe { std::mem::zeroed::<String128>() };
                // SAFETY: as above.
                if unsafe { c.getParamStringByValue(info.id, at, &mut s) } == kResultOk { wide(&s) } else { String::new() }
            };
            // SAFETY: as above.
            let default = unsafe { c.getParamNormalized(info.id) }.clamp(0.0, 1.0);
            let label = Some(wide(&info.title)).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Setting {}", i + 1));
            let units = wide(&info.units);
            let steps = info.stepCount.max(0) as usize;
            let param = if (1..=100).contains(&steps) {
                let names = (0..=steps).map(|s| shown(s as f64 / steps as f64)).collect();
                ParamInfo { id: info.id, label, unit: String::new(), default, shown: (default * steps as f64).round(), scale: Scale::Names(names) }
            } else {
                let texts: Vec<_> = (0..=64).map(|s| shown(f64::from(s) / 64.0)).collect();
                match table(&texts).zip(number(&shown(default)).filter(|v| v.0.is_finite())) {
                    Some(((values, unit), now)) => {
                        let unit = if unit.is_empty() { units } else { unit };
                        ParamInfo { id: info.id, label, unit, default, shown: now.0, scale: Scale::Table(values) }
                    }
                    None => ParamInfo { id: info.id, label, unit: "%".into(), default, shown: default * 100.0, scale: Scale::Percent },
                }
            };
            out.push(param);
            if out.len() == MAX_PARAMS {
                break;
            }
        }
        out
    }

    /// Put `channels`, at most [`BLOCK`] samples each, through the plug-in, with settings that
    /// changed. When it fails, the sound stays as it was.
    pub fn process(&mut self, channels: &mut [&mut [f32]], settings: &[(u32, f64)]) {
        let Some(p) = &self.parts else { return };
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0).min(BLOCK);
        if n == 0 {
            return;
        }
        self.changes.clear();
        self.replies.clear();
        for (id, value) in settings {
            self.changes.push(*id, *value);
        }
        for d in &mut self.input.data {
            d[..n].fill(0.0);
        }
        for d in &mut self.output.data {
            d[..n].fill(0.0);
        }
        for (to, from) in self.input.data.iter_mut().zip(channels.iter()).take(self.channels) {
            to[..n].copy_from_slice(&from[..n]);
        }
        // SAFETY: plain data, for which zero is a value.
        let mut context = unsafe { std::mem::zeroed::<ProcessContext>() };
        // The constants are signed on Windows only, as C's enums are.
        let state =
            ProcessContext_::StatesAndFlags_::kPlaying | ProcessContext_::StatesAndFlags_::kTempoValid | ProcessContext_::StatesAndFlags_::kTimeSigValid;
        context.state = u32::from_ne_bytes(state.to_ne_bytes());
        context.sampleRate = self.rate;
        context.projectTimeSamples = self.position;
        context.tempo = 120.0;
        context.timeSigNumerator = 4;
        context.timeSigDenominator = 4;
        let (mut inputs, mut outputs) = (self.input.buffers(), self.output.buffers());
        let events = self.events.as_com_ref::<IEventList>().map_or(std::ptr::null_mut(), |e| e.as_ptr());
        let list = |c: &ComWrapper<Changes>| c.as_com_ref::<IParameterChanges>().map_or(std::ptr::null_mut(), |c| c.as_ptr());
        let mut data = ProcessData {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: n as i32,
            numInputs: inputs.len() as i32,
            numOutputs: outputs.len() as i32,
            inputs: inputs.as_mut_ptr(),
            outputs: outputs.as_mut_ptr(),
            inputParameterChanges: list(&self.changes),
            outputParameterChanges: list(&self.replies),
            inputEvents: events,
            outputEvents: events,
            processContext: &mut context,
        };
        // SAFETY: an active plug-in, and buffers of `n` samples that live through the call.
        let status = unsafe { p.processor.process(&mut data) };
        self.position += n as i64;
        let made = &self.output.data[..self.channels.min(self.output.data.len())];
        if status != kResultOk || made.iter().any(|c| c[..n].iter().any(|v| !v.is_finite())) {
            return;
        }
        for (to, from) in channels.iter_mut().zip(made) {
            to[..n].copy_from_slice(&from[..n]);
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let Some(parts) = self.parts.take() else { return };
        let active = self.channels > 0;
        at_home(move || {
            let p = parts;
            // SAFETY: the plug-in's objects, ended in the standard's order on their thread.
            unsafe {
                if active {
                    p.processor.setProcessing(0);
                    p.component.setActive(0);
                }
                if let Some((a, b)) = &p.points {
                    a.disconnect(b.as_ptr());
                    b.disconnect(a.as_ptr());
                }
                p.controller.setComponentHandler(std::ptr::null_mut());
                if p.separate {
                    p.controller.terminate();
                }
                p.component.terminate();
            }
        });
    }
}

/// A module for a description in the cache, on the plug-in thread.
pub fn start(path: &Path, identifier: &str, rate: f64) -> Result<Instance, String> {
    let (path, identifier) = (path.to_owned(), identifier.to_owned());
    at_home(move || Module::open(&path)?.start(&identifier, rate)).unwrap_or_else(|| Err("no thread for sound plug-ins".into()))
}
