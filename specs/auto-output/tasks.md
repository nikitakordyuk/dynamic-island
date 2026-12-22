# Tasks: Automatic sound output

Status: Done · Last updated: 2026-12-22 · Design: [design.md](design.md)

- [x] **1.** `AutoOutput` and `Settings::auto_outputs` (`poni-core/src/settings.rs`); round-trip test. (R7)
- [x] **2.** `services/auto_output.rs`: `AutoWatch` with unit tests. (R2–R8, R10)
- [x] **3.** Hook it into `app.rs` (`Outputs`, `SetOutput`). (R2–R6, R9, R10)
- [x] **4.** Marks, dimmed rows and footnote in `pages/media.rs`; self-test seed; README. (R1)
- [x] **5.** Checks (`cargo test --workspace`, `cargo clippy --workspace`, `cargo build -p poni`, start the exe,
  self-test picture); mark the criteria. (all)

## Implementation notes
- The loop guard counts time only: without device changes there's no fight (a default change with no device
  arriving is taken as the person's), and a flapping device changes the list on every report.
- A report with no default keeps the last one, so a split burst (list first, Windows' pick later) still ends on the
  order's first device.
- The rule never switches during the self-test (`App::in_selftest`), whose fake order could match nothing real
  anyway.
- Self-test run: `page-media-outputs` ok; 4 checks outside this feature failed (`phone-drop-server`,
  `downloads-tab` ×3), not compared with the base branch.

- Revision 2 (2026-12-22): the person picked the JBL and the sound went back to the monitor. Causes found in the
  log: each restart of the island (by hand, by the installer) ran R2, and picking a Bluetooth speaker in Windows
  Settings connects it first, which R4 took for Windows grabbing it. Fix: R2 only with `autostart::ARG` (the Run
  value now carries it; the island rewrites the value at start while Start with Windows is on), and R4 is skipped
  while `sound_settings_in_front()`. Tests: `a_restart_leaves_the_sound_where_it_is`,
  `a_speaker_picked_in_sound_settings_as_it_connects_stays`, `sound_settings_hosts`.

- Revision 3 (2026-12-22): the JBL took the sound as it connected at 11:26. It stood 4th in the order, and R4 undid
  only devices outside it (the likely cause: the log didn't say what the order was then). Fix: R4 also undoes a
  device lower in the order than the previous default, so the speaker can be the last resort without grabbing the
  sound; R11 logs every change with the reason. Known gap: `applicationframehost.exe` counts as a sound settings
  window, and it also hosts other Store apps, so R4 is skipped with one of those in front (now seen in the log).
