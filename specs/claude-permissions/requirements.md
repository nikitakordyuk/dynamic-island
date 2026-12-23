# Requirements: answer Claude's permission requests on the island

Status: Done · Last updated: 2026-12-22

## Goal
When a Claude Code session asks for permission to use a tool, the user can read what it wants and allow or deny it on
the island, without going back to the Claude app or the terminal.

## Context
- The island already knows its sessions through hooks (`specs/claude-code-sessions`): the installed hooks run
  `dynamic-island.exe --claude-hook`, which sends one short message and exits. A wait is known only from
  `Notification` (`permission_prompt`), which Claude Code sends after about six seconds.
- Claude Code has a `PermissionRequest` hook: it runs when Claude Code is about to ask, gets `tool_name` and
  `tool_input`, and may print a decision (`allow`, or `deny` with a message). Printing nothing decides nothing.
- By Claude Code's docs, a hook's "allow" can't approve what the user's deny rules refuse.
- This feature lets a click on the island run a command on the user's PC, so a wrong or forged click matters more than
  anywhere else in the app.

## User stories
- As the user, I want to see exactly what Claude asks to do, so I decide on facts, not on a tool's name.
- As the user, I want to allow or deny it with one click over whatever I'm doing, so the session isn't left waiting.
- As the user, I want to stop being asked about something I always allow, without going to Claude's own prompt.
- As the user, I want Claude's own prompt to keep working, so the island is a shortcut and never the only way.

## Acceptance criteria
- **R1.** WHEN the user switches on "Answer permission requests" (its own switch, off by default, shown while the Claude
  Code add-on is on) THE SYSTEM SHALL add a `PermissionRequest` hook to Claude Code's settings file, and WHEN it is
  switched off SHALL remove only that hook.
- **R2.** WHEN a session asks for permission THE SYSTEM SHALL show a card on the island with the project, the tool and
  what it would do: the whole command for Bash and PowerShell, the file's full path for edits and writes, the address
  for web requests, the tool's name and input for anything else.
- **R3.** IF the text doesn't fit the card THEN THE SYSTEM SHALL say that it is cut and let the user scroll all of it
  before allowing. Line breaks, control and direction-changing characters SHALL be shown as visible marks, so a command
  can't look like another one.
- **R4.** WHEN the user clicks "Allow" THE SYSTEM SHALL allow that one request only; WHEN the user clicks "Deny" THE
  SYSTEM SHALL deny it, and Claude is told that the user denied it.
- **R5.** THE SYSTEM SHALL NOT allow anything without a click on "Allow" (or on R14's "Always allow") made on that card: not on a timeout, on an
  error, when the island closes, by a key press, or by a click that began before the card had been on screen for
  half a second.
- **R6.** WHEN the request isn't answered on the island (ignored, dismissed, timed out, the island not running) THE
  SYSTEM SHALL decide nothing, so Claude's own prompt handles it as it does today.
- **R7.** WHEN Claude Code reports that the request is settled (its tool ran, the turn stopped, a new prompt came, the
  session ended) or its hook process is gone THE SYSTEM SHALL take the card away. Claude Code doesn't tell a hook that
  the user answered in Claude's own prompt, so while an allowed command still runs its card can linger; a click on such
  a card SHALL change nothing (Claude Code ignores it, checked both ways).
- **R8.** WHILE several requests wait THE SYSTEM SHALL show them one at a time, oldest first, with how many more wait;
  answering one never answers another, and the next one waits out R5's half second again.
- **R9.** WHILE a request waits THE SYSTEM SHALL keep the orange pill and the session's row in the Claude tab as they are
  today, and opening that row SHALL offer the same card again.
- **R10.** WHEN a request comes while a full-screen app is in front THE SYSTEM SHALL show the card for a few seconds as
  other Claude notices, and leave the request unanswered when it hides.
- **R11.** Questions with choices (`AskUserQuestion`), plan approval (`ExitPlanMode`) and requests for access (MCP tools
  named `request_access` and `request_full_control`, as computer use has) SHALL NOT get Allow and Deny on the island:
  they show as "waiting", and a click opens Claude. (Access added 2026-12-23: the Claude app asks for it in its own
  window even after a hook allowed the call, so Allow did nothing the user could see.)
- **R12.** THE SYSTEM SHALL take a decision's request only from its own hook process and give the answer only to the
  process that asked, so another program's window message can neither show a card nor answer one. What can't be ruled
  out (a program already running as the user) is written down in the design.
- **R13.** WHEN Claude Code offers a lasting permission with the request THE SYSTEM SHALL show a third button, "Always…".
  IF it offers none, or one the island doesn't fully understand, THEN there is no such button.
- **R14.** WHEN the user clicks "Always…" THE SYSTEM SHALL change nothing yet and show, on the same card, every rule in
  full, and how far it reaches: this project, all projects, or until this session ends. Only a click on "Always allow"
  there applies it and allows the request; "Back" returns to the request. R3 and R5 hold for this step too.
- **R15.** THE SYSTEM SHALL pass on exactly what Claude Code offered, never a wider or edited rule. A rule that covers
  every use of a tool SHALL be marked as such. A mode that switches permission checks off SHALL never be offered.

## Non-functional requirements
- Nothing runs at rest: the hook process lives only while its request waits, and the island polls nothing.
- No network, no open port.
- The log says that a request was allowed or denied and for which tool, never the command, path or input.
- An island that hangs or crashes never holds a session for longer than the hook's own time limit.

## Assumptions
- "Always allow" is what Claude Code itself suggests for the request. Checked on real sessions (2026-12-22): for commands
  and web pages it is a rule saved in the project's `.claude/settings.local.json` (`Bash(mkdir -p sub)`,
  `WebFetch(domain:example.com)`); for edits, and for commands that only touch files, it is "accept edits" until the
  session ends. After either, Claude Code stopped asking.
- A saved rule is taken back in that file or in Claude, not on the island.
- Allow needs one click, not a second confirmation, also for commands that look dangerous; R2, R3 and R5 are the guard.
- Checked on real sessions (Claude Code 2.1.351, driven as an app drives it, 2026-12-22): Claude's own prompt comes at
  once, while the hook still waits. Allow and Deny from the hook work and withdraw that prompt; a hook that ends without
  an answer leaves it as it is; an answer that comes after Claude's own prompt was answered is ignored. The interactive
  terminal prompt was not checked (Claude Code was never set up there on this PC).
- A request is offered on the island for 5 minutes at most; after that only Claude's own prompt answers it.
- Card text is in English, as the rest of the app.

## Out of scope
- Writing or editing a rule or a command on the island, a list of saved rules, typing a reason for a denial.
- Answering Claude's questions or approving plans from the island.
- Keyboard shortcuts for Allow and Deny.
- Other agents (Codex, Cursor and so on).

## Open questions
None.
