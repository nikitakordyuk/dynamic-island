# Tasks: answer Claude's permission requests on the island

Status: Done · Last updated: 2026-12-22 · Design: [design.md](design.md)

- [x] 1. `poni_core::claude_ask`: request, visible text, "always" lines, decision JSON, table; tests (R2–R4, R7, R8, R11, R13–R15)
- [x] 2. `poni_core::claude_code`: second hook in install/remove/check, "ask" message, call hash; tests (R1, R7)
- [x] 3. `services/claude_ask.rs`: the hook's side and the island's thread (R4–R7, R12)
- [x] 4. State, events, commands, `Mode::Ask`, time on screen, full-screen, clicks (R5–R10)
- [x] 5. The card, `pages/claude_ask.rs`, and "Review" in the Claude tab (R2, R3, R8, R9, R13, R14)
- [x] 6. The switch in Pop-ups; hooks rewritten (R1)
- [x] 7. Self-test scenes; checks with two real processes; live Claude sessions (all)
- [x] 8. README, spec statuses, tests, clippy, commit, install

## Implementation notes
- Verified 2026-12-22 on real processes and real `claude -p` sessions: allow, deny, always (rule saved, no second request),
  no answer, island gone, another exe, too long, several at once. Not verified: the Claude desktop app by eye, the
  interactive terminal prompt, a card over a real full-screen app.
- A `*` in a rule Claude Code offers is a wildcard even when it came from the command itself; the card says so.
- One self-test island runs at a time: wait for the last one to end.
