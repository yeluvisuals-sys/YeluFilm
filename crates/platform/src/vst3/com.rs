//! The objects a VST3 plug-in expects from its host: names, messages, settings changes, streams.

use std::collections::BTreeMap;
use std::ffi::{CString, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use vst3::Steinberg::Vst::{
    Event, IAttributeList, IAttributeList_, IAttributeList_iid, IAttributeListTrait, IComponentHandler, IComponentHandler2, IComponentHandler2Trait,
    IComponentHandlerTrait, IEventList, IEventListTrait, IHostApplication, IHostApplicationTrait, IMessage, IMessage_iid, IMessageTrait, IParamValueQueue,
    IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait, ParamID, ParamValue, String128, TChar,
};
use vst3::Steinberg::{
    FIDString, IBStream, IBStreamTrait, TBool, TUID, int32, int64, kInvalidArgument, kNoInterface, kResultFalse, kResultOk, tresult, uint32,
};
use vst3::{Class, ComWrapper, Interface};

use crate::ofx::lock;

/// Copy `text` into a fixed UTF-16 field, with a closing zero.
fn write_wide(text: &str, out: &mut [TChar]) {
    let Some(last) = out.len().checked_sub(1) else { return };
    let mut n = 0;
    for (to, from) in out[..last].iter_mut().zip(text.encode_utf16()) {
        *to = from;
        n += 1;
    }
    out[n] = 0;
}

pub fn wide(text: &[TChar]) -> String {
    let units: Vec<u16> = text.iter().take_while(|c| **c != 0).copied().collect();
    String::from_utf16_lossy(&units).trim().to_owned()
}

/// Give the caller a new object as `iid`, or say it can't be had.
///
/// # Safety
/// `obj` is null or can be written.
unsafe fn give<C, I>(object: C, obj: *mut *mut c_void) -> tresult
where
    C: Class + 'static,
    C::Interfaces: vst3::com_scrape_types::MakeHeader<C, ComWrapper<C>>,
    I: Interface,
{
    match ComWrapper::new(object).to_com_ptr::<I>() {
        Some(p) if !obj.is_null() => {
            // SAFETY: checked above; the caller owns the reference that `into_raw` gives away.
            unsafe { *obj = p.into_raw().cast() };
            kResultOk
        }
        _ => kInvalidArgument,
    }
}

/// The host itself. Also hears about edits, which only a plug-in's own window makes.
#[derive(Default)]
pub struct App {
    edits: Mutex<Vec<(ParamID, ParamValue)>>,
    changed: AtomicBool,
}

impl App {
    /// The settings changed in the plug-in's window since the last call, oldest first.
    pub fn take_edits(&self) -> Vec<(ParamID, ParamValue)> {
        std::mem::take(&mut lock(&self.edits))
    }
    /// The plug-in said that something else changed since the last call.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::Relaxed)
    }
}

impl Class for App {
    type Interfaces = (IHostApplication, IComponentHandler, IComponentHandler2);
}

impl IHostApplicationTrait for App {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: null or a field of the plug-in's.
        let Some(name) = (unsafe { name.as_mut() }) else { return kInvalidArgument };
        write_wide("YeluFilm", name);
        kResultOk
    }
    unsafe fn createInstance(&self, cid: *mut TUID, _iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        // SAFETY: null or an id of 16 bytes.
        let Some(cid) = (unsafe { cid.as_ref() }) else { return kInvalidArgument };
        if *cid == IMessage_iid {
            // SAFETY: as `give` asks.
            unsafe { give::<_, IMessage>(Message::default(), obj) }
        } else if *cid == IAttributeList_iid {
            // SAFETY: as `give` asks.
            unsafe { give::<_, IAttributeList>(Attributes::default(), obj) }
        } else {
            kNoInterface
        }
    }
}

impl IComponentHandlerTrait for App {
    unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        if value.is_finite() {
            let mut edits = lock(&self.edits);
            edits.retain(|(i, _)| *i != id);
            edits.push((id, value.clamp(0.0, 1.0)));
        }
        kResultOk
    }
    unsafe fn endEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, _flags: int32) -> tresult {
        self.changed.store(true, Ordering::Relaxed);
        kResultOk
    }
}

impl IComponentHandler2Trait for App {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if state != 0 {
            self.changed.store(true, Ordering::Relaxed);
        }
        kResultOk
    }
    unsafe fn requestOpenEditor(&self, _name: FIDString) -> tresult {
        kResultFalse
    }
    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }
    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

/// What the two halves of a plug-in send each other.
struct Message {
    id: Mutex<CString>,
    attributes: ComWrapper<Attributes>,
}

impl Default for Message {
    fn default() -> Self {
        Self { id: Mutex::default(), attributes: ComWrapper::new(Attributes::default()) }
    }
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        lock(&self.id).as_ptr()
    }
    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null() {
            // SAFETY: a C string of the caller's.
            *lock(&self.id) = unsafe { std::ffi::CStr::from_ptr(id) }.to_owned();
        }
    }
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        // Borrowed: the message keeps it.
        self.attributes.as_com_ref::<IAttributeList>().map_or(std::ptr::null_mut(), |a| a.as_ptr())
    }
}

