# Design: Claude Code sessions on the island

Status: Done (revision 2) · Last updated: 2026-12-22 · Requirements: [requirements.md](requirements.md)

## Overview
Claude Code runs the island's own exe as a hook (`dynamic-island.exe --claude-hook`). That short-lived process
reads the hook JSON from stdin, keeps a few fields, sends them to the running island with `WM_COPYDATA` (the same
path the recorder uses) and exits. The island keeps a small table of sessions, draws a pill and a tab from it, and
shows notices on state changes. A built-in add-on "Claude Code" installs and removes the hooks.

## Current state
- `app.rs::island_wndproc` handles `WM_COPYDATA` only for the recorder (`recorder_message`, id
  `poni_core::recorder::COPYDATA_ID`).
- `app.rs::main_entry` already handles one helper mode before the single-instance mutex
  (`services::frames::ALLOW_ARG`).
- Built-in add-ons without files (`addons::SYSTEM`, `SCRIPT_READER`) only show or hide a tab; `AppState::addon(id)`
  gives their status.
- `activities.rs::current_activity` picks the live pill; `pill/live.rs` sizes it for the Pill theme.

## Approach
1. **Hook mode (R4).** `main_entry` checks `--claude-hook` first, before the log, the mutex and OLE. It reads stdin
   (at most 64 KiB), parses it with `poni_core::claude_code::HookInput`, builds a compact message, finds the island
   with `FindWindowW("DynamicIsland.Island")` and sends it with `SendMessageTimeoutW(WM_COPYDATA, SMTO_ABORTIFHUNG,
   500 ms)`. It always exits 0 and prints nothing. The exe is a GUI-subsystem binary, so no console window shows.
