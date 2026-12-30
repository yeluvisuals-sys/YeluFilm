//! The OpenFX parameter suite: what a plug-in declares, and the values it reads while it renders.

use std::ffi::{CString, VaList, c_char, c_double, c_int, c_uint, c_void};
use std::sync::Mutex;

use super::props::{PropSet, cstring, lock, text};
use super::{BAD_HANDLE, EXISTS, OK, Status, UNKNOWN, UNSUPPORTED};

/// One parameter: its declaration in `props`, its value now in `value`.
pub struct Param {
    pub name: String,
    pub kind: String,
    pub props: PropSet,
    pub value: Mutex<Value>,
}

#[derive(Clone, Default)]
pub struct Value {
    pub numbers: Vec<f64>,
    pub text: CString,
}

/// How a parameter's value travels through the variable arguments.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Ints(usize),
    Doubles(usize),
    Text,
    None,
}

fn shape(kind: &str) -> Shape {
    match kind {
        "OfxParamTypeInteger" | "OfxParamTypeBoolean" | "OfxParamTypeChoice" => Shape::Ints(1),
        "OfxParamTypeInteger2D" => Shape::Ints(2),
        "OfxParamTypeInteger3D" => Shape::Ints(3),
        "OfxParamTypeDouble" => Shape::Doubles(1),
        "OfxParamTypeDouble2D" => Shape::Doubles(2),
        "OfxParamTypeDouble3D" | "OfxParamTypeRGB" => Shape::Doubles(3),
        "OfxParamTypeRGBA" => Shape::Doubles(4),
        "OfxParamTypeString" | "OfxParamTypeCustom" | "OfxParamTypeStrChoice" => Shape::Text,
        _ => Shape::None,
    }
}

/// How many numbers a parameter of this kind holds.
pub fn count(kind: &str) -> usize {
    match shape(kind) {
        Shape::Ints(n) | Shape::Doubles(n) => n,
        Shape::Text | Shape::None => 0,
    }
}

impl Param {
    fn new(kind: &str, name: &str) -> Option<Self> {
        let known = shape(kind) != Shape::None || matches!(kind, "OfxParamTypeGroup" | "OfxParamTypePage" | "OfxParamTypePushButton");
        if !known {
            return None;
        }
        let p = PropSet::default();
        p.strs("OfxPropType", &["OfxTypeParameter"]);
        p.strs("OfxPropName", &[name]);
        for label in ["OfxPropLabel", "OfxPropShortLabel", "OfxPropLongLabel", "OfxParamPropScriptName"] {
            p.strs(label, &[name]);
        }
        p.strs("OfxParamPropType", &[kind]);
        p.strs("OfxParamPropHint", &[""]);
        p.strs("OfxParamPropParent", &[""]);
        p.ints("OfxParamPropSecret", &[0]);
        for on in ["OfxParamPropEnabled", "OfxParamPropCanUndo", "OfxParamPropPersistant", "OfxParamPropEvaluateOnChange", "OfxParamPropGroupOpen"] {
            p.ints(on, &[1]);
        }
        p.ints("OfxParamPropAnimates", &[1]);
        for off in ["OfxParamPropIsAnimating", "OfxParamPropIsAutoKeying", "OfxParamPropPluginMayWrite"] {
            p.ints(off, &[0]);
        }
        p.strs("OfxParamPropCacheInvalidation", &["OfxParamInvalidateValueChange"]);
        match shape(kind) {
            Shape::Ints(n) => {
                p.ints("OfxParamPropDefault", &vec![0; n]);
                for (name, v) in [
                    ("OfxParamPropMin", c_int::MIN),
                    ("OfxParamPropMax", c_int::MAX),
                    ("OfxParamPropDisplayMin", c_int::MIN),
                    ("OfxParamPropDisplayMax", c_int::MAX),
                ] {
                    p.ints(name, &vec![v; n]);
                }
            }
            Shape::Doubles(n) => {
                p.doubles("OfxParamPropDefault", &vec![0.0; n]);
                for (name, v) in
                    [("OfxParamPropMin", -f64::MAX), ("OfxParamPropMax", f64::MAX), ("OfxParamPropDisplayMin", -f64::MAX), ("OfxParamPropDisplayMax", f64::MAX)]
                {
                    p.doubles(name, &vec![v; n]);
                }
                p.doubles("OfxParamPropIncrement", &[1.0]);
                p.ints("OfxParamPropDigits", &[2]);
                p.strs("OfxParamPropDoubleType", &["OfxParamDoubleTypePlain"]);
                p.strs("OfxParamPropDefaultCoordinateSystem", &["OfxParamCoordinatesCanonical"]);
                p.ints("OfxParamPropShowTimeMarker", &[0]);
            }
            Shape::Text => {
                p.strs("OfxParamPropDefault", &[""]);
                p.strs("OfxParamPropStringMode", &["OfxParamStringIsSingleLine"]);
                p.ints("OfxParamPropStringFilePathExists", &[1]);
            }
            Shape::None => {}
        }
        Some(Self { name: name.to_owned(), kind: kind.to_owned(), props: p, value: Mutex::default() })
    }

