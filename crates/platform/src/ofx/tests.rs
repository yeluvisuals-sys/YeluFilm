//! The host against a plug-in written here, through the same C calls a real one makes.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};

use super::host::{Binary, EffectSuite, RawHost, RawPlugin};
use super::*;

static HOST: AtomicPtr<RawHost> = AtomicPtr::new(std::ptr::null_mut());

unsafe extern "C" fn set_host(h: *const RawHost) {
    HOST.store(h.cast_mut(), Ordering::SeqCst);
}

/// # Safety
/// `T` must be the suite's type.
unsafe fn suite<T>(name: &CStr) -> &'static T {
    // SAFETY: the host outlives the tests and returns the suite of that name.
    unsafe {
        let host = &*HOST.load(Ordering::SeqCst);
        (host.fetch)(host.props, name.as_ptr(), 1).cast::<T>().as_ref().unwrap()
    }
}

/// Multiplies red by `gain`, adds `add` to blue, on as many threads as the host gives.
unsafe extern "C" fn main_entry(action: *const c_char, h: *const c_void, input: *mut c_void, _out: *mut c_void) -> c_int {
    // SAFETY: every call below follows the OpenFX headers.
    unsafe {
        let action = CStr::from_ptr(action).to_str().unwrap();
        let h = h.cast_mut();
        let fx = || suite::<EffectSuite>(c"OfxImageEffectSuite");
        let props = || suite::<super::props::PropertySuite>(c"OfxPropertySuite");
        let par = || suite::<super::params::ParameterSuite>(c"OfxParameterSuite");
        let mut p = std::ptr::null_mut();
        match action {
            "OfxActionDescribe" => {
                (fx().props)(h, &mut p);
                (props().set_str)(p, c"OfxPropLabel".as_ptr(), 0, c"Test gain".as_ptr().cast_mut());
                (props().set_str)(p, c"OfxImageEffectPropSupportedContexts".as_ptr(), 0, c"OfxImageEffectContextFilter".as_ptr().cast_mut());
                (props().set_str)(p, c"OfxImageEffectPropSupportedPixelDepths".as_ptr(), 0, c"OfxBitDepthFloat".as_ptr().cast_mut());
                OK
            }
            "OfxImageEffectActionDescribeInContext" => {
                for clip in [c"Output", c"Source"] {
                    assert_eq!((fx().clip_define)(h, clip.as_ptr(), &mut p), OK);
                }
                let mut set = std::ptr::null_mut();
                (fx().params)(h, &mut set);
                assert_eq!((par().define)(set, c"OfxParamTypeDouble".as_ptr(), c"gain".as_ptr(), &mut p), OK);
                (props().set_double)(p, c"OfxParamPropDefault".as_ptr(), 0, 1.0);
                (props().set_double)(p, c"OfxParamPropDisplayMax".as_ptr(), 0, 4.0);
                (props().set_double)(p, c"OfxParamPropDisplayMin".as_ptr(), 0, 0.0);
                (par().define)(set, c"OfxParamTypeDouble2D".as_ptr(), c"add".as_ptr(), &mut p);
                (par().define)(set, c"OfxParamTypeBoolean".as_ptr(), c"previous".as_ptr(), &mut p);
                OK
            }
            "OfxImageEffectActionRender" => {
                let mut time = 0.0;
                (props().get_double)(input, c"OfxPropTime".as_ptr(), 0, &mut time);
                let (mut set, mut gain, mut x, mut y, mut previous) = (std::ptr::null_mut(), 0.0f64, 0.0f64, 0.0f64, 0 as c_int);
                (fx().params)(h, &mut set);
                (par().get_handle)(set, c"gain".as_ptr(), &mut p, std::ptr::null_mut());
                (par().get_value_at)(p, time, &raw mut gain);
                (par().get_handle)(set, c"add".as_ptr(), &mut p, std::ptr::null_mut());
                (par().get_value)(p, &raw mut x, &raw mut y);
                (par().get_handle)(set, c"previous".as_ptr(), &mut p, std::ptr::null_mut());
                (par().get_value)(p, &raw mut previous);
                let image = |name: &CStr, at: f64| {
                    let (mut clip, mut image, mut data, mut bounds) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), [0; 4]);
                    (fx().clip_handle)(h, name.as_ptr(), &mut clip, std::ptr::null_mut());
                    assert_eq!((fx().clip_image)(clip, at, std::ptr::null(), &mut image), OK);
                    assert_eq!((props().get_ptr)(image, c"OfxImagePropData".as_ptr(), 0, &mut data), OK);
                    (props().get_int_n)(image, c"OfxImagePropBounds".as_ptr(), 4, bounds.as_mut_ptr());
                    (data.cast::<f32>(), (bounds[2] * bounds[3]) as usize)
                };
                let (src, n) = image(c"Source", time - f64::from(previous));
                let (dst, _) = image(c"Output", time);
                struct Job(*const f32, *mut f32, usize, f32, f32);
                unsafe extern "C" fn work(i: c_uint, of: c_uint, job: *mut c_void) {
                    // SAFETY: the job outlives `multiThread`; each thread writes its own pixels.
                    unsafe {
                        let j = &*job.cast::<Job>();
                        for k in (i as usize..j.2).step_by(of as usize) {
                            for c in 0..4 {
                                let v = j.0.add(k * 4 + c).read();
                                j.1.add(k * 4 + c).write([v * j.3, v, v + j.4, v][c]);
                            }
                        }
                    }
                }
                let mut job = Job(src, dst, n, gain as f32, (x + y) as f32);
                (suite::<super::suites::ThreadSuite>(c"OfxMultiThreadSuite").multi_thread)(Some(work), 0, (&raw mut job).cast());
                OK
            }
            _ => REPLY_DEFAULT,
        }
    }
}

