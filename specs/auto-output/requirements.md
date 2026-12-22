# Requirements: Automatic sound output

Status: Done (checked by hand on the person's PC, 2026-12-22; revision 2: R2 only at sign-in, R4 spares picks made in sound settings) · R10 added at the person's request · Last updated: 2026-12-22

## Goal
Keep Windows from playing sound on a device the person didn't choose, above all a Bluetooth speaker that is
usually paired with their phone. At sign-in, and whenever the device in use goes away, sound goes to the first
connected device of a short ordered list (headphones, then the fallbacks); a device outside the list (the speaker)
plays only when picked by hand.

## Context
- `specs/sound-output` added the music page's output button and list (`pages/media.rs`), the device list from the
  audio worker (`services/audio.rs`, `AppEvent::Outputs { list, default }` at start and after each device
  notification Windows sends) and switching (`services/policy_config.rs`, `Command::SetOutput`).
- The island starts with Windows when "Start with Windows" is on, so "the island starts" is "sign-in".
- The person's devices: Headphones (PRO X3 LIGHTSPEED), Digital Output (Realtek(R) Audio), DELL AW2723DF (NVIDIA
  High Definition Audio), Speakers (JBL Flip 7, Bluetooth). Wanted order: headphones, Realtek, DELL; the JBL stays
  out of the list.

## User stories
- As the person, I want sound on my headphones at sign-in when they are connected, else on Realtek, else on the
  monitor, so that I never have to fix it by hand.
- As the person, I want the computer to stop grabbing my Bluetooth speaker when it connects or when my headphones
  go away, so that it doesn't interrupt what my phone plays on it.

## Acceptance criteria
- **R1.** WHILE the music page's output list is open THE SYSTEM SHALL show, at each device's right, its place in
  the automatic order (1, 2, 3…) or an empty mark; a click on the mark adds the device at the end of the order or
  takes it out (the others close up). A line under the rows says what the numbers do. Devices in the order that
  aren't connected are listed dimmed, so they can be taken out.
  - Verified: [x] self-test picture `page-media-outputs` (numbers 1–3, empty rings, a dimmed "Not connected" row, the footnote); clicks on the marks not tried by hand
- **R2.** WHEN the island starts at sign-in (Windows started it: the Run value's `--autostart` flag; a restart of
  the island by hand or after an update leaves the sound alone) AND the order is not empty THE SYSTEM SHALL make the first connected device of the order Windows' default output, unless it already is.
  - Verified: [x] `start_picks_the_first_connected_one`; checked by the person on their PC
- **R3.** WHEN the default output disconnects THE SYSTEM SHALL make the first connected device of the order the
  default, whichever device Windows chose in its place.
  - Verified: [x] `unplugged_headphones_go_to_realtek_whatever_windows_chose`, `a_split_burst_ends_on_the_same_device`; checked by the person (headphones unplugged)
- **R4.** WHEN Windows makes a device outside the order, or lower in the order than the previous default, the
  default by itself as it connects (the default
  changes within 3 seconds of a device appearing, and the island didn't ask for it) THE SYSTEM SHALL switch back
  to the previous default if it is still connected, else to the first connected device of the order, as soon as
  Windows reports the change. Not while a sound settings window is in front (Windows Settings, quick settings, the
  Sound control panel, the volume mixer, the island): picking a Bluetooth speaker there connects it first, and that
  is the person's pick, held as in R6 (the 3 seconds only tell Windows' own switch from the person's; they are not a wait).
  - Verified: [x] `the_speaker_grabbing_the_sound_as_it_connects_is_undone` (one report or two), `a_device_lower_in_the_order_doesnt_take_the_sound_as_it_connects`; outside the order checked by the person with the JBL, lower in the order not yet
- **R5.** WHEN a device of the order connects (the headphones come back) THE SYSTEM SHALL not switch to it by
  itself; if Windows switches to it on its own, that is kept, unless the previous default is higher in the order (R4).
  - Verified: [x] `returning_headphones_dont_take_the_sound`, `a_device_higher_in_the_order_may_take_the_sound_as_it_connects`
- **R6.** WHEN the person picks an output by hand (the island's list, or Windows' own settings at any other time
  than right after a device connected) THE SYSTEM SHALL keep it until that device disconnects (then R3).
  - Verified: [x] `the_speaker_picked_in_windows_later_is_kept`, `a_hand_picked_speaker_stays_and_comes_back_within_the_hold`
- **R10.** WHEN a device picked by hand disconnects and connects again within 10 minutes (the speaker switched off
  and on) THE SYSTEM SHALL make it the default again, and SHALL NOT undo Windows switching to it (R4 doesn't apply).
  The memory ends after 10 minutes away or at another manual pick (in the island or in Windows' settings).
  - Verified: [x] `a_hand_picked_speaker_stays_and_comes_back_within_the_hold`, `a_speaker_picked_in_windows_is_held_too`, `the_hold_ends_after_ten_minutes_away`, `another_pick_ends_the_hold`
- **R7.** THE SYSTEM SHALL store the order by device id together with its name and device ("Headphones",
  "PRO X3 LIGHTSPEED"); a connected device whose id isn't in the order but whose name and device match an entry
  takes that entry's place (a USB dongle in another port gets a new id).
  - Verified: [x] `a_new_id_with_the_same_name_takes_the_entry`, `settings::tests::auto_outputs_round_trip_and_default_to_none`
- **R8.** IF the rule would switch more than 3 times within 10 seconds THEN THE SYSTEM SHALL skip further switches
  until fewer than 3 fall within the last 10 seconds, so a flapping device or a fight with a driver can't loop.
  - Verified: [x] `the_loop_guard_stops_a_flapping_device`
- **R9.** IF an automatic switch fails THEN THE SYSTEM SHALL show the existing notice "Couldn't switch the sound
  output" and keep the device Windows chose.
  - Verified: [x] the rule's switch goes through `Services::set_output`, whose failure sends `OutputFailed` (code path only)
- **R11.** WHEN the outputs or the default change THE SYSTEM SHALL write one line to `poni.log`: what connected and
  went, the default before and after, each device's place in the order at that moment, the program in front, and
  what the rule did and why. The order is logged at start (with whether Windows started the island) and on each
  edit, and so is a pick in the island's list.
  - Verified: [x] `the_log_line_says_what_changed_and_why`; the lines in a real `poni.log` not seen yet (the self-test starts no audio service)

## Non-functional requirements
- Nothing runs at rest: the rule reacts only to the audio worker's device reports, which come from Windows'
  notifications. No timer, no polling, no new thread, no new crate.
- The choice logic is a pure function with unit tests.
- All UI text in English.

## Assumptions
- The rule is on while the order has at least one device; taking every device out turns it off. No separate switch.
- A restart of the island (by hand, after an update) does not count as a start for R2 (revision 2); only sign-in does.
- Only the default and multimedia roles change, as with a manual pick; the communications default (calls) is left
  as it is.
- If no device of the order is connected, the rule does nothing and Windows' choice stays (even the speaker).
- A manual pick is remembered only while the island runs (not across a restart), and for any device, in the order
  or not.
- Connecting the speaker from Windows' Bluetooth menu also counts as R4 (Windows switches by itself): sound stays
  where it was, and the speaker is then picked in the island's list.

## Out of scope
- The Pill and Diorama themes' music page (it has no output button yet).
- Input devices (microphones), the communications role, per-app output.
- Rules by time of day or by app.

## Open questions
None.
