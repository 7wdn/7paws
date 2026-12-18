<div align="center">
  <img src="assets/logo.png" alt="7paws" width="128" height="128" />
  <h1>7paws</h1>
  <p>A 3D desktop pet for Windows and macOS<br>Global keyboard &amp; mouse response · Custom cats from photos or AI · Purring when petted · Click-through</p>
  <p><a href="https://github.com/7wdn/7paws">GitHub</a> &nbsp;|&nbsp; <a href="https://github.com/7wdn/7paws/releases">Download</a> &nbsp;|&nbsp; <a href="https://github.com/7wdn/7paws/issues">Feedback</a></p>
  <p>Language: <b>English</b> · <a href="README.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a></p>
</div>

<div align="center">
  <a href="https://github.com/7wdn/7paws/releases"><img src="https://img.shields.io/github/v/release/7wdn/7paws?include_prereleases&amp;style=flat-square" alt="Release" /></a>
  <a href="https://github.com/7wdn/7paws"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-blue?style=flat-square" alt="Platforms" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green?style=flat-square" alt="License" /></a>
  <a href="https://github.com/7wdn/7paws/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/7wdn/7paws/ci.yml?branch=main&amp;style=flat-square" alt="CI" /></a>
</div>

<div align="center">
  <table>
    <tr>
      <td align="center">
        <img src="assets/demo-dami.gif" alt="Dami: the cat raises a paw with each key you type" width="360" /><br />
        <sub>Dami</sub>
      </td>
      <td align="center">
        <img src="assets/demo-mianmian.gif" alt="Mianmian: a black cat raising a paw with each key" width="360" /><br />
        <sub>Mianmian</sub>
      </td>
    </tr>
  </table>
</div>

## Contents

