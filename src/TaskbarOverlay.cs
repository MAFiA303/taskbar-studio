using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace TaskbarStudio
{
    internal sealed class TaskbarOverlay
    {
        private const uint SpiSetWorkArea = 0x002F;
        private const uint SpifSendChange = 0x0002;
        private const uint GwHwndPrev = 3;
        private const uint SwpNoSize = 0x0001;
        private const uint SwpNoMove = 0x0002;
        private const uint SwpNoZOrder = 0x0004;
        private const uint SwpNoActivate = 0x0010;
        private const uint SwpFrameChanged = 0x0020;
        private const uint SwpNoSendChanging = 0x0400;
        private const uint SwpAsyncWindowPos = 0x4000;
        private const int VkLButton = 0x01;
        private static readonly IntPtr HwndTopmost = new IntPtr(-1);

        private enum DockEdge { Bottom, Top, Right, Left }

        [StructLayout(LayoutKind.Sequential)]
        private struct NativeRect
        {
            internal int Left, Top, Right, Bottom;

            internal bool EqualsRect(NativeRect other)
            {
                return Left == other.Left && Top == other.Top && Right == other.Right && Bottom == other.Bottom;
            }
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct MonitorInfoNative
        {
            internal int Size;
            internal NativeRect Monitor;
            internal NativeRect WorkArea;
            internal uint Flags;
        }

        private sealed class WorkAreaChange
        {
            internal NativeRect Monitor, Original, Expanded;
            internal DockEdge Edge;
        }

        private readonly Dictionary<IntPtr, WorkAreaChange> managedMonitors = new Dictionary<IntPtr, WorkAreaChange>(4);
        private readonly List<IntPtr> extendedWindows = new List<IntPtr>(16);
        private readonly Dictionary<IntPtr, NativeRect> lastTriedFrame = new Dictionary<IntPtr, NativeRect>(16);
        private readonly List<IntPtr> taskbarsScratch = new List<IntPtr>(4);
        private readonly StringBuilder classBuffer = new StringBuilder(96);
        private readonly EnumWindowsProc extendVisitor;
        private readonly EnumWindowsProc shrinkVisitor;
        private IntPtr sweepMonitor;
        private NativeRect sweepStandardWork;
        private NativeRect sweepWantedWork;
        private DockEdge sweepEdge;
        private bool cachedAutoHide;
        private long lastAutoHideCheckTick;
        private bool wasDragging;
        private IntPtr lastFgWindow;
        private NativeRect lastFgRect;
        private long lastFullSweepTick;

        internal TaskbarOverlay()
        {
            extendVisitor = VisitExtendWindow;
            shrinkVisitor = VisitShrinkWindow;
        }

        internal void Apply(bool enabled, bool clearGdiWhenRaised)
        {
            if (!enabled)
            {
                Restore();
                return;
            }

            FillTaskbars(taskbarsScratch);
            if (taskbarsScratch.Count == 0) return;

            long now = Environment.TickCount & 0x7FFFFFFFL;
            if (lastAutoHideCheckTick == 0 || unchecked(now - lastAutoHideCheckTick) >= 2000)
            {
                try { cachedAutoHide = Native.IsTaskbarAutoHidden(); }
                catch (InvalidOperationException) { return; }
                lastAutoHideCheckTick = now == 0 ? 1 : now;
            }
            if (cachedAutoHide) return;

            bool dragging = IsLeftMouseDown();
            bool dragJustEnded = wasDragging && !dragging;
            wasDragging = dragging;

            IntPtr fg = GetForegroundWindow();
            NativeRect fgRect = default(NativeRect);
            if (fg != IntPtr.Zero)
            {
                ScreenRect fgBounds = Native.WindowBounds(fg);
                if (!fgBounds.IsEmpty) fgRect = ToNativeRect(fgBounds);
            }
            bool fgChanged = fg != lastFgWindow || !fgRect.EqualsRect(lastFgRect);
            lastFgWindow = fg;
            lastFgRect = fgRect;
            bool periodicSweep = lastFullSweepTick == 0 || unchecked(now - lastFullSweepTick) >= 1800;

            for (int i = 0; i < taskbarsScratch.Count; i++)
            {
                IntPtr bar = taskbarsScratch[i];
                IntPtr mon = Native.MonitorHandleForWindow(bar);
                if (mon == IntPtr.Zero) continue;

                MonitorInfoNative info = new MonitorInfoNative { Size = Marshal.SizeOf(typeof(MonitorInfoNative)) };
                if (!GetMonitorInfo(mon, ref info)) continue;

                ScreenRect barBounds = Native.WindowBounds(bar);
                if (barBounds.IsEmpty) continue;

                DockEdge edge = DetectDockEdge(info.Monitor, barBounds);
                NativeRect oldWork = info.WorkArea;
                WorkAreaChange change;
                bool workChanged = false;
                if (managedMonitors.TryGetValue(mon, out change)
                    && (!change.Monitor.EqualsRect(info.Monitor) || change.Edge != edge))
                {
                    RestoreWorkArea(mon, change, false);
                    managedMonitors.Remove(mon);
                    if (!GetMonitorInfo(mon, ref info)) continue;
                    oldWork = info.WorkArea;
                    change = null;
                }
                NativeRect wantedWork = ComputeExpandedWorkArea(info.Monitor, oldWork, edge);

                if (!oldWork.EqualsRect(wantedWork))
                {
                    // Avoid asking Explorer to reserve the taskbar again while overlay is active.
                    if (!SystemParametersInfo(SpiSetWorkArea, 0, ref wantedWork, 0)) continue;
                    change = new WorkAreaChange { Monitor = info.Monitor, Original = oldWork, Expanded = wantedWork, Edge = edge };
                    managedMonitors[mon] = change;
                    workChanged = true;
                }

                // Windows Snap still uses the taskbar boundary after SPI_SETWORKAREA.
                if (!dragging && change != null && (workChanged || dragJustEnded || fgChanged || periodicSweep))
                {
                    ExtendSnappedAndMaximizedWindows(mon, change.Original, wantedWork, edge);
                    lastFullSweepTick = now == 0 ? 1 : now;
                }
                EnsureTaskbarAboveForeground(bar, mon, fg, clearGdiWhenRaised);
            }
        }

        internal void InvalidateAutoHideCache()
        {
            lastAutoHideCheckTick = 0;
        }

        internal void Restore()
        {
            lastAutoHideCheckTick = 0;
            lastFullSweepTick = 0;
            lastFgWindow = IntPtr.Zero;
            if (managedMonitors.Count == 0 && extendedWindows.Count == 0) return;

            // If auto-hide was enabled in Windows Settings, leave its newly configured work area in place.
            bool autoHide = false;
            try { autoHide = Native.IsTaskbarAutoHidden(); }
            catch (InvalidOperationException) { }
            if (!autoHide)
                foreach (var pair in managedMonitors) RestoreWorkArea(pair.Key, pair.Value, true);

            managedMonitors.Clear();
            extendedWindows.Clear();
            lastTriedFrame.Clear();
        }

        private void RestoreWorkArea(IntPtr monitor, WorkAreaChange change, bool notify)
        {
            var info = new MonitorInfoNative { Size = Marshal.SizeOf(typeof(MonitorInfoNative)) };
            if (!GetMonitorInfo(monitor, ref info) || !change.Monitor.EqualsRect(info.Monitor)) return;
            NativeRect restored = RestoreWorkAreaEdge(info.WorkArea, change.Original, change.Expanded, change.Edge);
            if (!info.WorkArea.EqualsRect(restored)
                && SystemParametersInfo(SpiSetWorkArea, 0, ref restored, notify ? SpifSendChange : 0))
                ShrinkWindowsBackToStandardWorkArea(monitor, info.WorkArea, restored, change.Edge);
        }

        private static bool IsLeftMouseDown()
        {
            return (GetAsyncKeyState(VkLButton) & 0x8000) != 0;
        }

        private static DockEdge DetectDockEdge(NativeRect monitor, ScreenRect bar)
        {
            double midY = monitor.Top + (monitor.Bottom - monitor.Top) / 2.0;
            double midX = monitor.Left + (monitor.Right - monitor.Left) / 2.0;
            if (bar.Width >= bar.Height)
                return bar.Top >= midY ? DockEdge.Bottom : DockEdge.Top;
            return bar.Left >= midX ? DockEdge.Right : DockEdge.Left;
        }

        private static NativeRect ComputeExpandedWorkArea(NativeRect monitor, NativeRect currentWork, DockEdge edge)
        {
            NativeRect target = currentWork;
            switch (edge)
            {
                case DockEdge.Bottom: target.Bottom = monitor.Bottom; break;
                case DockEdge.Top: target.Top = monitor.Top; break;
                case DockEdge.Right: target.Right = monitor.Right; break;
                case DockEdge.Left: target.Left = monitor.Left; break;
            }
            return target;
        }

        private static NativeRect RestoreWorkAreaEdge(NativeRect currentWork, NativeRect original, NativeRect expanded, DockEdge edge)
        {
            NativeRect target = currentWork;
            switch (edge)
            {
                case DockEdge.Bottom:
                    if (target.Bottom == expanded.Bottom && original.Bottom > target.Top) target.Bottom = original.Bottom;
                    break;
                case DockEdge.Top:
                    if (target.Top == expanded.Top && original.Top < target.Bottom) target.Top = original.Top;
                    break;
                case DockEdge.Right:
                    if (target.Right == expanded.Right && original.Right > target.Left) target.Right = original.Right;
                    break;
                case DockEdge.Left:
                    if (target.Left == expanded.Left && original.Left < target.Right) target.Left = original.Left;
                    break;
            }
            return target;
        }

        private void ExtendSnappedAndMaximizedWindows(IntPtr monitor, NativeRect standardWork, NativeRect wantedWork, DockEdge edge)
        {
            int wantedW = wantedWork.Right - wantedWork.Left;
            int wantedH = wantedWork.Bottom - wantedWork.Top;
            if (wantedW <= 0 || wantedH <= 0 || standardWork.EqualsRect(wantedWork)) return;

            sweepMonitor = monitor;
            sweepStandardWork = standardWork;
            sweepWantedWork = wantedWork;
            sweepEdge = edge;
            EnumWindows(extendVisitor, IntPtr.Zero);
        }

        private bool VisitExtendWindow(IntPtr window, IntPtr lParam)
        {
            IntPtr monitor = sweepMonitor;
            NativeRect standardWork = sweepStandardWork;
            NativeRect wantedWork = sweepWantedWork;
            DockEdge edge = sweepEdge;
            int wantedW = wantedWork.Right - wantedWork.Left;
            int wantedH = wantedWork.Bottom - wantedWork.Top;

            if (!IsCandidateAppWindow(window, monitor)) return true;

            ScreenRect frame = Native.WindowBounds(window);
            if (frame.IsEmpty) return true;
            ScreenRect vis = Native.VisibleWindowBounds(window);
            if (vis.IsEmpty) vis = frame;

            NativeRect curFrame = ToNativeRect(frame);
            ClearTriedFrameIfMoved(window, curFrame);
            int padL = Math.Max(0, (int)Math.Round(vis.Left - frame.Left));
            int padT = Math.Max(0, (int)Math.Round(vis.Top - frame.Top));
            int padR = Math.Max(0, (int)Math.Round(frame.Right - vis.Right));
            int padB = Math.Max(0, (int)Math.Round(frame.Bottom - vis.Bottom));

            if (Native.IsZoomed(window))
            {
                if (!TouchesTaskbarBoundary(vis, standardWork, edge, 6)) return true;
                if (AlreadyTriedSameFrame(window, curFrame)) return true;

                int maxPadL = Math.Max(padL, Math.Max(0, standardWork.Left - curFrame.Left));
                int maxPadT = Math.Max(padT, Math.Max(0, standardWork.Top - curFrame.Top));
                int maxPadR = Math.Max(padR, Math.Max(0, curFrame.Right - standardWork.Right));
                int maxPadB = Math.Max(padB, Math.Max(0, curFrame.Bottom - standardWork.Bottom));

                lastTriedFrame[window] = curFrame;
                SetWindowPos(window, IntPtr.Zero,
                    wantedWork.Left - maxPadL,
                    wantedWork.Top - maxPadT,
                    wantedW + maxPadL + maxPadR,
                    wantedH + maxPadT + maxPadB,
                    SwpNoZOrder | SwpNoActivate | SwpFrameChanged | SwpAsyncWindowPos);
                RecordExtended(window);
                return true;
            }

            if (!Native.IsResizableWindow(window)) return true;

            // Detect any side-snapped / Snap Layout / WindowSplit window clamped at the taskbar edge!
            bool arranged = SafeIsWindowArranged(window);
            int tolerance = arranged ? 14 : 5;
            if (!TouchesTaskbarBoundary(vis, standardWork, edge, tolerance)) return true;

            bool spansFullAxis = SpansFullPerpendicularAxis(vis, wantedWork, standardWork, edge);
            bool dockedToScreenSide = TouchesOuterScreenEdge(vis, wantedWork, edge);
            if (!arranged && !spansFullAxis && !dockedToScreenSide) return true;

            if (AlreadyTriedSameFrame(window, curFrame)) return true;

            int x = curFrame.Left;
            int y = curFrame.Top;
            int w = curFrame.Right - curFrame.Left;
            int h = curFrame.Bottom - curFrame.Top;

            // Preserve any symmetric Snap Layout margin from the opposite screen edge if present.
            switch (edge)
            {
                case DockEdge.Bottom:
                {
                    int margin = spansFullAxis ? Math.Max(0, (int)Math.Round(vis.Top) - wantedWork.Top) : 0;
                    if (margin > 16) margin = 0;
                    int targetVisBottom = wantedWork.Bottom - margin;
                    if (targetVisBottom <= (int)Math.Round(vis.Bottom) + 1) return true;
                    h = (targetVisBottom + padB) - y;
                    break;
                }
                case DockEdge.Top:
                {
                    int margin = spansFullAxis ? Math.Max(0, wantedWork.Bottom - (int)Math.Round(vis.Bottom)) : 0;
                    if (margin > 16) margin = 0;
                    int targetVisTop = wantedWork.Top + margin;
                    if (targetVisTop >= (int)Math.Round(vis.Top) - 1) return true;
                    int oldBottom = curFrame.Bottom;
                    y = targetVisTop - padT;
                    h = oldBottom - y;
                    break;
                }
                case DockEdge.Right:
                {
                    int targetVisRight = wantedWork.Right;
                    if (targetVisRight <= (int)Math.Round(vis.Right) + 1) return true;
                    w = (targetVisRight + padR) - x;
                    break;
                }
                case DockEdge.Left:
                {
                    int targetVisLeft = wantedWork.Left;
                    if (targetVisLeft >= (int)Math.Round(vis.Left) - 1) return true;
                    int oldRight = curFrame.Right;
                    x = targetVisLeft - padL;
                    w = oldRight - x;
                    break;
                }
            }

            lastTriedFrame[window] = curFrame;
            SetWindowPos(window, IntPtr.Zero, x, y, w, h,
                SwpNoZOrder | SwpNoActivate | SwpAsyncWindowPos);
            RecordExtended(window);
            return true;
        }

        private void ShrinkWindowsBackToStandardWorkArea(IntPtr monitor, NativeRect expandedWork, NativeRect standardWork, DockEdge edge)
        {
            int stdW = standardWork.Right - standardWork.Left;
            int stdH = standardWork.Bottom - standardWork.Top;
            if (stdW <= 0 || stdH <= 0) return;

            sweepMonitor = monitor;
            sweepStandardWork = standardWork;
            sweepWantedWork = expandedWork;
            sweepEdge = edge;
            EnumWindows(shrinkVisitor, IntPtr.Zero);
        }

        private bool VisitShrinkWindow(IntPtr window, IntPtr lParam)
        {
            IntPtr monitor = sweepMonitor;
            NativeRect expandedWork = sweepWantedWork;
            NativeRect standardWork = sweepStandardWork;
            DockEdge edge = sweepEdge;
            int stdW = standardWork.Right - standardWork.Left;
            int stdH = standardWork.Bottom - standardWork.Top;

            if (!IsCandidateAppWindow(window, monitor)) return true;

            ScreenRect frame = Native.WindowBounds(window);
            if (frame.IsEmpty) return true;
            ScreenRect vis = Native.VisibleWindowBounds(window);
            if (vis.IsEmpty) vis = frame;

            NativeRect curFrame = ToNativeRect(frame);
            ClearTriedFrameIfMoved(window, curFrame);
            int padL = Math.Max(0, (int)Math.Round(vis.Left - frame.Left));
            int padT = Math.Max(0, (int)Math.Round(vis.Top - frame.Top));
            int padR = Math.Max(0, (int)Math.Round(frame.Right - vis.Right));
            int padB = Math.Max(0, (int)Math.Round(frame.Bottom - vis.Bottom));

            if (Native.IsZoomed(window))
            {
                int maxPadL = Math.Max(padL, Math.Max(0, expandedWork.Left - curFrame.Left));
                int maxPadT = Math.Max(padT, Math.Max(0, expandedWork.Top - curFrame.Top));
                int maxPadR = Math.Max(padR, Math.Max(0, curFrame.Right - expandedWork.Right));
                int maxPadB = Math.Max(padB, Math.Max(0, curFrame.Bottom - expandedWork.Bottom));

                SetWindowPos(window, IntPtr.Zero,
                    standardWork.Left - maxPadL,
                    standardWork.Top - maxPadT,
                    stdW + maxPadL + maxPadR,
                    stdH + maxPadT + maxPadB,
                    SwpNoZOrder | SwpNoActivate | SwpFrameChanged | SwpAsyncWindowPos);
                return true;
            }

            if (!Native.IsResizableWindow(window)) return true;
            if (!TouchesTaskbarBoundary(vis, expandedWork, edge, 14)) return true;

            bool wasExtendedByUs = extendedWindows.Contains(window);
            bool spansFullAxis = SpansFullPerpendicularAxis(vis, expandedWork, standardWork, edge);
            if (!wasExtendedByUs && !spansFullAxis && !SafeIsWindowArranged(window)) return true;

            int x = curFrame.Left;
            int y = curFrame.Top;
            int w = curFrame.Right - curFrame.Left;
            int h = curFrame.Bottom - curFrame.Top;

            switch (edge)
            {
                case DockEdge.Bottom:
                    h = (standardWork.Bottom + padB) - y;
                    break;
                case DockEdge.Top:
                    y = standardWork.Top - padT;
                    h = curFrame.Bottom - y;
                    break;
                case DockEdge.Right:
                    w = (standardWork.Right + padR) - x;
                    break;
                case DockEdge.Left:
                    x = standardWork.Left - padL;
                    w = curFrame.Right - x;
                    break;
            }

            if (w > 60 && h > 60)
            {
                SetWindowPos(window, IntPtr.Zero, x, y, w, h,
                    SwpNoZOrder | SwpNoActivate | SwpAsyncWindowPos);
            }
            return true;
        }

        private bool IsCandidateAppWindow(IntPtr window, IntPtr monitor)
        {
            if (!Native.IsWindowVisible(window) || IsIconic(window) || Native.IsWindowCloaked(window))
                return false;
            if (Native.MonitorHandleForWindow(window) != monitor)
                return false;

            long exStyle = Native.TryReadExtendedStyle(window);
            const long wsExToolWindow = 0x00000080L;
            if ((exStyle & wsExToolWindow) != 0)
                return false;

            return !IsShellOrSystemClass(window);
        }

        private static bool TouchesTaskbarBoundary(ScreenRect vis, NativeRect boundary, DockEdge edge, int tolerance)
        {
            switch (edge)
            {
                case DockEdge.Bottom: return Math.Abs(vis.Bottom - boundary.Bottom) <= tolerance;
                case DockEdge.Top: return Math.Abs(vis.Top - boundary.Top) <= tolerance;
                case DockEdge.Right: return Math.Abs(vis.Right - boundary.Right) <= tolerance;
                case DockEdge.Left: return Math.Abs(vis.Left - boundary.Left) <= tolerance;
                default: return false;
            }
        }

        private static bool SpansFullPerpendicularAxis(ScreenRect vis, NativeRect wantedWork, NativeRect standardWork, DockEdge edge)
        {
            if (edge == DockEdge.Bottom)
                return Math.Abs(vis.Top - wantedWork.Top) <= 14;
            if (edge == DockEdge.Top)
                return Math.Abs(vis.Bottom - wantedWork.Bottom) <= 14;
            return Math.Abs(vis.Top - standardWork.Top) <= 14 && Math.Abs(vis.Bottom - standardWork.Bottom) <= 14;
        }

        private static bool TouchesOuterScreenEdge(ScreenRect vis, NativeRect wantedWork, DockEdge edge)
        {
            if (edge == DockEdge.Bottom || edge == DockEdge.Top)
            {
                bool touchesLeftOrRight = Math.Abs(vis.Left - wantedWork.Left) <= 14 || Math.Abs(vis.Right - wantedWork.Right) <= 14;
                bool tallEnough = vis.Height >= (wantedWork.Bottom - wantedWork.Top) * 0.32;
                return touchesLeftOrRight && tallEnough;
            }
            return false;
        }

        private void ClearTriedFrameIfMoved(IntPtr window, NativeRect curFrame)
        {
            NativeRect prev;
            if (lastTriedFrame.TryGetValue(window, out prev) && !prev.EqualsRect(curFrame))
                lastTriedFrame.Remove(window);
        }

        private bool AlreadyTriedSameFrame(IntPtr window, NativeRect curFrame)
        {
            NativeRect prev;
            return lastTriedFrame.TryGetValue(window, out prev) && prev.EqualsRect(curFrame);
        }

        private void RecordExtended(IntPtr window)
        {
            if (!extendedWindows.Contains(window))
            {
                if (extendedWindows.Count >= 64) extendedWindows.RemoveAt(0);
                extendedWindows.Add(window);
            }
            if (lastTriedFrame.Count > 64)
                lastTriedFrame.Clear();
        }

        private static NativeRect ToNativeRect(ScreenRect r)
        {
            return new NativeRect
            {
                Left = (int)Math.Round(r.Left),
                Top = (int)Math.Round(r.Top),
                Right = (int)Math.Round(r.Right),
                Bottom = (int)Math.Round(r.Bottom)
            };
        }

        private static bool SafeIsWindowArranged(IntPtr window)
        {
            try { return IsWindowArranged(window); }
            catch { return false; }
        }

        private void EnsureTaskbarAboveForeground(IntPtr taskbar, IntPtr taskbarMonitor, IntPtr fg, bool clearGdiWhenRaised)
        {
            if (fg == IntPtr.Zero || fg == taskbar || !Native.IsWindowVisible(fg) || IsIconic(fg))
                return;
            if (Native.IsTaskbarMenuOpen(taskbar))
                return;
            if (Native.MonitorHandleForWindow(fg) != taskbarMonitor)
                return;

            // Never pull the taskbar in front of Start Menu, Tray flyouts, Jump Lists, Thumbnails, or Context Menus.
            if (IsShellFlyoutOrMenu(fg, taskbar))
                return;

            // Walk upward in Z-order from the foreground app window. If taskbar is already above fg, do nothing.
            IntPtr cur = fg;
            for (int step = 0; step < 96; step++)
            {
                cur = GetWindow(cur, GwHwndPrev);
                if (cur == IntPtr.Zero) break;
                if (cur == taskbar) return;
            }

            // Taskbar was pushed below the fullscreen/maximized foreground app; lift it back to topmost without stealing focus.
            SetWindowPos(taskbar, HwndTopmost, 0, 0, 0, 0,
                SwpNoMove | SwpNoSize | SwpNoActivate | SwpNoSendChanging);
            if (clearGdiWhenRaised)
                TaskbarBackdrop.RefreshOwnedTaskbarSurface(taskbar);
        }

        private static bool BufferEquals(StringBuilder sb, string literal)
        {
            if (sb.Length != literal.Length) return false;
            for (int i = 0; i < literal.Length; i++)
                if (sb[i] != literal[i]) return false;
            return true;
        }

        private bool IsShellOrSystemClass(IntPtr window)
        {
            if (Native.GetWindowClassName(window, classBuffer) <= 0) return false;
            return BufferEquals(classBuffer, "Shell_TrayWnd")
                || BufferEquals(classBuffer, "Shell_SecondaryTrayWnd")
                || BufferEquals(classBuffer, "Progman")
                || BufferEquals(classBuffer, "WorkerW")
                || BufferEquals(classBuffer, "Windows.UI.Core.CoreWindow")
                || BufferEquals(classBuffer, "XamlExplorerHostIslandWindow")
                || BufferEquals(classBuffer, "XamlExplorerHostIslandWindow_WASDK")
                || BufferEquals(classBuffer, "Xaml_WindowedPopupClass");
        }

        private bool IsShellFlyoutOrMenu(IntPtr fg, IntPtr taskbar)
        {
            if (Native.GetWindowClassName(fg, classBuffer) > 0)
            {
                if (BufferEquals(classBuffer, "Shell_TrayWnd")
                    || BufferEquals(classBuffer, "Shell_SecondaryTrayWnd")
                    || BufferEquals(classBuffer, "Progman")
                    || BufferEquals(classBuffer, "WorkerW")
                    || BufferEquals(classBuffer, "Windows.UI.Core.CoreWindow")
                    || BufferEquals(classBuffer, "XamlExplorerHostIslandWindow")
                    || BufferEquals(classBuffer, "XamlExplorerHostIslandWindow_WASDK")
                    || BufferEquals(classBuffer, "Xaml_WindowedPopupClass")
                    || BufferEquals(classBuffer, "TopLevelWindowForOverflowXamlIsland")
                    || BufferEquals(classBuffer, "Shell_InputSwitchTopLevelWindow")
                    || BufferEquals(classBuffer, "TaskListThumbnailWnd")
                    || BufferEquals(classBuffer, "MultitaskingViewFrame")
                    || BufferEquals(classBuffer, "#32768")
                    || BufferEquals(classBuffer, "tooltips_class32"))
                    return true;

                uint explorerPid, fgPid;
                Native.GetWindowThreadProcessId(taskbar, out explorerPid);
                Native.GetWindowThreadProcessId(fg, out fgPid);
                if (explorerPid != 0 && fgPid == explorerPid
                    && !BufferEquals(classBuffer, "CabinetWClass")
                    && !BufferEquals(classBuffer, "ExploreWClass"))
                    return true;
            }
            return false;
        }

        private static void FillTaskbars(List<IntPtr> list)
        {
            list.Clear();
            IntPtr primary = Native.FindWindow("Shell_TrayWnd", null);
            if (primary != IntPtr.Zero) list.Add(primary);
            IntPtr secondary = IntPtr.Zero;
            while (true)
            {
                secondary = Native.FindWindowEx(IntPtr.Zero, secondary, "Shell_SecondaryTrayWnd", null);
                if (secondary == IntPtr.Zero) break;
                list.Add(secondary);
            }
        }

        private delegate bool EnumWindowsProc(IntPtr window, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfoNative info);

        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool SystemParametersInfo(uint action, uint param, ref NativeRect rect, uint winIni);

        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr insertAfter, int x, int y, int width, int height, uint flags);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        [DllImport("user32.dll")]
        private static extern IntPtr GetWindow(IntPtr window, uint command);

        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr window);

        [DllImport("user32.dll")]
        private static extern bool IsWindowArranged(IntPtr window);

        [DllImport("user32.dll")]
        private static extern short GetAsyncKeyState(int vKey);
    }
}
