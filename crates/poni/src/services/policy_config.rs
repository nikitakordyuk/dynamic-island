//! Make an output device Windows' default, as Settings > System > Sound does.
//! Windows has no public API for it; every switcher (SoundSwitch,
//! EarTrumpet) uses this undocumented COM interface, `IPolicyConfig`,
//! unchanged since Windows 7 (`specs/sound-output`). Only
//! `SetDefaultEndpoint` is called; the slots before it are declared to keep
//! the vtable's order. Called on the audio worker's MTA thread.

#![allow(non_snake_case)]

use std::ffi::c_void;
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Media::Audio::{eConsole, eMultimedia, ERole};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// `PolicyConfigClient`.
const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, id: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, period: *mut i64, min: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    fn GetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn GetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

/// Make `id` the default device and the default for multimedia (the
/// communications default, for calls, stays as it is, as in Settings).
pub fn set_default(id: &str) -> windows::core::Result<()> {
    let policy: IPolicyConfig = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)? };
    let id = HSTRING::from(id);
    for role in [eConsole, eMultimedia] {
        unsafe { policy.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok()? };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Make the current default output the default again: Windows takes the
    /// call and nothing is heard to change. Needs a PC with sound, so it
    /// runs only when asked (`cargo test -p poni -- --ignored`).
    #[test]
    #[ignore]
    fn sets_the_current_default_again() {
        use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let id = e.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().GetId().unwrap().to_string().unwrap();
            super::set_default(&id).unwrap();
            let after = e.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().GetId().unwrap().to_string().unwrap();
            assert_eq!(after, id);
        }
    }
}