unsafe extern "C" fn plugin(_i: c_int) -> *const RawPlugin {
    struct Shared(RawPlugin);
    // SAFETY: only pointers to static strings and functions.
    unsafe impl Sync for Shared {}
    static PLUGIN: Shared = Shared(RawPlugin {
        api: c"OfxImageEffectPluginAPI".as_ptr(),
        api_version: 1,
        identifier: c"be.yelu.test.gain".as_ptr(),
        major: 1,
        minor: 0,
        set_host: Some(set_host),
        main: Some(main_entry),
    });
    &PLUGIN.0
}

fn frame(host: &Host, e: &EffectInstance, px: &mut [f32]) {
    let before = |_dt: f64| Some(vec![0.25; 2 * 2 * 4]);
    let f = PluginFrame { w: 2, h: 2, scale: 0.5, seconds: 1.0, duration: 4.0, frame_rate: 25.0, other: &before };
    host.render(e, Tick(0), px, &f).unwrap();
}

#[test]
fn a_plug_in_is_listed_with_its_settings_and_changes_the_picture() {
    let binary = Binary::of(plugin, 1);
    let (mut good, bad) = binary.describe();
    assert!(bad.is_empty(), "{bad:?}");
    let (info, loaded) = good.remove(0);
    let def = effect_def(&info);
    assert_eq!((def.id, def.name), ("ofx:be.yelu.test.gain", "Test gain"));
    assert_eq!(def.params.iter().map(|p| p.id).collect::<Vec<_>>(), ["gain", "add.x", "add.y", "previous"]);

    let host = Host::default();
    host.add(info, Path::new("test"), Some(loaded));
    let mut e = def.instance();
    // each pixel differs, so a wrong row order or a swapped channel shows
    let source: Vec<f32> = (0..16).map(|i| i as f32 / 32.0).collect();
    let mut px = source.clone();
    frame(&host, &e, &mut px);
    assert_eq!(px, source, "at its defaults it changes nothing");

    e.param_mut("gain").unwrap().value = ParamValue::Float(2.0);
    e.param_mut("add.y").unwrap().value = ParamValue::Float(0.5);
    frame(&host, &e, &mut px);
    for (after, before) in px.chunks(4).zip(source.chunks(4)) {
        assert_eq!(after, [before[0] * 2.0, before[1], before[2] + 0.5, before[3]]);
    }

    // asked for the frame before, the plug-in gets that one
    e.param_mut("previous").unwrap().value = ParamValue::Bool(true);
    frame(&host, &e, &mut px);
    assert_eq!(px[..4], [0.5, 0.25, 0.75, 0.25]);
}
