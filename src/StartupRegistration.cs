using System;
using System.Reflection;
using Microsoft.Win32;

namespace TaskbarStudio
{
    internal static class StartupRegistration
    {
        internal const string MinimizedArgument = "--minimized";
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string ValueName = "TaskbarStudio";

        private static string Command
        {
            get { return "\"" + Assembly.GetExecutingAssembly().Location + "\" " + MinimizedArgument; }
        }

        internal static bool IsEnabled()
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey))
                return key != null && string.Equals(key.GetValue(ValueName) as string, Command, StringComparison.OrdinalIgnoreCase);
        }

        internal static void SetEnabled(bool enabled)
        {
            if (enabled)
            {
                using (RegistryKey key = Registry.CurrentUser.CreateSubKey(RunKey))
                    key.SetValue(ValueName, Command, RegistryValueKind.String);
                return;
            }
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKey, true))
            {
                if (key != null) key.DeleteValue(ValueName, false);
            }
        }
    }
}