    /// The declared default as a value.
    pub fn default_value(&self) -> Value {
        Value { numbers: self.props.get_doubles("OfxParamPropDefault"), text: cstring(&self.props.get_str("OfxParamPropDefault")) }
    }

    /// Write the value into the variables the plug-in passed.
    ///
    /// # Safety
    /// `out` must hold one pointer per component, of the type [`shape`] says.
    unsafe fn read_into(&self, mut out: VaList<'_>) -> Status {
        let value = lock(&self.value);
        let at = |i: usize| value.numbers.get(i).copied().unwrap_or(0.0);
        match shape(&self.kind) {
            Shape::Ints(n) => {
                for i in 0..n {
                    // SAFETY: the parameter suite requires an `int *` per component.
                    unsafe {
                        let p = out.next_arg::<*mut c_int>();
                        if !p.is_null() {
                            p.write(at(i).round() as c_int);
                        }
                    }
                }
            }
            Shape::Doubles(n) => {
                for i in 0..n {
                    // SAFETY: the parameter suite requires a `double *` per component.
                    unsafe {
                        let p = out.next_arg::<*mut c_double>();
                        if !p.is_null() {
                            p.write(at(i));
                        }
                    }
                }
            }
            // SAFETY: the parameter suite requires a `char **`; the text lives until it is set again.
            Shape::Text => unsafe {
                let p = out.next_arg::<*mut *const c_char>();
                if !p.is_null() {
                    p.write(value.text.as_ptr());
                }
            },
            Shape::None => return UNSUPPORTED,
        }
        OK
    }

    /// Take a new value from the plug-in.
    ///
    /// # Safety
    /// `from` must hold one value per component, of the type [`shape`] says.
    unsafe fn write_from(&self, mut from: VaList<'_>) -> Status {
        let mut value = lock(&self.value);
        match shape(&self.kind) {
            // SAFETY: the parameter suite requires an `int` per component.
            Shape::Ints(n) => value.numbers = (0..n).map(|_| f64::from(unsafe { from.next_arg::<c_int>() })).collect(),
            // SAFETY: the parameter suite requires a `double` per component.
            Shape::Doubles(n) => value.numbers = (0..n).map(|_| unsafe { from.next_arg::<c_double>() }).collect(),
            // SAFETY: the parameter suite requires a C string.
            Shape::Text => value.text = unsafe { text(from.next_arg::<*const c_char>()) }.map(|s| cstring(&s)).unwrap_or_default(),
            Shape::None => return UNSUPPORTED,
        }
        OK
    }
}

/// A plug-in's parameters, in the order it declared them. Boxed: their addresses are the handles.
#[derive(Default)]
pub struct ParamSet {
    pub props: PropSet,
    #[allow(clippy::vec_box)]
    pub params: Mutex<Vec<Box<Param>>>,
}

