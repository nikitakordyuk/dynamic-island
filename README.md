# Dynamic Island

A living notch for Windows 10 and 11: a small island hangs from the top of the screen, shows what's playing,
counting down and arriving, and opens into quick pages when you point at it.

This is a personal fork of [Oyenza Studio](https://github.com/lucacadalora/oyenza-studio) by Jatevo Labs (MIT),
slimmed down and rebranded. It has no account, no paid tier, no update feed, and it never talks to oyenza.com.
Fixes from the original are brought in by cherry-picking.

## What it does

- **Music:** the song, album art and synced lyrics word by word (LRCLIB, or Apple Music with your own token).
- **Shelf:** a place to drop files for later, and **Phone drop** to send photos from a phone on the same Wi-Fi.
- **Tasks** and **Focus** (a Pomodoro timer).
- **Add-ons**, off until you switch them on: System monitor, Script reader (teleprompter), Screen recorder (with
  the separate Oyenza Studio Recorder app), video Downloader (yt-dlp) and **AI usage** (how much of your Claude
  Code, Codex and other AI plans is left).
- **Show over games:** FPS, GPU and CPU while a game is in front.
- **Themes:** Glass (the default), Classic, Pill and Diorama.
  Glass can take a colour: lilac and six more, any hue, or a code like `#D6CCFC` (Advanced settings → Appearance).
- **Clock styles** for the resting island: with the date (Date, the default, Split, Stack, Leaf, Chip, Week,
  Dial) or the time alone (Duo, Ring, Day, Slim, Plain), in Advanced settings → Appearance or the island's menu.

## Light by design

Native Rust, no web view and no runtime. It draws on the GPU in step with the display and draws nothing while
nothing moves. Features you don't use don't run, and add-ons download only when you switch them on.
[PRIVACY.md](PRIVACY.md) lists every request the app makes.

## Install

There is no installer yet. Build it (below) and run `target\release\dynamic-island.exe`. Settings live in
`%APPDATA%\DynamicIsland\`, cache and log in `%LOCALAPPDATA%\DynamicIsland\`. Right-click the island or the tray
icon for its menu; **Start with Windows** is in Settings.

## Guides

### Apple Music lyrics

Lyrics come from LRCLIB by default. With an Apple Music subscription, Dynamic Island can show Apple Music's own synced lyrics instead: the ones the Apple Music app shows. This works whichever app is playing. LRCLIB stays the backup for songs Apple has no synced lyrics for.

It needs your Apple Music token, copied once from the web player:

1. Open [music.apple.com](https://music.apple.com) in Chrome or Edge and sign in.
2. Press F12, open **Application** → **Cookies** → `https://music.apple.com`, and copy the value of `media-user-token`.
3. Right-click the island (or the tray icon) → **Apple Music lyrics** → **Use token from clipboard**.

Dynamic Island checks the token with Apple and says whether it worked. It stores the token encrypted for your Windows account (`%LOCALAPPDATA%\DynamicIsland\apple-music-token.bin`) and clears it from the clipboard. If Windows clipboard history (Win+V) is on, delete it there too. A token lasts for months; when Apple stops accepting it, Dynamic Island says so and you copy a fresh one. **Remove token** in the same menu turns this off.

With a token saved, Dynamic Island sends each song's title and artist to Apple to find its lyrics. It uses the Apple Music web player's own API, which Apple doesn't publish for other apps, so it can stop working when Apple changes its site. LRCLIB keeps working either way.

### Phone drop

Send photos and files from your phone to the Shelf, or save Shelf files on your phone, over your own Wi-Fi. Nothing to install on the phone, and it works with iPhones and Android phones alike.

1. Open the Shelf and click **Phone** (on an empty shelf, the **Phone drop** tile). A QR code opens under the shelf.
2. Scan it with the phone's camera. The phone opens a small page that Dynamic Island serves from your PC.
3. Pick photos or files on the phone and tap **Send**. The island asks first: **Accept** or **Decline**. Accepted files go to `Downloads\Dynamic Island` and onto the Shelf.
4. The page also lists the files on the Shelf. Tap **Save** to keep one on the phone.

| | |
|---|---|
| ![Phone drop open: the QR code waits for a phone](docs/screenshots/page-shelf-phone.png) | ![An iPhone asks to send three files](docs/screenshots/page-shelf-phone-ask.png) |

The phone and the PC need the same Wi-Fi; guest networks often keep devices apart. The first time, Windows asks whether Dynamic Island may use the network: allow it on private networks. If Windows treats your Wi-Fi as a public network, set it to private (Settings > Network & internet > Wi-Fi), or the phone can't reach the PC.

Each session gets a new secret link that only the QR code carries. It stops working when you click **Done**, and after 10 minutes without a phone. Dynamic Island reads nothing from an upload before you accept, keeps a transfer only when every file arrived, and never sends anything through the internet. Files travel over your Wi-Fi without extra encryption on top of the Wi-Fi's own, so use Phone drop on networks you trust rather than public hotspots.

This isn't AirDrop. An iPhone only AirDrops over Apple's own Wi-Fi link (AWDL), which Windows Wi-Fi drivers can't run, so Phone drop uses the phone's browser instead.

### Notifications

Other apps' notifications show on the island: a WhatsApp or Telegram message, or your phone's through Phone Link, shows who it's from and the message for 8 seconds, and **Open** (or a click on it) opens the app. There is a **Notifications** tab from the start: every app that has sent a notification since, each with a switch (WhatsApp, Telegram and Phone Link start on, the rest off), and **Who it's from** and **Message text** switches (off, they wait for **Show**). Nothing is read until Windows allows it: press **Allow** on the tab if it asks; Windows Settings > Privacy & security > Notifications takes it back. While Windows' Do not disturb is on, the island shows none either. Nothing is sent anywhere or written down: Windows keeps its own list, as always. In Telegram Desktop, turn on Settings > Notifications and Sounds > Use Windows notifications. To switch it off, tap **Notifications** beside **Tabs** in Settings: there's no tab then, and nothing listens.

### Clipboard

Switch on **Clipboard** in the "+" tab, and its tab lists the last 30 texts and pictures you copied. Click one and it's back on the clipboard, ready for Ctrl+V; the × removes it, **Clear** removes all. Texts come back plain, without their bold or links. Copies that a password manager marks as private are left out, and so are texts over 1 MB. The list is kept in memory only: it's gone when the island closes or you switch Clipboard off.

### Microphone and camera

While a program uses a microphone, the island carries an orange mark with a microphone; while one uses a camera, a green one with a camera. Open the island to see which programs. A muted microphone is crossed out on grey, with or without a program listening: when it is switched off in Windows, or by the mute button of a Logitech headset that tells of it (tried with the PRO X3 LIGHTSPEED). Other headsets' buttons show only while a program listens. A program's own mute, like the one in Discord, doesn't count. A mark can only show while such a device is connected. Settings > Pop-ups > While in use switches each off.

### Sound output

The music page shows where sound plays (a speaker and the device, at the right of the player's source line, or
at the top right when nothing plays). Click it for every active output device, as in Windows Settings > System >
Sound, and pick one: it becomes Windows' default output. The list follows Windows' own device notifications;
nothing polls.

The circle at each device's right puts it in the automatic order (1, 2, 3; a click on a number takes it out). With
an order, sound goes to its first connected device when the island starts and when the device in use goes away,
and if Windows moves sound to a device outside the order, or lower in it, as that device connects (a Bluetooth
speaker), it goes back.
A device you pick yourself, here or in Windows, stays; switched off and on within 10 minutes, it gets the sound
back.

### Claude Code

Switch on **Claude Code** in **+** and the island shows your Claude Code sessions: a spark and the number of
sessions working or waiting on the closed island (the spark turns the accent colour when one waits for your
answer or permission), a short notice when a session waits or finishes (a click opens its chat in the Claude app, or its terminal), and a **Claude** tab with every session,
its project and state. Switching it on adds the island's hooks to `%USERPROFILE%\.claude\settings.json` (or
`CLAUDE_CONFIG_DIR`), keeping the rest of the file and a one-time copy of it as
`settings.json.dynamic-island.bak`; switching it off takes them out again. On each session event Claude Code runs
`dynamic-island.exe --claude-hook`, which passes the event to the running island and exits (about 16 ms). Nothing
runs while no session is active, and nothing is sent anywhere.

