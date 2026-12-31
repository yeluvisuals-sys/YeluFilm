use std::sync::Mutex;

use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use super::*;

/// A plug-in with a gain from silence to +12 dB and a switch that swaps left and right. It delays
/// nothing and is both halves in one object.
#[derive(Default)]
struct TestGain {
    gain: Mutex<f64>,
    swap: Mutex<bool>,
    /// Turns the sound upside down. No setting: only its window has it, and its state.
    upside_down: Mutex<bool>,
}

thread_local! {
    /// Who hears of edits in the window of the plug-in that was made last.
    static HEARS: std::cell::RefCell<Option<ComPtr<IComponentHandler>>> = const { std::cell::RefCell::new(None) };
}

const UPSIDE_DOWN: ParamID = 99;
const ID: TUID = vst3::uid(1, 2, 3, 4);

impl Class for TestGain {
    type Interfaces = (IComponent, IAudioProcessor, IEditController);
}

fn put(text: &str, to: &mut [TChar]) {
    to.iter_mut().zip(text.encode_utf16().chain([0])).for_each(|(t, c)| *t = c);
}

impl IPluginBaseTrait for TestGain {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        *self.gain.lock().unwrap() = 0.75;
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for TestGain {
    unsafe fn getControllerClassId(&self, _id: *mut TUID) -> tresult {
        kNotImplemented
    }
    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }
    unsafe fn getBusCount(&self, _kind: MediaType, _dir: BusDirection) -> int32 {
        1
    }
    unsafe fn getBusInfo(&self, _kind: MediaType, _dir: BusDirection, _index: int32, _bus: *mut BusInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn getRoutingInfo(&self, _from: *mut RoutingInfo, _to: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(&self, _kind: MediaType, _dir: BusDirection, _index: int32, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setActive(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        let (mut bytes, mut n) = ([0u8; 9], 0);
        // SAFETY: the host's stream, and locals.
        unsafe { ComRef::from_raw(state).unwrap().read(bytes.as_mut_ptr().cast(), 9, &mut n) };
        assert_eq!(n, 9);
        *self.gain.lock().unwrap() = f64::from_le_bytes(bytes[..8].try_into().unwrap());
        *self.upside_down.lock().unwrap() = bytes[8] == 1;
        kResultOk
    }
    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let mut bytes = self.gain.lock().unwrap().to_le_bytes().to_vec();
        bytes.push(u8::from(*self.upside_down.lock().unwrap()));
        // SAFETY: the host's stream, and a local.
        unsafe { ComRef::from_raw(state).unwrap().write(bytes.as_mut_ptr().cast(), 9, std::ptr::null_mut()) }
    }
}

impl IAudioProcessorTrait for TestGain {
    unsafe fn setBusArrangements(&self, _i: *mut SpeakerArrangement, _n: int32, _o: *mut SpeakerArrangement, _m: int32) -> tresult {
        kResultFalse
    }
    unsafe fn getBusArrangement(&self, _dir: BusDirection, _index: int32, arr: *mut SpeakerArrangement) -> tresult {
        // SAFETY: the host's result.
        unsafe { *arr = SpeakerArr::kStereo };
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, _size: int32) -> tresult {
        kResultOk
    }
    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }
    unsafe fn setupProcessing(&self, _setup: *mut ProcessSetup) -> tresult {
        kResultOk
    }
    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: what the host promises for a block.
        unsafe {
            let data = &*data;
            if let Some(changes) = ComRef::from_raw(data.inputParameterChanges) {
                for i in 0..changes.getParameterCount() {
                    let queue = ComRef::from_raw(changes.getParameterData(i)).unwrap();
                    let (mut at, mut value) = (0, 0.0);
                    queue.getPoint(queue.getPointCount() - 1, &mut at, &mut value);
                    match queue.getParameterId() {
                        7 => *self.gain.lock().unwrap() = value,
                        _ => *self.swap.lock().unwrap() = value > 0.5,
                    }
                }
            }
            let gain = decibels(*self.gain.lock().unwrap()).map_or(0.0, |d| 10f64.powf(d / 20.0)) as f32;
            let gain = if *self.upside_down.lock().unwrap() { -gain } else { gain };
            let swap = *self.swap.lock().unwrap();
            let (from, to) = ((*data.inputs).__field0.channelBuffers32, (*data.outputs).__field0.channelBuffers32);
            for c in 0..2 {
                for i in 0..data.numSamples as usize {
                    *(*to.add(c)).add(i) = *(*from.add(if swap { 1 - c } else { c })).add(i) * gain;
                }
            }
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

/// -36 dB to +12 dB, and silence at the very bottom.
fn decibels(at: f64) -> Option<f64> {
    (at > 0.0).then_some(at * 48.0 - 36.0)
}

impl IEditControllerTrait for TestGain {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getParameterCount(&self) -> int32 {
        3
    }
    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        use ParameterInfo_::ParameterFlags_::*;
        // SAFETY: the host's result.
        let info = unsafe { &mut *info };
        let (id, name, steps, flags) = [(7, "Gain", 0, kCanAutomate), (8, "Swap", 1, kCanAutomate), (9, "Meter", 0, kIsReadOnly)][index as usize];
        info.id = id;
        put(name, &mut info.title);
        info.stepCount = steps;
        info.flags = flags;
        kResultOk
    }
    unsafe fn getParamStringByValue(&self, id: ParamID, value: f64, string: *mut String128) -> tresult {
        let text = match id {
            7 => decibels(value).map_or("-inf dB".into(), |d| format!("{d:.2} dB")),
            _ => if value > 0.5 { "On" } else { "Off" }.into(),
        };
        // SAFETY: the host's result.
        put(&text, unsafe { &mut *string });
        kResultOk
    }
    unsafe fn getParamValueByString(&self, _id: ParamID, _string: *mut TChar, _value: *mut f64) -> tresult {
        kNotImplemented
    }
    unsafe fn normalizedParamToPlain(&self, _id: ParamID, value: f64) -> f64 {
        value
    }
    unsafe fn plainParamToNormalized(&self, _id: ParamID, value: f64) -> f64 {
        value
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        if id == 7 { *self.gain.lock().unwrap() } else { 0.0 }
    }
    unsafe fn setParamNormalized(&self, id: ParamID, value: f64) -> tresult {
        if id == UPSIDE_DOWN {
            *self.upside_down.lock().unwrap() = value > 0.5;
        }
        kResultOk
    }
    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: null or the host's object, which counts its users.
        HEARS.set(unsafe { ComRef::from_raw(handler) }.map(|h| h.to_com_ptr()));
        kResultOk
    }
    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        #[cfg(windows)]
        return ComWrapper::new(view::TestView::default()).to_com_ptr::<IPlugView>().unwrap().into_raw();
        #[cfg(not(windows))]
        std::ptr::null_mut()
    }
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, _info: *mut PFactoryInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn countClasses(&self) -> int32 {
        1
    }
    unsafe fn getClassInfo(&self, _index: int32, info: *mut PClassInfo) -> tresult {
        // SAFETY: the host's result.
        let info = unsafe { &mut *info };
        info.cid = ID;
        for (field, text) in [(&mut info.category[..], "Audio Module Class"), (&mut info.name[..], "Test gain")] {
            field.iter_mut().zip(text.bytes().chain([0])).for_each(|(f, c)| *f = c as char8);
        }
        kResultOk
    }
    unsafe fn createInstance(&self, _cid: FIDString, _iid: FIDString, obj: *mut *mut std::ffi::c_void) -> tresult {
        // SAFETY: the host's result; it only asks for the component.
        unsafe { *obj = ComWrapper::new(TestGain::default()).to_com_ptr::<IComponent>().unwrap().into_raw().cast() };
        kResultOk
    }
}

