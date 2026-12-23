# Requirements: clipboard history, Windows notifications, microphone and camera indicator

Status: Partially done (what the user has to check is under Verification) · Last updated: 2026-12-23

## Goal
The island keeps the last things copied, shows new notifications from the apps the user picks, and shows when a program
is using the microphone or the camera.

## Context
- **Clipboard.** `services/clipboard.rs` reads and writes text on request; nothing watches the clipboard. Windows' own
  history (Win+V) is on, on the user's PC.
- **Notifications.** The page, the notice and the rules exist (`pages/notifications.rs`, `services/notifications.rs`,
  `poni_core::notifications`) but are closed off, because the code expects a package identity. Checked on the user's PC
  on 2026-12-22 with a small unpackaged program: access is "Allowed" and the list can be read (19 entries, about 40 ms).
  Only the `NotificationChanged` event fails ("Element not found"). So no package and no certificate are needed, but the
  moment a new notification comes has to be learned some other way. Tried with one silent test notification: Windows'
  internal "toast published" state (WNF, undocumented) told the program after 14 ms and is silent otherwise; the banner's
  window appearing (a documented event) came after 85 ms, but only comes when Windows shows a banner. The notification
  folder gives no sign, and one look at the list costs about 60 million CPU cycles, so asking every second is out.
- **Microphone and camera.** The user's microphone is the PRO X3 LIGHTSPEED headset's. No camera is connected now.

## User stories
- As the user, I want to get back something I copied earlier, without copying it again.
- As the user, I want to see a new message on the island and open its app with a click.
- As the user, I want to notice at a glance that a program is listening to me or filming me.

## Acceptance criteria

### Clipboard history
- **R1.** WHEN the user switches Clipboard on in **+** THE SYSTEM SHALL add a Clipboard tab and keep what is copied from
  then on: text and pictures. It is off by default. While it is off, nothing watches the clipboard.
- **R2.** THE SYSTEM SHALL keep the history in memory only: at most 30 entries and 64 MB, the oldest going first. It
  SHALL be gone when the island closes or Clipboard is switched off, and nothing of it SHALL reach the disk or the log.
- **R3.** THE SYSTEM SHALL skip a copy whose program marks it as not for clipboard histories or monitors, as password
  managers do.
- **R4.** WHEN the user clicks an entry THE SYSTEM SHALL put it back on the clipboard, move it to the top and say
  "Copied". The same thing copied twice SHALL be one entry.
- **R5.** THE SYSTEM SHALL let the user remove one entry and clear all of them.

### Notifications
- **R6.** WHEN a new notification comes from an app that is on in the Notifications tab THE SYSTEM SHALL show who it is
  from and the message for 8 seconds, within about a second of its arrival. "Open", or a click on it, opens the app.
- **R7.** THE SYSTEM SHALL list the apps that sent notifications, each with a switch. WhatsApp, Telegram and Phone Link
  start on, the rest off, as the existing rules say.
- **R8.** Notifications that were already in Windows' list when the island started SHALL NOT be shown as new, and none
  SHALL be shown twice.
- **R9.** IF Windows doesn't allow reading notifications THEN the tab SHALL say so and offer Windows' settings. WHEN the
  user hides the tab THE SYSTEM SHALL stop listening.
- **R10.** The words of a notification SHALL live only in its notice: never on the disk, never in the log.

- **R16.** (Added with the design.) WHILE Windows' Do not disturb is on THE SYSTEM SHALL show no
  notices of other apps.

### Microphone and camera
- **R11.** WHILE a program uses the microphone and a microphone is connected THE SYSTEM SHALL show a microphone mark on
  the closed island. WHILE a program uses the camera and a camera is connected THE SYSTEM SHALL show a camera mark.
- **R12.** WHEN no microphone is connected THE SYSTEM SHALL show no microphone mark, and WHEN no camera is connected no
  camera mark. Plugging one in or out SHALL take effect without a restart.
- **R13.** WHEN the island is open and a mark is on THE SYSTEM SHALL name the program or programs using the device.
- **R14.** Each mark SHALL have its own switch in Settings, on by default.
- **R17.** (Added 2026-12-23.) WHILE a program uses the microphone and the microphone is muted, in Windows or by the
  headset's own button, THE SYSTEM SHALL show its mark crossed out, within half a second of the change.
- **R18.** (Added 2026-12-23.) WHILE the default microphone is switched off, in Windows or by the button of a Logitech
  headset that tells of it, THE SYSTEM SHALL show the crossed mark also with no program using it, and SHALL NOT open the
  microphone to know.
- **R15.** The marks SHALL NOT hide or push out what the closed island already shows (music, timer, Claude, clock).

## Non-functional requirements
- Nothing polls at rest. (Only while a program listens, the microphone's level is read ten times a second, for R17.) The clipboard, the devices and their use are followed through Windows' own change notices.
- Nothing is sent over the network.
- The marks stand still, so they cost no frames while they show.
- No new crate.

## Assumptions
- "Connected" is what Windows says. If the headset is switched off while its USB receiver stays in, Windows may still
  list its microphone.
- Clicking an entry only fills the clipboard; the user pastes with Ctrl+V.
- The WNF state isn't documented, so a Windows update may break it. Then the banner's window is the signal, and
  notifications without a banner (Do not disturb) are missed.
- Win+V keeps working beside the island's history.
- Windows' own banners stay on; the user can switch them off per app in Windows' settings.
- A full-screen app in front is treated as for the island's other notices.
- Text on the island is in English, as in the rest of the app.

## Out of scope
- Copied files, pinned entries, search in the history, pasting by itself, sync between devices.
- Replying to a message or dismissing it in Windows' list from the island.
- Muting the microphone or switching off the camera from the island.

## Open questions
None.

## Verification (2026-12-22)
| Criteria | How | Result |
|---|---|---|
| R1–R5 | unit tests; `clip_live` (text, picture, a copy marked private); self-test pictures; the built app read real copies | verified, except clicks on the page by hand |
| R6, R8, R16 | `notify_live`; the built app showed a real test notification, and none while Do not disturb was on | verified; a real Telegram message is for the user |
| R7, R9 | existing rules and page, unit tests, self-test pictures | verified, except refusing access in Windows' settings |
| R10 | read in the code: only app ids and names are saved, nothing of a notification is logged | verified |
| R11, R13 (microphone) | `capture_live`; the built app showed the mark while Settings' Sound page used the microphone | verified; the open island's line only in self-test pictures |
| R11, R13 (camera) | the monitor starts; no camera is connected | not verified |
| R12 | no camera, no mark | plugging in and out not verified |
| R17, R18 | unit tests on the headset's real frames; `headset_live`; the built app with the user pressing the button, photographed after each press, and after 24 minutes at rest | verified with the PRO X3 LIGHTSPEED; not verified: the button with no program listening, `mute_live` (Windows' switch; a game held the microphone), the headset switched off and on, other headsets |
| R14 | self-test picture of the switches | not switched by hand |
| R15 | unit test in four themes: the content keeps its size; self-test pictures | verified |
