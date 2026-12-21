# Design: Slim down and rebrand the fork as "Dynamic Island"

Status: Done (manual walk left to the user) · Last updated: 2026-12-21 · Requirements: [requirements.md](requirements.md)

## Overview
Remove one feature at a time, compiler-driven: delete the feature's modules, then fix every place the compiler
reports, run the tests, run the app, commit. Least entangled parts go first, the Oyenza account (which the most
code depends on) goes last, then the rebrand. Each step is one commit on branch `slim-down-rebrand`, and after
each commit the app builds and starts, so the work can pause anywhere and any step can be reverted alone.

## Current state
- The features are spread across a few hub files rather than isolated plug-ins. Rough reference counts
  (outside the Mac app): `app.rs` — Oyenza 142, Notes 134, Prayer 107, IELTS 103; `state.rs` — Oyenza 64;
  `pages/mod.rs` — Oyenza 69; `selftest.rs` (screenshot self-test with sample data for every page) — 100+ each;
  `settings_window.rs` — Caffeine 91, Prayer 49.
- Pages are listed in `PageKind` and `pages::tabs()` (`crates/poni/src/pages/mod.rs`); add-ons in
  `poni_core::addons` (`crates/poni-core/src/addons.rs`) with on/off state in `AppState::addon()`.
- Studio Pro: `AppState::studio_pro()` (`state.rs`) returns the server's answer for a signed-in Oyenza account;
  `pages/addons.rs::needs_pro`, `Settings::ai_usage_on(pro)`, `state.rs` Downloader offer, `app.rs` gates.
- Updates: `crates/poni/src/updates.rs` (when), `services/update.rs` (download + silent Setup),
  `poni_core::update` (`FEED_URL`), tray menu "Check for updates…", Settings "Check now".
- Phone drop: LAN server in `poni_core::phonedrop` + `services/phonedrop.rs`; paired mode through
  `drop.oyenza.com` in `poni_core::pairdrop` + `services/pairdrop.rs`.
- Oyen: `poni_core::oyen` (face geometry/SVG), `crates/poni/src/oyen.rs` (drawing, animation), `Theme::Oyen`,
  uses in `activities.rs`, `pill/*`, `tray.rs`, `icons.rs`.
- Names: `[[bin]] name = "poni"` in `crates/poni/Cargo.toml`; `res/poni.rc` (icon, version info "Oyenza Studio",
  "Jatevo Labs"); `paths.rs` (`%APPDATA%\Poni`, `%LOCALAPPDATA%\Poni`); `app.rs` mutex `Local\Poni.Island`;
  `autostart.rs` Run value `Poni`; `window.rs` classes `Poni.Island/Helper/Visual` and title `Poni`.
- Mac app: `crates/poni/src/mac/` (18.6k lines) behind `cfg(target_os = "macos")` in `main.rs` and a few files.

## Approach
Order of steps (each = one commit, see tasks.md):

1. **Baseline** — record exe size, memory at rest, `cargo test --workspace` result on the untouched code.
2. **Repository cleanup (R12)** — delete `.github/workflows/*` except a trimmed `ci.yml` (Windows build + tests
   only), `site/`, `server/`, `installer/` (NSIS/Inno/MSIX of the author), Mac and website tools in `tools/`,
   `docs/brand/`, author release notes. No Rust changes.
3. **Mac app (R1)** — delete `crates/poni/src/mac/`, the `cfg(target_os = "macos")` branches and Mac-only
   dependencies (`objc2*`, `block2`, `dispatch2`, `p256`), `addons/downloader-mac`, `DOWNLOADER_MAC`.
4. **Author updates (R4)** — delete `updates.rs`, `services/update.rs`, `poni_core::update`; remove the tray item,
   the Settings row, the Update sheet and the "Update available" notice.
5. **Caffeine (R1)** — `pages/caffeine.rs`, `poni_core::caffeine`, `last_call.rs` parts, settings window section.
6. **Stocks (R1)** — `pages/stocks.rs`, `services/stocks.rs`, `poni_core::stocks`.
7. **Japanese readings (R1)** — `JAPANESE_READINGS` add-on, `romanize/ja_dict.rs`, `romanize_compare.rs`,
   `poni-core/data/ja-readings.dic.zst`, `addons/ja`, `tools/ja-dict`. Windows' own reading analyzer and the
   Korean/Chinese romanization stay (no download, no server).
