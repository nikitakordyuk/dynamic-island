# Design: clipboard history, Windows notifications, microphone and camera indicator

Status: Approved · Last updated: 2026-12-22 · Requirements: [requirements.md](requirements.md)

## Overview
Three parts that share nothing but the island. Each follows Windows' own change notices on a worker thread that sleeps
between them, starts only when its part is on, and reports to the UI thread through `EventSink`. What to keep, show and
say is decided by pure code in `poni-core`, with unit tests.

| Part | Signal | Checked on the user's PC |
|---|---|---|
| Clipboard | `AddClipboardFormatListener` → `WM_CLIPBOARDUPDATE` | standard, not tried yet |
| Notifications | WNF state "toast published" → one look at the list | yes: 14 ms after a test notification |
| Microphone | Core Audio session events on each connected microphone | yes: 16 ms after a program began to record |
| Camera | Media Foundation's sensor activity monitor | starts and reports "0 cameras"; no camera here to try more |

The registry's `LastUsedTimeStop` values, the usual way to find who uses the microphone, stay empty on this Windows
(build 26300): a test program recorded for two seconds and nothing was written. They are not used.

## 1. Clipboard history (R1–R5)

**Switch.** A new add-on `CLIPBOARD` (id `clipboard`, nothing to download, off) in **+**, and `PageKind::Clipboard`
after Downloads. On: `ClipboardWatch::start` registers the helper window as a listener and starts the thread
`poni-clipboard`. Off: unregister, end the thread, drop the history.

**Reading.** `WM_CLIPBOARDUPDATE` only wakes the thread. It waits 80 ms for a burst of updates to end, opens the
clipboard and:
1. leaves if a program marked the copy as private (R3): the formats `ExcludeClipboardContentFromMonitorProcessing` or
   `Clipboard Viewer Ignore` are there, or `CanIncludeInClipboardHistory` is 0;
2. takes the text, if there is any; text over 1 MiB is skipped, never kept cut short;
3. else takes the picture: the `PNG` format as it is, or `CF_DIB` encoded to PNG with WIC. A thumbnail is made here
   too, so the UI thread never touches a full picture. Pictures over 40 megapixels are skipped.

Copied files are left alone (out of scope).

**Keeping.** `poni_core::clip_history::History`: newest first, at most 30 entries and 64 MB (text bytes, PNG bytes,
thumbnails). The same text or the same PNG again moves its entry to the top (R4). Nothing implements `Serialize`, and
`Debug` prints only kind and size, so an entry can't slip into a file or the log (R2).

**Putting back.** A click sends `ClipCmd::Copy(id)`; the thread writes text, or `PNG` together with `CF_DIB` for a
picture. The row says "Copied" for 1.5 s. The island never takes the focus, so Ctrl+V goes to the window the user was in.
Only plain text is kept: bold, links and table cells of the original copy don't come back.

**Page.** Rows of 40 DIPs, about six at once, scrolling as in Downloads: a line of text (line breaks shown as spaces) or
a thumbnail with "Picture 1920 × 1080"; how long ago; a remove button on hover. Above them "Kept until the island
closes" and **Clear**.

The Apple Music token that "Use token from clipboard" reads is removed from the history as well.

## 2. Windows notifications (R6–R10)

`services/notifications.rs` keeps its shape (`Listener`, `NotifyEvent`) and loses the package check.

**Listening.** While the tab is on and access is "Allowed", the thread `poni-notify`:
1. reads the list once: those ids are known and not shown (R8), their apps go to the page (R7);
2. subscribes to WNF `0x0D83063EA3BD0035` with `RtlSubscribeWnfStateChangeNotification`, looked up in `ntdll` at run
   time. The callback only sends a message to the thread;
3. on each message waits 50 ms, reads the list, sends the new ids oldest first as `NotifyEvent::Seen`, and remembers
   the current ids.

If the function is missing or refuses, a `SetWinEventHook` for "window uncloaked" is used instead, and only the shell's
banner windows count. It misses notifications without a banner. The log says which signal is in use.

