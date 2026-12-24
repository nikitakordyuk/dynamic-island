# Requirements: Claude Code sessions on the island

Status: Done (revision 2; a real permission prompt left to check by hand) · Last updated: 2026-12-22

## Goal
Show on the island what the user's Claude Code sessions are doing (working, waiting for the user, done), so the
user can leave a session running and get back to it when it needs them, without watching the terminal or the app.

## Context
- The island shows live activities on the closed pill (`activities.rs`: `Activity`, `current_activity`), with
  priority rules (recording > game > media/timer > downloads).
- Short pop-ups are `Notice` (`state.rs`, `AppState::notify`).
- Built-in add-ons (Script reader, System) are switched on in the Add-ons page (`pages/addons.rs`,
  `poni_core::addons`) and then add a tab (`pages/mod.rs::row`).
- Another program already talks to the running island: Oyenza Studio Recorder sends `WM_COPYDATA` JSON messages
  (`app.rs::recorder_message`, `poni_core::recorder::parse_message`). Nothing runs at rest for it.
- Claude Code runs user-defined hooks (commands in `~/.claude/settings.json`) on session events and passes them a
  JSON object on stdin (session id, working folder, event name, notification text).

## User stories
- As the user, I want to see at a glance how many Claude Code sessions are working, so I know whether my agents
  are busy.
- As the user, I want the island to tell me when a session waits for my answer or permission, so I don't leave it
  blocked.
- As the user, I want a short notice when a session finishes, so I can review the result.
- As the user, I want to switch this on and off with one control, without editing config files by hand.

## Acceptance criteria
- **R1.** WHEN the user switches on the "Claude Code" add-on THE SYSTEM SHALL add its hooks to the user's Claude
  Code settings file (`%USERPROFILE%\.claude\settings.json`, or under `CLAUDE_CONFIG_DIR` when set), keeping every
  other setting and hook in that file unchanged.
  - Verified: [x] `claude_code::tests::keeps_everything_else_and_its_order`, `install_into_empty_and_missing_files`; real run: hooks written to the user's settings.json with a backup
- **R2.** WHEN the user switches the add-on off THE SYSTEM SHALL remove only the hooks it added and leave the rest
  of the file as it was.
  - Verified: [x] `keeps_everything_else_and_its_order` (off restores the text exactly); not yet switched off on the real file
- **R3.** IF the settings file is missing THEN THE SYSTEM SHALL create it; IF it exists but is not valid JSON THEN
  THE SYSTEM SHALL leave it untouched, keep the add-on off and say why on the Add-ons page.
  - Verified: [x] `refuses_files_it_cannot_read`; the Add-ons row's error line not seen on screen
- **R4.** WHEN Claude Code runs one of the island's hooks THE SYSTEM SHALL pass the event to the running island and
  exit within a fraction of a second, never block or fail the Claude Code session (exit code 0, nothing printed),
  and do nothing if the island is not running.
  - Verified: [x] hook mode timed at about 16 ms (first run 1.3 s while Windows scanned the new exe), exit 0; island not running: exits silently
- **R5.** WHEN a session gets a prompt or runs tools THE SYSTEM SHALL count it as working; WHEN it asks for
  permission or input THE SYSTEM SHALL count it as waiting; WHEN it stops THE SYSTEM SHALL count it as done; WHEN
  it ends THE SYSTEM SHALL forget it.
  - Verified: [x] `sessions_follow_events`, `reads_hook_input`; real `claude -p` session logged "oyenza-fork finished"
