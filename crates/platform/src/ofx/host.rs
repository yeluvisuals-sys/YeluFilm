//! Loading an OpenFX binary, asking its plug-ins what they are, and rendering frames with them.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::params::{ParamSet, Value, count};
use super::props::{PropSet, SUITE as PROPERTY_SUITE, lock, text};
use super::suites::{self, Reentrant};
use super::{BAD_HANDLE, EXISTS, FAILED, OK, REPLY_DEFAULT, Status, UNKNOWN};

const RGBA: &str = "OfxImageComponentRGBA";
const PREMULTIPLIED: &str = "OfxImageAlphaPremultiplied";
const FILTER: &str = "OfxImageEffectContextFilter";
const GENERAL: &str = "OfxImageEffectContextGeneral";

/// `OfxPlugin`.
#[repr(C)]
pub struct RawPlugin {
    pub api: *const c_char,
    pub api_version: c_int,
    pub identifier: *const c_char,
    pub major: u32,
    pub minor: u32,
    pub set_host: Option<unsafe extern "C" fn(*const RawHost)>,
    pub main: Option<unsafe extern "C" fn(*const c_char, *const c_void, *mut c_void, *mut c_void) -> Status>,
}

/// `OfxHost`.
#[repr(C)]
pub struct RawHost {
    pub props: *mut c_void,
    pub fetch: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> *const c_void,
}

// SAFETY: the pointer is to a `PropSet`, which locks its contents, in a static.
unsafe impl Send for RawHost {}
// SAFETY: as above.
unsafe impl Sync for RawHost {}

fn host() -> &'static RawHost {
    static PROPS: OnceLock<PropSet> = OnceLock::new();
    static HOST: OnceLock<RawHost> = OnceLock::new();
    let props = PROPS.get_or_init(|| {
        let p = PropSet::default();
        p.strs("OfxPropType", &["OfxTypeImageEffectHost"]);
        p.strs("OfxPropName", &["be.yelu.film"]);
        p.strs("OfxPropLabel", &["YeluFilm"]);
        p.ints("OfxPropVersion", &[1, 0, 0]);
        p.strs("OfxPropVersionLabel", &[env!("CARGO_PKG_VERSION")]);
        p.ints("OfxPropAPIVersion", &[1, 4]);
        for off in [
            "OfxImageEffectHostPropIsBackground",
            "OfxImageEffectPropSupportsOverlays",
            "OfxImageEffectPropSupportsTiles",
            "OfxImageEffectPropMultipleClipDepths",
            "OfxImageEffectPropSupportsMultipleClipPARs",
            "OfxImageEffectPropSetableFrameRate",
            "OfxImageEffectPropSetableFielding",
            "OfxImageEffectInstancePropSequentialRender",
            "OfxParamHostPropSupportsCustomInteract",
            "OfxParamHostPropSupportsCustomAnimation",
            "OfxParamHostPropSupportsStringAnimation",
            "OfxParamHostPropMaxPages",
        ] {
            p.ints(off, &[0]);
        }
        for on in [
            "OfxImageEffectPropSupportsMultiResolution",
            "OfxImageEffectPropTemporalClipAccess",
            "OfxParamHostPropSupportsChoiceAnimation",
            "OfxParamHostPropSupportsBooleanAnimation",
            "OfxParamHostPropSupportsStrChoice",
        ] {
            p.ints(on, &[1]);
        }
        p.ints("OfxParamHostPropSupportsStrChoiceAnimation", &[0]);
        p.ints("OfxParamHostPropMaxParameters", &[-1]);
        p.ints("OfxParamHostPropPageRowColumnCount", &[0, 0]);
        for gpu in ["OpenGL", "Cuda", "CudaStream", "Metal", "OpenCL"] {
            let name = if gpu == "CudaStream" { "OfxImageEffectPropCudaStreamSupported".into() } else { format!("OfxImageEffectProp{gpu}RenderSupported") };
            p.strs(&name, &["false"]);
        }
        p.strs("OfxImageEffectPropCPURenderSupported", &["true"]);
        p.strs("OfxImageEffectPropSupportedComponents", &[RGBA]);
        p.strs("OfxImageEffectPropSupportedContexts", &[FILTER, GENERAL]);
        p.strs("OfxImageEffectPropSupportedPixelDepths", &[Depth::Float.name(), Depth::Short.name(), Depth::Byte.name()]);
        p.strs("OfxImageEffectHostPropNativeOrigin", &["kOfxImageEffectHostPropNativeOriginTopLeft"]);
        p.ptr("OfxPropHostOSHandle", 0);
        p
    });
    HOST.get_or_init(|| RawHost { props: std::ptr::from_ref(props).cast_mut().cast(), fetch })
}