impl ParamSet {
    /// The parameters of an instance of the effect `declared` describes, at their defaults.
    pub fn instance_of(declared: &Self) -> Self {
        let out = Self::default();
        out.props.copy_from(&declared.props);
        for d in lock(&declared.params).iter() {
            let props = PropSet::default();
            props.copy_from(&d.props);
            props.strs("OfxPropType", &["OfxTypeParameterInstance"]);
            lock(&out.params).push(Box::new(Param { name: d.name.clone(), kind: d.kind.clone(), props, value: Mutex::new(d.default_value()) }));
        }
        out
    }

    pub fn set(&self, name: &str, value: Value) {
        if let Some(p) = lock(&self.params).iter().find(|p| p.name == name) {
            *lock(&p.value) = value;
        }
    }
}

/// # Safety
/// A non-null `h` must be a parameter set handle of a live effect.
unsafe fn set_of<'a>(h: *mut c_void) -> Option<&'a ParamSet> {
    // SAFETY: the caller's contract.
    unsafe { h.cast::<ParamSet>().as_ref() }
}

/// # Safety
/// A non-null `h` must be a parameter handle of a live effect.
unsafe fn param_of<'a>(h: *mut c_void) -> Option<&'a Param> {
    // SAFETY: the caller's contract.
    unsafe { h.cast::<Param>().as_ref() }
}

/// # Safety
/// `out` must be null or the plug-in's variable for a handle.
unsafe fn give<T>(out: *mut *mut c_void, what: &T) {
    if !out.is_null() {
        // SAFETY: the caller's contract; plug-ins only pass the handle back.
        unsafe { out.write(std::ptr::from_ref(what).cast_mut().cast()) };
    }
}

unsafe extern "C" fn define(h: *mut c_void, kind: *const c_char, name: *const c_char, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes its parameter set and two C strings.
    let (Some(set), Some(kind), Some(name)) = (unsafe { set_of(h) }, unsafe { text(kind) }, unsafe { text(name) }) else { return BAD_HANDLE };
    let mut params = lock(&set.params);
    if params.iter().any(|p| p.name == name) {
        return EXISTS;
    }
    let Some(param) = Param::new(&kind, &name) else { return UNSUPPORTED };
    let param = Box::new(param);
    // SAFETY: `out` receives a property set handle; the box keeps its address.
    unsafe { give(out, &param.props) };
    params.push(param);
    OK
}

unsafe extern "C" fn get_handle(h: *mut c_void, name: *const c_char, out: *mut *mut c_void, props: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes its parameter set and a C string.
    let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
    let params = lock(&set.params);
    let Some(p) = params.iter().find(|p| p.name == name) else { return UNKNOWN };
    // SAFETY: both receive handles to boxed values that live as long as the effect.
    unsafe {
        give(out, &**p);
        give(props, &p.props);
    }
    OK
}

unsafe extern "C" fn set_props(h: *mut c_void, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes its parameter set.
    let Some(set) = (unsafe { set_of(h) }) else { return BAD_HANDLE };
    // SAFETY: `out` receives a property set handle.
    unsafe { give(out, &set.props) };
    OK
}

unsafe extern "C" fn param_props(h: *mut c_void, out: *mut *mut c_void) -> Status {
    // SAFETY: the plug-in passes a parameter handle.
    let Some(p) = (unsafe { param_of(h) }) else { return BAD_HANDLE };
    // SAFETY: `out` receives a property set handle.
    unsafe { give(out, &p.props) };
    OK
}

unsafe extern "C" fn get_value(h: *mut c_void, args: ...) -> Status {
    // SAFETY: the plug-in passes a parameter handle and variables of that parameter's type.
    unsafe { param_of(h).map_or(BAD_HANDLE, |p| p.read_into(args)) }
}

/// YeluFilm evaluates its keyframes before it calls the plug-in, so every time reads the value now.
unsafe extern "C" fn get_value_at(h: *mut c_void, _time: f64, args: ...) -> Status {
    // SAFETY: as `get_value`.
    unsafe { param_of(h).map_or(BAD_HANDLE, |p| p.read_into(args)) }
}

unsafe extern "C" fn no_derivative(_h: *mut c_void, _time: f64, _args: ...) -> Status {
    UNSUPPORTED
}

unsafe extern "C" fn no_integral(_h: *mut c_void, _from: f64, _to: f64, _args: ...) -> Status {
    UNSUPPORTED
}

