<p align="center">
  <img src="docs/icon.png" width="84" height="84" alt="Taskbar Studio icon" />
</p>

<h1 align="center">Taskbar Studio</h1>

<p align="center">
  Customize color, transparency, and layout for the Windows 11 taskbar, File Explorer, Start menu, and Windows Settings — written in pure Rust with zero runtime dependencies.
</p>

<p align="center">
  <a href="https://github.com/MAFiA303/taskbar-studio/releases">Download <code>Taskbar Studio.exe</code></a> · Portable · No installer or admin rights required
</p>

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

- **General** sets the Windows dark accent and shared transparency. Applied custom colors enter the 6-swatch palette by replacing the least recently used unused swatch.
- **Taskbar** controls compact mode, corner radius, extending windows under the taskbar, and auto-hide.
- **File Explorer**, **Start menu**, and **Settings** each support independent color and transparency overrides. Click any swatch to override right away, or click the **chain icon** to relink.
- **Start menu** styles the background, pinned apps, and open folders independently.
- **Window split** (in General) lets you hold **Ctrl+Alt+Shift** and press **←** or **→** to place the active window into a custom-width column.

Click the tray icon to open settings. Right-click for quick controls (**Auto-hide taskbar**, **Extend under taskbar**, **Exit**).

Taskbar Studio loads a small embedded native tap library into the Windows processes it styles. Explorer may restart if you run auto-hide repair.

## Build and test

Requires Rust (`x86_64-pc-windows-gnu`) — no `.NET`, no external crates, and no `rc.exe` needed.

```powershell
.\build.ps1
.\tests\test.ps1
```
