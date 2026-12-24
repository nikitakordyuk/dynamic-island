//! Answering Claude Code's permission requests on the island
//! (`specs/claude-permissions`): the two ends of the pipe between the hook
//! process and the island.
//!
//! Claude Code starts this exe with `--claude-ask` when it is about to ask
//! for permission ([`ask_main`]). That process opens a pipe with a random
//! name, tells the island the name, hands the request over and waits. The
//! island gives each request one thread ([`take`]), which sleeps until the
//! person answers or the hook process ends. Both ends make sure the other
//! one is this same exe. Everything that goes wrong ends in no answer, and
//! Claude's own prompt, on screen all along, decides.
//!
//! Nothing here runs while no request waits.

use crate::events::{AppEvent, EventSink};
use poni_core::claude_ask::{self, Answer, Request, INPUT_MAX, MAX_ASKS};
use poni_core::claude_code;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};

/// The hook gives up after this long: a little before Claude Code would end
/// it (`claude_code::ASK_TIMEOUT_S`).
const GIVE_UP: Duration = Duration::from_secs(300);
/// The island picks a request up within this, or isn't going to.
const PICK_UP: Duration = Duration::from_secs(2);

/// A kernel handle, closed when it goes.
struct Handle(HANDLE);
// Kernel handles belong to the process, not to a thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn pipe_name(token: &str) -> HSTRING {
    HSTRING::from(format!(r"\\.\pipe\DynamicIsland.Ask.{token}"))
}

fn image_of(process: HANDLE) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).ok()? };
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
}

/// Process `pid`, if it runs this very exe.
fn same_exe(pid: u32) -> Option<Handle> {
    if pid == 0 {
        return None;
    }
    let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).ok()? });
    let theirs = image_of(h.0)?;
    let mine = image_of(unsafe { GetCurrentProcess() })?;
    theirs.as_os_str().eq_ignore_ascii_case(mine.as_os_str()).then_some(h)
}

fn read_exact(h: HANDLE, buf: &mut [u8]) -> Option<()> {
    let mut at = 0;
    while at < buf.len() {
        let mut n = 0u32;
        unsafe { ReadFile(h, Some(&mut buf[at..]), Some(&mut n), None).ok()? };
        if n == 0 {
            return None;
        }
        at += n as usize;
    }
    Some(())
}

fn write_all(h: HANDLE, mut buf: &[u8]) -> Option<()> {
    while !buf.is_empty() {
        let mut n = 0u32;
        unsafe { WriteFile(h, Some(buf), Some(&mut n), None).ok()? };
        if n == 0 {
            return None;
        }
        buf = &buf[n as usize..];
    }
    Some(())
}

// ---------------------------------------------------------------- the hook

/// Leave without a word after `after`, unless `done` by then.
fn leave_after(after: Duration, done: Option<Arc<AtomicBool>>) {
    std::thread::spawn(move || {
        std::thread::sleep(after);
        if !done.is_some_and(|d| d.load(Ordering::SeqCst)) {
            std::process::exit(0);
        }
    });
}

/// The waiting hook: exit code 0 always, and a decision printed only when
/// the person clicked one.
pub fn ask_main() -> i32 {
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(INPUT_MAX as u64 + 1).read_to_end(&mut raw);
    if let Some(out) = ask(&raw) {
        let mut o = std::io::stdout();
        let _ = o.write_all(out.as_bytes()).and_then(|_| o.flush());
    }
    0
}

fn ask(raw: &[u8]) -> Option<String> {
    let tool = claude_ask::tool_of(raw)?;
    if claude_ask::needs_claude(&tool) || claude_ask::parse(raw).is_none() {
        // Not a yes-or-no question, or not one the card can show: the island
        // says that the session waits, as it does without this hook.
        if let Some(mut e) = claude_code::from_hook_input(raw) {
            e.chat = super::claude_hooks::chat();
            e.process = super::claude_hooks::claude_above(std::process::id());
            super::claude_hooks::send(&claude_code::encode(&e));
        }
        return None;
    }
    leave_after(GIVE_UP, None);
    let (island, pid) = island()?;
    let token = token()?;
    let pipe = unsafe {
        CreateNamedPipeW(&pipe_name(&token), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 4096, 4096, 0, None)
    };
    if pipe.is_invalid() {
        return None;
    }
    let pipe = Handle(pipe);
    if !super::claude_hooks::send_to(island, &claude_code::encode_ask(&token)) {
        return None;
    }
    let here = Arc::new(AtomicBool::new(false));
    leave_after(PICK_UP, Some(here.clone()));
    unsafe {
        if ConnectNamedPipe(pipe.0, None).is_err() && GetLastError() != ERROR_PIPE_CONNECTED {
            return None;
        }
    }
    here.store(true, Ordering::SeqCst);
    // Only the island itself gets the request, and only it can answer.
    let mut client = 0u32;
    unsafe { GetNamedPipeClientProcessId(pipe.0, &mut client).ok()? };
    if client != pid {
        return None;
    }
    let _island = same_exe(client)?;
    write_all(pipe.0, &(raw.len() as u32).to_le_bytes())?;
    write_all(pipe.0, raw)?;
    let mut code = [0u8];
    read_exact(pipe.0, &mut code)?;
    claude_ask::decision(raw, Answer::from_code(code[0])?)
}