8. **Prayer times (R1)** — `pages/prayer.rs`, `services/adzan.rs`, `services/cities.rs`, `poni_core::prayer`,
   `addons/sholat`, prayer parts of `activities.rs`, `pill/live.rs`, `pill/diorama.rs`, settings window.
   `services/location.rs` is removed only if nothing kept uses it.
9. **Health, IELTS, Meeting notes (R1)** — their pages, services (`ielts.rs`, `notes.rs`, `notes_live*.rs`,
   `ws.rs`), `poni_core::{health, ielts, notes, notes_live}`. `mic.rs` / `voice.rs` stay if the Screen recorder
   or dictation still use them, else go.
10. **Today (R1)** — `pages/today.rs`, `poni_core::agenda`, `res/apps/*.png`.
11. **Oyenza account, Pro, inference (R1, R3, R7)** — delete `pages/oyenza.rs`, `services/oyenza.rs`,
    `poni_core::oyenza`, `studio_usage::oyenza`; delete `AppState::studio_pro`/`set_pro`/`await_pro`/`pro_line`
    and make every gate "on": AI tab and Downloader are ordinary add-ons the user switches on.
    `Addon::pro` field removed.
12. **Paired phone drop (R3, R5)** — delete `poni_core::pairdrop`, `services/pairdrop.rs`, the "paired phones"
    part of `pages/shelf.rs`, `examples/pairdrop_pc.rs`, and the `str0m` WebRTC dependency if nothing else
    uses it. LAN phone drop (`phonedrop`) stays.
13. **Oyen theme and character (R2)** — delete `Theme::Oyen`, `poni_core::oyen`, `crates/poni/src/oyen.rs` and
    Oyen drawings in `activities.rs`, `pill/*`, `tray.rs`, `icons.rs`. Default theme becomes Glass.
14. **Rebrand (R8–R11)** — names and identifiers (below), new icon, version info, user-visible strings,
    `README.md`, `ARCHITECTURE.md`, `AGENTS.md` rewritten for the fork, `LICENSE` + `THIRD-PARTY-NOTICES.txt`.
15. **Verification (R3, R6, R13)** — tests, clippy, release build, network check, manual walk, memory after.

How a removal is done: delete the files, run `cargo check -p poni`, follow the errors (each one points at a
use of the removed code), delete or simplify that use. `selftest.rs` loses the scenes of removed pages.

## File plan
| File | Change | Covers |
|---|---|---|
| `.github/workflows/*` | delete all but `ci.yml`; trim `ci.yml` to Windows build + test + clippy | R12, R13 |
| `site/`, `server/`, `installer/`, `docs/brand/`, Mac/website `tools/*` | delete | R12 |
| `crates/poni/src/mac/`, Mac deps in `crates/poni/Cargo.toml`, `cfg(macos)` code | delete | R1 |
| `crates/poni/src/updates.rs`, `services/update.rs`, `poni-core/src/update.rs`, tray/settings entries | delete | R4 |
| `pages/{caffeine,stocks,prayer,health,ielts,notes,today,oyenza}.rs` | delete | R1 |
| `services/{stocks,adzan,cities,ielts,notes,notes_live,notes_live_tests,ws,oyenza,pairdrop,romanize_compare}.rs` | delete (`location`, `mic`, `voice` only if unused) | R1, R3, R5 |
| `poni-core/src/{caffeine,stocks,prayer/,health,ielts,notes,notes_live,agenda,oyenza,pairdrop/,oyen/,romanize/ja_dict}.rs` | delete | R1, R2, R3 |
| `studio-usage/src/oyenza.rs` + its uses in `lib.rs`, `pace.rs`, `alerts.rs` | delete | R3 |
| `crates/poni/src/oyen.rs` | delete | R2 |
| `crates/poni/src/{app,state,activities,commands,events,icons,tray,last_call,gfx,settings_window}.rs`, `pages/{mod,addons,settings,shelf,media,usage,downloads}.rs`, `pill/*`, `selftest.rs` | modify: drop uses of removed parts, open Pro gates | R1–R7 |
| `poni-core/src/addons.rs` | remove add-ons and `pro` field; Downloader notice from this repo | R1, R7 |
| `poni-core/src/settings.rs` | remove `Theme::Oyen` (+ `#[serde(alias = "oyen")]` on Glass), Glass `#[default]`, drop removed features' settings | R1, R2 |
| `addons/{ja,sholat,downloader-mac}`, `poni-core/data/ja-readings.dic.zst`, `res/apps/` | delete | R1 |
| `crates/poni/Cargo.toml` | `[[bin]] name = "dynamic-island"`, description; remove unused deps | R9, R13 |
| `crates/poni/res/poni.rc` → `app.rc`, `poni.ico` → `app.ico`, `build.rs` | new icon, version info "Dynamic Island" | R8, R10 |
| `tools/make-icon.ps1` | new: draws the icon with .NET `System.Drawing` and writes the `.ico` | R10 |
| `crates/poni/src/{paths,autostart,window,app}.rs` | new folder names, Run value, mutex, window classes/title | R9 |
| user-visible strings across `crates/poni/src` | "Oyenza Studio"/"Oyen"/"Poni" → "Dynamic Island" | R8 |
| `LICENSE`, `THIRD-PARTY-NOTICES.txt`, `README.md`, `ARCHITECTURE.md`, `AGENTS.md`, `PRIVACY.md` | rewrite for the fork; keep the original MIT copyright | R11 |