unsafe extern "C" fn set_value(h: *mut c_void, args: ...) -> Status {
    // SAFETY: the plug-in passes a parameter handle and values of that parameter's type.
    unsafe { param_of(h).map_or(BAD_HANDLE, |p| p.write_from(args)) }
}

unsafe extern "C" fn set_value_at(h: *mut c_void, _time: f64, args: ...) -> Status {
    // SAFETY: as `set_value`.
    unsafe { param_of(h).map_or(BAD_HANDLE, |p| p.write_from(args)) }
}

unsafe extern "C" fn key_count(_h: *mut c_void, out: *mut c_uint) -> Status {
    if !out.is_null() {
        // SAFETY: `out` is the plug-in's unsigned int.
        unsafe { out.write(0) };
    }
    OK
}

unsafe extern "C" fn key_time(_h: *mut c_void, _nth: c_uint, _out: *mut f64) -> Status {
    super::BAD_INDEX
}

unsafe extern "C" fn key_index(_h: *mut c_void, _time: f64, _direction: c_int, _out: *mut c_int) -> Status {
    super::FAILED
}

unsafe extern "C" fn delete_key(_h: *mut c_void, _time: f64) -> Status {
    super::BAD_INDEX
}

unsafe extern "C" fn delete_keys(_h: *mut c_void) -> Status {
    OK
}

unsafe extern "C" fn copy(to: *mut c_void, from: *mut c_void, _offset: f64, _range: *const c_void) -> Status {
    // SAFETY: the plug-in passes two parameter handles.
    let (Some(to), Some(from)) = (unsafe { param_of(to) }, unsafe { param_of(from) }) else { return BAD_HANDLE };
    let value = lock(&from.value).clone();
    *lock(&to.value) = value;
    OK
}

unsafe extern "C" fn edit_begin(_h: *mut c_void, _name: *const c_char) -> Status {
    OK
}

unsafe extern "C" fn edit_end(_h: *mut c_void) -> Status {
    OK
}

type Handle = *mut c_void;

/// `OfxParameterSuiteV1`, in the header's order.
#[repr(C)]
pub struct ParameterSuite {
    pub define: unsafe extern "C" fn(Handle, *const c_char, *const c_char, *mut Handle) -> Status,
    pub get_handle: unsafe extern "C" fn(Handle, *const c_char, *mut Handle, *mut Handle) -> Status,
    pub set_props: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub param_props: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub get_value: unsafe extern "C" fn(Handle, ...) -> Status,
    pub get_value_at: unsafe extern "C" fn(Handle, f64, ...) -> Status,
    pub derivative: unsafe extern "C" fn(Handle, f64, ...) -> Status,
    pub integral: unsafe extern "C" fn(Handle, f64, f64, ...) -> Status,
    pub set_value: unsafe extern "C" fn(Handle, ...) -> Status,
    pub set_value_at: unsafe extern "C" fn(Handle, f64, ...) -> Status,
    pub key_count: unsafe extern "C" fn(Handle, *mut c_uint) -> Status,
    pub key_time: unsafe extern "C" fn(Handle, c_uint, *mut f64) -> Status,
    pub key_index: unsafe extern "C" fn(Handle, f64, c_int, *mut c_int) -> Status,
    pub delete_key: unsafe extern "C" fn(Handle, f64) -> Status,
    pub delete_keys: unsafe extern "C" fn(Handle) -> Status,
    pub copy: unsafe extern "C" fn(Handle, Handle, f64, *const c_void) -> Status,
    pub edit_begin: unsafe extern "C" fn(Handle, *const c_char) -> Status,
    pub edit_end: unsafe extern "C" fn(Handle) -> Status,
}

pub static SUITE: ParameterSuite = ParameterSuite {
    define,
    get_handle,
    set_props,
    param_props,
    get_value,
    get_value_at,
    derivative: no_derivative,
    integral: no_integral,
    set_value,
    set_value_at,
    key_count,
    key_time,
    key_index,
    delete_key,
    delete_keys,
    copy,
    edit_begin,
    edit_end,
};