unsafe extern "system" fn factory() -> *mut IPluginFactory {
    ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>().unwrap().into_raw()
}

#[test]
fn a_plug_in_is_listed_with_its_settings_and_changes_the_sound() {
    let (info, instance) = host::at_home(|| {
        let module = host::Module::of(factory).unwrap();
        let (mut good, bad) = module.describe();
        assert!(bad.is_empty(), "{bad:?}");
        let info = good.remove(0);
        let instance = module.start(&info.identifier, 48_000.0).unwrap();
        (info, instance)
    })
    .unwrap();
    let entry = Arc::new(Entry::new(info, Path::new("test")));
    let def = entry.def();
    assert_eq!((def.name, def.kind), ("Test gain", EffectKind::Audio));
    assert_eq!(def.params.iter().map(|p| p.label).collect::<Vec<_>>(), ["Gain", "Swap"], "what it only shows is no setting");
    assert!(matches!(def.params[0].kind, ParamKind::Float { unit: " dB", max: 12.0, .. }));

    let mut fx = running(&entry, instance);
    // longer than one block, so the parts have to join up
    let source: Vec<f32> = (0..BLOCK * 2 + 10).map(|i| i as f32 / 10_000.0).collect();
    let mut run = |settings: [f32; 2]| {
        fx.set_param("p7", settings[0]);
        fx.set_param("p8", settings[1]);
        let (mut l, mut r) = (source.clone(), vec![0.0; source.len()]);
        fx.process(&mut [&mut l, &mut r]);
        (l, r)
    };
    let silent = vec![0.0; source.len()];
    assert_eq!(run([0.0, 0.0]), (source.clone(), silent.clone()), "0 dB changes nothing");
    let (l, r) = run([6.0206, 1.0]);
    assert_eq!(l, silent);
    assert!(r.iter().zip(&source).all(|(a, b)| (a - b * 2.0).abs() < 1e-4), "twice as loud, on the other side");
    let lowest = entry.info.params[0].scale.clone();
    let Scale::Table(t) = lowest else { panic!("{lowest:?}") };
    assert_eq!(run([t[0] as f32, 0.0]), (silent.clone(), silent), "the bottom of the slider is silence");
}