**Do not disturb (new, R16).** Before showing a notice, the Focus Assist state (WNF `0x0D83063EA3BF1C75`) is read. When
it is on, the notice isn't shown; Windows keeps it in its own list. If the state can't be read, the notice shows.

**Offering it.** `notify_can` becomes true on every Windows that has the listener, so the Notifications tab appears by
itself, as the existing rules say. `NotifyAccess::NoPackage` and its text go. Privacy (R10) needs no change: only app
ids and names are saved, as today.

## 3. Microphone and camera (R11–R15)

**Who uses it.** `services/capture_use.rs`, thread `poni-capture`, reports `AppEvent::Capture { mic, cam }`, each a list
of program names:
- *Microphone:* for every active capture endpoint, `IAudioSessionManager2` with `IAudioSessionNotification` and one
  `IAudioSessionEvents` per session. In use = a session is Active. The process id comes from the session.
- *Camera:* `MFCreateSensorActivityMonitor`. In use = a process whose `GetStreamingState` is true.
- *Connected* (R12): microphones from `IMMNotificationClient`; cameras from `CM_Register_Notification` on the camera
  interface class. The camera monitor and Media Foundation load only once a camera is connected. Without a device there
  are no sessions to follow and no mark.
- *Name* (R13): the exe's file description, else its file name. The island's own process never counts.

Callbacks only wake the thread; Core Audio forbids more. A program that ends without closing its session is covered:
Windows reports the session as expired.

**Muted** (R17, R18, added 2026-12-23). Three sources, the first that knows decides:
1. *Windows' own switch:* `IAudioEndpointVolume` with its change notice.
2. *The headset itself* (`services/headset.rs`, `poni-core/src/centurion.rs`). The PRO X3 LIGHTSPEED's button changes
   nothing Windows shows, but over Logitech's USB channel (HID usage page FFA0, report 0x50, "Centurion") the headset
   answers whether it is muted (feature 0x0601, function 0) and tells of each press by itself. Seen on the user's headset
   with the microphone closed. The thread `poni-headset` asks once and sleeps; it asks anew when the headset reconnects,
   and ends with the headset's microphone. Only questions are sent; function 2, which sets it, never. The microphone and
   the channel are matched by USB ids (`IDeviceTopology`). HID needs one more feature of the `windows` crate, no crate.
3. *Silence,* for other headsets: a muted one gives exact zeros, while a quiet room gives noise. So while another program
   listens, the endpoint's peak (`IAudioMeterInformation`, no stream of our own) is read every 100 ms: zeros for 300 ms
   are a mute, for 1 s when nothing was heard yet.

The mark is then a crossed microphone on grey, and the line says "Muted · Discord" or "Microphone muted". Holding the
microphone open all day to see the silence was rejected: Windows would show it as in use, a wireless headset would lose
battery, a Bluetooth one would drop to call quality.

**On the closed island.** `marks.rs` adds a strip at the right end: a 18 DIP disc per device, orange with a white
microphone, green with a white camera. White on a filled disc stays readable on any glass.
- `marks::grow(mode, geom)` widens the island by 24 DIPs for one mark, 46 for two;
- `marks::split(mode, body)` gives the content the rest, so music, timer, Claude and clock draw at the size they have
  today and nothing drops out (R15). They move 12 or 23 DIPs to the left.