unsafe extern "C" fn fetch(_host: *mut c_void, name: *const c_char, version: c_int) -> *const c_void {
    fn at<T>(suite: &'static T) -> *const c_void {
        std::ptr::from_ref(suite).cast()
    }
    // SAFETY: the plug-in passes a C string.
    let Some(name) = (unsafe { text(name) }) else { return std::ptr::null() };
    match (&*name, version) {
        ("OfxPropertySuite", 1) => at(&PROPERTY_SUITE),
        ("OfxParameterSuite", 1) => at(&super::params::SUITE),
        ("OfxImageEffectSuite", 1) => at(&EFFECT_SUITE),
        ("OfxMemorySuite", 1) => at(&suites::MEMORY_SUITE),
        ("OfxMultiThreadSuite", 1) => at(&suites::THREAD_SUITE),
        ("OfxMessageSuite", 1 | 2) => at(&suites::MESSAGE_SUITE),
        ("OfxProgressSuite", 1) => at(&suites::PROGRESS_SUITE),
        ("OfxTimeLineSuite", 1) => at(&suites::TIMELINE_SUITE),
        _ => std::ptr::null(),
    }
}

/// Sample formats, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Depth {
    Float,
    Short,
    Byte,
}

impl Depth {
    fn name(self) -> &'static str {
        match self {
            Self::Float => "OfxBitDepthFloat",
            Self::Short => "OfxBitDepthShort",
            Self::Byte => "OfxBitDepthByte",
        }
    }
    fn bytes(self) -> usize {
        match self {
            Self::Float => 4,
            Self::Short => 2,
            Self::Byte => 1,
        }
    }
}

/// RGBA pixels in the plug-in's format, bottom row first, aligned for SIMD.
struct Buffer {
    data: Vec<u128>,
    depth: Depth,
    w: usize,
    h: usize,
}

impl Buffer {
    fn row_bytes(&self) -> usize {
        self.w * 4 * self.depth.bytes()
    }
    /// From RGBA float samples, top row first.
    fn new(px: &[f32], w: usize, h: usize, depth: Depth) -> Self {
        let mut b = Self { data: vec![0; (w * h * 4 * depth.bytes()).div_ceil(16)], depth, w, h };
        let n = w * 4;
        for (y, row) in px.chunks_exact(n).take(h).enumerate() {
            let at = (h - 1 - y) * n;
            match depth {
                Depth::Float => b.samples_mut::<f32>()[at..at + n].copy_from_slice(row),
                Depth::Short => b.samples_mut::<u16>()[at..at + n].iter_mut().zip(row).for_each(|(o, v)| *o = (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16),
                Depth::Byte => b.samples_mut::<u8>()[at..at + n].iter_mut().zip(row).for_each(|(o, v)| *o = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8),
            }
        }
        b
    }
    fn write_to(&mut self, px: &mut [f32]) {
        let (n, h) = (self.w * 4, self.h);
        for (y, row) in px.chunks_exact_mut(n).take(h).enumerate() {
            let at = (h - 1 - y) * n;
            match self.depth {
                Depth::Float => row.iter_mut().zip(&self.samples_mut::<f32>()[at..at + n]).for_each(|(o, v)| *o = if v.is_finite() { *v } else { 0.0 }),
                Depth::Short => row.iter_mut().zip(&self.samples_mut::<u16>()[at..at + n]).for_each(|(o, v)| *o = f32::from(*v) / 65535.0),
                Depth::Byte => row.iter_mut().zip(&self.samples_mut::<u8>()[at..at + n]).for_each(|(o, v)| *o = f32::from(*v) / 255.0),
            }
        }
    }
    /// The samples as `T`, which is one of the three sample types.
    fn samples_mut<T: Sample>(&mut self) -> &mut [T] {
        let len = self.data.len() * 16 / size_of::<T>();
        // SAFETY: `T` is f32, u16 or u8 (sealed by `Sample`): any bits are valid, u128 is aligned
        // for it, and `len` covers exactly the vector's bytes.
        unsafe { std::slice::from_raw_parts_mut(self.data.as_mut_ptr().cast(), len) }
    }
}

trait Sample {}
impl Sample for f32 {}
impl Sample for u16 {}
impl Sample for u8 {}

/// What a render needs besides the pixels.
pub struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    /// Working pixels per full-resolution pixel.
    pub scale: f64,
    /// In frames, from the start of the clip.
    pub time: f64,
    pub duration: f64,
    pub frame_rate: f64,
    /// The source picture `dt` frames from now (same size and layout as the picture), if there is one.
    pub other: &'a (dyn Fn(f64) -> Option<Vec<f32>> + Sync),
}

/// The pictures of the render under way. Raw: the plug-in reaches it through a handle.
struct Live {
    source: Buffer,
    output: Buffer,
    /// Pictures of other times the plug-in asked for, kept until the render ends.
    more: Vec<Pin<Box<Buffer>>>,
    /// The image property sets handed out.
    images: Vec<Pin<Box<PropSet>>>,
    scale: f64,
    /// `Frame::other` with its lifetime erased; cleared before the borrow ends.
    other: *const (dyn Fn(f64) -> Option<Vec<f32>> + Sync),
}

// SAFETY: the one raw pointer is to a `Sync` closure that outlives the render (`Effect::render`).
unsafe impl Send for Live {}

struct Clip {
    name: String,
    props: PropSet,
    effect: *const Effect,
}

/// An effect descriptor or instance: the handle a plug-in knows it by is its address.
pub struct Effect {
    props: PropSet,
    params: ParamSet,
    #[allow(clippy::vec_box)]
    clips: Mutex<Vec<Box<Clip>>>,
    live: Mutex<Option<Live>>,
    /// Time, duration of the render under way.
    clock: Mutex<(f64, f64)>,
}

