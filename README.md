<div align="center">

# SoundScene · 声景

**Speakers for work. Headphones for play. Quiet when your mic is in use.**

[English](README.md) · [简体中文](README.zh-CN.md)

![Windows desktop](https://img.shields.io/badge/Windows-desktop-0078D4)
![.NET 10](https://img.shields.io/badge/.NET-10-512BD4)
[![License: Unlicense](https://img.shields.io/badge/license-Unlicense-3867F4)](LICENSE)

A small native Windows audio panel for switching your everyday sound setup.

<img src="docs/images/panel.png" alt="SoundScene's Chinese interface with Work and Game scenes, volume control, and automatic speaker muting" width="422">

*Actual application screenshot. Device names are examples; choose your own in Settings.*

</div>

## Why SoundScene?

Working at your desk, you want speakers. Starting a game, you want headphones. Beginning voice input, you want the speakers to stop competing with your microphone. SoundScene puts those everyday actions in one compact panel, with global shortcuts and an optional entry through the Windows speaker icon.

The name combines **sound** with **scene**: one familiar setup for each part of your day.

## Features

| Feature | What it does |
| --- | --- |
| Work / Game scenes | Switch the default output for all three Windows audio roles. Game mode also mutes your configured work speakers. |
| Microphone choice | Keep the current microphone, or select an input for each scene. |
| Automatic quiet | Mute the work output when an application starts audio capture; restore its previous mute state when capture ends. |
| Speaker-icon entry | When the native volume button can be located, click it to toggle SoundScene. Hold Shift to open Windows' own panel. |
| Global shortcuts | Switch scenes or open the panel without leaving your current application. |
| Quiet startup | Optional silent launch after Windows login; one resident application instance. |
| Local operation | No account, cloud service, telemetry, or audio upload in the application. No extra driver or virtual audio device. |

**Early preview:** the app and installer currently use Simplified Chinese. Documentation is available in both languages; an English UI is not implemented yet.

## Compatibility

| Platform | Status |
| --- | --- |
| Windows 11 x64 | Local builds, rule tests, and selected hardware/UI checks completed. Native speaker clicking has not completed end-to-end acceptance. |
| Windows 10 x64, 1607 / build 14393 or newer | Compatibility code and installer minimum added. **Actual Windows 10 installation, taskbar clicks, audio behavior, and login startup remain unverified.** |
| Windows x86 / ARM64, Windows 7 / 8, macOS, Linux | Not supported by this package. |

The installer minimum is not a compatibility guarantee. Microsoft's .NET support also depends on the Windows edition and lifecycle; see the [official .NET 10 OS matrix](https://github.com/dotnet/core/blob/main/release-notes/10.0/supported-os.md). Verification boundaries are in [VALIDATION.md](VALIDATION.md).

## Get started

1. Download the Windows x64 setup from [Releases](https://github.com/huaimufengchun/soundscene/releases), or [build from source](#build-from-source).
2. Install and open SoundScene. Setup checks for **.NET 10 Desktop Runtime x64**. If missing, it runs the bundled official Microsoft runtime installer; this may require administrator approval. A failed or cancelled runtime installation stops setup.
3. Open **设备与偏好** (Devices & preferences) using the gear button.
4. Choose your speakers under **工作** (Work) and headphones under **游戏** (Game). These must be different output devices. Leave the microphone unchanged if desired, then save.
5. Use the shortcuts below, or click the speaker icon if its integration is connected.

Setup can enable silent login startup. When the runtime is already available, SoundScene installs for the current user. Runtime checking adds no background helper process.

### Controls

| Action | Result |
| --- | --- |
| `Alt + Shift + 1` | Work scene |
| `Alt + Shift + 2` | Game scene |
| `Alt + Shift + A` | Show / hide the panel |
| Click the native speaker icon | Show / hide SoundScene when integration is available |
| `Shift` + click the speaker icon | Open the Windows volume panel / Quick Settings |
| Gear button | Devices, native entry, login startup, and exit |

Click the **speaker glyph itself**. The adjacent Wi-Fi area in Windows 11 is outside SoundScene's click target. If the native button cannot be found, a separate tray icon appears. Running the app again opens the existing instance.

## Automatic quiet

SoundScene observes Windows WASAPI capture-session activity. When the work output is active and capture begins, it temporarily mutes that output. After all observed capture sessions become inactive for about 0.9 seconds, it restores the previous mute state. Normal operation does not read audio samples or change the volume level.

This detects **microphone use, not speech**. An app that holds a capture session open can keep speakers muted while you are silent. Individual voice-input applications have not been exhaustively tested. You can disable automatic quiet or override it with the panel's mute control.

Temporary mute changes are journaled for recovery on normal exit or next launch. Force-closing the process can leave an output muted until SoundScene is restarted. An output that was already muted stays muted after automatic quiet ends.

## Windows integration and limits

The taskbar entry uses UI Automation to locate the volume button and a mouse hook to handle its left click. It does not replace system files or inject a DLL into Explorer. Disabling native entry or exiting restores default click behavior. This is not an official Quick Settings extension; Windows taskbar updates may require adjustments.

Audio access uses NAudio and Windows Core Audio. Setting defaults relies on the undocumented `PolicyConfig` COM interface isolated in `AudioEngine.cs`. Apps pinned to a particular device may ignore system-default changes. Game mode explicitly mutes the configured work output to prevent those apps from continuing through its speakers.

Other device brands can be selected in Settings. Initial auto-detection and some legacy tray labels refer to EDIFIER / HyperX; those labels are not a hardware requirement.

## Build from source

Requirements: Windows x64 and the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0). Installer builds also need [Inno Setup 7](https://jrsoftware.org/isdl.php).

```powershell
git clone https://github.com/huaimufengchun/soundscene.git
cd soundscene
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Publish
.\dist\SoundScene\SoundScene.exe
```

The script prefers `.tools/dotnet/dotnet.exe` when present, otherwise `dotnet` on PATH. Published binaries need the Desktop Runtime. Exit an existing published copy before rebuilding into its folder.

Build the offline installer (adjust the compiler path for your installation):

```powershell
powershell -ExecutionPolicy Bypass -File .\build-installer.ps1 `
  -CompilerPath 'C:\Program Files (x86)\Inno Setup 7\ISCC.exe'
```

This publishes to `dist/InstallerPayload` and writes setup plus a SHA-256 manifest to `dist/Share`. The first build downloads the pinned Microsoft runtime and verifies its SHA-512 and Microsoft signature. Version and source URL are in [installer/runtime.json](installer/runtime.json). The SDK, compiler, local caches, and personal settings are not included in the source repository.

### Verification

```powershell
New-Item -ItemType Directory -Force artifacts | Out-Null
$app = Join-Path $PWD 'dist\SoundScene\SoundScene.exe'
$report = Join-Path $PWD 'artifacts\self-test.json'
Start-Process -FilePath $app -ArgumentList "--self-test `"$report`"" -Wait
Get-Content -LiteralPath $report
```

`--self-test` runs 13 simulated audio-rule checks without switching real devices. `--diagnose <absolute-report-path>` reads audio devices and taskbar structure; review its device names and process information before sharing a report publicly.

`--test-audio` is a separate **EDIFIER / HyperX hardware-specific** test. It changes real defaults and mute states and briefly opens capture while discarding samples. It attempts restoration in `finally`; run only with matching devices and after exiting the resident app. Installer test instructions and actual verification coverage are in [VALIDATION.md](VALIDATION.md).

## Data and startup

Settings, logs, and mute recovery state are stored locally under `%LOCALAPPDATA%\SoundScene`. Logs rotate at approximately 1 MB per file. Personal settings and logs are not distributed with setup.

Startup uses the current user's Windows `Run` entry with `/background`. Keep a portable build's folder in place after enabling startup. The optional [enable-startup.ps1](enable-startup.ps1) writes and verifies that entry for `dist/SoundScene`.

To uninstall, exit in Settings and remove SoundScene through Windows Apps. Personal settings and the shared .NET Runtime are retained.

## Source and contributions

| Path | Purpose |
| --- | --- |
| `src/SoundScene/` | Complete WPF UI, audio backend, scene rules, taskbar bridge, and diagnostics |
| `installer/` | Installer source, runtime detection and tests, pinned runtime metadata |
| `build.ps1`, `build-installer.ps1` | Application and installer builds |
| `docs/images/` | Application preview |
| `VALIDATION.md` | Test instructions and verified / unverified boundaries |

Reports and contributions are welcome through [Issues](https://github.com/huaimufengchun/soundscene/issues) and pull requests. Include Windows version/build, reproduction steps, and whether tray/hotkeys work. Run the rule checks for code changes and identify any hardware testing performed.

## License

Original code, documentation, and artwork use the [Unlicense](LICENSE): use, modify, distribute, sell, or include them in commercial or closed-source projects without an attribution requirement imposed by SoundScene. No warranty is provided.

Third-party components retain their terms. NAudio's MIT notice must be preserved when redistributing it. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
