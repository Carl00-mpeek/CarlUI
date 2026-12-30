<p align="center">
  <a href="README.md"><img src="https://img.shields.io/badge/English-3E8BFF?style=for-the-badge" alt="English"></a>
  <a href="README.tr.md"><img src="https://img.shields.io/badge/T%C3%BCrk%C3%A7e-1f2128?style=for-the-badge" alt="Türkçe"></a>
</p>

<h1 align="center">CarlUI</h1>

<p align="center">
  A lightweight, fast desktop shell for Windows 10 and 11, written in Rust.<br>
  Floating dock, a top island for the clock, notifications and media, search, clipboard history, a control center,<br>
  the Carl Vault password manager and on-device AI.
</p>

<p align="center">
  <a href="https://github.com/Carl00-mpeek/CarlUI/releases/latest"><img src="https://img.shields.io/github/v/release/Carl00-mpeek/CarlUI?style=flat-square&color=3E8BFF" alt="Release"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-3E8BFF?style=flat-square" alt="Windows 10 | 11">
  <img src="https://img.shields.io/badge/Rust-orange?style=flat-square" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green?style=flat-square" alt="MIT"></a>
</p>

<p align="center">
  <a href="https://github.com/Carl00-mpeek/CarlUI/releases/latest"><b>⬇ Download CarlUI-Setup.exe</b></a>
  &nbsp;·&nbsp; no admin rights needed &nbsp;·&nbsp; free and open source
</p>

<p align="center">
  <a href="https://buymeacoffee.com/carl00"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>
</p>

https://github.com/user-attachments/assets/e0d93873-5a6e-4288-a6a6-ff0b95643c70

## Features

- **Dock:** Pinned and running apps, live window previews, drag and drop,
  auto-hide, Win+1…9, Recycle Bin.
- **Living dock:** Tiny pixel pets (cat, dog, mouse, squirrel, lizard, spider,
  snake, dolphin; several in different colours) live on the dock, with scenes
  like rain, snow, night, clouds and an aquarium. The scene can follow the real
  weather of a city you pick (data by Open-Meteo.com, CC BY 4.0) and also shows
  behind notification cards. The pet reacts too: it dances to music, perks up
  at notifications, naps when you are idle and shows hearts when you pet it.
  Very light; pauses in fullscreen games and on battery.
- **Pet from a photo:** Pick a photo and the on-device AI cuts out the subject
  and turns it into a pixel pet. The photo never leaves your PC.
- **Island:** Clock at the top center; notifications, now playing (cover,
  progress, per-app volume, add to Liked Songs on Spotify), download progress with file name, size, speed
  and time left (each can be turned off in Settings). Downloads from other
  apps (Steam, Epic, torrent clients…) show up too: estimated from network and
  disk use, with the game's name and progress for Steam. On Windows 10 the
  volume display, with media buttons while a song plays, replaces Windows' own.
- **Search:** Windows key or Ctrl+Space. Apps, files, calculator,
  unit/currency conversion, web and AI shortcuts.
- **Win menu:** Pinned apps, folders, power buttons.
- **Clipboard history (Win+V):** Text and images, search, pinning, in-place
  editing, hidden passwords that delete themselves. Opens over fullscreen
  games without minimizing them.
- **Control center:** Tray icons, volume (output device and per-app volume),
  Wi-Fi (Ethernet when wired), Bluetooth, brightness (one slider per monitor).
- **Alerts:** A notification when the CPU, GPU or an SSD passes the
  temperature you set, or when a drive is almost full. Limits are in
  **Settings → Island and notifications → Alerts**.
- **Game mode:** In fullscreen the UI steps aside, modules go to sleep and
  notifications wait until you're done. The island still appears briefly when
  the song or volume changes.
- **Carl Office (free):** Opens and edits Excel, Word, PowerPoint and PDF
  files; no separate office suite or subscription needed.
  - **Excel (xlsx, xls, csv):** Cell editing, formulas (SUM, IF, VLOOKUP…),
    number/date/currency formats, colors.
  - **Word (docx):** Typing in page view, bold/italic, color, alignment,
    heading styles.
  - **PowerPoint (pptx):** Add, duplicate, delete and reorder slides, text
    boxes, fullscreen slideshow (F5).
  - **PDF:** Rotate, delete and reorder pages, merge PDFs, save a page on its
    own, add text to a page.
  - Saving keeps everything you didn't touch (charts, macros, images…) as it
    was. Nothing runs in the background; it's optional in the installer.
