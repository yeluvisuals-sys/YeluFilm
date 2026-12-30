//! OpenFX property sets: named, typed arrays that the host and a plug-in both read and write.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{BAD_HANDLE, BAD_INDEX, OK, Status, UNKNOWN};

/// Longest array a property may grow to: a wrong index must not exhaust memory.
const MAX_LEN: usize = 65_536;

#[derive(Clone, Debug, PartialEq)]
pub enum Prop {
    Int(Vec<c_int>),
    Double(Vec<f64>),
    Str(Vec<CString>),
    /// Addresses, only ever handed back to the plug-in that owns or was given them.
    Ptr(Vec<usize>),
}

impl Prop {
    fn len(&self) -> usize {
        match self {
            Self::Int(v) => v.len(),
            Self::Double(v) => v.len(),
            Self::Str(v) => v.len(),
            Self::Ptr(v) => v.len(),
        }
    }
}

/// Take a lock even if a panic poisoned it: the data stays plain values.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// The values of one property set, and what each was when the host made the set (`propReset`).
#[derive(Default)]
pub struct PropSet {
    map: Mutex<HashMap<String, Prop>>,
}

impl PropSet {
    pub fn set(&self, name: &str, value: Prop) {
        lock(&self.map).insert(name.to_owned(), value);
    }
    pub fn ints(&self, name: &str, v: &[c_int]) {
        self.set(name, Prop::Int(v.to_vec()));
    }
    pub fn doubles(&self, name: &str, v: &[f64]) {
        self.set(name, Prop::Double(v.to_vec()));
    }
    pub fn strs(&self, name: &str, v: &[&str]) {
        self.set(name, Prop::Str(v.iter().map(|s| cstring(s)).collect()));
    }
    pub fn ptr(&self, name: &str, v: usize) {
        self.set(name, Prop::Ptr(vec![v]));
    }

    pub fn get_ints(&self, name: &str) -> Vec<c_int> {
        match lock(&self.map).get(name) {
            Some(Prop::Int(v)) => v.clone(),
            Some(Prop::Double(v)) => v.iter().map(|d| *d as c_int).collect(),
            _ => vec![],
        }
    }
    pub fn get_doubles(&self, name: &str) -> Vec<f64> {
        match lock(&self.map).get(name) {
            Some(Prop::Double(v)) => v.clone(),
            Some(Prop::Int(v)) => v.iter().map(|i| f64::from(*i)).collect(),
            _ => vec![],
        }
    }
    pub fn get_strs(&self, name: &str) -> Vec<String> {
        match lock(&self.map).get(name) {
            Some(Prop::Str(v)) => v.iter().map(|s| s.to_string_lossy().into_owned()).collect(),
            _ => vec![],
        }
    }
    pub fn get_str(&self, name: &str) -> String {
        self.get_strs(name).into_iter().next().unwrap_or_default()
    }
    pub fn flag(&self, name: &str) -> bool {
        self.get_ints(name).first().is_some_and(|v| *v != 0)
    }
    /// Copy every value of `other` into this set.
    pub fn copy_from(&self, other: &Self) {
        let theirs = lock(&other.map).clone();
        lock(&self.map).extend(theirs);
    }
}

/// The set behind a handle the plug-in passed back.
///
/// # Safety
/// A non-null `h` must be a handle the host gave out for a [`PropSet`] that is still alive.
unsafe fn set_of<'a>(h: *mut c_void) -> Option<&'a PropSet> {
    // SAFETY: the caller's contract; the set is only used through shared references.
    unsafe { h.cast::<PropSet>().as_ref() }
}

/// # Safety
/// A non-null `p` must point at a NUL-terminated string.
pub unsafe fn text<'a>(p: *const c_char) -> Option<std::borrow::Cow<'a, str>> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    Some(unsafe { CStr::from_ptr(p) }.to_string_lossy())
}

/// Write `values` from `index` on, growing or retyping the property.
fn store<T: Clone>(set: &PropSet, name: &str, index: c_int, values: Vec<T>, blank: T, wrap: fn(Vec<T>) -> Prop, open: fn(&Prop) -> Option<&Vec<T>>) -> Status {
    let Ok(index) = usize::try_from(index) else { return BAD_INDEX };
    if index + values.len() > MAX_LEN {
        return BAD_INDEX;
    }
    let mut map = lock(&set.map);
    let mut now = map.get(name).and_then(open).cloned().unwrap_or_default();
    if now.len() < index + values.len() {
        now.resize(index + values.len(), blank);
    }
    for (slot, v) in now.iter_mut().skip(index).zip(values) {
        *slot = v;
    }
    map.insert(name.to_owned(), wrap(now));
    OK
}

