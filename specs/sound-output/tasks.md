# Tasks: Sound output on the music page

Status: Done · Last updated: 2026-12-22 · Design: [design.md](design.md)

- [x] **1.** Device list and notifications in the audio worker; `AppEvent::Outputs`. (R2, R4)
- [x] **2.** `IPolicyConfig` and `SetOutput`; failure notice. (R3, R5)
- [x] **3.** Button and list on the music page; Esc and outside click. (R1, R2, R6)
- [x] **4.** Tests, self-test scenes, manual switch, README. (all)

## Implementation notes
- The Pill theme draws its own music page (`pill::music`), which has no output button yet.
- The button click is applied after the session draw (`OUTPUT_TOGGLED`), since the page borrows the media session.
- Self-test: new scene `page-media-outputs`; every scene has four fake devices, so the music pictures show the button.
