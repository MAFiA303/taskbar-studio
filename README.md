<p align="center">
  <img src="docs/icon.png" width="84" height="84" alt="Taskbar Studio icon" />
</p>

<h1 align="center">Taskbar Studio</h1>

<p align="center">
  Customize the Windows 11 taskbar, File Explorer, Start menu, and Windows Settings — and pause unused background apps and services in one click.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/100%25_Pure_Rust-Zero_Dependencies-B3154D?style=flat-square" alt="100% Pure Rust" />
  <img src="https://img.shields.io/badge/Native-Win32-5C3AB8?style=flat-square" alt="Native Win32" />
  <img src="https://img.shields.io/badge/Privacy-100%25_Offline_%C2%B7_No_Data_Collected-1E7E4E?style=flat-square" alt="100% Offline, No Data Collected" />
</p>

<p align="center">
  <a href="https://github.com/MAFiA303/taskbar-studio/releases/latest/download/Taskbar.Studio.exe"><b>Download x64 (Intel / AMD)</b></a>
  ·
  <a href="https://github.com/MAFiA303/taskbar-studio/releases/latest/download/Taskbar.Studio.ARM64.exe"><b>Download ARM64 (Snapdragon)</b></a>
  <br />
  Portable Windows 11 app · No installer or admin rights required
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>100% Pure Rust</b><br />
      Native Win32 + Direct2D executable with zero external crates and no <code>.NET</code>, Electron, or WebView2 runtime.
    </td>
    <td width="33%" valign="top">
      <b>Lightweight tray app</b><br />
      The settings window runs in a separate process that exits when you close or minimize it. <a href="#measure-cpu-and-memory">Measure CPU and memory on your PC.</a>
    </td>
    <td width="33%" valign="top">
      <b>No Data Collected</b><br />
      100% offline with zero network calls, telemetry, tracking, or accounts. Settings stay locally on your PC.
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/screenshot-general.png" width="760" alt="Taskbar Studio — General tab with live preview, palette swatches, transparency, and window split" />
</p>

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshot-taskbar.png" alt="Taskbar Studio — Taskbar tab with compact rounded pill and extend under taskbar" />
      <br /><sub><b>Taskbar</b> — Compact rounded pill, extend under taskbar, and auto-hide</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshot-start.png" alt="Taskbar Studio — Start menu tab with independent background, pinned apps, open folders, and custom color picker" />
      <br /><sub><b>Start menu</b> — Separate background, pinned apps, and open folders with floating color picker</sub>
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/screenshot-tray.png" width="220" alt="Taskbar Studio — Dark system tray quick menu" />
  <br /><sub>Dark system tray quick menu</sub>
</p>

## Quick start

Check **Settings → System → About → System type** in Windows. Use the x64 build for Intel or AMD and the native ARM64 build for Snapdragon. The embedded taskbar library must run inside Windows Explorer. When updating from an older copy, exit Taskbar Studio and sign out and back in to unload the previous library before testing the new build.

- **General** sets the Windows dark accent and shared transparency. Applied custom colors enter the 6-swatch palette by replacing the least recently used unused swatch.
- **Taskbar** controls compact mode, corner radius, extending windows under the taskbar (automatically yields to fullscreen games and video), and auto-hide.
- **File Explorer**, **Start menu**, and **Settings** each support independent color and transparency overrides. Click any swatch to override right away, or click the **chain icon** to relink.
- **Start menu** styles the background, pinned apps, and open folders independently.
- **Processes** groups unused background apps and optional Windows services into **Safe** (pre-selected) and **Caution** tiers with OS-core protection, pausing and restoring them in one click (prompts UAC only when stopping or restoring services).
- **Window split** (in General) lets you hold **Ctrl+Alt+Shift** and press **←** or **→** to place the active window into a custom-width column.

Click the tray icon to open settings. Right-click for quick controls (**Auto-hide taskbar**, **Extend under taskbar**, **Pause background apps**, **Restore paused apps**, **Exit**).

Taskbar Studio loads a small embedded native tap library into the Windows processes it styles. Explorer may restart if you run auto-hide repair.

## Build and test

Requires Rust (`x86_64-pc-windows-gnu`) — no `.NET`, no external crates, and no `rc.exe` needed.

```powershell
.\build.ps1
.\tests\test.ps1
```

To cross-compile `Taskbar Studio ARM64.exe` on x64 Windows, unpack the Windows x86_64 UCRT distribution of [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) and pass its bin directory directly.

```powershell
rustup target add aarch64-pc-windows-gnullvm
.\build.ps1 -Architecture arm64 -LlvmMingwBin 'C:\llvm-mingw\bin'
```

Each build checks that the executable and embedded library match the requested architecture. Test the appearance on the target device by unlinking **Taskbar → Transparency** with the chain icon and moving the slider from 0% to 100%.

## Measure CPU and memory

Start Taskbar Studio, close its settings window and let the taskbar settle. Run `.\tests\measure.ps1` in PowerShell for a 60-second sample. Repeat with the same features enabled to compare builds.

CPU is averaged over the sample as a percentage of the whole PC. Memory is a snapshot at the end. **Private WS** shows RAM unique to each process. **WS** includes shared pages, which can appear in multiple processes. **Commit** shows private committed memory, including pages that may be outside RAM.

The script measures Taskbar Studio processes running when sampling starts. It excludes work inside Explorer, Start and Windows Settings, and helpers that start during the sample.