fn running(entry: &Arc<Entry>, instance: Instance) -> Running {
    let ready = Ready::new(vec![instance], &entry.info);
    Running { entry: Arc::clone(entry), rate: 48_000, channels: 2, ready: Some(ready), changed: vec![], load: false }
}

/// All in one go on the plug-in thread, where windows are.
#[test]
fn what_its_window_changes_reaches_the_sound_and_undo_reaches_the_window() {
    let done = host::at_home(|| {
        let module = host::Module::of(factory).unwrap();
        let info = module.describe().0.remove(0);
        let start = || module.start(&info.identifier, 48_000.0).unwrap();
        let entry = Arc::new(Entry::new(info.clone(), Path::new("test")));
        let mut fx = running(&entry, start());
        let mut heard = |gain: f32, state: &str| {
            fx.set_state(state);
            fx.set_param("p7", gain);
            let (mut l, mut r) = (vec![0.5; 8], vec![0.0; 8]);
            fx.process(&mut [&mut l, &mut r]);
            l[7]
        };
        let own = entry.info.params[0].shown as f32;
        let before = heard(own, "");

        let mut window = editor::Editor::new(Arc::clone(&entry), start(), &[own, 0.0], "");
        assert_eq!(window.news(true), (vec![], None), "opening it changes nothing");
        let hears = HEARS.with_borrow(Clone::clone).unwrap();
        // SAFETY: the host's object, and a controller on its thread.
        unsafe {
            hears.performEdit(7, 0.5);
            window.instance().controller().unwrap().setParamNormalized(UPSIDE_DOWN, 1.0);
        }
        let (edits, state) = window.news(false);
        assert_eq!((edits, state), (vec![(0, -12.0)], None), "the setting at once, its state when the mouse rests");
        let state = window.news(true).1.unwrap();
        let changed = heard(-12.0, &state);
        assert!((changed + 0.5 * 10f32.powf(-0.6)).abs() < 1e-3, "quieter and upside down: {changed}");
        assert_eq!(heard(own, ""), before, "without the state it is as it was");

        window.show(Some(""), &[(0, own), (1, 0.0)]);
        assert_eq!(window.news(true), (vec![], None), "following undo is no news");
        assert_ne!(window.instance().state().unwrap(), state);
    });
    assert!(done.is_some());
}

#[test]
fn numbers_in_texts_become_a_scale() {
    let texts = |t: &[&str]| t.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    assert_eq!(host::table(&texts(&["20 Hz", "630 Hz", "1,5 kHz"])), Some((vec![20.0, 630.0, 1500.0], "Hz".into())));
    assert_eq!(host::table(&texts(&["800 ms", "1.2 s"])), Some((vec![800.0, 1200.0], "ms".into())));
    for no_scale in [&["Low", "High"][..], &["1", "3", "2"], &["5 dB", "5 dB"], &["1 dB", "2 %"]] {
        assert_eq!(host::table(&texts(no_scale)), None);
    }
}

