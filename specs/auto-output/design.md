# Design: Automatic sound output

Status: Done · Last updated: 2026-12-22 · Requirements: [requirements.md](requirements.md)

## Overview
The audio worker stays as it is: it already sends `AppEvent::Outputs { list, default }` after every burst of
Windows device notifications. The app thread feeds each report to a small pure state machine, `AutoWatch`, which
remembers the last report and returns the device to switch to, if any; the app then sends `SetOutput` as a manual
pick does. The order lives in the settings; the music page's output list edits it.

## Current state
- `services/audio.rs`: `report_outputs` at start and after each burst of `DevicesChanged` / `DefaultChanged`.
- `app.rs`: `AppEvent::Outputs` stores `st.outputs` / `st.output_default`; `Command::SetOutput(id)` →
  `Services::set_output` → worker → `policy_config::set_default`; failure → `AppEvent::OutputFailed` → notice.
- `pages/media.rs`: `draw_outputs` lists the devices (radio dot, name, device), a row click sends `SetOutput`.

## Approach
`AutoWatch::update(list, default, order, now) -> Option<String>` (R2–R8), called on each report:
1. **Resolve the order** to connected ids (R7): for each entry, the connected device with its id, else the first
   connected device with the same name and device that no entry names by id. `first` = the first resolved one.
2. **Arrivals:** ids in this report and not in the last one are stamped `now` (`arrived`, kept 3 s); departures are
   dropped from it.
3. **Manual memory** (R10): `held` = the id picked by hand and when it disconnected. On a report where it is
   missing, the time is stamped; after 10 minutes away it is forgotten.