enum Attribute {
    Int(i64),
    Float(f64),
    Text(Vec<TChar>),
    Bytes(Box<[u8]>),
}

#[derive(Default)]
struct Attributes(Mutex<BTreeMap<CString, Attribute>>);

impl Class for Attributes {
    type Interfaces = (IAttributeList,);
}

impl Attributes {
    /// # Safety
    /// `id` is null or a C string.
    unsafe fn set(&self, id: IAttributeList_::AttrID, value: Attribute) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: as above.
        lock(&self.0).insert(unsafe { std::ffi::CStr::from_ptr(id) }.to_owned(), value);
        kResultOk
    }
    /// # Safety
    /// `id` is null or a C string.
    unsafe fn get(&self, id: IAttributeList_::AttrID, read: impl FnOnce(&Attribute) -> bool) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: as above.
        let id = unsafe { std::ffi::CStr::from_ptr(id) };
        if lock(&self.0).get(id).is_some_and(read) { kResultOk } else { kResultFalse }
    }
}

/// Write `v` where the plug-in asked for it.
///
/// # Safety
/// `to` is null or can be written.
unsafe fn put<T>(to: *mut T, v: T) -> bool {
    // SAFETY: as above.
    unsafe { to.as_mut() }.map(|to| *to = v).is_some()
}

impl IAttributeListTrait for Attributes {
    unsafe fn setInt(&self, id: IAttributeList_::AttrID, value: int64) -> tresult {
        // SAFETY: the plug-in's C string.
        unsafe { self.set(id, Attribute::Int(value)) }
    }
    unsafe fn getInt(&self, id: IAttributeList_::AttrID, value: *mut int64) -> tresult {
        // SAFETY: the plug-in's C string and result.
        unsafe { self.get(id, |a| matches!(a, Attribute::Int(v) if put(value, *v))) }
    }
    unsafe fn setFloat(&self, id: IAttributeList_::AttrID, value: f64) -> tresult {
        // SAFETY: the plug-in's C string.
        unsafe { self.set(id, Attribute::Float(value)) }
    }
    unsafe fn getFloat(&self, id: IAttributeList_::AttrID, value: *mut f64) -> tresult {
        // SAFETY: the plug-in's C string and result.
        unsafe { self.get(id, |a| matches!(a, Attribute::Float(v) if put(value, *v))) }
    }
    unsafe fn setString(&self, id: IAttributeList_::AttrID, string: *const TChar) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        let mut text = vec![];
        // SAFETY: the plug-in's text ends in a zero, where this stops.
        unsafe {
            while *string.add(text.len()) != 0 {
                text.push(*string.add(text.len()));
            }
            text.push(0);
            self.set(id, Attribute::Text(text))
        }
    }
    unsafe fn getString(&self, id: IAttributeList_::AttrID, string: *mut TChar, bytes: uint32) -> tresult {
        let room = bytes as usize / size_of::<TChar>();
        if string.is_null() || room == 0 {
            return kInvalidArgument;
        }
        let read = |a: &Attribute| {
            let Attribute::Text(text) = a else { return false };
            let n = text.len().min(room);
            // SAFETY: `string` has room for `room` units, and `text` holds `n`.
            unsafe {
                std::ptr::copy_nonoverlapping(text.as_ptr(), string, n);
                *string.add(n - 1) = 0;
            }
            true
        };
        // SAFETY: the plug-in's C string.
        unsafe { self.get(id, read) }
    }
    unsafe fn setBinary(&self, id: IAttributeList_::AttrID, data: *const c_void, bytes: uint32) -> tresult {
        if data.is_null() && bytes != 0 {
            return kInvalidArgument;
        }
        // SAFETY: `data` holds `bytes` bytes.
        let copy = if bytes == 0 { Box::default() } else { unsafe { std::slice::from_raw_parts(data.cast::<u8>(), bytes as usize) }.into() };
        // SAFETY: the plug-in's C string.
        unsafe { self.set(id, Attribute::Bytes(copy)) }
    }
    unsafe fn getBinary(&self, id: IAttributeList_::AttrID, data: *mut *const c_void, bytes: *mut uint32) -> tresult {
        // SAFETY: the plug-in's C string and results; the bytes stay until the attribute is set again.
        unsafe { self.get(id, |a| matches!(a, Attribute::Bytes(b) if put(data, b.as_ptr().cast()) && put(bytes, b.len() as u32))) }
    }
}

/// A plug-in's state, in memory.
#[derive(Default)]
pub struct Stream(Mutex<(Vec<u8>, usize)>);

impl Class for Stream {
    type Interfaces = (IBStream,);
}