**Advanced settings → Pop-ups → Answer Claude's requests here** (off by default) also lets you allow or deny
Claude's permission requests on the island: a card shows the whole command, path or address, with **Allow** (this
once), **Deny**, and **Always…**, which first shows the lasting rule Claude Code offers and where it applies. Claude's
own prompt stays open, and answers if you don't. When Claude asks for access to your apps or the whole screen, only
its own window can answer: the island says it waits, and a click brings that window forward. This adds one more hook, `dynamic-island.exe --claude-ask`, which
runs only while a request waits, five minutes at most.

If you move the exe, start it once: it puts its new
path in the hooks.

### Add-ons

The **+** at the end of the tabs lists features that stay off until you switch them on. The Downloader's files
(yt-dlp, QuickJS-ng, FFmpeg) download when you switch it on, from the original project's GitHub releases and the
tools' own, each checked against the size and SHA-256 built into the app. Switching it off deletes them.

## Build

A Cargo workspace:

| Crate | What |
|---|---|
| `crates/poni` | The app: Win32, Direct2D and WinRT through [windows-rs](https://github.com/microsoft/windows-rs). Builds `dynamic-island.exe`. |
| `crates/poni-core` | Pure logic (springs, lyrics, Pomodoro, tasks, settings, Phone drop's web server). Unit-tested on any OS. |
| `crates/studio-usage` | The AI tab's readers. Unit-tested on any OS. |
| `crates/studio-diorama` | The Diorama theme's pixel-art picture. |

With Rust stable and the MSVC toolchain:

```
cargo test --workspace
cargo build -p poni --release        # target\release\dynamic-island.exe
```

`dynamic-island.exe --selftest <dir>` drives the app through every state with fake data and writes a screenshot
of each, plus `report.json`. [ARCHITECTURE.md](ARCHITECTURE.md) explains how the pieces fit.

`python tools/make_icon.py` redraws the app icon; `python tools/make_notices.py` rewrites the Rust crates part of
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).


To install the build for yourself, run `powershell -ExecutionPolicy Bypass -File tools\install.ps1` from a normal
terminal after `cargo build --release -p poni`: it copies the exe to `%LOCALAPPDATA%\Programs\DynamicIsland`, adds a
**Dynamic Island** shortcut to the Start menu (Windows search and launchers find it by name), stops any running copy
and starts the installed one. Run it again after each build to update.
## Credits

- Based on [Oyenza Studio](https://github.com/lucacadalora/oyenza-studio) by Jatevo Labs (MIT).
- Synced lyrics from [LRCLIB](https://lrclib.net). QR codes from [qrcodegen](https://github.com/nayuki/QR-Code-generator) (MIT).
  Phone drop follows the design of [Windfall](https://github.com/UvejsGj/Windfall)'s phone page (MIT).
- The AI tab's readers port logic from [CodexBar](https://github.com/steipete/CodexBar) by Peter Steinberger (MIT).
- The Outfit font is under the SIL Open Font License (`crates/poni/res/fonts/OFL.txt`).

## License

[MIT](LICENSE). The Oyenza Studio name, its logo and the Oyen character belong to Jatevo Labs and are not used
here. [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) holds the licenses of the code this app is built from.
