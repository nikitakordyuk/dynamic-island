# Tasks: Slim down and rebrand the fork as "Dynamic Island"

Status: Done (manual walk left to the user) · Last updated: 2026-12-21
Requirements: [requirements.md](requirements.md) · Design: [design.md](design.md)

Every task ends with: `cargo check -p poni` → `cargo test --workspace` → release build → start the app briefly →
commit on `slim-down-rebrand`.

## Tasks
- [x] **1. Baseline** — exe size, memory at rest, test results of the untouched code.
  - Files: `specs/slim-down-rebrand/tasks.md` (notes)
  - Covers: NFR
  - Verify: numbers recorded below
- [x] **2. Repository cleanup** — author workflows, `site/`, `server/`, `installer/`, brand docs, Mac/website tools.
  - Files: `.github/workflows/`, `site/`, `server/`, `installer/`, `docs/`, `tools/`
  - Covers: R12
  - Verify: `git ls-files` review; build still passes
- [x] **3. Remove the Mac app**
  - Files: `crates/poni/src/mac/`, `main.rs`, `cfg(macos)` code, `crates/poni/Cargo.toml`, `poni-core/src/addons.rs`
  - Covers: R1
  - Verify: build + tests
- [x] **4. Remove the author's updates**
  - Files: `updates.rs`, `services/update.rs`, `poni-core/src/update.rs`, `tray.rs`, `pages/settings.rs`, `app.rs`
  - Covers: R4
  - Verify: build + tests; tray menu has no "Check for updates"
- [x] **5. Remove Caffeine**
  - Covers: R1 · Verify: build + tests
- [x] **6. Remove Stocks**
  - Covers: R1 · Verify: build + tests
- [x] **7. Remove the Japanese readings add-on**
  - Covers: R1 · Verify: build + tests
- [x] **8. Remove Prayer times**
  - Covers: R1 · Verify: build + tests
- [x] **9. Remove Health, IELTS and Meeting notes**
  - Covers: R1 · Verify: build + tests
- [x] **10. Remove Today**
  - Covers: R1 · Verify: build + tests
- [x] **11. Remove the Oyenza account, Studio Pro and inference connect; AI tab and Downloader free**
  - Covers: R1, R3, R7 · Verify: build + tests; AI tab shows Claude limits without sign-in
- [x] **12. Remove the paired phone drop (drop.oyenza.com)**
  - Covers: R3, R5 · Verify: build + tests; LAN phone drop works
- [x] **13. Remove the Oyen theme and character; Glass default**
  - Covers: R2 · Verify: build + tests; theme picker shows 4 themes
- [x] **14. Rebrand: identifiers, icon, version info, visible strings, docs, license**
  - Files: `Cargo.toml`, `res/`, `build.rs`, `paths.rs`, `autostart.rs`, `window.rs`, `app.rs`, `tools/make-icon.ps1`, docs
  - Covers: R8, R9, R10, R11
  - Verify: exe name, folders, Run value, icon, About
- [x] **15. Verify all acceptance criteria** and update their "Verified" lines in requirements.md.

## Implementation notes
- **Baseline (0.2.33, untouched, 2026-12-21):** `poni.exe` 10,207,232 B; after 17 min running with the user
  using it: 108.3 MB working set, 86.0 MB private, 93 s CPU (high for "at rest"; compare after the change).
  `cargo test --workspace`: poni 361 passed / 6 ignored, poni-core 588 / 1, studio-diorama 21, studio-usage 208.
- Task 2: `site/` and `tools/make_world_places.py` stay until task 8 (prayer tests read `site/places`).
  `tools/tokens.py` + `design/` removed (they only fed the website). CI-only smoke/weight scripts removed with
  the author's CI; `ci.yml` rewritten as one Windows job (test, clippy, notices check, release build).
- Smoke check per task: a debug build started for 8 s (scratch script), not a release build each time; release
  builds run at the end (task 15). Tests run per task.
- Task 3: `poni-core::mediaremote` (Mac now-playing) and `third_party/mediaremote-adapter` removed; the Downloader
  is now one Windows add-on (`DOWNLOADER`). `tools/build-ffmpeg-min.sh` restored: it documents how the
  Downloader's `ffmpeg.exe` (from the author's `addon-downloader-1` pre-release) is built. Leftover
  `cfg!(target_os = "macos")` branches in shared files are dead code on Windows; they go with their files or in
  the rebrand task. Tests: poni 361, poni-core 582 (−6 Mac media tests), diorama 21, usage 208.
- Task 4: removed `updates.rs`, `services/update.rs`, `poni_core::update`, `data/update-keys.txt`, the tray's
  "Update to…/Check for updates…", Settings' Check now and the Update sheet, the Settings window's update row,
  the update notices and self-test scenes, and the add-on thread's one-off job runner (only updates used it).
  `poni_core::ielts::b64_decode` got its own copy of the base64 decoder (ielts goes in task 9). `SCENES` is now a
  slice, so removing scenes needs no count edits. Tests: poni 349, poni-core 569.
- Task 5: Caffeine page, `poni_core::caffeine`, `last_call.rs` (its reminder), the Settings window section, settings
  and store fields, scenes and tests removed. `addons::ALL` is now a slice. `PageKind::ALL` / `Section::ALL` stay
  fixed-size arrays (slices broke many `into_iter` uses): their lengths are edited per removal.
  `ui::InputLook::Box` is now unused (dead-code warning; cleanup in task 15). Tests: poni 328, poni-core 561.
- Task 6: Stocks page, worker, `poni_core::stocks`, store field, add-on entry, scenes and tests removed; the
  add-ons page's "free add-on" test now uses System. No requests to oyenza.trade remain. Tests: poni 325, poni-core 551.
