using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;

namespace TaskbarStudio
{
    internal enum RepairResult
    {
        Idle, Checking, Hidden, NeedsRestart, Restarting, Restarted, ExplorerBusy, Failed, StillVisible, TaskbarInUse
    }

    internal static class AutoHideRepair
    {
        private static readonly string ExplorerPath = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");

        internal static async Task<bool> WaitUntilHidden(int milliseconds)
        {
            var elapsed = Stopwatch.StartNew();
            do
            {
                TaskbarPosition position = TaskbarPosition.Read();
                if (position != null && Native.IsTaskbarAutoHidden())
                {
                    ScreenRect visible = ScreenRect.Intersect(position.Bar, position.Screen);
                    if (visible.IsEmpty || Math.Min(visible.Width, visible.Height) <= 4 * position.Scale) return true;
                }
                await Task.Delay(100);
            }
            while (elapsed.ElapsedMilliseconds < milliseconds);
            return false;
        }

        internal static bool TaskbarInUse()
        {
            TaskbarPosition position = TaskbarPosition.Read();
            ScreenPoint pointer;
            if (position == null) return false;
            return Native.IsTaskbarMenuOpen(position.Window) ||
                (Native.TryGetPointer(out pointer) && position.Bar.Contains(pointer));
        }

        internal static async Task<RepairResult> RestartExplorer()
        {
            uint shellId = Owner(Native.FindWindow("Shell_TrayWnd", null));
            if (shellId == 0 || shellId != Owner(GetShellWindow())) return RepairResult.Failed;

            using (var explorer = Process.GetProcessById((int)shellId))
            {
                if (!string.Equals(explorer.MainModule.FileName, ExplorerPath, StringComparison.OrdinalIgnoreCase))
                    return RepairResult.Failed;
                if (HasOpenExplorerWindows(shellId)) return RepairResult.ExplorerBusy;
                if (shellId != Owner(Native.FindWindow("Shell_TrayWnd", null))) return RepairResult.Failed;

                explorer.Kill();
                if (!await Task.Run(() => explorer.WaitForExit(4000))) return RepairResult.Failed;
            }

            if (!await WaitForNewTaskbar(shellId, 2800))
            {
                // Windows normally brings the desktop shell back itself.
                using (Process started = Process.Start(new ProcessStartInfo(ExplorerPath) { UseShellExecute = false })) { }
                if (!await WaitForNewTaskbar(shellId, 6500)) return RepairResult.Failed;
            }

            if (!Native.IsTaskbarAutoHidden()) Native.SetTaskbarAutoHide(true);
            return await WaitUntilHidden(2500) ? RepairResult.Restarted : RepairResult.StillVisible;
        }

        private static async Task<bool> WaitForNewTaskbar(uint oldShellId, int milliseconds)
        {
            var elapsed = Stopwatch.StartNew();
            do
            {
                uint shell = Owner(Native.FindWindow("Shell_TrayWnd", null));
                if (shell != 0 && shell != oldShellId && shell == Owner(GetShellWindow())) return true;
                await Task.Delay(100);
            }
            while (elapsed.ElapsedMilliseconds < milliseconds);
            return false;
        }

        private static bool HasOpenExplorerWindows(uint shellId)
        {
            var name = new StringBuilder(64);
            return !EnumWindows(delegate(IntPtr window, IntPtr parameter)
            {
                if (!IsWindowVisible(window) || Owner(window) != shellId) return true;
                if (GetClassName(window, name, name.Capacity) == 0) return true;
                switch (name.ToString())
                {
                    case "CabinetWClass":
                    case "ExploreWClass":
                    case "OperationStatusWindow":
                    case "#32770": return false;
                    default: return true;
                }
            }, IntPtr.Zero);
        }

        private static uint Owner(IntPtr window)
        {
            uint process;
            return window != IntPtr.Zero && Native.GetWindowThreadProcessId(window, out process) != 0 ? process : 0;
        }

        private delegate bool WindowVisitor(IntPtr window, IntPtr parameter);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(WindowVisitor visitor, IntPtr parameter);

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);

        [DllImport("user32.dll")]
        private static extern IntPtr GetShellWindow();
    }
}
