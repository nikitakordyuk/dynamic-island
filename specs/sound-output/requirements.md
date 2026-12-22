# Requirements: Sound output on the music page

Status: Done (switching between two real devices left to check by hand) · Last updated: 2026-12-22

## Goal
Choose where Windows plays sound (speakers, headphones, the monitor) from the island's music page, the way
Windows Settings > System > Sound > "Choose where to play sound" does, without opening Settings.

## Context
- `services/audio.rs` already watches the default output (Core Audio, `IMMNotificationClient`) for the volume HUD;
  it sleeps until Windows reports a change.
- The music page is `pages/media.rs` (a session, or the "Nothing playing" state).
- Windows has no public API to change the default output. Every switcher (SoundSwitch, EarTrumpet) uses the
  undocumented `IPolicyConfig` COM interface, stable since Windows 7.

## Acceptance criteria
- **R1.** WHILE the music page is open THE SYSTEM SHALL show the current output device's name with a speaker icon
  as a small button (with or without music playing).
  - Verified: [x] self-test picture `page-media` (speaker and "Portable Speaker" on the source line); empty state draws it at the top right (not pictured)
- **R2.** WHEN the user clicks it THE SYSTEM SHALL list every active output device in the page: its name
  ("Speakers"), its device ("JBL Flip 7") and a mark on the current one, as Windows Settings does.
  - Verified: [x] self-test picture `page-media-outputs`; real devices read by `outputs()` (not seen on screen)
- **R3.** WHEN the user picks a device THE SYSTEM SHALL make it Windows' default output (default device and
  multimedia roles, as Settings does) and close the list; the button then shows its name.
  - Verified: [x] `policy_config::tests::sets_the_current_default_again` (ignored by default, run by hand: passes); switching between two real devices not tried
- **R4.** WHEN a device is plugged in, removed or made default elsewhere THE SYSTEM SHALL update the button and the
  list from Windows' own notifications, without polling.
  - Verified: [x] device notifications wake the worker and `report_outputs` runs; not tried by unplugging
- **R5.** IF switching fails THEN THE SYSTEM SHALL keep the old device and show a short notice "Couldn't switch the
  sound output".
  - Verified: [x] `AppEvent::OutputFailed` shows the notice; not triggered
- **R6.** WHEN the user clicks beside the rows or the pointer leaves the page THE SYSTEM SHALL close the list without a
  change. (Esc was dropped: the island has no keyboard focus outside text fields.)
  - Verified: [x] code path only; not tried by hand

## Non-functional requirements
- Nothing new runs at rest: the device list is read on the audio thread at start and on Windows' device
  notifications only. No new crate. All text in English.

## Assumptions
- The default communications device (used by calls) is left as it is, like Settings' main list does.
- Disabled and unplugged devices are not listed.

## Out of scope
- Per-app output, input devices, volume per device, spatial sound.

## Open questions
None.