## Interfaces and data
- Identifiers (R9): exe `dynamic-island.exe`; `%APPDATA%\DynamicIsland` (settings, tasks, shelf);
  `%LOCALAPPDATA%\DynamicIsland` (cache, add-ons, logs); mutex `Local\DynamicIsland.Island`
  (`...SelfTest` for the self-test); HKCU Run value `DynamicIsland`; window classes `DynamicIsland.Island`,
  `.Helper`, `.Visual`; window title "Dynamic Island".
- Settings file: same JSON format. Removed features' keys are ignored on read (serde ignores unknown fields — to
  be confirmed per struct; where a struct uses `deny_unknown_fields`, it is dropped). `"theme": "oyen"` reads as
  Glass via `#[serde(alias)]`.
- `Addon` loses `pro: bool`. `Settings::ai_usage_on()` no longer takes the Pro flag.
- Crate names `poni`, `poni-core`, `studio-usage`, `studio-diorama` stay (assumption in requirements).

## Error handling and edge cases
- A removal that breaks a kept feature (e.g. `voice.rs` used by dictation, `location.rs` by the weather of a theme)
  is caught by the compiler; such modules stay and the spec notes it.
- First start after the rename starts with default settings (no migration, as agreed).
- If an Oyenza Studio install is present, both can run: different mutex, folders, Run value and classes.
- Hotkey clashes found during the manual walk are fixed in the step where they show up.

## Testing strategy
- After every step: `cargo check -p poni`, `cargo test --workspace`, `cargo build -p poni --release --locked`,
  start the app for a few seconds.
- End: `cargo clippy --workspace` (R13); `git grep -iE "oyenza\.(com|app|trade)"` and visible-string grep for
  "Oyenza|Oyen|Poni" in UI text (R3, R8); run the app with the AI tab and Shelf open and list its TCP connections
  with `Get-NetTCPConnection -OwningProcess` (R3); manual walk through every kept page, theme picker, tray menu,
  About, autostart toggle, LAN phone drop, Downloader (R2, R5, R6, R7, R9, R10); exe size and memory at rest
  versus the baseline.
- The self-test screenshot mode (`--selftest`) is kept working for the remaining pages as a regression check.

## Alternatives considered
- Hide removed features behind flags instead of deleting: smaller diff, easier cherry-picks, but the code stays
  as big and confusing for learning, and Oyenza calls could stay reachable. Rejected.
- Start a new app and copy kept parts in: cleaner, but much longer and riskier than subtracting. Rejected.
- Rename crates now: larger diff with no visible gain. Postponed (assumption).

## Risks
- Hub files (`app.rs`, `state.rs`, `selftest.rs`) are large; removals there may break unrelated behavior that the
  compiler cannot see (e.g. a timer that also served a kept page). Mitigation: small steps, app run after each.
- Cherry-picking future upstream fixes into files we changed or deleted will conflict more often (accepted).
- The Notifications page stays inactive outside a Store package (unchanged behavior).
- Effort: roughly 15 commits touching most of `crates/poni/src`; several sessions of work.
