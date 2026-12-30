//! The smaller OpenFX suites: memory, threads, messages, progress and the timeline.

use std::alloc::{Layout, alloc, dealloc};
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::ThreadId;

use super::props::{lock, text};
use super::{BAD_HANDLE, FAILED, MEMORY, OK, Status};

/// Room in front of each block for its size, keeping the block aligned for SIMD.
const HEADER: usize = 64;

fn layout(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(HEADER)?, HEADER).ok()
}

/// A block of `size` bytes aligned to 64, or null.
fn allocate(size: usize) -> *mut c_void {
    let Some(l) = layout(size) else { return std::ptr::null_mut() };
    // SAFETY: the layout is never empty; the size goes in the header, which the block has room for.
    unsafe {
        let base = alloc(l);
        if base.is_null() {
            return std::ptr::null_mut();
        }
        base.cast::<usize>().write(size);
        base.add(HEADER).cast()
    }
}

unsafe extern "C" fn memory_alloc(_h: *mut c_void, size: usize, out: *mut *mut c_void) -> Status {
    let p = allocate(size);
    if p.is_null() || out.is_null() {
        return MEMORY;
    }
    // SAFETY: `out` is the plug-in's pointer variable.
    unsafe { out.write(p) };
    OK
}

unsafe extern "C" fn memory_free(p: *mut c_void) -> Status {
    if p.is_null() {
        return OK;
    }
    // SAFETY: `p` came from `allocate`, so its size stands in the header before it.
    unsafe {
        let base = p.cast::<u8>().sub(HEADER);
        if let Some(l) = layout(base.cast::<usize>().read()) {
            dealloc(base, l);
        }
    }
    OK
}

#[repr(C)]
pub struct MemorySuite {
    pub alloc: unsafe extern "C" fn(*mut c_void, usize, *mut *mut c_void) -> Status,
    pub free: unsafe extern "C" fn(*mut c_void) -> Status,
}
pub static MEMORY_SUITE: MemorySuite = MemorySuite { alloc: memory_alloc, free: memory_free };

// The image effect suite's own memory calls: here a handle is the block itself.
pub unsafe extern "C" fn image_memory_alloc(_effect: *mut c_void, size: usize, out: *mut *mut c_void) -> Status {
    // SAFETY: passed on unchanged.
    unsafe { memory_alloc(std::ptr::null_mut(), size, out) }
}
pub unsafe extern "C" fn image_memory_free(h: *mut c_void) -> Status {
    // SAFETY: passed on unchanged.
    unsafe { memory_free(h) }
}
pub unsafe extern "C" fn image_memory_lock(h: *mut c_void, out: *mut *mut c_void) -> Status {
    if h.is_null() || out.is_null() {
        return BAD_HANDLE;
    }
    // SAFETY: `out` is the plug-in's pointer variable.
    unsafe { out.write(h) };
    OK
}
pub unsafe extern "C" fn image_memory_unlock(_h: *mut c_void) -> Status {
    OK
}

thread_local! {
    /// The index `multiThread` gave this thread, on a thread it started.
    static INDEX: Cell<Option<c_uint>> = const { Cell::new(None) };
}

type ThreadFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_void);

fn cpus() -> c_uint {
    std::thread::available_parallelism().map_or(1, |n| n.get() as c_uint)
}

unsafe extern "C" fn multi_thread(func: Option<ThreadFn>, threads: c_uint, arg: *mut c_void) -> Status {
    let Some(func) = func else { return FAILED };
    // The suite forbids starting threads from a started thread.
    if INDEX.get().is_some() {
        return super::EXISTS;
    }
    let n = if threads == 0 { cpus() } else { threads.min(cpus()) };
    let arg = arg.expose_provenance();
    let run = move |i: c_uint| {
        let before = INDEX.replace(Some(i));
        // SAFETY: the plug-in's thread function, with the index, count and argument it expects.
        unsafe { func(i, n, std::ptr::with_exposed_provenance_mut(arg)) };
        INDEX.set(before);
    };
    let run = &run;
    std::thread::scope(|s| {
        for i in 1..n {
            // A thread the system refuses to start does its share here instead.
            if std::thread::Builder::new().name("plug-in".into()).spawn_scoped(s, move || run(i)).is_err() {
                run(i);
            }
        }
        run(0);
    });
    OK
}