Both are called in one place (`activities::geom` / `activities::draw`), so all themes and clock faces get them. Pop-ups
(volume, notices, Claude's card) stay as they are. With the Hidden idle look the marks show on a small pill of their
own. Over full-screen apps the island hides as today, marks included.

**On the open island.** A 22 DIP line at the bottom while something is in use: the disc and "Discord, Chrome". It is
added to the page's height by the same two functions.

**Settings** (R14). `mark_mic` and `mark_camera`, on by default, in Settings → Pop-ups → "While in use". With both off
the thread doesn't run.

## Idle cost
Clipboard and notifications: nothing between events. A copied picture costs its PNG encoding once; a new notification
costs one look at the list (about 60 million cycles, 13 ms of one core, in a debug build). Marks stand still. Two to
three sleeping threads.

## File plan
| File | Change | Covers |
|---|---|---|
| `crates/poni-core/src/clip_history.rs` | new: `History`, `Entry`, limits, duplicates, one-line preview | R2, R4, R5 |
| `crates/poni-core/src/capture.rs` | new: what is in use, from sessions and devices; names joined for the line | R11–R13 |
| `crates/poni-core/src/notifications.rs` | modify: `Known`, which ids are new | R8 |
| `crates/poni-core/src/addons.rs` | modify: `CLIPBOARD` | R1 |
| `crates/poni-core/src/settings.rs` | modify: `mark_mic`, `mark_camera` | R14 |
| `crates/poni/src/services/clipboard.rs` | modify: private marks, pictures in and out | R1, R3, R4 |
| `crates/poni/src/services/clip_watch.rs` | new: the listener and its thread | R1–R4 |
| `crates/poni/src/services/notifications.rs` | modify: list + WNF, fallback, Do not disturb | R6–R9, R16 |
| `crates/poni/src/services/wnf.rs` | new: the two undocumented calls, in one place | R6, R16 |
| `crates/poni/src/services/capture_use.rs` | new: sessions, camera monitor, devices | R11–R13 |
| `crates/poni/src/pages/clipboard.rs` | new: the page | R1, R4, R5 |
| `crates/poni/src/pages/notifications.rs` | modify: texts | R9 |
| `crates/poni/src/pages/mod.rs`, `pages/addons.rs` | modify: the tab and the row | R1 |
| `crates/poni/src/marks.rs` | new: discs, `grow`, `split`, the bottom line | R11, R13, R15 |
| `crates/poni/src/activities.rs`, `app.rs`, `state.rs`, `events.rs`, `commands.rs` | modify: wiring | all |
| `crates/poni/src/app_live.rs` | new: the app's side of the three parts, so `app.rs` doesn't grow | all |
| `crates/poni/src/settings_window.rs` | modify: two switches | R14 |
| `crates/poni/src/selftest.rs` | modify: scenes for the page, the marks (idle, music, open) and an empty history | all |
| `crates/poni/Cargo.toml` | modify: `Win32_Media_MediaFoundation` and `Data_Xml_Dom` features; no new crate | — |
| `README.md`, `PRIVACY.md`, `ARCHITECTURE.md` | modify: what is read, and that it stays in memory | — |

## Errors
Every part fails on its own: it logs one line without content and stays off, and the island goes on. A busy clipboard is
retried as today, then that copy is skipped. If the camera monitor can't start, there is no camera mark.

## Testing
- Unit tests: limits and duplicates of the history; private marks; new ids, including an id that left and an update;
  in-use rules with devices coming and going; `grow` and `split` leaving the content its size.
- Live tests, ignored by default: copy text and a picture and get them back (the user's clipboard is saved and
  restored); a silent test notification is seen once; a session of a test program turns the microphone on and off.
- Self-test in Classic, Glass and Pill, dark and light glass, with the new scenes looked at.
- Load: the bench from the glass work, before and after, idle and with music.
- By hand, with the user: a real Telegram message, a Discord call, unplugging the headset, Do not disturb. The camera
  can't be checked until one is connected.

## Alternatives considered
- **A signed package for notifications:** the documented event, but a certificate to trust on the PC. Not needed.
- **Asking for the list every second:** about 60 million cycles each time.
- **Taking the entries of Win+V:** needs Windows' history switched on, and its API reads only while the app is in front.
- **Pasting by itself after a click:** a key press sent to whatever window is in front can land in the wrong place.
- **Marks in a second bubble beside the island:** the glass draws one body.

## Risks
- Two WNF states are undocumented; `wnf.rs` keeps them in one place, with a fallback for the first.
- A program that keeps the microphone open all the time (a voice changer, a noise filter) keeps the mark on. A muted
  Discord may too: Windows sees the microphone as in use. If that bothers the user, a list of programs to ignore is next.
- A microphone whose driver gives exact zeros between words (some noise filters do) would look muted in the pauses.
- With Windows' banners on, a message shows twice: in the corner and on the island.
