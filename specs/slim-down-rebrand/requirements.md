# Requirements: Slim down and rebrand the fork as "Dynamic Island"

Status: Done (manual walk left to the user) · Last updated: 2026-12-21

## Goal
Turn the fork of Oyenza Studio 0.2.33 (`nikitakordyuk/dynamic-island`, upstream `lucacadalora/oyenza-studio`)
into the user's own Windows app "Dynamic Island": remove the features the user does not need, every tie to the
Oyenza brand, account and servers, and the author's update channel, while everything kept keeps working.
This is the base for the user's own features (separate specs, see Out of scope).

## Context
- Workspace crates: `poni` (Windows app, plus the Mac app in `crates/poni/src/mac/`), `poni-core` (pure logic),
  `studio-usage` (AI tab readers), `studio-diorama` (Diorama theme picture). ~116k lines of Rust without the Mac app.
- Pages: `PageKind` in `crates/poni/src/pages/mod.rs` (Media, Today, Shelf, Tasks, Focus, Ai, Oyenza, Health,
  Ielts, Notes, System, Script, Record, Prayer, Stocks, Caffeine, Downloads, Notifications).
- Add-ons: `crates/poni-core/src/addons.rs` (PRAYER_TIMES, JAPANESE_READINGS, SCRIPT_READER, SYSTEM, HEALTH, STOCKS,
  CAFFEINE, SCREEN_RECORDER, DOWNLOADER, AI_USAGE, IELTS, MEETING_NOTES).
- Themes: `Theme` in `crates/poni-core/src/settings.rs` (Classic, Oyen, Glass, Pill, Diorama).
- Studio Pro is decided by the Oyenza server through the signed-in account (`AppState::studio_pro` in
  `crates/poni/src/state.rs`); it gates the AI tab and the Downloader.
- Oyenza network ties: update feed `poni_core::update::FEED_URL` (`studio.oyenza.com/latest.json`) and the Setup
  it installs (`services/update.rs`, `updates.rs`); account and Pro (`services/oyenza.rs`, `poni_core::oyenza`);
  `inference.oyenza.com` device connect in the AI tab (`studio_usage::oyenza`); paired phone drop through
  `drop.oyenza.com` (`poni_core::pairdrop`); Today's agenda through oyenza.app (`poni_core::agenda`).
- Internal names kept by the author for upgrades: `poni.exe`, `%APPDATA%\Poni`, `%LOCALAPPDATA%\Poni`,
  mutex `Local\Poni.Island`, Run value `Poni`, window classes `Poni.*`.
- Baseline (local release build, 2026-12-21): builds in 3 m 15 s, `poni.exe` 10.2 MB, ~103 MB working set /
  79 MB private right after start.

## User stories
- As the user, I want my own island app with my own name, so that it is my project and not someone else's brand.
- As the user, I want only the features I may use, so that the app is lighter and the code is easier to learn.
- As the user, I want the app to never replace itself with the author's version and never talk to Oyenza
  servers, so that my changes stay and nothing depends on a third party's account.
- As the user, I want the AI usage tab and the video downloader without a paid account, since they run locally.

## Acceptance criteria
**Removed**
- **R1.** THE SYSTEM SHALL not contain the pages, add-ons, settings or code paths of: Oyenza account and money
  (`Oyenza`), Health, IELTS, Meeting notes, Prayer times (and the adzan sound), Stocks, Caffeine, Japanese readings
  add-on, Today (its agenda exists only through the Oyenza account), and the Mac app (`crates/poni/src/mac/`).
  - Verified: [ ] code search finds no `PageKind` variant or add-on for them; build passes
- **R2.** THE SYSTEM SHALL keep the Classic, Glass, Pill and Diorama themes and SHALL remove the Oyen theme and
  every drawing of the Oyen character (it is the author's brand, not covered by MIT). Glass is the default for a
  new install.
  - Verified: [ ] theme picker lists the four themes; a `settings.json` that names `Oyen` opens as Glass
- **R3.** THE SYSTEM SHALL make no network request to any `oyenza.com`, `oyenza.app` or `oyenza.trade` host,
  including the update feed, account sign-in, Pro checks, `inference.oyenza.com` and `drop.oyenza.com`.
  - Verified: [ ] code search for those hosts finds nothing outside LICENSE/notices; a run with the AI tab and
    Shelf open shows no such connection (`Get-NetTCPConnection` / resource monitor)
- **R4.** THE SYSTEM SHALL not check for, download or install updates from the author; the menu and Settings
  shall not offer "Check for updates" or an Update sheet.
  - Verified: [ ] code search; manual check of the tray menu and Settings
- **R5.** THE SYSTEM SHALL keep the Shelf's phone drop over the local network (QR code), and SHALL remove the
  paired-phone mode that goes through `drop.oyenza.com`.
  - Verified: [ ] manual: phone on the same Wi-Fi sends a file to the Shelf

**Kept and free**
- **R6.** THE SYSTEM SHALL keep these working as in 0.2.33: Media (music, synced lyrics, volume), Shelf, Tasks,
  Focus, the AI tab, and the add-ons System, Script reader, Screen recorder and Downloader, plus the clipboard,
  live activities on the collapsed island, "Start with Windows" and show-over-games FPS.
  - Verified: [ ] manual walk through each page; `cargo test --workspace` passes
- **R7.** WHEN the AI tab or the Downloader is switched on THE SYSTEM SHALL work without any account or
  Studio Pro (all former Pro gates removed).
  - Verified: [ ] manual: AI tab shows Claude Code limits; Downloader saves a test video

**Rebranded**
- **R8.** THE SYSTEM SHALL show the name "Dynamic Island" wherever people see the app's name (window title,
  tray tooltip and menu, Settings, About, installer-free exe version info, notifications), and SHALL not show
  "Oyenza", "Oyen" or "Poni" anywhere in the UI.
  - Verified: [ ] code search of user-visible strings; manual look at tray, Settings, About
