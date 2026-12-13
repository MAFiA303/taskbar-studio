using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace TaskbarStudio
{
    // Legacy layered-window transparency cleanup.
    // Earlier versions of Taskbar Studio faded Shell_TrayWnd via WS_EX_LAYERED, which faded icons along with the bar.
    // Modern Taskbar Studio fades only the XAML taskbar background (TaskbarBackdrop), keeping icons 100% clear.
    internal static class TaskbarOpacity
    {
        internal const int MaximumTransparency = 100;
        private const string OriginalLayer = "TaskbarStudio.Mafium.OriginalLayer.v1";
        private const string OriginalColorKey = "TaskbarStudio.Mafium.OriginalColorKey.v1";
        private const long Layered = 0x00080000;

        internal static void Restore()
        {
            try { Restore(Native.FindWindow("Shell_TrayWnd", null)); }
            catch (Win32Exception) { }
            catch (InvalidOperationException) { }
        }

        private static uint ReadOriginalColorKey(IntPtr window)
        {
            return unchecked((uint)Native.GetProp(window, OriginalColorKey).ToInt64());
        }

        private static void Restore(IntPtr window)
        {
            if (window == IntPtr.Zero) return;
            int saved = Native.GetProp(window, OriginalLayer).ToInt32();
            if (saved == 0) return;

            long style = Native.ReadExtendedStyle(window);
            if ((saved & 2) != 0)
            {
                if ((style & Layered) == 0) Native.WriteExtendedStyle(window, style | Layered);
                byte alpha = (byte)((saved >> 2) & 0xFF);
                uint flags = (uint)saved >> 10;
                Native.SetLayeredWindowAttributes(window, ReadOriginalColorKey(window), alpha, flags);
            }
            else if ((style & Layered) != 0)
            {
                Native.WriteExtendedStyle(window, style & ~Layered);
            }

            Native.RemoveProp(window, OriginalLayer);
            Native.RemoveProp(window, OriginalColorKey);
        }
    }
}