/// The island's window and process: the running copy of this very exe.
fn island() -> Option<(HWND, u32)> {
    let mut after = HWND::default();
    loop {
        after = unsafe { FindWindowExW(None, after, crate::window::ISLAND_CLASS, PCWSTR::null()) }.ok().filter(|h| !h.is_invalid())?;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(after, Some(&mut pid)) };
        if same_exe(pid).is_some() {
            return Some((after, pid));
        }
    }
}

/// 128 random bits as hex.
fn token() -> Option<String> {
    let mut b = [0u8; 16];
    unsafe { BCryptGenRandom(BCRYPT_ALG_HANDLE::default(), &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok().then(|| b.iter().map(|x| format!("{x:02x}")).collect())
}

// ---------------------------------------------------------------- the island

/// How the island answers one request. Dropped without an answer, the hook
/// leaves and Claude's own prompt decides.
pub struct AskHandle {
    slot: Arc<Mutex<Option<Answer>>>,
    wake: Arc<Handle>,
}

impl AskHandle {
    pub fn answer(self, a: Answer) {
        if let Ok(mut s) = self.slot.lock() {
            *s = Some(a);
        }
        // Dropping it wakes the thread.
    }
}

impl AskHandle {
    /// Self-test: a handle with no hook behind it, and where its answer lands.
    pub fn loose() -> Option<(AskHandle, Arc<Mutex<Option<Answer>>>)> {
        let slot = Arc::new(Mutex::new(None));
        let wake = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.ok()?));
        Some((AskHandle { slot: slot.clone(), wake }, slot))
    }
}

impl Drop for AskHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.wake.0);
        }
    }
}

/// What a request's thread reports.
pub enum AskEvent {
    /// A request to show, and its session's Claude Code process (0: unknown).
    New { id: u64, req: Box<Request>, process: u32, handle: AskHandle },
    /// Its hook process ended by itself; `stopped`: Claude Code stopped it,
    /// so the request was settled there and nothing waits any more.
    Gone { id: u64, stopped: bool },
}

/// Requests held at once; more are left to Claude's own prompt.
static HELD: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A hook waits behind the pipe `token`: take its request.
pub fn take(token: String, sink: EventSink) {
    if HELD.fetch_add(1, Ordering::SeqCst) >= MAX_ASKS {
        HELD.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    std::thread::spawn(move || {
        if let Err(why) = hold(&token, &sink) {
            crate::pwarn!("claude: a permission request wasn't taken: {why}");
        }
        HELD.fetch_sub(1, Ordering::SeqCst);
    });
}

fn hold(token: &str, sink: &EventSink) -> Result<(), &'static str> {
    // The other end may learn who we are, not act as us.
    let flags = SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
    let pipe = unsafe { CreateFileW(&pipe_name(token), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) }.map(Handle).map_err(|_| "its pipe is gone")?;
    let mut server = 0u32;
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) }.map_err(|_| "its process is unknown")?;
    let hook = same_exe(server).ok_or("it comes from another exe")?;
    let mut n = [0u8; 4];
    read_exact(pipe.0, &mut n).ok_or("it ended early")?;
    let n = u32::from_le_bytes(n) as usize;
    if n == 0 || n > INPUT_MAX {
        return Err("its size is wrong");
    }
    let mut raw = vec![0u8; n];
    read_exact(pipe.0, &mut raw).ok_or("it ended early")?;
    let req = claude_ask::parse(&raw).ok_or("it can't be read")?;
    drop(raw);
    let tool = req.tool.clone();
    let process = super::claude_hooks::claude_above(server);
    let wake = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(|_| "no event")?));
    let slot = Arc::new(Mutex::new(None));
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    sink.send(AppEvent::Ask(AskEvent::New { id, req: Box::new(req), process, handle: AskHandle { slot: slot.clone(), wake: wake.clone() } }));
    let first = unsafe { WaitForMultipleObjects(&[wake.0, hook.0], false, INFINITE) };
    if first != WAIT_OBJECT_0 {
        // One that leaves on its own (nobody answered in time) says 0.
        let mut code = 0u32;
        let stopped = unsafe { GetExitCodeProcess(hook.0, &mut code) }.is_ok() && code != 0;
        sink.send(AppEvent::Ask(AskEvent::Gone { id, stopped }));
        return Ok(());
    }
    let answer = slot.lock().ok().and_then(|mut s| s.take());
    let Some(a) = answer else { return Ok(()) };
    let sent = write_all(pipe.0, &[a.code()]).is_some() && unsafe { FlushFileBuffers(pipe.0).is_ok() };
    if sent {
        let word = match a {
            Answer::Allow => "allowed",
            Answer::Always => "always allowed",
            Answer::Deny => "denied",
        };
        // The tool's name only: what it was asked to do isn't the log's.
        crate::pinfo!("claude: {word} {}", tool.chars().filter(|c| c.is_ascii_graphic()).take(64).collect::<String>());
        // It prints and leaves; keep the pipe until then.
        unsafe { WaitForSingleObject(hook.0, 2000) };
    } else {
        crate::pwarn!("claude: the answer didn't reach the hook");
    }
    Ok(())
}
