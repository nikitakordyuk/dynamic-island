# Tasks: clipboard history, Windows notifications, microphone and camera indicator

Status: Done, except what needs the user (see requirements.md) · Last updated: 2026-12-23 · Design: [design.md](design.md)

- [x] **1. Clipboard history, the rules** (`poni-core/src/clip_history.rs`, `addons.rs`) — R1, R2, R4, R5. Verify: unit tests.
- [x] **2. Clipboard, Windows' side** (`services/clipboard.rs`, `services/clip_watch.rs`) — R1–R4. Verify: unit tests, live test.
- [x] **3. Clipboard page and wiring** (`pages/clipboard.rs`, `pages/mod.rs`, `app_live.rs`) — R1, R4, R5. Verify: self-test scenes.
- [x] **4. Notifications without a package** (`services/wnf.rs`, `services/notifications.rs`, `poni-core/src/notifications.rs`) — R6–R10, R16. Verify: unit tests, live test.
- [x] **5. Who uses the microphone and the camera** (`poni-core/src/capture.rs`, `services/capture_use.rs`) — R11–R13. Verify: unit tests, live test.
- [x] **6. Marks on the island and their switches** (`marks.rs`, `activities.rs`, `settings.rs`, `settings_window.rs`) — R11–R15. Verify: unit tests, self-test scenes.
- [x] **7. Whole-app checks**: all tests, clippy, self-test (Classic and Glass whole, Pill and Diorama the new scenes), load before and after.
- [x] **8. Documents**: `README.md`, `PRIVACY.md`, `ARCHITECTURE.md`; mark the requirements verified.
- [x] **9. A muted microphone is crossed out** (`capture.rs`, `capture_use.rs`, `marks.rs`, `icons.rs`, `app_live.rs`) — R17, R18. Verify: unit tests, `mute_live`, self-test scenes `marks-muted`, `marks-openmuted`, the real button.
- [x] **10. The headset's button without a call** (`poni-core/src/centurion.rs`, `services/headset.rs`, `capture_use.rs`) — R17, R18. Verify: unit tests on the headset's real frames, `headset_live`, the real button.

## Implementation notes
- The marks are part of `activities::geom` and `activities::draw` (and `pages::draw_expanded`), so the ghost of a morph
  has them too. The Pill theme's glow under a song runs along the whole island (`marks::whole`).
- The Hidden idle look counts as shown while a mark is on (`App::rests_hidden`, `marks::alone`).
- A picture goes back as `PNG` and `CF_DIB`, not `CF_DIBV5`: Windows makes the V5 form from it, and transparency is in the PNG.
- Do not disturb is read once per new notification (`services::wnf::quiet_hours`); both states were seen to be read
  right. While it is on, Windows didn't send the "toast published" signal at all. Windows also switches it on by itself
  while a full-screen app is in front.
- The listening thread needs a listener of its own: one made on the UI thread answers only there (0x8001010E). The unit
  tests missed it, the built app showed it; `notify_live` now starts as the UI thread does.
- The clipboard is opened for the helper window, never for none: two programs that open it for no window aren't kept
  apart, and one closes it under the other. One reader at a time inside the app (`clipboard::OpenGuard`).
- `Data_Xml_Dom` is a second new feature of the `windows` crate; only the live test for notifications uses it.
- Live tests (`cargo test -p poni <name> -- --ignored --nocapture`): `clip_live` (puts the clipboard back with its
  formats), `capture_live`, `notify_live`. On 2026-12-22: text back after 98 ms, the microphone seen on after 52 ms and
  off after 62 ms, a notification after 103 ms.
- The Settings app's Sound page has the microphone open for its level meter, so it counts as a program using it.
- Load in a release build, Glass with music: 283 Mcycles/s before, 289 after. At rest the three threads used 0.00 in 12 s.
