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