// SAFETY: the clips' back pointers are to the effect that owns them; everything mutable is locked.
unsafe impl Send for Effect {}
// SAFETY: as above.
unsafe impl Sync for Effect {}

/// # Safety
/// A non-null `h` must be an effect handle the host gave out that is still alive.
pub unsafe fn effect_of<'a>(h: *mut c_void) -> Option<&'a Effect> {
    // SAFETY: the caller's contract.
    unsafe { h.cast::<Effect>().as_ref() }
}

fn handle<T>(v: &T) -> *mut c_void {
    std::ptr::from_ref(v).cast_mut().cast()
}

impl Effect {
    fn blank() -> Box<Self> {
        Box::new(Self { props: PropSet::default(), params: ParamSet::default(), clips: Mutex::default(), live: Mutex::default(), clock: Mutex::default() })
    }

    pub fn time(&self) -> f64 {
        lock(&self.clock).0
    }
    pub fn duration(&self) -> f64 {
        lock(&self.clock).1
    }

    /// An empty description for the plug-in to fill in.
    fn descriptor(file: &str) -> Box<Self> {
        let e = Self::blank();
        let p = &e.props;
        p.strs("OfxPropType", &["OfxTypeImageEffect"]);
        for s in
            ["OfxPropLabel", "OfxPropShortLabel", "OfxPropLongLabel", "OfxPropPluginDescription", "OfxPropVersionLabel", "OfxImageEffectPluginPropGrouping"]
        {
            p.strs(s, &[""]);
        }
        p.strs("OfxPluginPropFilePath", &[file]);
        p.ints("OfxPropVersion", &[1]);
        for empty in ["OfxImageEffectPropSupportedContexts", "OfxImageEffectPropSupportedPixelDepths", "OfxImageEffectPropClipPreferencesSlaveParam"] {
            p.strs(empty, &[]);
        }
        p.strs("OfxImageEffectPluginRenderThreadSafety", &["OfxImageEffectRenderInstanceSafe"]);
        for off in [
            "OfxImageEffectPluginPropSingleInstance",
            "OfxImageEffectPropTemporalClipAccess",
            "OfxImageEffectPropMultipleClipDepths",
            "OfxImageEffectPropSupportsMultipleClipPARs",
            "OfxImageEffectPluginPropFieldRenderTwiceAlways",
        ] {
            p.ints(off, &[0]);
        }
        for on in ["OfxImageEffectPluginPropHostFrameThreading", "OfxImageEffectPropSupportsMultiResolution", "OfxImageEffectPropSupportsTiles"] {
            p.ints(on, &[1]);
        }
        p.ptr("OfxImageEffectPluginPropOverlayInteractV1", 0);
        for gpu in ["OpenGL", "Cuda", "Metal", "OpenCL"] {
            p.strs(&format!("OfxImageEffectProp{gpu}RenderSupported"), &["false"]);
        }
        p.strs("OfxImageEffectPropCPURenderSupported", &["true"]);
        e
    }

    /// Room for a clip, with every property a plug-in may read before a render.
    fn clip(&self, name: &str) -> Box<Clip> {
        let p = PropSet::default();
        p.strs("OfxPropType", &["OfxTypeClip"]);
        for label in ["OfxPropName", "OfxPropLabel", "OfxPropShortLabel", "OfxPropLongLabel"] {
            p.strs(label, &[name]);
        }
        p.strs("OfxImageEffectPropSupportedComponents", &[]);
        for off in [
            "OfxImageEffectPropTemporalClipAccess",
            "OfxImageClipPropOptional",
            "OfxImageClipPropIsMask",
            "OfxImageClipPropConnected",
            "OfxImageClipPropContinuousSamples",
        ] {
            p.ints(off, &[0]);
        }
        p.ints("OfxImageEffectPropSupportsTiles", &[1]);
        p.strs("OfxImageClipPropFieldExtraction", &["OfxFieldDoubled"]);
        Box::new(Clip { name: name.to_owned(), props: p, effect: self })
    }

    fn call(&self, main: Main, action: &CStr, input: Option<&PropSet>, output: Option<&PropSet>) -> Status {
        let of = |p: Option<&PropSet>| p.map_or(std::ptr::null_mut(), handle);
        // SAFETY: the plug-in's entry point with a live effect handle and live property sets.
        unsafe { main(action.as_ptr(), handle(self), of(input), of(output)) }
    }

    fn set_frame(&self, f: &Frame<'_>) {
        *lock(&self.clock) = (f.time, f.duration);
        let size = [f.w as f64 / f.scale, f.h as f64 / f.scale];
        let p = &self.props;
        for name in ["OfxImageEffectPropProjectSize", "OfxImageEffectPropProjectExtent"] {
            p.doubles(name, &size);
        }
        p.doubles("OfxImageEffectPropProjectOffset", &[0.0, 0.0]);
        p.doubles("OfxImageEffectPropPixelAspectRatio", &[1.0]);
        p.doubles("OfxImageEffectInstancePropEffectDuration", &[f.duration]);
        p.doubles("OfxImageEffectPropFrameRate", &[f.frame_rate]);
        for c in lock(&self.clips).iter() {
            for name in ["OfxImageEffectPropFrameRate", "OfxImageEffectPropUnmappedFrameRate"] {
                c.props.doubles(name, &[f.frame_rate]);
            }
            for name in ["OfxImageEffectPropFrameRange", "OfxImageEffectPropUnmappedFrameRange"] {
                c.props.doubles(name, &[0.0, f.duration]);
            }
        }
    }