- [Features](#features)
- [Download and install](#download-and-install)
- [First launch on macOS](#first-launch-on-macos)
- [Windows installation](#windows-installation)
- [Fullscreen games](#fullscreen-games)
- [Windows 7 compatibility build](#windows-7-compatibility-build)
- [Usage](#usage)
- [AI assistant access (MCP)](#ai-assistant-access-mcp)
- [Default settings](#default-settings)
- [Tech stack](#tech-stack)
- [Build from source](#build-from-source)
- [Project structure](#project-structure)
- [Browser preview](#browser-preview)
- [Privacy and security](#privacy-and-security)
- [Current scope](#current-scope)
- [Releasing](#releasing)
- [Contributors](#contributors)
- [License](#license)

## Features

### Interaction

- **Global keyboard & mouse response** — No window focus needed: typing or moving the mouse in any app triggers the pet's reactions.
- **Scroll wheel reaction** — Scrolling the wheel makes the on-desk mouse scroll along, and the gap between the middle keys flashes the eye color of the current coat.
- **Scheduled voice reminders** — Turn on reminders at a minute interval in settings; at each tick 7paws reads your custom text aloud with a local system voice and shows a text bubble above the pet that fades out after about 10 seconds. The bubble never takes focus and is click-through, and "Text bubble" can be turned off separately. The timer restarts after each reminder, and empty reminder text skips speaking.
- **3D cat** — Rounded procedural models with thirteen cat coats. Create any number of "My cats", sample colors from a photo of your own cat, fine-tune color slots (including heterochromia) and patterns, or let AI generate colors and markings over the built-in MCP; the pet types along, watches the cursor, reaches for the mouse and falls asleep when idle.
- **Cat shift change** — Switching to another built-in or custom cat brings the newcomer onstage on short, planted legs for a side-on standoff with arched backs, tilted heads, fierce glares and an arguing sound effect. Both cats hold their standoff until the sound finishes, then the outgoing cat flattens its ears, crouches and timidly backs away as the new cat takes over the keyboard. Editing the current cat’s colors does not trigger a shift change. "Cat switch standoff" is on by default in the native app settings; turn it off to switch cats immediately without the standoff animation or sound.
- **Idle actions** — After a short pause the pet randomly licks a paw or its fur, loafs, or curls up, and also stretches, yawns and flicks its tail; transitions are smooth and any key, mouse, petting or drag ends the action immediately. Can be turned off in settings.
- **Petting and dragging** — Hold the head to pet, hold the body to drag the window; the head hit test uses renderer raycasting.
- **Purring** — Bundled purr recording played in a WebAudio loop with smooth fades; petting purr and sleep purr toggle independently.

### Desktop

- **Click-through and always on top** — Transparent areas never block desktop use; when you need the mouse fully free, lock pass-through from the settings menu or the tray and hold `Alt` to interact temporarily. Turn off always-on-top if you don't want the pet above other windows. The tray or menu bar icon shows and hides the pet.
- **Fullscreen game topmost guard** — On Windows 10/11 with borderless or fullscreen-optimized games, 7paws keeps restoring the pet's topmost state without stealing game focus; exclusive fullscreen and anti-cheat games are not guaranteed to be covered. The guard stops when always-on-top is off.
- **macOS multi-display and Spaces** — After dragging the pet between displays with different scale factors it stays clickable, pettable and draggable; the pet and settings window appear in every Space, so switching desktops or entering a fullscreen app doesn't require reopening them.
- **65% / 98 / 104 keyboards** — Switch at runtime in the same installer, defaulting to the 65% compact layout; the 98-key layout keeps the F row, navigation island and numpad while staying narrower than 104.
- **UI languages** — The settings window, right-click menu, tray menu and reminder voice support English, Simplified Chinese and Traditional Chinese, following the system language by default and switchable in settings; the installer follows the system language with English / Simplified Chinese / Traditional Chinese.
- **Live green screen** — One click in settings paints the pet window with a green, blue or magenta screen for OBS or Live Studio (直播姬) window capture plus chroma key; a single-window implementation that also works on macOS.
- **Privacy mode** — Only left/right hand hints, never specific keys.
- **Settings persistence** — Coat, size, layout, sleep time and every toggle are saved locally.
- **Check for updates** — One click in the settings header compares against the latest GitHub Release and links to it when a newer version exists.

## Download and install

Packages are published on [GitHub Releases](https://github.com/7wdn/7paws/releases).

This branch's [v0.6.0 GPUI (Windows)](https://github.com/7wdn/7paws/releases/tag/v0.6.0-gpui.1) is a separate prerelease with Windows x64/ARM64 installers and portable archives only. Download macOS and legacy Tauri packages from [stable v0.6.0](https://github.com/7wdn/7paws/releases/tag/v0.6.0); native macOS packages remain test builds and are not included in this GPUI Release.

| Platform | Package | Notes |
| --- | --- | --- |
| Windows x64 | `*-x64-setup.exe` | Windows 10/11 x64 |
| Windows ARM64 | `*-arm64-setup.exe` | Windows ARM64; the installer is x86, the app is native ARM64 |
| Windows x64 GPUI installer | `*_x64-gpui-setup.exe` | Per-user install; includes the pet and GPUI settings helper, with no WebView2 |
| Windows ARM64 GPUI installer | `*_arm64-gpui-setup.exe` | Per-user Windows ARM64 install; the installer itself is x86 |
| Windows x64 portable | `*-x64-portable.zip` | Unzip and run, no installation; requires WebView2 Runtime on the system |
| Windows ARM64 portable | `*-arm64-portable.zip` | Same as above |
| Windows x64 GPUI portable | `*_x64-gpui-portable.zip` | Win32/D3D11 build; the archive contains both `7paws.exe` and `7paws-settings.exe`, with no WebView2 |
| Windows ARM64 GPUI portable | `*_arm64-gpui-portable.zip` | Native ARM64 build; same contents |
| Windows 7 SP1 x64 compatibility portable | `*-win7-x64-portable.zip` | Unofficial compatibility build; bundles the WebView2 109 Fixed Version runtime and runs locally after unzipping |
| macOS Intel | `*-x64.dmg` | Intel Mac |
| macOS Apple Silicon | `*-aarch64.dmg` | Apple Silicon |
| macOS Intel native | `*-x86_64-native.dmg` / `*-x86_64-native-app.zip` | AppKit/Metal native build; requires macOS 12+ |
| macOS Apple Silicon native | `*-arm64-native.dmg` / `*-arm64-native-app.zip` | AppKit/Metal native build; requires macOS 12+ |

Every release ships a `SHA256SUMS.txt`, and its body is that version's changelog. The Windows installer follows the system language and includes English, Simplified Chinese and Traditional Chinese. Historical changes are in [CHANGELOG.md](CHANGELOG.md).

Current packages are unsigned and not notarized. macOS may need a manual approval on first launch; the unsigned Windows installer may trigger SmartScreen.

## First launch on macOS

After dragging the `7paws.app` for your architecture into Applications:

- If you see "cannot verify the developer" or "is damaged", run this in Terminal:

```bash
xattr -cr /Applications/7paws.app
```

- Open System Settings → Privacy & Security and enable 7paws in **Accessibility** (shown as "Device Control & Data Access" on macOS 26/27) and **Input Monitoring**, then fully quit the app and open it again.
- Only these two permissions are needed; there is no third one.
- Use the `aarch64` package on Apple Silicon and `x64` on Intel; don't run the app directly from the DMG or the Downloads folder.

If the notice persists after enabling the switches:

1. Quit 7paws completely from the menu bar and make sure no process remains;
2. Make sure the app is in `/Applications` and matches the machine's architecture;
3. Clear the quarantine attribute and old grants:

```bash
xattr -cr /Applications/7paws.app
tccutil reset All com.qoder.7paws
```

4. Re-add `/Applications/7paws.app` with **+** in Accessibility and Input Monitoring and turn both switches on; fully quit and relaunch.
5. On macOS 26/27, if the switches are already on but launching still asks "7paws wants to control this Mac and access your data": turn both switches off and on again so the system rebinds the grant to the current build, then fully quit and relaunch. Release builds are ad-hoc signed and grants bind to a specific build, so an update may require confirming once more.
6. If it still doesn't work, proper distribution needs Developer ID signing and notarization.

## Windows installation

- Legacy Tauri installers require Microsoft Edge WebView2 Runtime and try to install it automatically; GPUI `*-gpui-setup.exe` needs no WebView2.
- If you see **Could not find the WebView2 Runtime**, this is common on Windows 10 LTSC, trimmed-down builds or systems with Edge removed. Install Microsoft's official [Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) and reopen 7paws. For offline machines, download the installer on a networked machine first and copy it over.
- The unsigned installer may show "Unknown publisher"; once you've confirmed the file came from this repository's Releases, choose "More info → Run anyway".
- The legacy Windows ARM64 Tauri build needs the ARM64 WebView2 Runtime; the native ARM64 installer does not.
- A new GPUI installation uses `%LOCALAPPDATA%\Programs\7paws` for the current user. The installer, shortcuts and Installed apps entry are all named `7paws`. It creates a Start menu shortcut, and "Create a desktop shortcut" is checked by default on the finish page and can be unchecked. Upgrades reuse the existing native installation directory and migrate old `7paws Native` shortcuts. Settings and custom cats stay in `%APPDATA%\7paws` and are preserved during uninstall.
- The native Windows portable build can create a desktop shortcut from the settings page; the shortcut points at the current `7paws.exe` and copies no files or runtimes. Installed builds hide this entry.
- See below for the Windows 7 SP1 x64 compatibility build's installation and limits.

## Fullscreen games

- Windows 10/11 keeps checking the pet's topmost state and the foreground window Z order; when covered by a borderless or fullscreen-optimized game it restores topmost without stealing focus.
- The guard pauses while the settings window is open, while dragging the pet, or while the pet is hidden.
- If the game itself runs as administrator, choose "Restart as administrator" in settings. This does not elevate automatically; you confirm the UAC prompt.
- You can enable "Run as administrator by default" to request UAC on the next launch; there are no repeated prompts once elevated. Off by default; launch at login may also trigger UAC because of it.
- Exclusive fullscreen and games with kernel anti-cheat may forbid other windows on top; prefer borderless windowed mode and pause or hide the pet if needed.

## Windows 7 compatibility build

- Only an unofficial **Windows 7 SP1 x64** compatibility portable package `*-win7-x64-portable.zip` is provided; x86 and Windows 8 are not supported.
- Unzip all files, keep `7paws.exe` next to `WebView2Runtime`, and run from a local disk; don't run from a UNC or network path.
- Bundles the WebView2 **109.0.1518.78** Fixed Version runtime, which never auto-updates; normal Windows 10/11 packages still use the system Evergreen Runtime.
- The pet renders through a native layered window at about 30fps with the frame buffer aligned to the window's physical size; the settings window uses an opaque background and doesn't show a taskbar button.
- Windows 7 and Runtime 109 are past security maintenance; the compatibility package is not official or security-supported.

## Usage

- Right-click the pet to open the settings window next to the cat; drag the title bar to move it; click outside, press `Esc` or use the top-right close button to close it.
- Hold the head to pet; hold the body to drag the window.
- Left-click the tray icon (menu bar icon on macOS) to show or hide the pet; the menu toggles mouse pass-through lock, opens settings or quits.
- The settings menu switches coat (including "My cats": create, sample from a photo, export/import coat codes, per-eye heterochromia slots, name and switch any number), keyboard layout, UI language, sleep time, live green screen, left-handed mouse, always on top, pass-through lock, tray icon, launch at login, privacy mode, purr toggles, key letters and scheduled voice reminders.
- With pass-through locked the whole window ignores the mouse; hold `Alt` to drag or right-click the menu temporarily.
- Dragging the size slider only previews the percentage; release to apply.
- The settings header can check for updates and open the GitHub repository; the bottom shows the current version.

### Live green screen

1. In Settings → "Live capture", enable "Green screen" and pick the key color matching the cat: green `#00FF00`, blue `#0000FF` or magenta `#FF00FF`. The pet window becomes a solid opaque screen rendered at 100% opacity.
2. Add a "Window Capture" source in OBS or Live Studio and pick the 7paws pet window. OBS recommends the **Windows 10 (1903 and later)** capture method; on macOS grant OBS "Screen Recording" permission first.
3. Add a "Chroma Key" filter with the same key color. If the coat or eyes contain the key color, switch to another screen color.
4. While enabled the window is a full screen; clicks still pass through using the cat-shaped hit regions. Capture resolution follows the pet size, so set the size to 100% or larger before streaming. Hiding the pet from the tray stops the capture; turning the green screen off restores the transparent pet.

Live green screen renders entirely locally and opens no network ports. The reminder text bubble is a separate small window, so capturing the pet window doesn't put it on stream.

### Settings UI

<div align="center">
  <table>
    <tr>
      <td align="center">
        <img src="assets/settings-custom-cat.png" alt="My cats: heterochromia slots, patterns, markings and photo sampling" width="200" /><br />
        <sub>My cats: heterochromia slots, patterns and markings</sub>
      </td>
      <td align="center">
        <img src="assets/settings-mcp.png" alt="Coat code and AI access (MCP) configuration" width="200" /><br />
        <sub>Coat code and AI access (MCP)</sub>
      </td>
      <td align="center">
        <img src="assets/settings-toggles.png" alt="Opacity, sleep time and the various toggles" width="200" /><br />
        <sub>Opacity, sleep and toggles</sub>
      </td>
    </tr>
  </table>
</div>

## AI assistant access (MCP)

7paws embeds a stdio MCP server that needs no Node or Python. You send photos to the AI client; the AI reads them and generates colors, patterns and markings, and the running pet hot-reloads within about a second, no restart needed.

### Setup

1. Right-click the pet to open settings and find "AI access (MCP)"; make sure the toggle is on.
2. Pick your AI tool from the client dropdown (Qoder first; 15 in total: Claude Code, Cursor, CodeBuddy, ZCode, TRAE, VS Code, Windsurf, Codex, DeepSeek Harness, OpenCode, Pi, Cherry Studio, WorkBuddy, Antigravity).
3. Click "Copy" and paste the generated config into the file shown under the dropdown (e.g. `~/.qoder/mcp.json`) or the client's settings page, then reload the MCP config or restart the client.

A generic stdio config looks like this (the `command` points at the 7paws executable; you can also use a fixed copy such as `~/.7paws-mcp/7paws.exe` so development doesn't lock the install or build directory):

```json
{
  "mcpServers": {
    "7paws": {
      "command": "InstallDir\\7paws.exe",
      "args": ["--mcp"]
    }
  }
}
```

### Tools

| Tool | Purpose |
| --- | --- |
| `get_cat_schema` | Color semantics, the four patterns, marking coordinates and templates; the AI usually reads it first |
| `list_cats` | Lists built-in and custom cats, marking the active one |
| `upsert_cat` | Creates or overwrites a cat (colors, pattern, markings) and can switch to it immediately |
| `switch_cat` | Switches the current pet by id |
| `delete_cat` | Deletes a custom cat |

### Things to tell the AI

Drag photos into the chat or just describe in words, for example:

- "Use the 7paws MCP to design a cat from this photo: read the schema first, pick colors, pattern and markings from the photo, use a new id, and switch to it when done."
- "It has a dark vertical stripe on the forehead, a white chest and a large orange patch on the back — put those three into spots."
- "Move the white chest patch on the cat you just made up a bit and scale it up."
- "Change the current cat to calico: cream base, orange and black patches, amber eyes."
- "It has heterochromia: one blue eye and one amber eye."
- "List all my cats, then switch back to the tuxedo."
- "This one doesn't look right; delete it."

Markings are placed by the AI using the uv coordinates from the schema, so the first pass may be off. Tell it which way to move, enlarge or shrink and it will adjust the coordinates and reapply, taking about a second each time.

### Notes

- Spots currently only support the head and body (up to 24 each); limbs and the tail are not supported yet. Coordinates use 0.25 for the front center and 0.75 for the back, and the schema includes forehead stripe, eye mask, white chest and back patch templates.
- With "Allow AI access (MCP)" off, tool calls return a clear message; turn it back on to resume, no client restart needed.
- Custom cats live in `cats.json` next to the config file; the app polls the file while running and hot-reloads changes. The settings window can also generate a coat code for "My cats" to copy, share or paste back.
- Photos go only to your AI client; apart from reading the GitHub version number when you click "Check for updates", 7paws makes no network requests.
- When upgrading, the installer uses the Windows Restart Manager to detect locks (including the `--mcp` processes spawned by AI clients) and asks you to close them and continue; restart the AI client afterwards to restore MCP. If the AI client runs as administrator, quit it manually before upgrading.

## Default settings

| Setting | Default |
| --- | --- |
| Size | 60% (10%–150%) |
| Opacity | 100% (10%–100%) |
| Keyboard layout | 65% compact |
| UI language | Follow system (can be fixed to English / Simplified Chinese / Traditional Chinese) |
| Live green screen | Off |
| Live key color | Green screen (`#00FF00`) |
| Coat | Tuxedo |
| My cats | None (click "＋ New" in settings, or let AI create one over MCP) |
| Sleep time | 5 min |
| Idle actions | On |
| Cat switch standoff (native app) | On |
| Purr when petted | On |
| Purr in sleep | Off |
| Show key letters | On |
| Voice reminders | Off |
| Text bubble | On |
| Reminder text | Empty |
| Reminder interval | 30 min (1–1440) |
| Always on top | On |
| Show tray icon | On |
| Allow AI access (MCP) | On |
| Launch at login | Off |
| Run as administrator by default | Off |
| Mouse on left side | Off |
| Lock mouse pass-through | Off |
| Privacy mode | Off |

Config file locations:

- Windows: `%APPDATA%\7paws\settings.json`
- macOS: `~/Library/Application Support/7paws/settings.json`

Launch at login on macOS registers `~/Library/LaunchAgents/com.qoder.7paws.plist`.

## Tech stack

- **Native Windows build (this branch)** — The `native/` Rust workspace uses Win32 + D3D11 for the pet, GPUI for settings, and Media Foundation + WASAPI for local audio, without WebView.
- **Legacy desktop shell** — Tauri 2 + Rust; global input hooks, windows, tray, click-through and settings persistence.
- **Legacy frontend** — TypeScript + Vite without a UI framework; three.js + WebGL renders the 3D pet.
- **Input** — Windows low-level keyboard/mouse hooks; macOS CGEventTap (Accessibility + Input Monitoring).
- **Legacy audio** — WebAudio plays the bundled purr recording; no network audio assets; no network requests, accounts or telemetry.

## Build from source

Build this branch's native Windows version inside `native/` with its specified Rust toolchain. These commands target x64; use `aarch64-pc-windows-msvc` for ARM64:

```powershell
cd native
cargo build --release --locked --target x86_64-pc-windows-msvc -p sevenpaws-app -p sevenpaws-ui
.\target\x86_64-pc-windows-msvc\release\7paws.exe
```

The native pet is `native/target/x86_64-pc-windows-msvc/release/7paws.exe`; its GPUI settings helper is `7paws-settings.exe` in the same directory. Neither uses WebView.

With NSIS installed, build the per-user installer from the repository root; use `-Arch arm64` for ARM64:

```powershell
pwsh .\scripts\package-native-windows.ps1 -Arch x64
```

The output is `native/target/native-bundle/7paws_<version>_x64-gpui-setup.exe`. CI silently installs the x64 package, verifies a running MCP process is detected as a file lock, checks files and the uninstall entry, then uninstalls it.

To give testers downloadable builds, manually run **Build native test bundles** in GitHub Actions. The workflow uploads test artifacts only and does not create a Release: Windows provides x64/ARM64 installers and portable archives containing both executables, while macOS provides Intel/Apple Silicon DMGs and app zips. ARM64 packages need to be installed on an ARM64 Windows device; macOS packages need real-Mac checks for permissions, input and window behavior.

The native macOS build is being brought to parity using AppKit windows, Metal rendering and local audio, without WebView. Native test bundles currently require macOS 12+ because of the settings UI dependency; macOS 10.15/11 should keep using the Tauri build. Build a test bundle on macOS with Xcode Command Line Tools installed:

```bash
bash scripts/package-native-macos.sh aarch64-apple-darwin
# Intel: bash scripts/package-native-macos.sh x86_64-apple-darwin
```

Bundles are written to `native/target/<target>/release/bundle/` and include the pet and settings helper in one app. Move `7paws.app` to `/Applications`, open it, and grant Accessibility and Input Monitoring; the pet displays a hint when permissions are missing. The manual **Build native test bundles** workflow builds test bundles for both architectures without publishing a Release. Native permissions, petting, dragging, click-through, sleep, audio, reminders and OBS capture still require testing on a Mac; the Tauri build remains available for comparison.

Legacy Tauri build:

```bash
pnpm install
pnpm build
pnpm tauri:dev
```

Packages:

```bash
# Windows x64 NSIS
pnpm tauri:build

# macOS Intel / Apple Silicon
pnpm tauri build --target x86_64-apple-darwin
pnpm tauri build --target aarch64-apple-darwin

# Windows ARM64 (cross-compile on Windows)
pnpm tauri build --target aarch64-pc-windows-msvc --bundles nsis

# Windows 7 SP1 x64 compatibility build (separate target-win7, normal packages untouched)
pnpm tauri:win7
pnpm verify:win7
```

macOS packages must be built on macOS; Tauri doesn't support cross-compiling from Windows. Per-architecture artifacts land in `src-tauri/target/<target>/release/bundle/`.

Rust checks:

```bash
cd src-tauri
cargo check
```

## Project structure

```text
.
├─ .github/workflows/   CI, manual builds and tag releases
├─ native/              Native Windows Rust workspace (Win32 / D3D11 / GPUI / WASAPI)
├─ src/                 Frontend entry, adapter, coats, audio and styles
├─ public/vendor/       three.js and the 3D renderer
├─ public/audio/        Bundled purr and handoff audio (embedded in native builds)
├─ src-tauri/           Tauri windows, global input, settings, tray and platform config
├─ assets/              App icon source, alternate icons and README logo
├─ index.html           Pet window skeleton and startup error overlay
├─ settings.html        Standalone settings window
├─ LICENSE              MIT license
├─ README.md            Simplified Chinese README
├─ README.en.md         English README
└─ README.zh-TW.md      Traditional Chinese README
```

## Browser preview

```bash
pnpm dev
```

The browser preview has no Tauri global hooks or native windows: keyboard and mouse actions don't trigger global responses, and settings only live in memory. Right-clicking the pet opens the settings page in a new window, or visit `settings.html` directly. Available parameters:

- `?demo=1`: auto-typing demo.
- `?localinput`: capture keyboard and wheel events inside the current window.
- `?previewCoat=tuxedo`: preview a coat; options are `tuxedo`, `orange`, `tabby`, `calico`, `siamese`, `black`, `white`, `blue`, `gray-white`, `orange-white`, `tortie`, `cream`, `silver`.

## Privacy and security

- 7paws reads global keyboard and mouse input only to drive the pet's actions; keystrokes are never recorded, stored or uploaded.
- Privacy mode only sends left/right hand hints and never shows specific keys.
- Settings are written to local files only; there are no accounts, telemetry or analytics. The only network access is the GitHub Releases API when the user clicks "Check for updates" in the settings window: it reads the latest version number only, sends no local data, and never checks automatically.
- Config paths: `%APPDATA%\7paws\settings.json` on Windows, `~/Library/Application Support/7paws/settings.json` on macOS.

## Current scope

- Officially supports Windows 10/11 x64 and ARM64, and macOS 10.15+ on Intel and Apple Silicon.
- Windows 7 SP1 x64 has an unofficial compatibility portable build; Windows 8 and Linux are not supported yet, with X11 sessions considered first for future versions.
- On macOS the app lives in the menu bar and shows no Dock icon.
- Release packages are currently unsigned; if macOS 26/27 can't keep the permissions, Developer ID signing and notarization are required.
- The 104 layout follows a standard full keyboard with the F row, navigation cluster, arrow keys and numpad.
- The 98 layout keeps the F row and the right-side Del/Ins/PgUp/PgDn navigation island; the numpad is tucked to the right of the main block and the arrow keys sit between the main block and the numpad.

## Releasing

Stable versions continue to use this process:

1. Sync the version across `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `native/Cargo.toml` and `native/Cargo.lock`.
2. Push a `vX.Y.Z` tag.
3. The GitHub Actions release workflow builds the legacy Tauri packages, native Windows x64/ARM64 installers and portable archives, and native macOS Intel/Apple Silicon DMG/app zip bundles, then publishes the Release with `SHA256SUMS.txt`.

For a separate GPUI version, push a `vX.Y.Z-gpui.N` tag from this branch, such as `v0.6.0-gpui.1`. Keep the numeric `X.Y.Z` version in the application and version files, and add a changelog section matching the full tag. The same `release.yml` builds only Windows x64/ARM64 GPUI installers and portable archives: four packages plus `SHA256SUMS.txt`. It publishes a prerelease without replacing the stable Latest release.

Releases go through the single build triggered by the tag; don't run "Build bundles" manually and then tag. The manual build workflow is for troubleshooting only.

## Contributors

<a href="https://github.com/7wdn/7paws/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=7wdn/7paws&max=300&columns=15" alt="7paws contributors" />
</a>

## License

[MIT](LICENSE)