unsafe extern "C" fn cpu_count(out: *mut c_uint) -> Status {
    if out.is_null() {
        return FAILED;
    }
    // SAFETY: `out` is the plug-in's unsigned int.
    unsafe { out.write(cpus()) };
    OK
}

unsafe extern "C" fn thread_index(out: *mut c_uint) -> Status {
    if out.is_null() {
        return FAILED;
    }
    // SAFETY: `out` is the plug-in's unsigned int.
    unsafe { out.write(INDEX.get().unwrap_or(0)) };
    OK
}

unsafe extern "C" fn is_spawned() -> c_int {
    c_int::from(INDEX.get().is_some())
}

/// A lock one thread may take again while it holds it.
#[derive(Default)]
pub struct Reentrant {
    state: Mutex<(Option<ThreadId>, u32)>,
    free: Condvar,
}

impl Reentrant {
    pub fn acquire(&self) {
        let me = std::thread::current().id();
        let mut s = lock(&self.state);
        while s.0.is_some_and(|owner| owner != me) {
            s = self.free.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
        *s = (Some(me), s.1 + 1);
    }
    fn try_acquire(&self) -> bool {
        let me = std::thread::current().id();
        let mut s = lock(&self.state);
        if s.0.is_some_and(|owner| owner != me) {
            return false;
        }
        *s = (Some(me), s.1 + 1);
        true
    }
    pub fn release(&self) {
        let mut s = lock(&self.state);
        s.1 = s.1.saturating_sub(1);
        if s.1 == 0 {
            s.0 = None;
            self.free.notify_one();
        }
    }
    /// Hold the lock while `f` runs.
    pub fn with<R>(&self, f: impl FnOnce() -> R) -> R {
        struct Release<'a>(&'a Reentrant);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                self.0.release();
            }
        }
        self.acquire();
        let _held = Release(self);
        f()
    }
}

unsafe extern "C" fn mutex_create(out: *mut *mut c_void, count: c_int) -> Status {
    if out.is_null() {
        return FAILED;
    }
    let m = Box::new(Reentrant::default());
    for _ in 0..count.max(0) {
        m.acquire();
    }
    // SAFETY: `out` is the plug-in's handle variable; `mutex_destroy` takes the box back.
    unsafe { out.write(Box::into_raw(m).cast()) };
    OK
}

unsafe extern "C" fn mutex_destroy(m: *mut c_void) -> Status {
    if m.is_null() {
        return BAD_HANDLE;
    }
    // SAFETY: `m` came from `mutex_create` and the plug-in gives it up here.
    drop(unsafe { Box::from_raw(m.cast::<Reentrant>()) });
    OK
}

unsafe extern "C" fn mutex_lock(m: *mut c_void) -> Status {
    // SAFETY: `m` came from `mutex_create` and is alive.
    let Some(m) = (unsafe { m.cast::<Reentrant>().as_ref() }) else { return BAD_HANDLE };
    m.acquire();
    OK
}

unsafe extern "C" fn mutex_unlock(m: *mut c_void) -> Status {
    // SAFETY: `m` came from `mutex_create` and is alive.
    let Some(m) = (unsafe { m.cast::<Reentrant>().as_ref() }) else { return BAD_HANDLE };
    m.release();
    OK
}

unsafe extern "C" fn mutex_try(m: *mut c_void) -> Status {
    // SAFETY: `m` came from `mutex_create` and is alive.
    let Some(m) = (unsafe { m.cast::<Reentrant>().as_ref() }) else { return BAD_HANDLE };
    if m.try_acquire() { OK } else { FAILED }
}