    /// The property set of one picture.
    fn image(&self, buffer: &mut Buffer, scale: f64, id: &str) -> Box<PropSet> {
        let p = PropSet::default();
        let bounds = [0, 0, buffer.w as c_int, buffer.h as c_int];
        p.strs("OfxPropType", &["OfxTypeImage"]);
        p.strs("OfxImageEffectPropPixelDepth", &[buffer.depth.name()]);
        p.strs("OfxImageEffectPropComponents", &[RGBA]);
        p.strs("OfxImageEffectPropPreMultiplication", &[PREMULTIPLIED]);
        p.doubles("OfxImageEffectPropRenderScale", &[scale, scale]);
        p.doubles("OfxImagePropPixelAspectRatio", &[1.0]);
        p.ptr("OfxImagePropData", buffer.data.as_mut_ptr().expose_provenance());
        p.ints("OfxImagePropBounds", &bounds);
        p.ints("OfxImagePropRegionOfDefinition", &bounds);
        p.ints("OfxImagePropRowBytes", &[buffer.row_bytes() as c_int]);
        p.strs("OfxImagePropField", &["OfxFieldNone"]);
        p.strs("OfxImagePropUniqueIdentifier", &[id]);
        Box::new(p)
    }
}

type Main = unsafe extern "C" fn(*const c_char, *const c_void, *mut c_void, *mut c_void) -> Status;

// The image effect suite.

unsafe extern "C" fn get_props(h: *mut c_void, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes an effect handle; `out` is its handle variable.
    match unsafe { (effect_of(h), out.as_mut()) } {
        (Some(e), Some(out)) => *out = handle(&e.props),
        _ => return BAD_HANDLE,
    }
    OK
}

unsafe extern "C" fn get_params(h: *mut c_void, out: *mut *mut c_void) -> Status {
    // SAFETY: as `get_props`.
    match unsafe { (effect_of(h), out.as_mut()) } {
        (Some(e), Some(out)) => *out = handle(&e.params),
        _ => return BAD_HANDLE,
    }
    OK
}