- Task 7: the Japanese readings add-on, `romanize::JaDict` (`ja_dict.rs`), the 3.8 MB dictionary, `addons/ja/`,
  the Music page's offer, the auto switch-on, its scenes and `romanize_compare.rs` removed, with the `vibrato` and
  `ruzstd` crates and the mecab-ipadic notice. Japanese lyrics still get romaji from Windows' own analyzer where
  Windows has Japanese data; without it, kana lines read and kanji stay without romaji. Add-on file-check tests now
  use generated bytes. Also removed `data/update-sample.json` (left from task 4). Tests: poni 322, poni-core 538.
- Task 8: Prayer times and the Hijri calendar removed: `poni_core::{prayer,hijri}`, `services/{adzan,location,cities}.rs`,
  the Prayer page, its countdown pill (Classic and Pill), its notice and Stop, its Settings section, settings and state,
  `addons/sholat`, the prayer test fixtures, `site/` and `tools/make_world_places.py`. The app no longer asks Windows
  for the PC's location. Diorama's sun now always keeps the house's day (six to six). The self-test's Add-ons state
  scenes show the Downloader instead; add-on tests use a sample add-on. `ruzstd` is gone. Tests: poni 311, poni-core 494.
- Task 9: Health (steps from the Oyenza phone app), IELTS (already taken down upstream) and Meeting notes removed:
  their pages, `poni_core::{health,ielts,notes,notes_live}`, `services/{ielts,mic,ws,voice,notes,notes_live}.rs`,
  the meeting pill, the steps polling in the Oyenza worker, their settings, the self-test's IELTS and notes turns
  (local test servers) and scenes, and the add-ons' "taken down" list, which only IELTS used. Oyen's examiner
  drawing (`oyen::coach`), the IELTS and notes folders in `paths.rs` and two HTTP helpers went with them.
  Today's "Updated" line is empty until Today goes in task 10. Tests: poni 301, poni-core 443.
- Task 10: the Today page, `poni_core::agenda`, the day polling in the Oyenza worker, and the once-a-second stats
  sampler (`services/sysstats.rs`, only Today's tiles used it) removed, with `Command::{BlurText,OpenSystem,WantStats}`.
  The header now always shows the date. Self-test scenes that started on Today start on Focus. Tests: poni 290,
  poni-core 430.
- Task 11: the Oyenza account (`poni_core::oyenza`, `services/oyenza.rs`, `pages/oyenza.rs`, the tray's Oyenza menu,
  the Settings page's sign-in row, money and bill notices), Studio Pro (`Addon::pro`, `AppState::{studio_pro, set_pro,
  await_pro, pro_line}`, the add-on worker's Pro gate, the Add-ons page's Pro sheet) and Oyenza Inference
  (`studio_usage::oyenza`, `ProviderId::Oyenza`, the AI tab's connect flow, the "keep going" nudge) removed.
  AI usage is now an ordinary add-on, off until switched on (`Settings::ai_usage_on()`); the Downloader needs only
  its switch. `offset_minutes` moved to `poni_core::datetime`; the held-notice slot and its times moved to
  `state.rs`. The Settings page's top row now shows the app's icon, name and version (`version::APP_NAME`).
  The Downloader still fetches ffmpeg.exe and NOTICE.txt from the author's GitHub pre-release (GitHub, not an
  Oyenza host). Tests: poni 283, poni-core 409, usage 192.
- Task 12: paired phone drop removed (`poni_core::pairdrop`, `services/pairdrop.rs`, `examples/pairdrop_pc.rs`, the
  Shelf panel's pairing views, `PairCmd`, `PhoneView`). str0m, sha2 and hmac left the dependency tree, with their
  size profiles; notices regenerated. LAN phone drop untouched (its self-test scenes stay). Tests: poni 283,
  poni-core 385.
- Task 13: Oyen theme and character removed (`poni_core::oyen`, `poni/src/oyen.rs`, OYEN looks, Icon::Oyenza, the
  Settings window's "Oyenza account" section). Glass is the default; `"oyen"` in settings.json reads as Glass
  (`serde(alias)`). New `brand.rs` draws a placeholder app mark (lilac pill on a dark tile) until the real icon
  lands in task 14. Memory at start went from ~80 MB to ~91 MB: Glass keeps a copy of the screen behind the island.
- Task 14: visible name, version info, User-Agents, MiniMax header and texts now say Dynamic Island; exe
  `dynamic-island.exe` (`[[bin]]` rename, crate stays `poni`), data in `%APPDATA%\DynamicIsland` and
  `%LOCALAPPDATA%\DynamicIsland`, mutex, Run value and window classes renamed. Icon redrawn by the new
  `tools/make_icon.py` (lilac island on a dark tile). Kept on purpose: "Oyenza Studio Recorder" (a separate app)
  and `poni_core::addons::RELEASES` (add-on files are hosted on the original project's releases). README,
  PRIVACY and AGENTS rewritten for the fork; ARCHITECTURE renamed with a fork note (some sections are stale).
  Data from `%APPDATA%\Poni` is not migrated. Debug build at rest with Glass: ~104 MB.
- Task 15: `cargo test --workspace` passes (poni 276, poni-core 355, diorama 21, usage 192). `cargo clippy
  --workspace` has no errors; its warnings are style lints that were there before the fork. Release build
  `dynamic-island.exe` is 5.0 MB. Release build at rest: ~90 MB with Glass (the original measured 108 MB), and no
  TCP connection in 20 s at rest. No `oyenza.com/.app/.trade` host left in the code. The manual walk through every
  page is left to the user.
