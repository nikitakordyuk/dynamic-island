# Design: Sound output on the music page

Status: Done · Last updated: 2026-12-22 · Requirements: [requirements.md](requirements.md)

## Approach
1. **Device list (R1, R2, R4).** The audio worker (`services/audio.rs`) gets `list_outputs()`:
   `EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)`, and for each its id, `PKEY_Device_DeviceDesc` ("Speakers")
   and `PKEY_DeviceInterface_FriendlyName` ("JBL Flip 7"), plus the default id (`GetDefaultAudioEndpoint(eRender,
   eConsole)`). It sends `AppEvent::Outputs(Vec<Output>)` at start and whenever its `IMMNotificationClient` hears
   of a device added, removed, changed state or made default (the client already wakes the worker; it gains the
   other callbacks). `AppState::outputs` keeps the list.
2. **Switching (R3, R5).** `Command::SetOutput(id)` → `AudioService::set_default(id)` → a message to the worker,
   which calls `IPolicyConfig::SetDefaultEndpoint(id, eConsole)` and `(id, eMultimedia)`. The interface is declared
   in the new `services/policy_config.rs` with `windows-core`'s `#[interface]` (CLSID
   `870af99c-171d-4f9e-af0d-e63df40c2bc9`, IID `f8679f50-850a-41cf-9c72-430f290290c8`; only `SetDefaultEndpoint`
   is called, the earlier vtable slots are declared to keep the order). A failure sends `AppEvent::OutputFailed`,
   which shows the notice. The default-change notification then updates the list.
3. **Button (R1).** In `pages/media.rs`, on the source line's right ("Spotify · Paused ... [speaker] JBL Flip 7"),
   right-aligned in the middle column; in "Nothing playing" at the top right. Text: the device part
   ("JBL Flip 7"), else the name. Footnote type, dim, hover wash, hand cursor.
4. **List (R2, R3, R6).** A panel over the page (inside its area, the island doesn't grow): one 40 DIP row per
   device, a radio dot (accent on the current one), the name and the device under it, like the screenshot. Click
   a row: switch and close. Click outside, or Esc: close. `st.ui.media.outputs_open: bool`.

## File plan
- `services/policy_config.rs` (new), `services/audio.rs`, `services/mod.rs` (`set_output`). The property keys are
  written out in `audio.rs`, so no new Windows feature is needed.
- `events.rs` (`Outputs`, `OutputFailed`), `commands.rs` (`SetOutput`), `state.rs` (`outputs`, UI flag),
  `app.rs` (events, command, notice).
- `pages/media.rs` (button, list). Pure helpers (the button's text, which device is current) tested in
  `pages/media.rs`.
- `README.md`: one line under the music page.

## Testing
Unit tests for the pure helpers; self-test scenes "page-media-outputs" (button) and "page-media-outputs-open"
(list) with fake devices; by hand: switch JBL ↔ headphones and watch Windows Settings follow, unplug a device.

## Risks
- `IPolicyConfig` is undocumented: a future Windows could change it. A failed call only shows the notice.
