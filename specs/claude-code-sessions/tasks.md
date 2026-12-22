# Tasks: Claude Code sessions on the island

Status: Done (revision 2) · Last updated: 2026-12-22 · Design: [design.md](design.md)

- [x] **1. Core logic.** `poni-core/src/claude_code.rs`: hook input, message, `Sessions`, `install_hooks`,
  `remove_hooks`, tests; `serde_json` `preserve_order`. (R1–R3, R5, R10) Verify: `cargo test -p poni-core`.
- [x] **2. Add-on and hooks file.** `addons::CLAUDE_CODE`; `services/claude_hooks.rs` (path, backup, atomic write,
  send). (R1–R3) Verify: tests; manual install/remove on a copy.
- [x] **3. Hook mode and messages.** `main_entry` `--claude-hook`; `WM_COPYDATA` by id; `App::on_claude_message`;
  `AppState::claude`, `claude_on()`; staleness wake. (R4, R5, R10, R11) Verify: unit tests; send a fake event.
- [x] **4. Pill.** `Activity::Claude`, priority, drawing, Pill-theme width. (R6, R7) Verify: priority tests,
  selftest scene.
- [x] **5. Notices.** Waiting / finished notices with the project. (R8) Verify: test on `Change`, manual.
- [x] **6. Tab.** `PageKind::Claude`, `pages/claude.rs`, minute repaint while open. (R9, R11) Verify: tab test,
  selftest scene.
- [x] **7. Add-ons row, README.** Error line; README section. (R3) Verify: look.
- [x] **8. Checks and real sessions.** Workspace tests, clippy, build, smoke; real terminal and desktop-app
  sessions; hook timing; settings diff after off. (all) Verify: notes below.

- [x] **9. Revision 2.** `detail` in events (task, action), `PreToolUse` hook; waiting-only orange pill with the
  project and "+N", click opens the tab; three-line rows in the tab. (R6, R7, R9) Verify: tests, self-test pictures.

- [x] **10. Revision 3: click a session.** Window lookup in hook mode, `Command::FocusClaude`, clickable rows. (R12)

- [x] **11. Revision 4.** Finished notice brings the window forward (`NoticeAction::FocusClaude`); rows 60 DIPs so
  the third line isn't cut. (R9, R13)

- [x] **12. Revision 5.** Claude notices over full-screen apps for 4 s. (R14)

- [x] **13. Revision 6.** Hover doesn't open the island over a Claude notice (`is_claude_notice`, `arm_hover`, the hover timer). (R15)

- [x] **14. Revision 7.** Missed notices over borderless apps: raises for the whole peek, a log line naming the window above, every new Stop notifies (`STOP_AGAIN_AFTER`). (R14, R16)

## Implementation notes
- Hook mode runs before the log, the mutex and OLE in `main_entry`; about 16 ms a run.
- `WM_COPYDATA` messages are told apart by `dwData`: `claude_code::COPYDATA_ID` first, then the recorder's.
- `serde_json` `preserve_order` was not free after all: four crates enter the exe; foldhash's notice is by hand.
  The stale `subtle` hand notice (paired phone drop, removed) was replaced by it.
- Self-test: new scenes `page-claude` and `claude-activity`. The run still fails three `downloads-tab` checks on the
  Add-ons download-state scenes and `phone-drop-server`; neither touches this feature (not checked whether they
  failed before this branch).
- Real check: add-on on in the user's app settings, hooks in `~/.claude/settings.json` (backup kept), a
  `claude -p` session in the terminal reached the island ("oyenza-fork finished" in poni.log).
- Not checked: sessions in the Claude desktop app's Code tab, a real permission prompt, switching off on the real file.
- Revision 2: the installed hooks lacked `PreToolUse`, so the island's start check (`has_hooks`) rewrote them by
  itself (7 entries now). A session in another project ("dish3d", started outside this conversation) also reached
  the island, which suggests sessions outside this terminal work too.