unsafe extern "C" fn clip_define(h: *mut c_void, name: *const c_char, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes an effect handle and a C string.
    let (Some(e), Some(name)) = (unsafe { effect_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
    let mut clips = lock(&e.clips);
    if clips.iter().any(|c| c.name == name) {
        return EXISTS;
    }
    let clip = e.clip(&name);
    // SAFETY: `out` is null or the plug-in's handle variable.
    if let Some(out) = unsafe { out.as_mut() } {
        *out = handle(&clip.props);
    }
    clips.push(clip);
    OK
}

unsafe extern "C" fn clip_handle(h: *mut c_void, name: *const c_char, out: *mut *mut c_void, props: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes an effect handle and a C string.
    let (Some(e), Some(name)) = (unsafe { effect_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
    let clips = lock(&e.clips);
    let Some(clip) = clips.iter().find(|c| c.name == name) else { return UNKNOWN };
    // SAFETY: both are null or the plug-in's handle variables.
    unsafe {
        if let Some(out) = out.as_mut() {
            *out = handle(&**clip);
        }
        if let Some(props) = props.as_mut() {
            *props = handle(&clip.props);
        }
    }
    OK
}

/// # Safety
/// A non-null `h` must be a clip handle of a live effect.
unsafe fn clip_of<'a>(h: *mut c_void) -> Option<(&'a Clip, &'a Effect)> {
    // SAFETY: the caller's contract; a clip's effect owns it, so it is alive too.
    unsafe {
        let clip = h.cast::<Clip>().as_ref()?;
        Some((clip, clip.effect.as_ref()?))
    }
}

unsafe extern "C" fn clip_props(h: *mut c_void, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes a clip handle; `out` is its handle variable.
    match unsafe { (clip_of(h), out.as_mut()) } {
        (Some((c, _)), Some(out)) => *out = handle(&c.props),
        _ => return BAD_HANDLE,
    }
    OK
}

unsafe extern "C" fn clip_image(h: *mut c_void, time: f64, _region: *const [f64; 4], out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes a clip handle; `out` is its handle variable.
    let (Some((clip, e)), Some(out)) = (unsafe { (clip_of(h), out.as_mut()) }) else { return BAD_HANDLE };
    let dt = time - e.time();
    // Fetch another time's picture without the lock: it may render other effects.
    let mut fetched = None;
    let wanted = {
        let live = lock(&e.live);
        let Some(live) = live.as_ref() else { return FAILED };
        (clip.name == "Source" && dt.abs() > 1e-3).then_some(live.other)
    };
    if let Some(other) = wanted {
        // SAFETY: the closure outlives the render this call is part of.
        fetched = unsafe { (*other)(dt) };
    }
    let mut guard = lock(&e.live);
    let Some(live) = guard.as_mut() else { return FAILED };
    let (scale, w, h, depth) = (live.scale, live.source.w, live.source.h, live.source.depth);
    let image = match &*clip.name {
        "Output" => e.image(&mut live.output, scale, "output"),
        "Source" => match fetched {
            Some(px) if px.len() == w * h * 4 => {
                let mut b = Box::new(Buffer::new(&px, w, h, depth));
                let image = e.image(&mut b, scale, &format!("source {time}"));
                live.more.push(Pin::from(b));
                image
            }
            // Past either end of the clip the plug-in sees the current picture.
            _ => e.image(&mut live.source, scale, &format!("source {}", e.time())),
        },
        _ => return FAILED,
    };
    *out = handle(&*image);
    live.images.push(Pin::from(image));
    OK
}

/// The pictures are freed together when the render ends.
unsafe extern "C" fn clip_release(_image: *mut c_void) -> Status {
    OK
}

unsafe extern "C" fn clip_rod(h: *mut c_void, _time: f64, out: *mut [f64; 4]) -> Status {
    // SAFETY: the plug-in passes a clip handle; `out` is its rectangle.
    let (Some((_, e)), Some(out)) = (unsafe { (clip_of(h), out.as_mut()) }) else { return BAD_HANDLE };
    let size = e.props.get_doubles("OfxImageEffectPropProjectSize");
    let [w, h] = size[..] else { return FAILED };
    *out = [0.0, 0.0, w, h];
    OK
}

unsafe extern "C" fn abort(_h: *mut c_void) -> c_int {
    0
}

type Handle = *mut c_void;

/// `OfxImageEffectSuiteV1`, in the header's order.
#[repr(C)]
pub struct EffectSuite {
    pub props: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub params: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub clip_define: unsafe extern "C" fn(Handle, *const c_char, *mut Handle) -> Status,
    pub clip_handle: unsafe extern "C" fn(Handle, *const c_char, *mut Handle, *mut Handle) -> Status,
    pub clip_props: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub clip_image: unsafe extern "C" fn(Handle, f64, *const [f64; 4], *mut Handle) -> Status,
    pub clip_release: unsafe extern "C" fn(Handle) -> Status,
    pub clip_rod: unsafe extern "C" fn(Handle, f64, *mut [f64; 4]) -> Status,
    pub abort: unsafe extern "C" fn(Handle) -> c_int,
    pub memory_alloc: unsafe extern "C" fn(Handle, usize, *mut Handle) -> Status,
    pub memory_free: unsafe extern "C" fn(Handle) -> Status,
    pub memory_lock: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub memory_unlock: unsafe extern "C" fn(Handle) -> Status,
}

static EFFECT_SUITE: EffectSuite = EffectSuite {
    props: get_props,
    params: get_params,
    clip_define,
    clip_handle,
    clip_props,
    clip_image,
    clip_release,
    clip_rod,
    abort,
    memory_alloc: suites::image_memory_alloc,
    memory_free: suites::image_memory_free,
    memory_lock: suites::image_memory_lock,
    memory_unlock: suites::image_memory_unlock,
};

/// One parameter as YeluFilm shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamInfo {
    pub name: String,
    pub label: String,
    /// The OpenFX type name.
    pub kind: String,
    pub group: Option<String>,
    pub default: Vec<f64>,
    pub default_text: String,
    /// Slider range per component (`min`, `max`); `None` where the plug-in gives none.
    pub range: Vec<Option<(f64, f64)>>,
    pub digits: u8,
    pub options: Vec<String>,
    /// The values behind the options of a text choice.
    pub option_ids: Vec<String>,
    pub animates: bool,
    /// Values are fractions of the picture: per component, 0 = width, 1 = height.
    pub fraction_of: Vec<Option<u8>>,
}

/// What a plug-in says it is; kept between starts, so a start doesn't load every plug-in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    pub identifier: String,
    pub version: (u32, u32),
    /// Its place in the binary.
    pub index: c_int,
    pub label: String,
    pub grouping: String,
    pub context: String,
    pub depth: Depth,
    pub unsafe_threads: bool,
    pub params: Vec<ParamInfo>,
}

fn load(path: &Path) -> Result<libloading::Library, String> {
    #[cfg(windows)]
    {
        // The plug-in's own folder is searched for the DLLs it needs.
        let flags = libloading::os::windows::LOAD_WITH_ALTERED_SEARCH_PATH;
        // SAFETY: running a plug-in's code is what the person installed it for.
        unsafe { libloading::os::windows::Library::load_with_flags(path, flags) }.map(Into::into).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    // SAFETY: running a plug-in's code is what the person installed it for.
    unsafe { libloading::Library::new(path) }.map_err(|e| e.to_string())
}

/// A loaded binary; never unloaded, since plug-ins may leave threads and exit handlers behind.
pub struct Binary {
    get: unsafe extern "C" fn(c_int) -> *const RawPlugin,
    count: c_int,
    file: String,
}

impl Binary {
    pub fn open(path: &Path) -> Result<Self, String> {
        let library = Box::leak(Box::new(load(path)?));
        // SAFETY: the two functions every OpenFX binary exports, with the header's signatures.
        let (number, get) = unsafe {
            (
                library.get::<unsafe extern "C" fn() -> c_int>(b"OfxGetNumberOfPlugins\0").map_err(|e| e.to_string())?,
                library.get::<unsafe extern "C" fn(c_int) -> *const RawPlugin>(b"OfxGetPlugin\0").map_err(|e| e.to_string())?,
            )
        };
        // SAFETY: as above.
        let count = unsafe { number() }.clamp(0, 4096);
        // A bundle's path is its folder, `<name>.ofx.bundle`.
        let bundle = path.ancestors().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bundle"))).unwrap_or(path);
        Ok(Self { get: *get, count, file: bundle.to_string_lossy().into_owned() })
    }

    #[cfg(test)]
    pub fn of(get: unsafe extern "C" fn(c_int) -> *const RawPlugin, count: c_int) -> Self {
        Self { get, count, file: String::new() }
    }

    /// Describe every image effect in the binary; the second list says why others don't work here.
    pub fn describe(&self) -> (Vec<(PluginInfo, Plugin)>, Vec<String>) {
        let (mut good, mut bad) = (vec![], vec![]);
        for index in 0..self.count {
            match Plugin::start(self, index).and_then(|p| Ok((p.info(index)?, p))) {
                Ok(info) => good.push(info),
                Err(why) => bad.push(why),
            }
        }
        (good, bad)
    }
}

/// A plug-in that has been loaded and described.
pub struct Plugin {
    main: Main,
    identifier: String,
    version: (u32, u32),
    context: String,
    descriptor: Box<Effect>,
    file: String,
    /// Instances not in use now.
    idle: Mutex<Vec<Pin<Box<Effect>>>>,
    /// Held during a render by plug-ins that cannot run twice at once.
    alone: Reentrant,
}

fn good(status: Status) -> bool {
    matches!(status, OK | REPLY_DEFAULT)
}

impl Plugin {
    pub fn start(binary: &Binary, index: c_int) -> Result<Self, String> {
        // SAFETY: `index` is below the count; the plug-in's struct is static in the library.
        let raw = unsafe { (binary.get)(index).as_ref() }.ok_or("the file gave no plug-in")?;
        // SAFETY: C strings, static in the library.
        let (api, identifier) = unsafe { (text(raw.api).unwrap_or_default(), text(raw.identifier).unwrap_or_default().into_owned()) };
        if api != "OfxImageEffectPluginAPI" || raw.api_version != 1 {
            return Err(format!("{identifier}: not an image effect"));
        }
        let (Some(set_host), Some(main)) = (raw.set_host, raw.main) else { return Err(format!("{identifier}: incomplete")) };
        // SAFETY: the host is static.
        unsafe { set_host(host()) };
        // SAFETY: the load action takes no handle and no property sets.
        let loaded = unsafe { main(c"OfxActionLoad".as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if !good(loaded) {
            return Err(format!("{identifier}: did not load (status {loaded})"));
        }
        let first = Effect::descriptor(&binary.file);
        let status = first.call(main, c"OfxActionDescribe", None, None);
        if !good(status) {
            return Err(format!("{identifier}: did not describe itself (status {status})"));
        }
        let contexts = first.props.get_strs("OfxImageEffectPropSupportedContexts");
        let Some(context) = [FILTER, GENERAL].into_iter().find(|c| contexts.iter().any(|x| x == c)) else {
            return Err(format!("{identifier}: It is not an effect for a single clip."));
        };
        let descriptor = Effect::descriptor(&binary.file);
        descriptor.props.copy_from(&first.props);
        let args = PropSet::default();
        args.strs("OfxImageEffectPropContext", &[context]);
        let status = descriptor.call(main, c"OfxImageEffectActionDescribeInContext", Some(&args), None);
        if !good(status) {
            return Err(format!("{identifier}: did not describe its settings (status {status})"));
        }
        let names: Vec<_> = lock(&descriptor.clips).iter().map(|c| (c.name.clone(), c.props.flag("OfxImageClipPropOptional"))).collect();
        if !names.iter().any(|(n, _)| n == "Source") || names.iter().any(|(n, optional)| n != "Source" && n != "Output" && !optional) {
            return Err(format!("{identifier}: It needs more than one picture."));
        }
        Ok(Self {
            main,
            identifier,
            version: (raw.major, raw.minor),
            context: context.to_owned(),
            descriptor,
            file: binary.file.clone(),
            idle: Mutex::default(),
            alone: Reentrant::default(),
        })
    }

    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    fn info(&self, index: c_int) -> Result<PluginInfo, String> {
        let p = &self.descriptor.props;
        let depths = p.get_strs("OfxImageEffectPropSupportedPixelDepths");
        let depth = [Depth::Float, Depth::Short, Depth::Byte].into_iter().find(|d| depths.iter().any(|x| x == d.name()));
        let depth = depth.ok_or_else(|| format!("{}: no pixel format YeluFilm has", self.identifier))?;
        if p.get_str("OfxImageEffectPropCPURenderSupported") == "false" {
            return Err(format!("{}: It only works on the graphics card, which YeluFilm can't give plug-ins yet.", self.identifier));
        }
        let label = Some(p.get_str("OfxPropLabel")).filter(|l| !l.is_empty()).unwrap_or_else(|| self.identifier.clone());
        Ok(PluginInfo {
            identifier: self.identifier.clone(),
            version: self.version,
            index,
            label,
            grouping: p.get_str("OfxImageEffectPluginPropGrouping"),
            context: self.context.clone(),
            depth,
            unsafe_threads: p.get_str("OfxImageEffectPluginRenderThreadSafety") == "OfxImageEffectRenderUnsafe",
            params: self.param_infos(),
        })
    }

    fn param_infos(&self) -> Vec<ParamInfo> {
        let params = lock(&self.descriptor.params.params);
        let label = |p: &PropSet, name: &str| Some(p.get_str("OfxPropLabel")).filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_owned());
        let mut out = vec![];
        for p in params.iter() {
            let n = count(&p.kind);
            let is_text = matches!(p.kind.as_str(), "OfxParamTypeString" | "OfxParamTypeStrChoice");
            let hidden = {
                // A setting in a hidden group is hidden too.
                let mut at = Some(p);
                let mut hidden = false;
                for _ in 0..16 {
                    let Some(q) = at else { break };
                    hidden |= q.props.flag("OfxParamPropSecret");
                    let parent = q.props.get_str("OfxParamPropParent");
                    at = params.iter().find(|x| !parent.is_empty() && x.name == parent);
                }
                hidden
            };
            if hidden || (n == 0 && !is_text) || p.props.get_str("OfxParamPropStringMode") == "OfxParamStringIsLabel" {
                continue;
            }
            let parent = p.props.get_str("OfxParamPropParent");
            let limits = |lo: &str, hi: &str| {
                let (lo, hi) = (p.props.get_doubles(lo), p.props.get_doubles(hi));
                (0..n).map(|i| Some((*lo.get(i)?, *hi.get(i)?)).filter(|(a, b)| a < b && a.abs() < 1e8 && b.abs() < 1e8)).collect::<Vec<_>>()
            };
            let (shown, hard) = (limits("OfxParamPropDisplayMin", "OfxParamPropDisplayMax"), limits("OfxParamPropMin", "OfxParamPropMax"));
            let double_type = p.props.get_str("OfxParamPropDoubleType");
            let fraction = p.props.get_str("OfxParamPropDefaultCoordinateSystem") == "OfxParamCoordinatesNormalised" || double_type.contains("Normalised");
            let axis = |i: usize| match (fraction, n) {
                (false, _) => None,
                (true, 1) => Some(u8::from(double_type.contains("TypeY") || double_type.contains("NormalisedY"))),
                (true, _) => Some(u8::from(i == 1)),
            };
            out.push(ParamInfo {
                name: p.name.clone(),
                label: label(&p.props, &p.name),
                kind: p.kind.clone(),
                group: params.iter().find(|x| x.name == parent && x.kind == "OfxParamTypeGroup").map(|g| label(&g.props, &g.name)),
                default: p.props.get_doubles("OfxParamPropDefault"),
                default_text: p.props.get_str("OfxParamPropDefault"),
                range: shown.into_iter().zip(hard).map(|(a, b)| a.or(b)).collect(),
                digits: p.props.get_ints("OfxParamPropDigits").first().map_or(2, |d| (*d).clamp(0, 4) as u8),
                options: p.props.get_strs("OfxParamPropChoiceOption"),
                option_ids: p.props.get_strs("OfxParamPropChoiceEnum"),
                animates: p.props.flag("OfxParamPropAnimates"),
                fraction_of: (0..n).map(axis).collect(),
            });
        }
        out
    }

    fn instance(&self, depth: Depth, f: &Frame<'_>) -> Result<Pin<Box<Effect>>, String> {
        let mut e = Effect::blank();
        e.props.copy_from(&self.descriptor.props);
        e.props.strs("OfxPropType", &["OfxTypeImageEffectInstance"]);
        e.props.strs("OfxImageEffectPropContext", &[&self.context]);
        e.props.ptr("OfxPropInstanceData", 0);
        e.props.ptr("OfxImageEffectPropPluginHandle", 0);
        e.props.ints("OfxPropIsInteractive", &[0]);
        e.props.strs("OfxPluginPropFilePath", &[&self.file]);
        e.params = ParamSet::instance_of(&self.descriptor.params);
        for d in lock(&self.descriptor.clips).iter() {
            let c = e.clip(&d.name);
            c.props.copy_from(&d.props);
            let connected = d.name == "Source" || d.name == "Output";
            c.props.ints("OfxImageClipPropConnected", &[c_int::from(connected)]);
            for name in ["OfxImageEffectPropPixelDepth", "OfxImageClipPropUnmappedPixelDepth"] {
                c.props.strs(name, &[if connected { depth.name() } else { "OfxBitDepthNone" }]);
            }
            for name in ["OfxImageEffectPropComponents", "OfxImageClipPropUnmappedComponents"] {
                c.props.strs(name, &[if connected { RGBA } else { "OfxImageComponentNone" }]);
            }
            c.props.strs("OfxImageEffectPropPreMultiplication", &[PREMULTIPLIED]);
            c.props.strs("OfxImageClipPropFieldOrder", &["OfxFieldNone"]);
            c.props.doubles("OfxImagePropPixelAspectRatio", &[1.0]);
            lock(&e.clips).push(c);
        }
        e.set_frame(f);
        let status = e.call(self.main, c"OfxActionCreateInstance", None, None);
        if !good(status) {
            return Err(format!("{}: could not start (status {status})", self.identifier));
        }
        // The plug-in's preferences only matter to it here: YeluFilm keeps one format throughout.
        let out = PropSet::default();
        for d in lock(&e.clips).iter() {
            out.strs(&format!("OfxImageClipPropComponents_{}", d.name), &[RGBA]);
            out.strs(&format!("OfxImageClipPropDepth_{}", d.name), &[depth.name()]);
            out.doubles(&format!("OfxImageClipPropPAR_{}", d.name), &[1.0]);
        }
        out.doubles("OfxImageEffectPropFrameRate", &[f.frame_rate]);
        out.strs("OfxImageEffectPropPreMultiplication", &[PREMULTIPLIED]);
        out.strs("OfxImageClipPropFieldOrder", &["OfxFieldNone"]);
        out.ints("OfxImageClipPropContinuousSamples", &[0]);
        out.ints("OfxImageEffectFrameVarying", &[0]);
        e.call(self.main, c"OfxImageEffectActionGetClipPreferences", None, Some(&out));
        Ok(Pin::from(e))
    }

    /// Render one picture (RGBA float, premultiplied, top row first) in place. On an error the
    /// picture is unchanged.
    pub fn render(&self, px: &mut [f32], depth: Depth, alone: bool, values: &[(String, Value)], f: &Frame<'_>) -> Result<(), String> {
        if alone { self.alone.with(|| self.render_now(px, depth, values, f)) } else { self.render_now(px, depth, values, f) }
    }

    fn render_now(&self, px: &mut [f32], depth: Depth, values: &[(String, Value)], f: &Frame<'_>) -> Result<(), String> {
        let ready = lock(&self.idle).pop();
        let e = match ready {
            Some(e) => e,
            None => self.instance(depth, f)?,
        };
        e.set_frame(f);
        for (name, value) in values {
            e.params.set(name, value.clone());
        }
        let source = Buffer::new(px, f.w, f.h, depth);
        let output = Buffer::new(px, f.w, f.h, depth);
        // SAFETY: only the lifetime changes; `live` is taken back below, before `f` ends.
        let other = unsafe {
            std::mem::transmute::<*const (dyn Fn(f64) -> Option<Vec<f32>> + Sync + '_), *const (dyn Fn(f64) -> Option<Vec<f32>> + Sync + 'static)>(f.other)
        };
        *lock(&e.live) = Some(Live { source, output, more: vec![], images: vec![], scale: f.scale, other });
        let status = self.actions(&e, f);
        let live = lock(&e.live).take();
        lock(&self.idle).push(e);
        match (status, live) {
            (Ok(true), Some(mut live)) => {
                live.output.write_to(px);
                Ok(())
            }
            (Ok(_), _) => Ok(()),
            (Err(status), _) => Err(format!("{}: could not render (status {status})", self.identifier)),
        }
    }

    /// `Ok(false)` when the plug-in says it would change nothing.
    fn actions(&self, e: &Effect, f: &Frame<'_>) -> Result<bool, Status> {
        let args = PropSet::default();
        args.doubles("OfxPropTime", &[f.time]);
        args.strs("OfxImageEffectPropFieldToRender", &["OfxFieldNone"]);
        args.ints("OfxImageEffectPropRenderWindow", &[0, 0, f.w as c_int, f.h as c_int]);
        args.doubles("OfxImageEffectPropRenderScale", &[f.scale, f.scale]);
        for off in [
            "OfxImageEffectPropSequentialRenderStatus",
            "OfxImageEffectPropInteractiveRenderStatus",
            "OfxImageEffectPropRenderQualityDraft",
            "OfxImageEffectPropOpenGLEnabled",
            "OfxImageEffectPropCudaEnabled",
            "OfxImageEffectPropMetalEnabled",
            "OfxImageEffectPropOpenCLEnabled",
            "OfxPropIsInteractive",
        ] {
            args.ints(off, &[0]);
        }
        let identity = PropSet::default();
        identity.strs("OfxPropName", &[""]);
        identity.doubles("OfxPropTime", &[f.time]);
        if e.call(self.main, c"OfxImageEffectActionIsIdentity", Some(&args), Some(&identity)) == OK
            && identity.get_str("OfxPropName") == "Source"
            && identity.get_doubles("OfxPropTime") == [f.time]
        {
            return Ok(false);
        }
        args.doubles("OfxImageEffectPropFrameRange", &[f.time, f.time]);
        args.doubles("OfxImageEffectPropFrameStep", &[1.0]);
        let begun = e.call(self.main, c"OfxImageEffectActionBeginSequenceRender", Some(&args), None);
        if !good(begun) {
            return Err(begun);
        }
        let status = e.call(self.main, c"OfxImageEffectActionRender", Some(&args), None);
        e.call(self.main, c"OfxImageEffectActionEndSequenceRender", Some(&args), None);
        if status == OK { Ok(true) } else { Err(status) }
    }
}

pub fn value(numbers: Vec<f64>, text: &str) -> Value {
    Value { numbers, text: CString::new(text.replace('\0', "")).unwrap_or_default() }
}