- **Carl Vault (Ctrl+Alt+P):** An encrypted password and 2FA vault. It stays
  on this PC only, encrypted with your master password (Argon2id +
  XChaCha20-Poly1305); nothing goes to the cloud.
  - Passwords, emails, cards, notes and 2FA entries; 2FA codes are generated
    in the vault, and the browser extension types them into the site's code
    box for you.
  - Strong password generator and strength meter.
  - With the browser extension it fills login pages (Ctrl+Shift+L), offers to
    save new logins and changed passwords, and suggests a strong password on
    sign-up forms. It stores passkeys too.
  - Email codes: connect Gmail (Security page, read-only access) and when a
    site emails you a code, "Vault: 123456" appears next to the code box;
    press it to fill. In desktop apps (Steam Guard, Epic…) the island's button
    turns into "Code 123456" and types the code into the focused box. Setup:
    the extension's `KURULUM.md`.
  - Mozilla account 2FA page in Firefox, where extensions can't run: the same
    "Code 123456" button appears inside the code box after the page address is
    verified.
  - In desktop apps (Steam, Discord…) a "Vault" button appears on the sign-in
    screen; pick an item and the login is typed and submitted. The item is
    linked to that app for next time. Never shown over games.
  - Import from Bitwarden, Chrome, Edge, Brave, Firefox, 1Password, LastPass,
    KeePass, Proton Pass, Dashlane, NordPass; for 2FA from Aegis, 2FAS,
    andOTP, otpauth lists and the Google Authenticator export QR.
  - Backup and export (Settings → Security, asks for the master password):
    an encrypted `.carlvault` file sealed with your master password or a
    generated strong password that's shown once. CSV and JSON are available
    too, with a warning that they aren't encrypted. Restore a `.carlvault`
    from Import.
  - Locks itself after a period of inactivity, on sleep and when Windows
    locks.
  - **Windows Hello:** Unlock with your face, fingerprint or PIN. Turn it on
    in the vault's Security page; the key stays in this PC's security chip
    and the master password always works. Hidden when Hello isn't set up.
  - **Breach check (Security page):** Checks your passwords against Have I
    Been Pwned. Only the first 5 characters of each password's SHA-1 hash are
    sent, and only when you press the button; leaked items are listed with
    how often they were seen.
- **Area recording:** Select an area in the screenshot tool and press the
  record button (Ctrl+R). The area is recorded to an MP4 with sound until you
  press Stop or **Ctrl+Alt+R**, and the result can be turned into a GIF.
- **File unlocker (Ctrl+Alt+U):** Shows which app is holding a file or folder
  and asks it to close, or force closes it once you confirm. Also offered for
  items the Full Uninstaller can't delete.
- **Window layouts (Ctrl+Alt+L):** Puts windows back after a screen is
  unplugged and returned or after sleep. Save arrangements as "work" or
  "game" and apply them in one click; apps that are closed aren't launched.
- **Snap zones (Shift + drag):** Hold Shift while dragging a window and
  zones appear on that screen; let go and the window fills the highlighted
  one. Ctrl+Shift merges zones. Layouts: auto, halves, thirds, focus, grid
  or your own list in `config.toml`.