2. **Events (R5, R9).** Hooks registered: `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`,
   `Notification`, `Stop`, `SessionEnd`. Each event carries a short `detail` (100 characters at most): the prompt's
   first line for `UserPromptSubmit` (the session's task), a phrase built from `tool_name` and `tool_input` for
   `PreToolUse` (its action: "Editing app.rs", "Reading lib.rs", "Running: <description or command>",
   "Searching: <pattern>", "Fetching <host>", "Running an agent: <description>", "Updating its plan",
   "Using <tool>"), and the notification's `message` for a wait ("Claude needs your permission to use Bash"). Mapping:
   - `SessionStart` → known, idle; `UserPromptSubmit`, `PostToolUse` → working (`PostToolUse`, not `PreToolUse`,
     so an approved permission prompt flips the session back to working);
   - `Notification` with `notification_type` `permission_prompt` or `elicitation_dialog` → waiting; other types
     (`idle_prompt`, `auth_success`) change nothing;
   - `Stop` → done; `SessionEnd` → removed.
3. **Session table (R5, R6, R10).** `poni_core::claude_code::Sessions`: `Vec<Session>` keyed by session id, each
   with project name, state and `changed_at`. Pure, no I/O, unit-tested. Staleness: a working session with no event
   for 20 minutes counts as idle (an interrupted turn sends no `Stop`); any session with no event for 6 hours is
   dropped. The island schedules one wake at the earliest of these deadlines (the existing next-wake path), not a
   repeating timer, and none while the table is empty.
4. **Island state.** `AppState::claude: Sessions`. `AppEvent`-free: the message arrives on the UI thread in the
   window procedure, so `App::on_claude_message` applies it directly (with the same "app is borrowed" queue as the
   recorder). Messages are ignored while the add-on is off (R11).
5. **Pill (R6, R7), revision 2.** `Activity::Claude` only while a session waits: after recording and game, before
   media and timer; working sessions never take the pill. Drawing: a twelve-ray spark (lines, Claude orange
   #D97757), the latest waiting session's project in the same orange (cut with an ellipsis at 22 characters), and a
   grey "+N" chip when N more wait. Width from the text length (no canvas in `geom`). A click on it opens the
   Claude tab (`open_from_press`). Nothing moves, so it costs no frames at rest.
6. **Notices (R8).** On a change to waiting: `st.notify(Icon, accent, "Claude is waiting", project, 6 s,
   OpenPage(Claude))`; on a change to done: "Claude finished", project, 4 s. No sound. Repeated events for the same
   state don't repeat the notice.
7. **Tab (R9), revision 2.** `PageKind::Claude`, shown while the add-on is on (`pages/mod.rs::row`).
   `pages/claude.rs`: one three-line row per session, newest change first: a state dot (orange = waiting, white =
   working, dim = done/idle), the project, the state word and "2 min ago"; then the task; then the action (while
   working or waiting). Up to four rows, then "+N more". With no sessions: a short line on how it works. While the page is open
   it repaints once a minute for the "ago" text (next-wake, only while open).
8. **Add-on and hooks (R1, R2, R3).** `addons::CLAUDE_CODE` (built in, no files). Switching it on or off calls
   `services::claude_hooks::install(exe)` / `remove()` on the UI thread (a few KB of file I/O). The JSON edit is
   pure: `poni_core::claude_code::{install_hooks, remove_hooks}(text, command) -> Result<String, HookError>`.
   - Our entries are recognised by a command that ends with `--claude-hook`; install first removes old ones (a moved
     exe gets the new path), then appends one group per event: `{"hooks":[{"type":"command","command":"\"C:/…/
     dynamic-island.exe\" --claude-hook","timeout":5}]}`. Forward slashes, quoted, so Git Bash runs it as is.
   - Remove drops our entries, then empty groups, empty event arrays and an empty `hooks` object.
   - Writing: keep a one-time backup `settings.json.dynamic-island.bak`, write `settings.json.tmp`, then replace.
   - Key order is kept: turn on `serde_json`'s `preserve_order` feature. This brings four small crates into the exe
     (indexmap, hashbrown, foldhash, equivalent; the release exe is 5.08 MB with the whole feature). foldhash is
     Zlib, so its notice is written by hand (`tools/make_notices.py` BY_HAND).
   - Settings path: `CLAUDE_CONFIG_DIR\settings.json` when set, else `%USERPROFILE%\.claude\settings.json`.
   - Invalid JSON or a write error: the add-on stays off and its row says "Can't edit ~/.claude/settings.json".

9. **Click a session (R12), revision 3.** On `Start` and `Prompt` only, hook mode walks up its parent processes
   (ToolHelp snapshot, at most 16 steps) to the first one with a visible, unowned, titled top-level window and sends
   it as `w`. `Session::window` keeps the latest. A click on a row in `pages/claude.rs` pushes
   `Command::FocusClaude(window)`; `shell::focus_window` restores and raises it, else `shell::open_claude_app`.

10. **Over full-screen apps (R14), revision 5.** `App::claude_peek_until`: `fullscreen_hides` returns false until
    then. A waiting or finished change while `fullscreen_on` cuts the notice to `CLAUDE_PEEK_S` (4 s), sets the
    peek and `TIMER_CLAUDE_PEEK`, and calls `apply_fullscreen` (which raises the island). The timer ends the peek,
    waiting a second more while the pointer is on the island, as the game readout's peek does.

## File plan
- `crates/poni-core/src/claude_code.rs` (new): `HookInput`, message encode/parse, `Sessions`, `install_hooks`,
  `remove_hooks`, tests. `lib.rs`: `pub mod claude_code`.
- `crates/poni-core/src/addons.rs`: `CLAUDE_CODE` in `ALL`.
- `crates/poni/src/services/claude_hooks.rs` (new): settings path, install/remove with backup and atomic write;
  `send_hook()` for hook mode. `services/mod.rs`: `pub mod claude_hooks`.
- `crates/poni/src/app.rs`: hook mode in `main_entry`; `WM_COPYDATA` dispatch by id; `on_claude_message`; add-on
  switch calls install/remove; next-wake for staleness.
- `crates/poni/src/state.rs`: `claude: Sessions`, `claude_on()`.
- `crates/poni/src/activities.rs`, `pill/live.rs`, `pill/mod.rs`: `Activity::Claude`, priority, drawing, width.
- `crates/poni/src/pages/mod.rs`, `pages/claude.rs` (new): the tab.
- `crates/poni/src/pages/addons.rs`: the row's error line.
- `crates/poni/src/selftest.rs`: a Claude pill scene and a Claude page scene.
- `Cargo.toml`: `serde_json` with `preserve_order`.
- `README.md`: a short "Claude Code" section.

## Interfaces and data
```rust
// poni_core::claude_code
pub const COPYDATA_ID: usize = 0x4449_434C;      // "DICL"
pub const MESSAGE_MAX: usize = 2048;
pub enum Kind { Start, Prompt, Doing, Tool, Waiting, Stop, End }   // Doing = PreToolUse
pub struct HookEvent { pub session: String, pub project: String, pub kind: Kind, pub detail: String }
pub fn from_hook_input(stdin: &[u8]) -> Option<HookEvent>;  // None: an event we don't use
pub fn encode(e: &HookEvent) -> Vec<u8>;                   // {"v":1,"s":..,"p":..,"k":..}
pub fn parse_message(bytes: &[u8]) -> Option<HookEvent>;
pub enum State { Idle, Working, Waiting, Done }
pub struct Session { pub id, pub project, pub task, pub action: String, pub state: State, pub changed_at, pub seen_at: f64 }
pub enum Change { None, NowWaiting, NowDone }
impl Sessions {
    pub fn apply(&mut self, e: HookEvent, now: f64) -> Change;
    pub fn prune(&mut self, now: f64);
    pub fn active(&self, now: f64) -> usize;   // working (not stale) + waiting
    pub fn any_waiting(&self) -> bool;
    pub fn next_deadline(&self) -> Option<f64>;
    pub fn list(&self) -> &[Session];
}
pub fn install_hooks(settings: &str, command: &str) -> Result<String, HookError>;
pub fn remove_hooks(settings: &str) -> Result<String, HookError>;
```
Project and session strings are cut to 64 and 80 characters; the project is the last part of `cwd`.

## Error handling and edge cases
- Island not running, window not found, send timeout: hook mode exits 0 silently (R4).
- Unknown or malformed message: ignored (size, id, `v`, JSON checked as for the recorder).
- More than 32 sessions: the oldest one is dropped.
- Hook mode never writes the log (it runs on every tool call). The island logs only "hooks in place / taken out"
  and the rare waits / finished changes.
- While the add-on is on, the island checks the hooks at start and rewrites them only if they name another exe.
- The island is left out of screen capture (Glass), so its look is checked with the self-test pictures.
- An interrupted turn (Esc) sends no `Stop`: the 20-minute idle rule clears the pill; the next prompt fixes it.
- Both a debug and a release exe: whichever turns the add-on on writes its own path.

## Testing strategy
- poni-core unit tests: hook-input parsing for each event, notification types, encode/parse round trip and bad
  messages, the state machine (transitions, `Change` values, staleness, cap), `install_hooks`/`remove_hooks`
  (empty file, existing hooks kept, key order kept, re-install replaces the path, remove leaves the file as before,
  invalid JSON errors).
- poni tests: `current_activity` priority (waiting vs media, working vs media), tab shows only with the add-on on.
- Selftest scenes for the pill and the page (render without panics, size checks).
- Manual: switch the add-on on, run a real Claude Code session in the terminal and in the desktop app's Code tab,
  check working → waiting (permission prompt) → working → done, the notices, the tab; switch off and diff
  `settings.json` against the backup. Measure hook mode time with `Measure-Command`.

## Alternatives considered
- **Watching `~/.claude/projects/*.jsonl` transcripts:** no setup, but needs a folder watcher running all day and
  guessing states from log lines. Rejected: runs at rest, fragile.
- **A local HTTP or pipe server for hooks (curl in the hook):** a listener running all day, and curl quoting on
  Windows. Rejected: `WM_COPYDATA` needs nothing running at rest and is already used.
- **A separate tiny hook exe:** faster start, but a second binary to ship and keep in step. Rejected for now; the
  main exe starts fast enough if hook mode runs before any setup (measured in testing).

## Risks
- The desktop app's Code tab may not run user hooks; then only terminal sessions show (checked in testing, noted).
- Hook start time on every tool call; if it's noticeably slow, drop `PostToolUse` and accept a stale "waiting"
  after an approval until the next prompt or stop.
- Claude Code may rename events or fields; parsing is lenient and unknown events are ignored.
