//! Notices when a session's Claude Code ends (`specs/claude-code-sessions`,
//! R17). One stopped from outside (a time limit, Task Manager, a closed
//! terminal) sends no last event, so its hooks alone would leave it waiting.
//!
//! Windows itself tells: a wait in the process's own thread pool, so nothing
//! runs until a session's process is gone.

use crate::events::{AppEvent, EventSink};
use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, BOOLEAN, ERROR_INVALID_PARAMETER, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Threading::{OpenProcess, RegisterWaitForSingleObject, UnregisterWaitEx, INFINITE, PROCESS_SYNCHRONIZE, WT_EXECUTEONLYONCE};

/// Reports `AppEvent::ClaudeEnded` once its process ends; dropped, it stops.
pub struct Life {
    wait: HANDLE,
    process: HANDLE,
    /// What the callback reads; freed only after the wait is gone.
    told: *mut (EventSink, u32),
}

unsafe extern "system" fn ended(told: *mut c_void, _timed_out: BOOLEAN) {
    let (sink, pid) = &*(told as *const (EventSink, u32));
    sink.send(AppEvent::ClaudeEnded(*pid));
}

impl Life {
    /// `None`: it can't be followed. One already gone is reported all the same.
    pub fn follow(pid: u32, sink: &EventSink) -> Option<Life> {
        unsafe {
            let process = match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                Ok(h) => h,
                Err(e) => {
                    if e.code() == ERROR_INVALID_PARAMETER.to_hresult() {
                        sink.send(AppEvent::ClaudeEnded(pid));
                    }
                    return None;
                }
            };
            let told = Box::into_raw(Box::new((sink.clone(), pid)));
            let mut wait = HANDLE::default();
            if RegisterWaitForSingleObject(&mut wait, process, Some(ended), Some(told as *const c_void), INFINITE, WT_EXECUTEONLYONCE).is_err() {
                drop(Box::from_raw(told));
                let _ = CloseHandle(process);
                return None;
            }
            Some(Life { wait, process, told })
        }
    }
}

impl Drop for Life {
    fn drop(&mut self) {
        unsafe {
            // Waits for a running callback, which only posts a message.
            let _ = UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
            let _ = CloseHandle(self.process);
            drop(Box::from_raw(self.told));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_stopped_process_is_told_once() {
        let (tx, rx) = channel();
        let sink = EventSink::for_test(tx);
        let sleeper = || Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let (mut stopped, mut left) = (sleeper(), sleeper());
        let life = Life::follow(stopped.id(), &sink);
        assert!(life.is_some());
        let dropped = Life::follow(left.id(), &sink);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "both still run");
        drop(dropped);
        left.kill().unwrap();
        stopped.kill().unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(AppEvent::ClaudeEnded(p)) if p == stopped.id()));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "nothing about the dropped one");
        let _ = (left.wait(), stopped.wait());
    }
}