impl Stream {
    pub fn of(data: Vec<u8>) -> Self {
        Self(Mutex::new((data, 0)))
    }
    pub fn take_bytes(&self) -> Vec<u8> {
        std::mem::take(&mut lock(&self.0).0)
    }
    pub fn rewind(&self) {
        lock(&self.0).1 = 0;
    }
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, bytes: int32, done: *mut int32) -> tresult {
        let mut s = lock(&self.0);
        let (data, at) = &mut *s;
        let n = data.len().saturating_sub(*at).min(bytes.max(0) as usize);
        if buffer.is_null() && n > 0 {
            return kInvalidArgument;
        }
        if n > 0 {
            // SAFETY: `buffer` has room for `bytes`, and the data has `n` left.
            unsafe { std::ptr::copy_nonoverlapping(data.as_ptr().add(*at), buffer.cast(), n) };
        }
        *at += n;
        // SAFETY: null or the plug-in's result.
        unsafe { put(done, n as i32) };
        kResultOk
    }
    unsafe fn write(&self, buffer: *mut c_void, bytes: int32, done: *mut int32) -> tresult {
        let n = bytes.max(0) as usize;
        if buffer.is_null() && n > 0 {
            return kInvalidArgument;
        }
        let mut s = lock(&self.0);
        let (data, at) = &mut *s;
        if n > 0 {
            if data.len() < *at + n {
                data.resize(*at + n, 0);
            }
            // SAFETY: `buffer` holds `bytes` bytes, and the data was made long enough.
            unsafe { std::ptr::copy_nonoverlapping(buffer.cast(), data.as_mut_ptr().add(*at), n) };
        }
        *at += n;
        // SAFETY: null or the plug-in's result.
        unsafe { put(done, n as i32) };
        kResultOk
    }
    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let mut s = lock(&self.0);
        let from = match mode {
            0 => 0,
            1 => s.1 as i64,
            2 => s.0.len() as i64,
            _ => return kInvalidArgument,
        };
        // Never past the end by more than a plug-in's state could be.
        s.1 = from.saturating_add(pos).clamp(0, 1 << 30) as usize;
        // SAFETY: null or the plug-in's result.
        unsafe { put(result, s.1 as i64) };
        kResultOk
    }
    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        // SAFETY: null or the plug-in's result.
        if unsafe { put(pos, lock(&self.0).1 as i64) } { kResultOk } else { kInvalidArgument }
    }
}

/// One setting's new value for a block.
#[derive(Default)]
struct Queue(Mutex<(ParamID, ParamValue)>);

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        lock(&self.0).0
    }
    unsafe fn getPointCount(&self) -> int32 {
        1
    }
    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        // SAFETY: the plug-in's results.
        if index == 0 && unsafe { put(offset, 0) && put(value, lock(&self.0).1) } { kResultOk } else { kInvalidArgument }
    }
    unsafe fn addPoint(&self, _offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        lock(&self.0).1 = value;
        // SAFETY: null or the plug-in's result.
        unsafe { put(index, 0) };
        kResultOk
    }
}

/// The settings that change in a block. The queues are kept for the next one.
#[derive(Default)]
pub struct Changes(Mutex<(Vec<ComWrapper<Queue>>, usize)>);

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl Changes {
    pub fn clear(&self) {
        lock(&self.0).1 = 0;
    }
    pub fn push(&self, id: ParamID, value: ParamValue) -> (*mut IParamValueQueue, usize) {
        let mut s = lock(&self.0);
        let (queues, used) = &mut *s;
        if *used == queues.len() {
            queues.push(ComWrapper::new(Queue::default()));
        }
        let queue = &queues[*used];
        *lock(&queue.0) = (id, value);
        *used += 1;
        (queue.as_com_ref::<IParamValueQueue>().map_or(std::ptr::null_mut(), |q| q.as_ptr()), *used - 1)
    }
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        lock(&self.0).1 as i32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        let s = lock(&self.0);
        let queue = usize::try_from(index).ok().filter(|i| *i < s.1).and_then(|i| s.0.get(i));
        queue.and_then(|q| q.as_com_ref::<IParamValueQueue>()).map_or(std::ptr::null_mut(), |q| q.as_ptr())
    }
    unsafe fn addParameterData(&self, id: *const ParamID, index: *mut int32) -> *mut IParamValueQueue {
        // SAFETY: null or the plug-in's id.
        let Some(id) = (unsafe { id.as_ref() }) else { return std::ptr::null_mut() };
        let (queue, at) = self.push(*id, 0.0);
        // SAFETY: null or the plug-in's result.
        unsafe { put(index, at as i32) };
        queue
    }
}

/// No notes: YeluFilm has none to send.
pub struct NoEvents;

impl Class for NoEvents {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for NoEvents {
    unsafe fn getEventCount(&self) -> int32 {
        0
    }
    unsafe fn getEvent(&self, _index: int32, _e: *mut Event) -> tresult {
        kInvalidArgument
    }
    unsafe fn addEvent(&self, _e: *mut Event) -> tresult {
        kResultOk
    }
}
