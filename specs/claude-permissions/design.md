# Design: answer Claude's permission requests on the island

Status: Done · Last updated: 2026-12-22 · Requirements: [requirements.md](requirements.md)

## Overview
A second hook, `dynamic-island.exe --claude-ask`, runs on `PermissionRequest`. It opens a one-time private pipe, tells
the island about it, hands over the request and waits. The island shows a card with Allow and Deny; a click writes one
word into that pipe, the hook prints the decision for Claude Code and exits. Without a click the hook exits silently, and
Claude's own prompt, on screen all along, decides.

## Current state
- `services/claude_hooks.rs`: `set(on)` edits Claude's settings file, `hook_main` is the short hook mode, `send` passes
  one message to the island with `WM_COPYDATA` (2 KB at most, one way). None of it can carry an answer back.
- `poni_core::claude_code`: `install_hooks` / `remove_hooks` / `has_hooks` know one command, ending in `--claude-hook`.
- A Claude wait is a `Notice` (one title, one line, `Mode::Notice`), and hover doesn't open the island over it.

## Approach
1. **The hook (R1, R6).** Registered for `PermissionRequest` with matcher `*` and `"timeout": 310`, only while the new
   setting `Settings::claude_ask` (default false) and the add-on are both on. `ask_main`:
   - reads stdin (64 KB at most; more: exit silently, Claude's prompt handles it);
   - for `AskUserQuestion` and `ExitPlanMode` sends the usual "waiting" message and exits (R11);
   - creates `\\.\pipe\DynamicIsland.Ask.<32 random hex digits>`: first instance only, one client, local only, default
     access rights (the user's own account);
   - sends the island a `WM_COPYDATA` "ask" message with the pipe's name; if there is no island, or it doesn't connect
     within 2 seconds, exits;
   - writes the request, reads the answer, prints the decision. A watchdog thread ends the process silently after
     300 seconds. Every error is a silent exit 0, which decides nothing.
2. **Who is on the other end (R12).** Both sides ask Windows for the process at the other end of the pipe and compare
   its exe path with their own: the island checks the pipe's server, the hook checks that the client is the process that
   owns the island window. A mismatch closes the pipe. The hook looks for the island window
   of its own exe, so another copy's island is never asked. The request itself never travels in a window message.
3. **Waiting (non-functional).** One island thread per request: connect, check, read, post `AppEvent::ClaudeAsk`, then
   sleep in `WaitForMultipleObjects` on the hook's process and the answer's event. It ends when either fires. No polling,
   and no thread while nothing waits. At most 8 requests are held; more are left to Claude's own prompt.
4. **The request (R2, R3).** `poni_core::claude_ask::Request`, pure and unit-tested, from `tool_name` and `tool_input`:
   a headline ("Run a command", "Edit a file", "Write a file", "Open a web page", "Use <tool>"), the main text (the whole
   command, the full path, the URL) and every other field of the input as `name: value` lines, so nothing Claude asks for
   is hidden (`run_in_background`, a file's new text). Claude's own `description` is labelled "Claude says", since it is
   not what runs. `visible_text` shows control characters, zero-width and direction-changing ones as `[U+202E]`.
5. **The table (R7, R8).** `Asks`: oldest first, each with an id, session, project, request and the time it was first
   drawn. Settled by: the hook's process ending; `PostToolUse` of the same session with the same tool and input (compared
   by a hash that both hooks compute); the session's `Stop`, `UserPromptSubmit` or `SessionEnd`. Another tool's
   `PreToolUse` settles nothing: Claude runs tools side by side.
6. **The card (R2–R5, R8–R10).** `Mode::Ask`, drawn by `pages/claude_ask.rs` in every theme, 480 wide:
   - the orange spark, the project, the headline, and "1 of 3" when more wait;
   - the text in a fixed-width font on a darker field, up to 8 lines, then it scrolls with the wheel (a file's contents
     are cut after 40 lines, saying so: the path is what is asked);
   - Deny, Always… (R13) and Allow at the bottom right, the same size, Allow in Claude orange.
   Allow is dim until the card has been drawn for 0.5 s, and, for a text that scrolls, until its end was reached ("Scroll
   to the end to allow"). A press that began before that doesn't count. No key does anything.
   It comes up instead of the "Claude is waiting" notice, stays 20 seconds (4 over a full-screen app), longer while the
   pointer is on it, and hover doesn't open the island. A click elsewhere on it opens the Claude app, as today. After it
   hides, the orange pill stays; in the Claude tab a session with a request shows "Review", which opens the same card.
7. **The answer (R4).** A click sends `allow` or `deny` to that request's thread and removes the card at once. The hook
   prints `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`, or `deny` with
   `"message":"The user denied this request."`. `updatedInput` is never sent, so a click can't change the command.
8. **Always allow (R13–R15).** `PermissionRequest` carries `permission_suggestions`. `Request::always` reads them into
   lines to show, and is `None` (no button) unless every entry is one of:
   - `addRules` with `behavior: allow`: each rule as `Bash(npm run test:*)`; a rule without content, or `*`, reads "Any use
     of Bash" in orange;
   - `setMode` with `mode: acceptEdits`: "Accept all file edits". Any other mode, `bypassPermissions` above all: no button;
   - `addDirectories`: "Also work in <folder>".
   The reach comes from `destination`: `session` "Until this session ends", `localSettings` and `projectSettings` "In this
   project" (the second adds "shared through its repository"), `userSettings` "In all your projects"; an unknown one: no
   button. A `*` in a rule is explained under it ("* stands for anything"): Claude Code reads one as a wildcard even where
   it was a plain part of the command. The click on "Always…" turns the card to this second step, which starts its own half second and scroll rule.
   "Always allow" sends the word `always`; the hook process, which kept Claude's own entries, puts them unchanged into
   `updatedPermissions` next to `behavior: allow`. The island never sends a rule, so it can't widen one. Claude Code writes
   the file; the island doesn't touch it. The log says "claude: always allowed Bash", without the rule.
9. **The switch (R1).** Advanced settings → Pop-ups: "Answer Claude's requests here", "Allow or deny from the island;
   Claude's own prompt still works". Shown while the Claude Code add-on is on. It rewrites the hooks as the add-on's switch
   does (backup, temporary file, rename). Switching the add-on off removes both hooks.

## File plan
- `crates/poni-core/src/claude_ask.rs` (new): `Request`, `visible_text`, `Asks`, the decision's JSON, tests.
- `crates/poni-core/src/claude_code.rs`: `ASK_ARG`; install, remove and check for both hooks; the "ask" message; the
  tool-and-input hash in `PostToolUse` messages.
- `crates/poni-core/src/settings.rs`: `claude_ask`.
- `crates/poni/src/services/claude_ask.rs` (new): `ask_main` (the hook's side) and the island's thread.
- `crates/poni/src/services/claude_hooks.rs`: `set(on, ask)`.
- `crates/poni/src/pages/claude_ask.rs` (new): the card. `pages/claude.rs`: "Review".
- `crates/poni/src/app.rs`, `state.rs`, `events.rs`, `activities.rs`, `pill/mod.rs`: `--claude-ask`, `Mode::Ask`, its
  place above notices, time on screen, full-screen, hover, clicks.
- `crates/poni/src/settings_window.rs`: the switch. `crates/poni/src/selftest.rs`: scenes. `README.md`: a line.
- `crates/poni/Cargo.toml`: `windows` feature `Win32_System_Pipes`. No new crate.

## Error handling and edge cases
- The island quits or crashes: the pipe breaks, the hook exits silently.
- Two copies of the exe (a debug build, a moved one): paths differ, so no card.
- The answer can't be written (the hook just ended): the card goes, the log says so, Claude's prompt still decides.
- The log gets "claude: allowed Bash" or "claude: denied Edit", nothing of the input.
- The lock screen: a card isn't raised while the session is locked; it is there after unlocking if it still waits.

## Risks
- **A program already running as the user** can edit Claude's settings, send clicks to any window, or start this exe with
  a made-up request. It gains nothing it couldn't do without the island: an answer only goes to the process that asked,
  and only Claude Code acts on it. The checks in 2 keep out mix-ups and simple forgeries, not such a program.
- **A stale card** (R7) is harmless to Claude but may confuse. It leaves the screen after 20 seconds.
- **Claude Code changes the hook's format:** the hook then finds no known fields and exits silently.

## Testing strategy
- poni-core: requests for each tool, each kind of suggestion and the refused ones (unknown type, mode or reach), odd characters, long and missing fields, table order, each way of settling, hooks
  text in all four switch states with other people's hooks kept, the exact decision JSON.
- poni: Allow ignored before 0.5 s, before the end of a long text, and for a press begun earlier; the next card starts its
  half second anew.
- A real pipe between two processes of the built exe (`PONI_SELFTEST_SERVE_ASKS=<seconds>`, a test island that answers by
  itself; in debug builds only): allow, always (entries byte for byte), deny, no answer, island gone, wrong exe.
- Self-test pictures: a short command, a long one that scrolls, an edit, three waiting, the "always" step; light, dark and lilac glass.
- By hand, on a real session in the Claude app: allow, always (and no second request), deny, ignore, answer in Claude first, over a full-screen app.

## Alternatives considered
- **Answer through `WM_COPYDATA`:** any program could send the island's hook an answer; a pipe ties it to one process.
- **An HTTP hook to a local port:** Claude Code supports it, but it needs a port open all day and a secret in a file.
- **A `PreToolUse` hook:** runs before every tool call, also those that need no permission, and would slow each one down.
- **"Always allow" in one click:** quicker, but it lasts, and its rule can be wider than the command on the card.
- **Allow on the small notice:** one line can't show a whole command.