macro_rules! accessors {
    ($set:ident, $set_n:ident, $get:ident, $get_n:ident, $c:ty, $blank:expr, $variant:ident, $to:expr, $from:expr) => {
        unsafe extern "C" fn $set(h: *mut c_void, name: *const c_char, index: c_int, value: $c) -> Status {
            // SAFETY: the plug-in passes a live handle and a C string, as the suite requires.
            let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
            #[allow(clippy::redundant_closure_call)]
            store(set, &name, index, vec![($to)(value)], $blank, Prop::$variant, |p| if let Prop::$variant(v) = p { Some(v) } else { None })
        }
        unsafe extern "C" fn $set_n(h: *mut c_void, name: *const c_char, count: c_int, value: *const $c) -> Status {
            // SAFETY: as in the single-value setter.
            let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
            let Ok(count) = usize::try_from(count) else { return BAD_INDEX };
            if value.is_null() || count > MAX_LEN {
                return BAD_INDEX;
            }
            // SAFETY: the suite requires `value` to hold `count` values.
            #[allow(clippy::redundant_closure_call)]
            let values = (0..count).map(|i| ($to)(unsafe { value.add(i).read() })).collect::<Vec<_>>();
            set.set(&name, Prop::$variant(values));
            OK
        }
        unsafe extern "C" fn $get(h: *mut c_void, name: *const c_char, index: c_int, out: *mut $c) -> Status {
            // SAFETY: as in the setter.
            let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
            let Ok(index) = usize::try_from(index) else { return BAD_INDEX };
            let map = lock(&set.map);
            let Some(prop) = map.get(&*name) else { return UNKNOWN };
            #[allow(clippy::redundant_closure_call)]
            let Some(v) = ($from)(prop, index) else { return if index >= prop.len() { BAD_INDEX } else { UNKNOWN } };
            if !out.is_null() {
                // SAFETY: `out` is the plug-in's variable of the suite's type.
                unsafe { out.write(v) };
            }
            OK
        }
        unsafe extern "C" fn $get_n(h: *mut c_void, name: *const c_char, count: c_int, out: *mut $c) -> Status {
            for i in 0..count {
                // SAFETY: `out` holds `count` values, so `out + i` is in bounds (null stays null).
                let slot = if out.is_null() { out } else { unsafe { out.add(i as usize) } };
                // SAFETY: the same handle and name the plug-in passed.
                let status = unsafe { $get(h, name, i, slot) };
                if status != OK {
                    return status;
                }
            }
            OK
        }
    };
}

accessors!(set_ptr, set_ptr_n, get_ptr, get_ptr_n, *mut c_void, 0usize, Ptr, |p: *mut c_void| p.expose_provenance(), |p: &Prop, i: usize| match p {
    Prop::Ptr(v) => v.get(i).map(|a| std::ptr::with_exposed_provenance_mut::<c_void>(*a)),
    _ => None,
});
accessors!(set_double, set_double_n, get_double, get_double_n, f64, 0.0, Double, |v: f64| v, |p: &Prop, i: usize| match p {
    Prop::Double(v) => v.get(i).copied(),
    Prop::Int(v) => v.get(i).map(|n| f64::from(*n)),
    _ => None,
});
accessors!(set_int, set_int_n, get_int, get_int_n, c_int, 0, Int, |v: c_int| v, |p: &Prop, i: usize| match p {
    Prop::Int(v) => v.get(i).copied(),
    Prop::Double(v) => v.get(i).map(|n| *n as c_int),
    _ => None,
});
accessors!(
    set_str,
    set_str_n,
    get_str,
    get_str_n,
    *mut c_char,
    CString::default(),
    Str,
    // SAFETY: a string property's value is a NUL-terminated string (or null, kept as empty).
    |p: *mut c_char| if p.is_null() { CString::default() } else { unsafe { CStr::from_ptr(p) }.to_owned() },
    // The pointer is into the CString's own heap block, valid until the property is set again.
    |p: &Prop, i: usize| match p {
        Prop::Str(v) => v.get(i).map(|s| s.as_ptr().cast_mut()),
        _ => None,
    }
);

unsafe extern "C" fn reset(h: *mut c_void, name: *const c_char) -> Status {
    // SAFETY: the plug-in passes a live handle and a C string.
    let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
    if lock(&set.map).contains_key(&*name) { OK } else { UNKNOWN }
}

unsafe extern "C" fn dimension(h: *mut c_void, name: *const c_char, out: *mut c_int) -> Status {
    // SAFETY: the plug-in passes a live handle and a C string.
    let (Some(set), Some(name)) = (unsafe { set_of(h) }, unsafe { text(name) }) else { return BAD_HANDLE };
    let map = lock(&set.map);
    let Some(prop) = map.get(&*name) else { return UNKNOWN };
    if !out.is_null() {
        // SAFETY: `out` is the plug-in's int.
        unsafe { out.write(prop.len() as c_int) };
    }
    OK
}

type Set<T> = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, T) -> Status;

/// `OfxPropertySuiteV1`, in the header's order.
#[repr(C)]
pub struct PropertySuite {
    pub set_ptr: Set<*mut c_void>,
    pub set_str: Set<*mut c_char>,
    pub set_double: Set<f64>,
    pub set_int: Set<c_int>,
    pub set_ptr_n: Set<*const *mut c_void>,
    pub set_str_n: Set<*const *mut c_char>,
    pub set_double_n: Set<*const f64>,
    pub set_int_n: Set<*const c_int>,
    pub get_ptr: Set<*mut *mut c_void>,
    pub get_str: Set<*mut *mut c_char>,
    pub get_double: Set<*mut f64>,
    pub get_int: Set<*mut c_int>,
    pub get_ptr_n: Set<*mut *mut c_void>,
    pub get_str_n: Set<*mut *mut c_char>,
    pub get_double_n: Set<*mut f64>,
    pub get_int_n: Set<*mut c_int>,
    pub reset: unsafe extern "C" fn(*mut c_void, *const c_char) -> Status,
    pub dimension: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> Status,
}

pub static SUITE: PropertySuite = PropertySuite {
    set_ptr,
    set_str,
    set_double,
    set_int,
    set_ptr_n,
    set_str_n,
    set_double_n,
    set_int_n,
    get_ptr,
    get_str,
    get_double,
    get_int,
    get_ptr_n,
    get_str_n,
    get_double_n,
    get_int_n,
    reset,
    dimension,
};