- **R6.** WHILE at least one session waits for the user THE SYSTEM SHALL show a Claude pill on the closed island:
  the Claude mark in Claude orange (#D97757), the waiting session's project in orange, and "+N" when N more
  sessions wait. WHILE sessions only work THE SYSTEM SHALL show no Claude pill (revision 2).
  - Verified: [x] `activities::tests::claude_shows_only_while_a_session_waits`; self-test picture `claude-activity` (orange mark, "api-server")
- **R7.** WHILE a session is waiting THE SYSTEM SHALL show the Claude pill above media and the timer (a recording
  and the game readout still come first); WHEN the user clicks it THE SYSTEM SHALL open the Claude tab.
  - Verified: [x] same test (game first, answered: gone); click opens the tab in `open_from_press` (not clicked by hand)
- **R8.** WHEN a session starts waiting THE SYSTEM SHALL show a notice for a few seconds, "Claude is waiting —
  <project>", with no sound; WHEN a session stops THE SYSTEM SHALL show "Claude finished — <project>". The project
  name is the last part of the session's working folder.
  - Verified: [x] fake events and a real session reach `on_claude_message` (log); the notice itself not seen (the island is left out of screen capture)
- **R9.** WHEN the user opens the island while the add-on is on THE SYSTEM SHALL offer a "Claude" tab listing the
  known sessions: project name, state (working / waiting / done), how long ago it last changed, the task (the
  user's last prompt, first line) and what the session does right now (for example "Editing app.rs",
  "Running: cargo test", or the permission it waits for). All text in English.
  - Verified: [x] self-test picture `page-claude` (task and action per row); `claude_code::tests::actions_read_well`; real `claude -p` with a Read tool reached the island
- **R10.** IF a session sends no event for a long time (it was closed without an end event) THEN THE SYSTEM SHALL
  drop it from the count, so the pill never stays on forever.
  - Verified: [x] `quiet_sessions_go_idle_then_away`, priority test (quiet session leaves the pill)
- **R11.** WHILE the add-on is off THE SYSTEM SHALL not show the tab or the pill and SHALL ignore hook messages.
  - Verified: [x] priority test (add-on off: no pill); tab filtered by `claude_on()`

- **R12.** WHEN the user clicks a session in the Claude tab THE SYSTEM SHALL bring that session's window forward
  (the terminal or the Claude app, restored if minimized); IF its window isn't known or is gone THEN THE SYSTEM
  SHALL open the Claude app (`claude://`). The exact terminal tab is not chosen (revision 3). A session of the Claude
  app SHALL open at its own chat, by the link the app gives for it (`claude://claude.ai/epitaxy/local_…`; the number
  comes from `CLAUDE_CODE_HOST_SESSION_ID`, which the app sets for each chat's processes) (added 2026-12-23).
  - Verified: [ ] process chain checked by hand (Claude Code → Claude helper → Claude app with a window); not clicked
    by hand yet

- **R13.** WHEN the user clicks a "Claude finished" notice THE SYSTEM SHALL bring that session's window forward (or
  open the Claude app at its chat), as a click on its row does; "Claude is waiting" does the same; the island stays closed (revision 4).
  - Verified: [ ] not clicked by hand

- **R14.** WHEN a session starts waiting or finishes while a full-screen app is in front (a game, a video, F11) THE
  SYSTEM SHALL show the island with the notice over it for 4 seconds, then hide the island again (revision 5).
  Exclusive full-screen games, which no window can cover, are out of reach. The island keeps raising itself for all
  4 seconds (a borderless app may take the top back), and the log names the window above it (revision 7).
  - Verified: [x] seen by the person over Kingdom Rush 5 (borderless), also after the island restarted under the game

- **R15.** WHILE a Claude notice (waiting or finished) shows THE SYSTEM SHALL NOT open the island when the pointer
  rests on it, so the notice can be clicked (R12, R13); when the notice ends, hover opens the island again on the
  pointer's next move (revision 6).
  - Verified: [ ] built; not tried by hand

- **R16.** WHEN a session's Stop comes 2 seconds or more after its last event THE SYSTEM SHALL count it as a new
  finish (a notice), also when the session was already done: a turn may begin without a prompt (Claude carrying on
  after a background task) and use no tool (revision 7).
  - Verified: [x] `sessions_follow_events` (a repeated Stop at once: no notice; 25 s later: a notice)

- **R17.** WHEN a session's Claude Code process ends without its last event (stopped by a time limit, Task Manager or
  a closed terminal) THE SYSTEM SHALL drop the session at once if it was working or waiting, with its permission
  requests; a finished one stays in the list, as its row leads to its chat. WHEN Claude Code itself stops the hook
  that waits for an answer THE SYSTEM SHALL no longer show the session as waiting. The process is followed by a wait
  that Windows wakes, not by polling (added 2026-12-24).
  - Verified: [x] `a_stopped_process_takes_its_unfinished_sessions`, `a_stopped_process_is_told_once`; live with a test
    copy: the process of a waiting session killed, and only its hook stopped;
    a real `claude -p` killed while it worked

## Non-functional requirements
- Nothing runs at rest: no polling, no file watching, no timer while no session is active. The island only reacts
  to hook messages; a timer for R10 or "how long ago" runs only while a session is known and stops after.
- The hook process starts and exits fast (target under 100 ms), sends one message and opens no window.
- Messages from other programs are checked (size limit, own message id, valid JSON) like the recorder's.
- No network. New crates: indexmap, hashbrown, foldhash, equivalent (serde_json's `preserve_order`, to keep the
  key order of the user's file); see design.
- The settings file is written safely: read, change, write to a temp file, replace; a backup of the previous file
  is kept next to it once.

## Assumptions
- Hooks are the source of truth. Claude Code in the terminal and in the Claude desktop app's Code tab both read
  `~/.claude/settings.json` hooks; to be checked during implementation by a real session.
- Events used: `UserPromptSubmit`, `PreToolUse` and `PostToolUse` (working), `Notification` (waiting), `Stop` (done), `SessionEnd`
  (gone), `SessionStart` (known). Exact names and payload fields are checked against Claude Code's docs in design.
- The hook command is the island's own exe with a flag (for example `dynamic-island.exe --claude-hook`); if the exe
  moves, switching the add-on off and on again fixes the path.
- "Done" sessions stay in the tab list until they end or go stale, but do not count on the pill.
- The stale timeout for R10 is a few hours (picked in design).
- Clicking a session in the list does not choose the terminal's tab (see Out of scope).

## Out of scope
- Choosing the exact terminal tab. Answering permission prompts: see `specs/claude-permissions`.
- Showing the session's messages, tool calls, cost or token use.
- Other agents (Codex, Cursor and so on).
- Reading Claude Code's transcript files.

## Open questions
None.
