# Taskbar Studio

Double-click **Taskbar Studio.exe** on Windows 11. The app runs under your account and requires no installation or administrator approval.

## General color and transparency

**General** sets the master Windows dark accent color and the master transparency slider for every linked surface.

- **Dynamic palette**: Pick a swatch, enter a six-digit RGB hex color, or open **Choose color** for a floating RGB slider popup. Clicking **Apply color** (in **General** or any surface popup) saves any newly chosen color into the 6-swatch palette by replacing the **least recently used free swatch**. Every color currently in use across General or any unlinked surface override is protected.
- **1-click surface colors & link toggles**: Every surface tab shows all 6 palette swatches inline plus a clickable hex/color pill—clicking any swatch or applying a custom color from the floating popup automatically unlinks that surface and applies immediately. Click the chain icon to re-link a surface’s transparency or color back to General (or Start background for Start’s inner panels).
- **Preview & Launch at sign-in**: The top Preview card updates live for the selected tab and shows pending color edits before you click **Apply**. Use **Launch at sign-in** in the bottom footer to start Taskbar Studio automatically in the notification area.

## Taskbar

**Taskbar** controls the Windows taskbar’s transparency, color, compact mode, auto-hide, and extend-under-taskbar behavior. At 0% (with color linked to General) the original bar returns. At 100% the background is completely clear while icons, the clock, and the system tray stay sharp and opaque. You can also assign a custom color override even at 0% (solid) or anywhere in between. Left-click the notification area icon to open Settings, or right-click for the compact black quick menu (**Auto-hide taskbar**, **Extend under taskbar**, **Exit**).

Taskbar Studio uses Windows’ XAML Diagnostics API (`InitializeXamlDiagnosticsEx`) to load its embedded native library (`TaskbarBackdropTap.dll`) into the processes it themes.

- **Compact taskbar**: Trims empty space around taskbar buttons and the system tray, with adjustable **Corner radius**.
- **Extend windows under taskbar**: Expands the desktop work area for maximized, snapped, and split windows and temporarily disables auto-hide. Turning it off or exiting restores the saved work area and previous auto-hide setting.
- **Auto-hide & Repair auto-hide**: Works with compact mode and lets you reset or recover a stuck auto-hide bar.
- **Automatic recovery**: The native library restores XAML surfaces on exit, and a lightweight recovery watcher restores taskbar and Settings window attributes after an unexpected termination.

## File Explorer

Turn on **File Explorer glass** to shade the navigation pane and file list with live colored glass. Unlink **Transparency** or **Color** to customize File Explorer independently of General. Taskbar Studio supports both the main taskbar Explorer process and a separate Explorer folder process, shows the active folder window count, and pauses glass while a Windows contrast theme is active.

## Start menu

Turn on **Start menu** to style three separate Start areas—each with its own independent **Transparency** and **Color** link toggles:

- **Background**: Main frosted acrylic backdrop and outer edges (links to General).
- **Pinned apps**: The pinned apps panel inside Start (defaults to an opaque darker contrast shade of Start’s color; unlink either control for any custom color or transparency).
- **Start menu folders** controls expanded folders of pinned apps. Its transparency defaults to 0%. Linking it follows the Start background. File Explorer has its own controls.

## Windows Settings

The **Settings** tab gives the Windows Settings app (`SystemSettings.exe`) its own enable toggle plus independent **Transparency** and **Color** overrides (linking to General by default). Changes apply whenever Windows Settings is open; turning it off restores its original Windows appearance immediately.

## Window split

In **General**, under **Window split**, set **Left width** (default 33% / 67%). Focus a resizable app and press **Ctrl+Alt+Shift+Left** or **Ctrl+Alt+Shift+Right** to place it in a column.

## Build and test from source

Download the latest portable **Taskbar Studio.exe** from [GitHub Releases](https://github.com/MAFiA303/taskbar-studio/releases), or build from source in PowerShell (requires `rustc` on `PATH` and Windows 11's built-in .NET Framework 4.x compiler):

```powershell
./build.ps1
```

The build script compiles `src/tap/backdrop_tap.rs` with `rustc`, embeds `TaskbarBackdropTap.dll`, `Studio.xaml`, and `mafium.ico`, and outputs the single portable `Taskbar Studio.exe`.

Run `./tests/test.ps1` to run both the managed regression tests (`SwatchPalette`, settings migration, shared-memory publication, and 5-tab offscreen WPF layout) and the native Rust regression tests.