#[cfg(windows)]
mod view {
    use std::cell::Cell;
    use std::ffi::c_void;

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowTextW, PostMessageW, WM_CLOSE};

    use super::*;

    thread_local! {
        static PARENT: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
    }

    #[derive(Default)]
    pub struct TestView;

    impl Class for TestView {
        type Interfaces = (IPlugView,);
    }

    impl IPlugViewTrait for TestView {
        unsafe fn isPlatformTypeSupported(&self, _kind: FIDString) -> tresult {
            kResultOk
        }
        unsafe fn attached(&self, parent: *mut c_void, _kind: FIDString) -> tresult {
            PARENT.set(parent);
            kResultOk
        }
        unsafe fn removed(&self) -> tresult {
            PARENT.set(std::ptr::null_mut());
            kResultOk
        }
        unsafe fn onWheel(&self, _distance: f32) -> tresult {
            kResultFalse
        }
        unsafe fn onKeyDown(&self, _key: char16, _code: int16, _modifiers: int16) -> tresult {
            kResultFalse
        }
        unsafe fn onKeyUp(&self, _key: char16, _code: int16, _modifiers: int16) -> tresult {
            kResultFalse
        }
        unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
            // SAFETY: the host's result.
            unsafe { *size = ViewRect { left: 0, top: 0, right: 420, bottom: 160 } };
            kResultOk
        }
        unsafe fn onSize(&self, _size: *mut ViewRect) -> tresult {
            kResultOk
        }
        unsafe fn onFocus(&self, _state: TBool) -> tresult {
            kResultOk
        }
        unsafe fn setFrame(&self, _frame: *mut IPlugFrame) -> tresult {
            kResultOk
        }
        unsafe fn canResize(&self) -> tresult {
            kResultFalse
        }
        unsafe fn checkSizeConstraint(&self, _size: *mut ViewRect) -> tresult {
            kResultOk
        }
    }

    /// Opened as the app does it, changed, and closed with the button in its title bar.
    #[test]
    fn a_plug_in_shows_its_window_until_it_is_closed() {
        use filmcraft_render::plugins::PluginWindow as _;
        use filmcraft_time::Tick;

        let entry = host::at_home(|| {
            let module = host::Module::of(factory).unwrap();
            host::Module::keep(Path::new("test-window"), module.clone());
            Arc::new(Entry::new(module.describe().0.remove(0), Path::new("test-window")))
        })
        .unwrap();
        filmcraft_project::effect::register_plugins(vec![entry.def()]);
        let effect = filmcraft_project::find_effect(entry.id).unwrap().instance();
        let host = Arc::new(Host::default());
        host.shelf.write().unwrap().entries.push(entry);
        let window = editor::Windows(host);
        window.open(&effect, Tick::ZERO).unwrap();
        let (title, width) = host::at_home(|| {
            let parent = HWND(PARENT.get());
            let (mut text, mut inside) = ([0; 64], Default::default());
            HEARS.with_borrow(|h| {
                // SAFETY: the window that is open on this thread, locals, and the host's object.
                unsafe {
                    let n = GetWindowTextW(parent, &mut text);
                    GetClientRect(parent, &mut inside).unwrap();
                    h.as_ref().unwrap().performEdit(7, 0.5);
                    PostMessageW(Some(parent), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
                    (String::from_utf16_lossy(&text[..n as usize]), inside.right)
                }
            })
        })
        .unwrap();
        assert_eq!((title.as_str(), width), ("Test gain", 420));
        let mut news = window.news();
        for _ in 0..200 {
            if !news.open {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            let more = window.news();
            news.edits.extend(more.edits);
            (news.open, news.state) = (more.open, more.state.or(news.state));
        }
        assert!(!news.open, "its close button closes it");
        assert_eq!(news.edits, [("p7".to_owned(), -12.0)]);
        assert!(news.state.is_some(), "the last state is kept on closing");
        assert!(host::at_home(|| PARENT.get().is_null()).unwrap(), "the plug-in was told");
    }
}
