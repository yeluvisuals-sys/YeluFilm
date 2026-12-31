//! A Windows window around a plug-in's own view.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::time::Duration;

use vst3::Steinberg::Vst::{IEditControllerTrait, ViewType};
use vst3::Steinberg::{
    IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport, IPlugViewContentScaleSupportTrait, IPlugViewTrait, ViewRect, kInvalidArgument,
    kPlatformTypeHWND, kResultOk, tresult,
};
use vst3::{Class, ComPtr, ComWrapper};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
    IDC_ARROW, LoadCursorW, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::super::host;
use super::Instance;

const CLASS: PCWSTR = w!("YeluFilmPlugIn");

thread_local! {
    /// The view in the window that is open now.
    static VIEW: RefCell<Option<ComPtr<IPlugView>>> = const { RefCell::new(None) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
}

/// Lets a plug-in change the size of its window.
struct Frame(HWND);

impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, view: *mut IPlugView, size: *mut ViewRect) -> tresult {
        // SAFETY: null or the plug-in's rectangle.
        let Some(size) = (unsafe { size.as_ref() }) else { return kInvalidArgument };
        fit(self.0, size);
        // SAFETY: null or the plug-in's own view, which hears its new size after the window has it.
        if let Some(view) = unsafe { vst3::ComRef::from_raw(view) } {
            // SAFETY: as above.
            unsafe { view.onSize(std::ptr::from_ref(size).cast_mut()) };
        }
        kResultOk
    }
}

/// Make the inside of the window as large as `size`.
fn fit(window: HWND, size: &ViewRect) {
    let mut r = RECT { left: 0, top: 0, right: (size.right - size.left).max(1), bottom: (size.bottom - size.top).max(1) };
    // SAFETY: this thread's window, and a local.
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32);
        if let Err(e) = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), GetDpiForWindow(window)) {
            log::debug!("plug-in window: {e}");
        }
        if let Err(e) = SetWindowPos(window, None, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) {
            log::debug!("plug-in window: {e}");
        }
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        // The plug-in thread takes it away, after it kept the last changes.
        WM_CLOSE => CLOSED.set(true),
        WM_DESTROY => CLOSED.set(true),
        WM_TIMER if w.0 == 1 => {
            host::turn(Duration::ZERO);
        }
        WM_SIZE => {
            let view = VIEW.try_with(|v| v.try_borrow().ok().and_then(|v| v.clone())).ok().flatten();
            let mut r = RECT::default();
            // SAFETY: this thread's window, and a local.
            if let Some(view) = view
                && unsafe { GetClientRect(window, &mut r) }.is_ok()
                && r.right > 0
                && r.bottom > 0
            {
                let mut size = ViewRect { left: 0, top: 0, right: r.right, bottom: r.bottom };
                // SAFETY: an attached view, on its thread.
                unsafe { view.onSize(&mut size) };
            }
        }
        // SAFETY: the message as it came.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

pub struct Window {
    window: HWND,
    view: ComPtr<IPlugView>,
    /// The plug-in may hold on to it without counting.
    _frame: ComWrapper<Frame>,
}

/// The window the person works in, when it is one of ours: the plug-in's stays in front of it.
fn owner() -> Option<HWND> {
    // SAFETY: only questions, and a local.
    unsafe {
        let front = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(front, Some(&mut process));
        (!front.is_invalid() && process == GetCurrentProcessId()).then_some(front)
    }
}

impl Window {
    /// On the plug-in thread.
    pub fn open(of: &Instance, title: &str) -> Result<Self, String> {
        let none = || "This plug-in has no window of its own.".to_owned();
        let controller = of.controller().ok_or_else(none)?;
        // SAFETY: a controller that has been initialized, on its thread; the caller owns the view.
        let view = unsafe { ComPtr::from_raw(controller.createView(ViewType::kEditor)) }.ok_or_else(none)?;
        // SAFETY: a valid view and a constant of the standard.
        if unsafe { view.isPlatformTypeSupported(kPlatformTypeHWND) } != kResultOk {
            return Err(none());
        }
        // SAFETY: as above.
        let sizable = unsafe { view.canResize() } == kResultOk;
        let mut style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        if sizable {
            style |= WS_THICKFRAME | WS_MAXIMIZEBOX;
        }
        CLOSED.set(false);
        // SAFETY: the standard way to make a window; the class stays registered, and `handle` handles
        // its messages on this thread.
        let window = unsafe {
            let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(handle),
                hInstance: module.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH((COLOR_WINDOW.0 as usize + 1) as *mut c_void),
                lpszClassName: CLASS,
                ..Default::default()
            };
            // Zero the second time, when it is there already.
            RegisterClassExW(&class);
            let (at, size) = (CW_USEDEFAULT, 400);
            CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, &HSTRING::from(title), style, at, at, size, size, owner(), None, Some(module.into()), None)
        }
        .map_err(|e| e.to_string())?;
        let frame = ComWrapper::new(Frame(window));
        // From here on, dropping it undoes everything.
        let this = Self { window, view, _frame: frame };
        // SAFETY: a valid view, called in the standard's order with this thread's window.
        unsafe {
            if let Some(scale) = this.view.cast::<IPlugViewContentScaleSupport>() {
                scale.setContentScaleFactor(GetDpiForWindow(window) as f32 / 96.0);
            }
            if let Some(frame) = this._frame.as_com_ref::<IPlugFrame>() {
                this.view.setFrame(frame.as_ptr());
            }
            let mut size = ViewRect { left: 0, top: 0, right: 0, bottom: 0 };
            if this.view.getSize(&mut size) == kResultOk && size.right > size.left {
                fit(window, &size);
            }
            if this.view.attached(window.0, kPlatformTypeHWND) != kResultOk {
                return Err("The plug-in could not show its window.".into());
            }
            // Some only know their size once they are shown.
            if this.view.getSize(&mut size) == kResultOk && size.right > size.left {
                fit(window, &size);
            }
            VIEW.set(Some(this.view.clone()));
            SetTimer(Some(window), 1, 30, None);
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetForegroundWindow(window);
        }
        Ok(this)
    }

    pub fn is_closed(&self) -> bool {
        CLOSED.get()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        VIEW.set(None);
        // SAFETY: the standard's order, on the window's thread. `removed` is also right after a failed
        // `attached`.
        unsafe {
            self.view.setFrame(std::ptr::null_mut());
            self.view.removed();
            if let Err(e) = DestroyWindow(self.window) {
                log::debug!("plug-in window: {e}");
            }
        }
    }
}