- **Task Manager:** Processes grouped by app (unsigned programs first) with
  CPU, GPU, memory, I/O and, when opened as administrator, per-app network
  speed (from the Windows kernel's network events; nothing leaves the PC).
  Every startup item. A **Performance** page shows CPU, memory, each disk,
  network and GPU with small live graphs on one screen, like Windows; click
  one for its details (per-core CPU, temperatures with the lowest and highest
  seen, disk health, receive/send speed). A **Run as administrator** button for
  processes that need it.
- **Screenshot (Alt+X):** All monitors freeze; select an area, draw, type,
  erase, undo, copy or save. **Ctrl+T** reads the text in the selection and
  copies it (OCR); QR codes in the selection are read, and a 2FA QR goes to
  Carl Vault with one button. Doesn't minimize fullscreen games. When done, a
  notification with **Open / Edit / Delete** appears on the island.
- **File converter (Win+Alt):** Converts the selected images, videos and audio
  files to other formats; turns video into GIF or extracts its audio.
- **Carl Files:** A two-panel file manager; opens zip, rar and 7z and creates
  zip files (on all cores, without wasting time on files that are already
  compressed). Files changed from inside a zip are saved back into it, and an
  optional right-click menu on the desktop and in Explorer compresses to ZIP, 7z
  or RAR (RAR needs WinRAR). The side menu shows where the open folder is. Right-click an empty area to create a new folder,
  text document or image. Files dragged in from Explorer go to the folder or quick-access
  item under the mouse, which is highlighted (Ctrl copies, Shift moves). Click
  the address bar to type a path (Tab completes); right-click it to copy the
  location. In other apps' Open/Save dialogs, **Pick with Carl** lets you
  choose the file, folder or save location here.
- **Small tools:**
  - **Text expander:** Type an abbreviation like `;addr` and it's replaced
    with longer text; it stays off in apps you choose (games, terminals).
  - **Color picker**, **batch rename (Ctrl+Shift+R)** and **disk analyzer**
    (which folders take up space).
- **Download manager:** Paste a link into search and pick "Download" (or type
  `download <url>`); the file goes to Downloads with percent and speed on the
  island. Pause / resume / cancel.
- **Playlist Converter:** Moves playlists between Spotify, YouTube, Apple Music,
  Deezer and iTunes, and can keep two playlists in sync (a song added to one is
  added to the other). Public playlists are read without an account; connect
  your account to write to Spotify and YouTube.
- **Look:** Light / dark / system theme, accent color, glass density, corner
  radius, animation speed and an optional **CarlUI cursor** (turn it off to
  get the Windows cursor back).
- **Ready-made looks:** One-click themes; export or import your own look as a
  `.carllook` file. Pick any accent color or take it from your wallpaper, and
  turn on **Reduce motion**.
- **Settings:** Everything in one window, applied instantly; export / import
  all settings as a single file. Text doesn't get cut off on small screens
  (1366×768) either. Long explanations sit behind small "i" buttons, and a
  short welcome guides the first launch.
- **Shortcuts:** All of them can be changed in **Settings → Shortcuts** (see
  the table below).
- **English and Turkish:** Follows the Windows display language; change it in
  **Settings → General → Language**.

### Shortcuts

| Shortcut | What it does |
|---|---|
| Windows key / Ctrl+Space | Win menu / search |
| Win+1…9 | Opens the 1st–9th app on the dock |
| Win+V | Clipboard history |
| Alt+X | Screenshot (in a selection, Ctrl+T: copy text, Ctrl+Shift+T: translate) |
| Win+Alt | File converter |
| Ctrl+Alt+P | Carl Vault |
| Ctrl+Shift+R | Batch rename |
| Ctrl+Alt+R | Stop area recording |
| Ctrl+Alt+U | File unlocker |
| Ctrl+Alt+L | Window layouts |
| Ctrl+Alt+S | Read selected text aloud |
| Ctrl+Alt+D | Dictation |
| Ctrl+Alt+A (hold) | Voice assistant |

The color picker and disk analyzer have no shortcut by default; you can set one
in Settings. Any shortcut can also be a mouse button (middle, back, forward).

### Search commands

- Type `yt`, `chatgpt`, `claude`, `grok`, `gemini` or `wp` to open that site or
  app; keep typing to search / ask there. `@` lists them all. `wp name message`
  opens that contact's WhatsApp chat with the message ready.
- `/lock`, `/restart`, `/shutdown`: lock, restart, shut down.
- `:fire`, `:heart`… copy an emoji. `>` lists open windows, `recent` lists
  recently opened files.
- `wifi off`, `bluetooth on`, `volume 30`, `mute`, `brightness 70`,
  `dark mode`: quick settings.
- `note buy milk` saves a line to `%APPDATA%\CarlUI\notes.md`; `notes` lists
  recent notes and `notes milk` searches them (Enter copies one).
- **Plugins:** every `.toml` file in `%APPDATA%\CarlUI\plugins` adds a search
  keyword. It can open a URL template (`url = "https://github.com/search?q={q}"`),
  run a program (`run` + `args`) or list a script's output lines
  (`title|subtitle|target`). Changes apply without a restart.

### AI

Everything runs on your PC; nothing goes to the cloud. Options are in
**Settings → AI**.

- **Voice studio:** Turn text into speech (save as WAV/MP3), or transcribe your
  voice or an audio/video file (TXT or SRT subtitles).
- **Read aloud (Ctrl+Alt+S):** Reads the selected text, or the clipboard;
  press again to stop. Turkish text gets a Turkish voice, English text an
  English voice.
- **Dictation (Ctrl+Alt+D):** Speak and your words are typed where the cursor
  is.
- **Voice assistant (Ctrl+Alt+A):** Hold the shortcut, say a command, let go:
  "open YouTube", "set volume to 30", "search lofi on YouTube". It does by
  voice anything search can do. It never listens all the time; optional in the
  installer and in Settings.
  - **Smart assistant (optional, 2.5 GB):** A small language model on your PC
    understands full sentences: "put Discord and Steam side by side on screen
    1", "turn Spotify down to 20", "play lofi on Spotify". Download it in
    **Settings → AI → Smart assistant**. Turn it on there; it starts only while
    you hold the shortcut and closes once the command is done. Pick the CPU or
    the graphics card (much faster); in a full-screen game the model stays off unless allowed.
- **Screen translation:** Select an area in the screenshot tool and press
  **Ctrl+Shift+T**; English text on screen is translated to Turkish (or the
  other way round) and copied to the clipboard.
- **Background removal** and **Image quality enhancement:** Sharpens blurry or
  small photos 2-4×. Both are in the file converter's "AI" section ("Remove background", "Enhance quality").

**Models:** None ship with the installer. In the Voice studio you pick the one
you want from a **Small / Medium / Large** list; each shows its size, license
and recommended system, and an orange warning appears if your PC is below the
recommendation. Models are downloaded only from their official source and
verified with SHA-256. With a graphics card (DirectML) they run much faster;
otherwise the CPU is used. The Turkish voice (Piper dfki) has a non-commercial
license: personal use is fine, but it can't be used for paid work (ads, paid
voice-over). You're asked about this before it downloads.

