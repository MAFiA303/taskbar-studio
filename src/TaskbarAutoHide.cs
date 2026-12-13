using System;
using System.Diagnostics;

namespace TaskbarStudio
{
    internal sealed class TaskbarPosition
    {
        internal IntPtr Window;
        internal ScreenRect Bar, Screen;
        internal double Scale;

        internal bool IsHorizontal { get { return !Bar.IsEmpty && Bar.Width > Bar.Height * 2; } }
        internal bool IsAtBottom { get { return Bar.Top + Bar.Height / 2 >= Screen.Top + Screen.Height / 2; } }
        internal bool IsFullyVisible { get { return ScreenRect.Intersect(Bar, Screen).Height >= Bar.Height - 3 * Scale; } }

        internal static TaskbarPosition Read()
        {
            IntPtr window = Native.FindWindow("Shell_TrayWnd", null);
            ScreenRect bar = Native.WindowBounds(window);
            ScreenRect screen = Native.MonitorBounds(window);
            if (bar.IsEmpty || screen.IsEmpty) return null;
            return new TaskbarPosition { Window = window, Bar = bar, Screen = screen,
                Scale = Math.Max(96u, Native.GetDpiForWindow(window)) / 96.0 };
        }

        internal bool IsNearEdge(ScreenPoint pointer, double depth)
        {
            if (!Screen.Contains(pointer)) return false;
            double inset = IsAtBottom ? Screen.Bottom - pointer.Y : pointer.Y - Screen.Top;
            return inset <= depth;
        }
    }

    internal sealed class TaskbarAutoHide
    {
        private const int RevealDelay = 650;
        private const int LeaveDelay = 900;
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private long? edgeEntered;
        private long visibleUntil;

        internal bool HoldingVisible { get; private set; }

        internal void Update(TaskbarPosition position, bool compact, TaskbarLayout layout)
        {
            ScreenPoint pointer;
            if (position == null || !position.IsHorizontal || !Native.TryGetPointer(out pointer)) return;
            long now = clock.ElapsedMilliseconds;
            bool overSection = !compact || (layout != null && layout.HasSectionAt(position, pointer.X));

            if (HoldingVisible)
            {
                if ((overSection && position.IsNearEdge(pointer, position.Bar.Height + 6 * position.Scale))
                    || Native.IsTaskbarMenuOpen(position.Window))
                    visibleUntil = Math.Max(visibleUntil, now + LeaveDelay);
                if (now >= visibleUntil) EndRecovery(true);
                return;
            }

            if (!overSection || !position.IsNearEdge(pointer, 3 * position.Scale))
            {
                edgeEntered = null;
                return;
            }
            if (!edgeEntered.HasValue) edgeEntered = now;
            if (!position.IsFullyVisible && now - edgeEntered.Value >= RevealDelay && Native.IsTaskbarAutoHidden()) Show(LeaveDelay);
        }

        private void Show(int holdMilliseconds)
        {
            if (!HoldingVisible)
            {
                Native.SetTaskbarAutoHide(false);
                HoldingVisible = true;
            }
            visibleUntil = clock.ElapsedMilliseconds + holdMilliseconds;
            edgeEntered = null;
        }

        internal void EndRecovery(bool restoreAutoHide)
        {
            if (HoldingVisible && restoreAutoHide) Native.SetTaskbarAutoHide(true);
            HoldingVisible = false;
            edgeEntered = null;
        }
    }
}