- **R9.** THE SYSTEM SHALL use its own internal identifiers so it can run next to an installed Oyenza Studio:
  exe `dynamic-island.exe`, data folders `%APPDATA%\DynamicIsland` and `%LOCALAPPDATA%\DynamicIsland`,
  mutex `Local\DynamicIsland.Island`, Run value `DynamicIsland`, window classes `DynamicIsland.*`.
  - Verified: [ ] build output name; folders created on first start; registry Run value after toggling autostart
- **R10.** THE SYSTEM SHALL use a new app icon that is not the Oyenza/Oyen artwork.
  - Verified: [ ] exe icon in Explorer and tray
- **R11.** THE SYSTEM SHALL keep the MIT `LICENSE` with the original copyright line and add the user's line,
  and SHALL keep `THIRD-PARTY-NOTICES.txt` for the code still included.
  - Verified: [ ] file review

**Repository**
- **R12.** THE SYSTEM SHALL not contain the author's release, website, Store, Mac-signing and metrics workflows,
  the website (`site/`), the drop server (`server/`), or tools used only by removed parts.
  - Verified: [ ] `git ls-files` review
- **R13.** THE SYSTEM SHALL build with `cargo build -p <app crate> --release --locked` and pass
  `cargo test --workspace` and `cargo clippy --workspace` without errors.
  - Verified: [ ] commands run

## Non-functional requirements
- Windows 10/11 x64, MSVC toolchain (Rust 1.100.1, VS Build Tools 2026). macOS is no longer supported.
- Memory at rest and exe size must not grow versus the baseline; record both after the change.
- Existing behavior that saves CPU (nothing runs at rest unless switched on) stays.
- Every step leaves the app building and running, so the work can stop at any commit.

## Assumptions
- **Today** is removed (not kept as the user asked "keep the rest") because without an Oyenza account it shows
  nothing; a local Today (Windows calendar / weather) can come back in its own spec.
- The **Notifications** page works only in the author's Microsoft Store copy (package identity); it stays in the
  code but is inactive, as it is in any non-Store build. Revisit when/if the app gets an MSIX package.
- The Downloader keeps downloading yt-dlp and QuickJS from their official GitHub releases with the pinned SHA-256.
  Its license notice now comes from this repository instead of the author's release tag.
- Apple Music lyrics (optional token) and LRCLIB lyrics stay; they are not Oyenza services.
- Crate names `poni` / `poni-core` may stay internally for now to keep the diff and the learning curve small;
  only the exe and everything the user sees are renamed (R8, R9). Renaming crates can be a later cleanup.
- Data from the author's version is not migrated (no settings carried over from `%APPDATA%\Poni`).
- The local folder `C:\Users\nikit\ClaudeProjects\oyenza-fork` is renamed to `dynamic-island` when the app is closed.
- Hotkeys stay as the author set them; any clash with Flow Launcher (Alt+Space) is fixed if found.
- Fixes from the author are taken by hand with git (`git fetch upstream` + `git cherry-pick`), never by the app.
  The more the fork diverges, the more often a cherry-pick conflicts; that is accepted.
- The author's `AGENTS.md` (release, website, "names that stay") no longer applies and is rewritten for this fork.

## Out of scope
- Claude Code session status on the island — next spec (`claude-code-sessions`).
- Lilac ForestLilac colours (`#D6CCFC` / `#14111D`) for the Glass theme. Done later without a spec: Glass takes any colour (`Settings::glass_color`).
- An installer, MSIX package, auto-update of our own, code signing.
- Deciding finally on Tasks/Focus and Media vs FluentFlyout: the user will try them first.
- Detaching the fork from the upstream network on GitHub.

## Open questions
(none)
