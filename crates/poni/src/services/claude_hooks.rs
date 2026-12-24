//! Claude Code sessions (`specs/claude-code-sessions`): the hooks in Claude
//! Code's `settings.json`, and hook mode, the short run of this exe that
//! Claude Code starts on each session event.
//!
//! Nothing here runs at rest: [`set`] runs when the add-on is switched and
//! once at start while it is on; [`hook_main`] runs in its own short-lived
//! process. The text edits are `poni_core::claude_code`'s.

use poni_core::claude_code::{self, ASK_ARG, COPYDATA_ID, HOOK_ARG};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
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

/// This exe's hook commands: the short one, and the one that waits for the
/// person's answer to a permission request.
fn commands() -> Option<(String, String)> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_string_lossy();
    Some((claude_code::hook_command(&exe), claude_code::ask_command(&exe)))
}

/// Put the hooks in (`on`), with the waiting one when `ask`, or take them
/// all out. Leaves the file alone when it
/// already is as asked. The error is a short line for the Add-ons page.
pub fn set(on: bool, ask: bool) -> Result<(), String> {
    let path = settings_path().ok_or("no home folder")?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    let new = if on {
        let (cmd, ask_cmd) = commands().ok_or("can't find this app's path")?;
        let ask_cmd = ask.then_some(ask_cmd.as_str());
        if claude_code::has_hooks(&text, &cmd, ask_cmd) {
            return Ok(());
        }
        claude_code::install_hooks(&text, &cmd, ask_cmd)
    } else {
        if !text.contains(HOOK_ARG) && !text.contains(ASK_ARG) {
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
        // Its window and process only on the rare events: a tool call stays quick.
        use claude_code::Kind;
        if matches!(e.kind, Kind::Start | Kind::Prompt | Kind::Waiting) {
            let above = above(std::process::id());
            e.process = claude_among(&above);
            if e.kind != Kind::Waiting {
                e.window = session_window(&above);
            }
        }
        e.chat = chat();
        send(&claude_code::encode(&e));
    }
    0
}

/// The Claude app's chat this session is, which the app tells its processes;
/// 0 in a terminal.
pub fn chat() -> u128 {
    std::env::var(claude_code::CHAT_ENV).map_or(0, |n| claude_code::chat_of(&n))
}

/// The processes above `pid`, the nearest first, with their exe names in
/// lower case.
fn above(pid: u32) -> Vec<(u32, String)> {
    use std::collections::HashMap;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut all: HashMap<u32, (u32, [u16; 260])> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                all.insert(e.th32ProcessID, (e.th32ParentProcessID, e.szExeFile));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut at = pid;
    while let Some(&(up, _)) = all.get(&at).filter(|(up, _)| *up != 0 && *up != at && out.len() < 16) {
        // A parent that is gone already ends the chain.
        let Some((_, name)) = all.get(&up) else { break };
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        out.push((up, String::from_utf16_lossy(&name[..len]).to_lowercase()));
        at = up;
    }
    out
}

/// The Claude Code among them: its own exe, or Node running it. The nearest,
/// as one session may start another. 0: none.
fn claude_among(above: &[(u32, String)]) -> u32 {
    above.iter().find(|(_, exe)| exe == "claude.exe" || exe == "node.exe").map_or(0, |(pid, _)| *pid)
}

/// The Claude Code process above a running hook; 0 when none is found.
pub fn claude_above(hook: u32) -> u32 {
    claude_among(&above(hook))
}

/// The window this session runs in: the nearest process up the chain
/// (Claude Code, its shell, the terminal or the Claude app) that has a
/// visible top-level window of its own. 0 when none is found (a classic
/// console, whose window is conhost's).
fn session_window(above: &[(u32, String)]) -> u64 {
    above.iter().find_map(|(pid, _)| window_of(*pid)).unwrap_or(0)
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

/// Pass a message to the island, if one runs.
pub fn send(bytes: &[u8]) {
    if let Ok(island) = unsafe { FindWindowW(crate::window::ISLAND_CLASS, PCWSTR::null()) } {
        send_to(island, bytes);
    }
}

/// Pass a message to the island's window. False: it didn't take it.
pub fn send_to(island: HWND, bytes: &[u8]) -> bool {
    if island.is_invalid() {
        return false;
    }
    let cds = COPYDATASTRUCT { dwData: COPYDATA_ID, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
    let mut result = 0usize;
    let ok = unsafe { SendMessageTimeoutW(island, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, SEND_TIMEOUT_MS, Some(&mut result)) };
    ok.0 != 0 && result != 0
}