#[repr(C)]
pub struct ThreadSuite {
    pub multi_thread: unsafe extern "C" fn(Option<ThreadFn>, c_uint, *mut c_void) -> Status,
    pub cpu_count: unsafe extern "C" fn(*mut c_uint) -> Status,
    pub thread_index: unsafe extern "C" fn(*mut c_uint) -> Status,
    pub is_spawned: unsafe extern "C" fn() -> c_int,
    pub create: unsafe extern "C" fn(*mut *mut c_void, c_int) -> Status,
    pub destroy: unsafe extern "C" fn(*mut c_void) -> Status,
    pub lock: unsafe extern "C" fn(*mut c_void) -> Status,
    pub unlock: unsafe extern "C" fn(*mut c_void) -> Status,
    pub try_lock: unsafe extern "C" fn(*mut c_void) -> Status,
}
pub static THREAD_SUITE: ThreadSuite = ThreadSuite {
    multi_thread,
    cpu_count,
    thread_index,
    is_spawned,
    create: mutex_create,
    destroy: mutex_destroy,
    lock: mutex_lock,
    unlock: mutex_unlock,
    try_lock: mutex_try,
};

/// Messages go to the log with their format text; a question gets its default answer.
unsafe extern "C" fn message(_h: *mut c_void, kind: *const c_char, _id: *const c_char, format: *const c_char, _args: ...) -> Status {
    // SAFETY: both are C strings (or null).
    let (kind, format) = unsafe { (text(kind).unwrap_or_default(), text(format).unwrap_or_default()) };
    log::warn!("plug-in message ({kind}): {format}");
    if kind == "OfxMessageQuestion" { super::REPLY_DEFAULT } else { OK }
}

unsafe extern "C" fn clear_message(_h: *mut c_void) -> Status {
    OK
}

type MessageFn = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, ...) -> Status;

/// `OfxMessageSuiteV2`; its first call is all of version 1.
#[repr(C)]
pub struct MessageSuite {
    pub message: MessageFn,
    pub persistent: MessageFn,
    pub clear: unsafe extern "C" fn(*mut c_void) -> Status,
}
pub static MESSAGE_SUITE: MessageSuite = MessageSuite { message, persistent: message, clear: clear_message };

unsafe extern "C" fn progress_start(_h: *mut c_void, _label: *const c_char) -> Status {
    OK
}
unsafe extern "C" fn progress_update(_h: *mut c_void, _progress: f64) -> Status {
    OK
}
unsafe extern "C" fn progress_end(_h: *mut c_void) -> Status {
    OK
}

#[repr(C)]
pub struct ProgressSuite {
    pub start: unsafe extern "C" fn(*mut c_void, *const c_char) -> Status,
    pub update: unsafe extern "C" fn(*mut c_void, f64) -> Status,
    pub end: unsafe extern "C" fn(*mut c_void) -> Status,
}
pub static PROGRESS_SUITE: ProgressSuite = ProgressSuite { start: progress_start, update: progress_update, end: progress_end };

unsafe extern "C" fn timeline_time(h: *mut c_void, out: *mut f64) -> Status {
    // SAFETY: the suite passes an effect instance handle.
    let Some(e) = (unsafe { super::host::effect_of(h) }) else { return BAD_HANDLE };
    if out.is_null() {
        return FAILED;
    }
    // SAFETY: `out` is the plug-in's double.
    unsafe { out.write(e.time()) };
    OK
}
unsafe extern "C" fn timeline_goto(_h: *mut c_void, _time: f64) -> Status {
    FAILED
}
unsafe extern "C" fn timeline_bounds(h: *mut c_void, first: *mut f64, last: *mut f64) -> Status {
    // SAFETY: the suite passes an effect instance handle.
    let Some(e) = (unsafe { super::host::effect_of(h) }) else { return BAD_HANDLE };
    if first.is_null() || last.is_null() {
        return FAILED;
    }
    // SAFETY: both are the plug-in's doubles.
    unsafe {
        first.write(0.0);
        last.write(e.duration());
    }
    OK
}

#[repr(C)]
pub struct TimelineSuite {
    pub time: unsafe extern "C" fn(*mut c_void, *mut f64) -> Status,
    pub goto: unsafe extern "C" fn(*mut c_void, f64) -> Status,
    pub bounds: unsafe extern "C" fn(*mut c_void, *mut f64, *mut f64) -> Status,
}
pub static TIMELINE_SUITE: TimelineSuite = TimelineSuite { time: timeline_time, goto: timeline_goto, bounds: timeline_bounds };
