//! Two of Windows' internal notification states (WNF), which nothing
//! documented replaces for an app without a package:
//!
//! - [`TOAST_PUBLISHED`]: an app has just posted a notification. The
//!   documented event (`UserNotificationListener.NotificationChanged`) is for
//!   packaged apps only, and one look at the list costs too much to repeat.
//! - [`QUIET_HOURS`]: whether Do not disturb is on.
//!
//! The functions are looked up in ntdll when first needed, and everything
//! here says so when Windows no longer has them: the callers then do without
//! (`services::notifications`).

use std::ffi::c_void;
use std::sync::{Mutex, Once};
use windows::core::{s, w, PCSTR};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

/// WNF_SHEL_TOAST_PUBLISHED.
const TOAST_PUBLISHED: u64 = 0x0D83_063E_A3BD_0035;
/// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED: 0 off, 1 priority only, 2 alarms only.
const QUIET_HOURS: u64 = 0x0D83_063E_A3BF_1C75;

type Callback = unsafe extern "system" fn(u64, u32, *const c_void, *const c_void, *const c_void, u32) -> i32;
type Subscribe = unsafe extern "system" fn(*mut *mut c_void, u64, u32, Callback, *const c_void, *const c_void, u32, u32) -> i32;
type Query = unsafe extern "system" fn(*const u64, *const c_void, *const c_void, *mut u32, *mut c_void, *mut u32) -> i32;

unsafe fn ntdll(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, name)
}

type Heard = Box<dyn Fn() + Send>;
/// Who hears about new notifications now.
static HEARD: Mutex<Option<Heard>> = Mutex::new(None);

unsafe extern "system" fn published(_: u64, _: u32, _: *const c_void, _: *const c_void, _: *const c_void, _: u32) -> i32 {
    if let Some(f) = HEARD.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        f();
    }
    0
}

/// Call `f` (on a thread of Windows' own: it may only pass the word on) each
/// time an app posts a notification, until [`stop_toasts`]. False: Windows
/// doesn't offer it.
pub fn on_toast(f: impl Fn() + Send + 'static) -> bool {
    // Subscribed once and for good: a callback with nobody to tell costs
    // nothing, and there is no moment when Windows calls into something gone.
    static ONCE: Once = Once::new();
    static WORKS: Mutex<bool> = Mutex::new(false);
    *HEARD.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    ONCE.call_once(|| unsafe {
        let Some(p) = ntdll(s!("RtlSubscribeWnfStateChangeNotification")) else { return };
        let subscribe: Subscribe = std::mem::transmute(p);
        let mut subscription = std::ptr::null_mut();
        let status = subscribe(&mut subscription, TOAST_PUBLISHED, 0, published, std::ptr::null(), std::ptr::null(), 0, 1);
        *WORKS.lock().unwrap_or_else(|p| p.into_inner()) = status >= 0;
    });
    let works = *WORKS.lock().unwrap_or_else(|p| p.into_inner());
    if !works {
        stop_toasts();
    }
    works
}

pub fn stop_toasts() {
    *HEARD.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Do not disturb is on. None: Windows doesn't say.
pub fn quiet_hours() -> Option<bool> {
    unsafe {
        let query: Query = std::mem::transmute(ntdll(s!("NtQueryWnfStateData"))?);
        let (mut stamp, mut value, mut size) = (0u32, 0u32, 4u32);
        let status = query(&QUIET_HOURS, std::ptr::null(), std::ptr::null(), &mut stamp, (&mut value as *mut u32).cast(), &mut size);
        (status >= 0 && size == 4).then_some(value != 0)
    }
}