## Install

**Requirements:** Windows 10 or Windows 11, 64-bit.
On Windows 10 everything works; only the look differs a little: the glass
blur becomes a solid, slightly transparent layer, other apps' window corners stay
square (an experimental, off-by-default setting rounds them on one supported
Windows 10 version, along with Windows' right-click menu; read its warning about anti-cheats first),
and icons use Segoe MDL2 Assets and text uses Segoe UI when the Windows 11
fonts aren't installed.

1. Download `CarlUI-Setup.exe` from [Releases](https://github.com/Carl00-mpeek/CarlUI/releases/latest).
2. Run it and click **Install**. No admin rights needed: CarlUI installs to
   `%LOCALAPPDATA%\Programs\CarlUI`, adds itself to the Start menu and starts
   when you sign in.

**"Windows protected your PC":** The installer isn't code-signed, so
SmartScreen shows this warning. Click **More info → Run anyway**. Some
antivirus tools may raise a false alarm too: CarlUI hides the taskbar, uses a
keyboard hook for its shortcuts, and the optional temperature reader runs as
admin. All of this stays on your PC. CarlUI collects no data; it only goes
online for things you ask for (currency rates, translation, web search,
downloads, the daily update check). All of the source code is in this repo.

A [VirusTotal scan](https://www.virustotal.com/gui/file/3563d3310a40bc053c981eb4d83b9694dc96d62a26b3439e282ff4ace31e3597)
of an earlier installer (November 2026): 68 of 71 engines, including Microsoft Defender,
found it clean. Only ESET's generic "Kryptik" heuristic, Bkav and SecureAge
flagged it, all common false positives for unsigned installers. You can
compare the SHA-256 of your download with the one on the Releases page.

### Optional parts

- **CPU temperature:** The most accurate reading on Intel and AMD Ryzen/EPYC
  (Zen 1–5) CPUs comes from the optional [PawnIO](https://pawnio.eu) driver.
  Tick "CPU temperature (PawnIO)" in the installer to download PawnIO's
  official installer (pinned version, SHA-256 checked) and finish it in its own
  window; on AMD the AMDFamily17 module is downloaded too. It asks for admin
  rights once. If you install PawnIO later, the island tells you and a click
  opens **Settings → Island and notifications → CPU temperature reader → Set up**. Without
  a driver, CarlUI reads the temperature from [HWiNFO](https://www.hwinfo.com)
  when it's running with "Shared Memory Support" on (Intel and AMD), or else
  from Windows' ACPI thermal zone (approximate, mostly useful on laptops;
  ignored if the board reports a fixed value). If none is available it shows "—".
- **Browser extension:** Moves downloads started in the browser to the island
  and fills login pages from Carl Vault.
  Firefox: install it from the
  [Firefox add-ons store](https://addons.mozilla.org/firefox/addon/carlui/).
  Chrome / Edge: it ships in
  `%LOCALAPPDATA%\Programs\CarlUI\extension\carlui-downloads`; turn on developer
  mode on the extensions page and use **Load unpacked** on that folder. See
  **Settings → Downloads → Browser extension**.
- **Wallpaper:** The installer's "CarlUI wallpaper" option. The file is
  [assets/wallpaper/carlui.png](assets/wallpaper/carlui.png); the installer shows
  a preview when you hover its thumbnail.

### Updates

Once a day CarlUI checks GitHub for a new version and, if there is one, shows
a notification on the island. Nothing happens until you click it: then CarlUI
downloads the new installer, checks its SHA-256 against the release, installs
it silently and restarts. Your settings are kept. If something goes wrong, the
notification links to the release page so you can update by hand. Turn the
check off in **Settings → Update**.

### Uninstall

From **Windows Settings → Apps → Installed apps**, or the **Uninstall CarlUI**
shortcut in the Start menu. The taskbar comes back and installed files go to
the Recycle Bin. You choose whether to keep your settings.

**Emergency:** If the taskbar somehow doesn't come back:

```powershell
& "$env:LOCALAPPDATA\Programs\CarlUI\carlui.exe" --restore-taskbar
```

## Settings and data

| What | Where |
|---|---|
| Program | `%LOCALAPPDATA%\Programs\CarlUI\` |
| Settings | `%APPDATA%\CarlUI\config.toml` (edited from the Settings window, applied instantly) |
| Clipboard history, cache | `%LOCALAPPDATA%\CarlUI\` |
| Carl Vault | `%APPDATA%\CarlUI\vault\vault.json` (encrypted with your master password) |
| Area recordings | `Videos\CarlUI\` (`[record] folder` in `config.toml` changes it) |
| AI models | `%LOCALAPPDATA%\CarlUI\models\` (remove them from the Voice studio) |
| Logs | `%LOCALAPPDATA%\CarlUI\logs\` (kept for 7 days) |

## Building from source

You need [Rust](https://rustup.rs) and Visual Studio Build Tools (C++).

```powershell
cargo build --release
.\target\release\carlui.exe          # run
.\target\release\carlui.exe --quit   # quit
```

To build the single-file installer:

```powershell
powershell -ExecutionPolicy Bypass -File tools\build-setup.ps1   # → dist\CarlUI-Setup.exe
```

Architecture: every module (dock, tray, island, Win menu…) is its own
process; if one crashes, the main process restarts it. Modules talk over a
named pipe. UI strings live side by side in both languages:
`t!("Kapat", "Close")`. Development notes (in Turkish):
[docs/GELISTIRME-NOTLARI.md](docs/GELISTIRME-NOTLARI.md).

## Code signing policy

Windows installers are to be signed for free through
[SignPath.io](https://about.signpath.io), with a certificate from
[SignPath Foundation](https://signpath.org) (application in progress).

- Only `CarlUI-Setup.exe` built by the [Release workflow](.github/workflows/release.yml)
  from this repository's source gets signed; nothing built on a personal
  machine.
- Committers, reviewers and approvers: [Carl00-mpeek](https://github.com/Carl00-mpeek)
  (the only maintainer). Every release is approved by hand.

### Privacy

CarlUI collects no data and has no telemetry. It only connects to other
systems when you ask it to (currency rates, translation, web search, the
vault breach check, codes from Gmail if you connected it, downloads, model
downloads) and for the daily update
check against the GitHub API, which can be turned off in **Settings →
Update**. AI features
run entirely on your PC; your voice, text and images are never sent anywhere.

## License

MIT © 2026 Demhat Dayan. See [LICENSE](LICENSE). Third-party parts (PawnIO
IntelMSR module, LGPL-2.1, Rust crates, and the optional AI models and their
licenses):
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Bugs and ideas: [Issues](https://github.com/Carl00-mpeek/CarlUI/issues).
Contact: maildemhat@gmail.com
