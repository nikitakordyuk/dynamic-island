# Notes for coding agents

Codex, Claude Code or any other agent working in this repo: read this before you change the app.

This is **Dynamic Island**, a personal fork of [Oyenza Studio](https://github.com/lucacadalora/oyenza-studio)
(MIT). The fork keeps no website, release pipeline, Mac app, account or update feed. Specs for its changes live in
`specs/<feature>/` (requirements, design, tasks).

## Keep it light

The app sits on screen all day, so how little it costs is part of the product:

- **Nothing runs at rest unless the person switched it on or its page is open.** No new thread, timer, poll or
  network call that keeps going while the island is idle. React to Windows' own notifications where there are some.
  When something has to repeat, give the interval a reason in a comment and stop it as soon as nothing needs it.
- **Anything that repeats rests when nobody is there:** while the session is locked, the display is off or battery
  saver is on (`App::locked`, `App::display_off`, `st.power.saver`).
- **Motion costs a frame every refresh.** Something that moves by itself on the closed island redraws for as long as
  it shows. Add one only where people watch it, and let it stop.
- **Load heavy Windows parts when the feature first needs them, not at start.**
- **Big data is an add-on, never part of the exe.** Add-on files download when first needed, checked against the
  size and SHA-256 in `poni_core::addons`. `include_bytes!` is for small things the app can't start without.
- **A new crate needs a reason and its size.**
- **Measure CPU in cycles, not milliseconds** (`QueryProcessCycleTime`, `QueryThreadCycleTime`).

## Never contact the original author's servers

The app must make no request to `oyenza.com`, `oyenza.app`, `oyenza.trade` or their subdomains. The only link to
the original project left is the add-on downloads from its GitHub releases (`poni_core::addons::RELEASES`).
Never push to the `upstream` remote; its push URL is disabled on purpose.

## Names

The visible name is **Dynamic Island**. Identifiers: `dynamic-island.exe`, `%APPDATA%\DynamicIsland`,
`%LOCALAPPDATA%\DynamicIsland`, mutex `Local\DynamicIsland.Island`, Run value `DynamicIsland`, window classes
`DynamicIsland.*`. The crate names (`poni`, `poni-core`, `studio-usage`, `studio-diorama`) and the `PONI_*`
environment variables stay, so upstream fixes cherry-pick cleanly. "Oyenza Studio Recorder" is a separate app by
the original author and keeps its name.

## Checks before a commit

`cargo test --workspace`, `cargo clippy --workspace`, `cargo build -p poni`, and a start of the built exe.
`python tools/make_notices.py --check` must pass when dependencies change.