4. **Decide**, the first that applies:
   - **first report** (R2): switch to `first` if it isn't the default;
   - **the held device is back** within 10 minutes (R10): switch to it unless it is the default;
   - **the last default disconnected** (its id is missing from `list`) (R3): switch to `first` if it isn't the
     default (Windows' pick, or none yet);
   - **the default changed** (and the last one is still connected):
     - to the id the island asked for last (`expect`, set on every `SetOutput`, manual or automatic) → keep (R6); a
       manual one becomes `held`;
     - else, to the held device → keep (R10);
     - else, if it didn't arrive within 3 s, or a sound settings window is in front, it was picked in Windows →
       keep, and it becomes `held` (R6, R10);
     - else, to a device outside the resolved order, or lower in it than the last default (R4) → switch back to the
       last default;
     - else keep (R5): a device higher in the order, or the last default was outside it.
   `held` ends only after 10 minutes away or at another manual pick; Windows' own switches don't touch it.
5. **Loop guard** (R8): switches made in the last 10 s are counted; a fourth is refused (and logged). Without
   device changes there is no fight to guard against: a default change with no device arriving is the person's.
6. Remember `list` ids and `default` for the next report (a report with no default keeps the last one, so a
   split burst still sees the old default gone). A switch the island asked for (`expect`) counts for 3 s. An empty order returns `None` at every step (rule off).

The app: `App::auto_output` (`AutoWatch`). In `AppEvent::Outputs` it calls `update` with `self.st.settings.auto_outputs`
and `Instant::now()`; a returned id goes to `Services::set_output`. `Command::SetOutput` (the list) calls
`auto.expect(id, true, now)` (manual); the rule's own switch calls `auto.expect(id, false, now)`. The rule never
switches while the self-test runs (its fake order). A failure is the existing `OutputFailed` path (R9).

**Log (R11).** `update` keeps the reason of its last decision (`why()`); `describe(old, new, order)` words the
difference between two reports (`None` when nothing changed, so repeated notifications add no lines). The app joins
them in one `sound:` line per change. The log stays on the PC, so it names the devices.

Why the last default disconnecting beats a pending `expect`: an unplug while a switch is on its way still ends on
the order's first device.

**List (R1).** In `draw_outputs`, each row gets a 20 DIP mark at its right: the place number on an accent disc
when the device is in the order, a faint ring otherwise (with a "+" on hover). A mark click toggles it in
`st.settings.auto_outputs` (add at the end with id, name, device; or remove) and sends `Command::SaveSettings`; it
doesn't pick the row. Entries of the order that aren't connected follow the connected rows, dimmed, with
"Not connected" under the name and only the mark live. A footnote line ends the panel: "Numbered: played
automatically, the first connected one wins". `outputs_h` counts the extra rows and the line.

## File plan
| File | Change | Covers |
|---|---|---|
| `crates/poni-core/src/settings.rs` | modify: `AutoOutput { id, name, device }`, `Settings::auto_outputs: Vec<AutoOutput>` (serde default: empty) | R1, R7 |
| `crates/poni/src/services/auto_output.rs` | new: `AutoWatch`, pure, with unit tests | R2–R8 |
| `crates/poni/src/services/mod.rs` | modify: `pub mod auto_output` | — |
| `crates/poni/src/app.rs` | modify: `auto` field, `Outputs` and `SetOutput` hooks | R2–R6, R9 |
| `crates/poni/src/pages/media.rs` | modify: marks, dimmed rows, footnote, height | R1 |
| `crates/poni/src/selftest.rs` | modify: `seed_outputs` puts Headphones 1, Digital Output 2 and a disconnected "DELL" 3 in the order, so `page-media-outputs` shows it | R1 |
| `README.md` | modify: one line under the music page | — |

## Interfaces and data
- Settings JSON: `"auto_outputs": [{"id": "{0.0.0.00000000}.{…}", "name": "Headphones", "device": "PRO X3 LIGHTSPEED"}, …]`.
  Older files read as empty (rule off). No `SETTINGS_VERSION` bump.
- `AutoWatch::update(&mut self, list: &[Output], default: Option<&str>, order: &[AutoOutput], now: Instant) -> Option<String>`;
  `AutoWatch::expect(&mut self, id: &str, manual: bool, now: Instant)`; `matches(order, list)` (per entry, the connected id), also used by the list's marks.

## Error handling and edge cases
- No device of the order connected → `None`, Windows' choice stays.
- `default` is `None` (no output at all) → nothing to do; the next report decides.
- Split bursts (the device list and the new default come in two reports): the arrival stamp and the "last default
  disconnected" check both carry over to the next report, so either order of the two ends the same.
- Display off: an HDMI/DP monitor's endpoint can disappear and come back; if it was the default, R3 moves sound to
  the order's first device, and its return is a device of the order (kept if Windows switches to it).

## Testing strategy
- Unit tests in `auto_output.rs`: start picks headphones / Realtek when headphones are missing / nothing when the
  order is empty or nothing connected; headphones unplugged → Realtek even if Windows chose JBL or DELL; JBL arrives
  and Windows switches → back to the previous default; same JBL picked in Windows settings later → kept; headphones
  return → no switch; manual pick of JBL → kept, JBL leaves → first; id changed but name+device match; loop guard;
  split burst; JBL picked by hand, off and on within 10 minutes → back to JBL (and Windows' own switch kept), after
  10 minutes → reverted; held forgotten after another pick.
- Self-test picture `page-media-outputs` shows the marks, a dimmed row and the footnote.
- By hand, on the person's PC: restart the island with JBL as default; unplug the headphones' dongle; connect the JBL.

## Alternatives considered
- Run the rule in the audio worker: it would need the order sent over; the app already has the settings and the
  report, and the logic is pure either way.
- An "Auto" switch plus order in the Settings window: farther from the list where devices are picked; the person
  chose the list.
- Re-assert the order's first device on every change: would undo the person's manual picks and headphone reconnects
  they don't want switched.

## Risks
- Windows' own switch on connect may come later than 3 s after the device appears on some drivers; then it's
  treated as a manual change and kept. The window is one constant to tune.
- `IPolicyConfig` stays undocumented (as in `specs/sound-output`).
