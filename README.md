# Taskbar Studio

Customize color and transparency for the Windows 11 taskbar, File Explorer, Start menu, and Windows Settings.

[Download Taskbar Studio.exe from GitHub Releases](https://github.com/MAFiA303/taskbar-studio/releases) and run it. No installation or admin rights required.

## Quick start

- **General** sets the Windows accent and shared transparency.
- Click the **chain icon** to unlink color or transparency. Click again to relink.
- **Start menu** lets you style the background, pinned apps, and folders separately.
- **Taskbar** controls compact mode, rounded corners, and auto-hide.
- Enable **Window split** in General. Hold **Ctrl+Alt+Shift** and press **←** or **→** to move a window.

Click the tray icon to reopen settings. Right-click for quick controls or **Exit**.

Taskbar Studio loads a native library into the Windows processes it styles. Explorer may restart during updates.

## Build and test

Use PowerShell with the .NET Framework 4.x compiler and Rust (`x86_64-pc-windows-gnu`).

```powershell
.\build.ps1
.\tests\test.ps1
```
