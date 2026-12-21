//! Claude Code sessions (`specs/claude-code-sessions`): the hooks in Claude
//! Code's `settings.json`, and hook mode, the short run of this exe that
//! Claude Code starts on each session event.
//!
//! Nothing here runs at rest: [`set`] runs when the add-on is switched and
//! once at start while it is on; [`hook_main`] runs in its own short-lived
//! process. The text edits are `poni_core::claude_code`'s.

use poni_core::claude_code::{self, COPYDATA_ID, HOOK_ARG};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA};

/// The most stdin hook mode reads; a hook's input is a few hundred bytes.
const STDIN_MAX: u64 = 64 * 1024;
/// How long hook mode waits for the island before giving up.
const SEND_TIMEOUT_MS: u32 = 500;

/// Claude Code's user settings: `CLAUDE_CONFIG_DIR\settings.json` when set,
/// else `%USERPROFILE%\.claude\settings.json`.
pub fn settings_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join("settings.json"));
    }
    let home = std::env::var_os("USERPROFILE").filter(|d| !d.is_empty())?;
    Some(PathBuf::from(home).join(".claude").join("settings.json"))
}

/// This exe's hook command.
pub fn command() -> Option<String> {
    std::env::current_exe().ok().map(|p| claude_code::hook_command(&p.to_string_lossy()))
}

/// Put the hooks in (`on`) or take them out. Leaves the file alone when it
/// already is as asked. The error is a short line for the Add-ons page.
pub fn set(on: bool) -> Result<(), String> {
    let path = settings_path().ok_or("no home folder")?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    let new = if on {
        let cmd = command().ok_or("can't find this app's path")?;
        if claude_code::has_hooks(&text, &cmd) {
            return Ok(());
        }
        claude_code::install_hooks(&text, &cmd)
    } else {
        if !text.contains(HOOK_ARG) {
            return Ok(());
        }
        claude_code::remove_hooks(&text)
    }
    .map_err(|e| e.to_string())?;
    write(&path, &text, &new).map_err(|e| format!("can't write {}: {e}", path.display()))
}

/// Replace the file: a one-time backup of what was there, then a temporary
/// file renamed over it, so a crash never leaves half a file.
fn write(path: &Path, old: &str, new: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if !old.trim().is_empty() {
        let backup = path.with_file_name("settings.json.dynamic-island.bak");
        if !backup.exists() {
            std::fs::write(&backup, old)?;
        }
    }
    let tmp = path.with_file_name("settings.json.dynamic-island.tmp");
    std::fs::write(&tmp, new)?;
    std::fs::rename(&tmp, path)
}

/// Hook mode: read the hook's input, pass what matters to the running
/// island, exit. Always 0 and silent, so a Claude Code session never fails
/// or waits because of the island; no log (it runs on every tool call).
pub fn hook_main() -> i32 {
    let mut buf = Vec::new();
    let _ = io::stdin().take(STDIN_MAX).read_to_end(&mut buf);
    if let Some(mut e) = claude_code::from_hook_input(&buf) {
        // Its window only on the rare events: a tool call stays quick.
        if matches!(e.kind, claude_code::Kind::Start | claude_code::Kind::Prompt) {
            e.window = session_window();
        }
        send(&claude_code::encode(&e));
    }
    0
}

/// The window this session runs in: the nearest process up the chain
/// (Claude Code, its shell, the terminal or the Claude app) that has a
/// visible top-level window of its own. 0 when none is found (a classic
/// console, whose window is conhost's).
fn session_window() -> u64 {
    use std::collections::HashMap;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut parent: HashMap<u32, u32> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return 0 };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                parent.insert(e.th32ProcessID, e.th32ParentProcessID);
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut pid = std::process::id();
    for _ in 0..16 {
        match parent.get(&pid) {
            Some(&pp) if pp != 0 && pp != pid => pid = pp,
            _ => break,
        }
        if let Some(w) = window_of(pid) {
            return w;
        }
    }
    0
}

/// A visible, unowned, titled top-level window of process `pid`.
fn window_of(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER};
    struct Find {
        pid: u32,
        found: u64,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp.0 as *mut Find);
        let mut owner = 0u32;
        GetWindowThreadProcessId(h, Some(&mut owner));
        let unowned = GetWindow(h, GW_OWNER).map_or(true, |o| o.is_invalid());
        if owner == f.pid && IsWindowVisible(h).as_bool() && unowned && GetWindowTextLengthW(h) > 0 {
            f.found = h.0 as usize as u64;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut f = Find { pid, found: 0 };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
    }
    (f.found != 0).then_some(f.found)
}

fn send(bytes: &[u8]) {
    unsafe {
        let Ok(island) = FindWindowW(crate::window::ISLAND_CLASS, PCWSTR::null()) else { return };
        if island.is_invalid() {
            return;
        }
        let cds = COPYDATASTRUCT { dwData: COPYDATA_ID, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
        let mut result = 0usize;
        let _ = SendMessageTimeoutW(island, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, SEND_TIMEOUT_MS, Some(&mut result));
    }
}
