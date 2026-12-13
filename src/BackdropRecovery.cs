using System;
using System.Diagnostics;
using System.Globalization;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace TaskbarStudio
{
    // The separate process can restore window properties after the tray process has been terminated.
    internal sealed class BackdropRecovery : IDisposable
    {
        internal const string Argument = "--restore-backdrop";
        private const string ReadyPrefix = "Local\\TaskbarStudio.BackdropRecovery.";
        private EventWaitHandle ready;
        private Process watcher;

        internal int OwnerId { get; private set; }

        internal BackdropRecovery()
        {
            OwnerId = unchecked((int)GetCurrentProcessId());
        }

        internal bool IsReady()
        {
            if (watcher != null && !watcher.HasExited) return ready.WaitOne(0);
            Dispose();
            string token = Guid.NewGuid().ToString("N");
            try
            {
                ready = new EventWaitHandle(false, EventResetMode.ManualReset, ReadyPrefix + token);
                var info = new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,
                    Argument + " " + OwnerId.ToString(CultureInfo.InvariantCulture) + " " + token)
                {
                    UseShellExecute = false,
                    CreateNoWindow = true
                };
                watcher = Process.Start(info);
            }
            catch (System.ComponentModel.Win32Exception) { Dispose(); }
            catch (UnauthorizedAccessException) { Dispose(); }
            return false;
        }

        internal static int Run(string[] args)
        {
            int pid;
            Guid token;
            if (args.Length != 3 || !int.TryParse(args[1], NumberStyles.None, CultureInfo.InvariantCulture, out pid)
                || pid <= 0 || !Guid.TryParseExact(args[2], "N", out token)) return 1;
            const uint synchronizeAndQuery = 0x00100000u | 0x1000u;
            IntPtr owner = OpenProcess(synchronizeAndQuery, false, (uint)pid);
            if (owner == IntPtr.Zero) return 1;
            try
            {
                var path = new StringBuilder(320);
                uint cap = (uint)path.Capacity;
                if (!QueryFullProcessImageName(owner, 0, path, ref cap)
                    || !string.Equals(path.ToString(), Assembly.GetExecutingAssembly().Location,
                        StringComparison.OrdinalIgnoreCase))
                    return 1;

                using (var signal = EventWaitHandle.OpenExisting(ReadyPrefix + token.ToString("N")))
                    signal.Set();

                // Drop idle working set to <1 MB before blocking on the tray process lifetime.
                Native.TrimProcessMemory();
                WaitForSingleObject(owner, 0xFFFFFFFFu);

                for (int attempt = 0; attempt < 3; attempt++)
                {
                    if (TaskbarBackdrop.RestoreExternalChanges(pid)) return 0;
                    Thread.Sleep(100);
                }
                return 1;
            }
            catch (ArgumentException) { return 1; }
            catch (InvalidOperationException) { return 1; }
            catch (System.ComponentModel.Win32Exception) { return 1; }
            catch (WaitHandleCannotBeOpenedException) { return 1; }
            catch (UnauthorizedAccessException) { return 1; }
            finally { CloseHandle(owner); }
        }

        public void Dispose()
        {
            if (watcher != null) { watcher.Dispose(); watcher = null; }
            if (ready != null) { ready.Dispose(); ready = null; }
        }

        [DllImport("kernel32.dll")]
        private static extern uint GetCurrentProcessId();

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr OpenProcess(uint desiredAccess, bool inheritHandle, uint processId);

        [DllImport("kernel32.dll", EntryPoint = "QueryFullProcessImageNameW", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool QueryFullProcessImageName(IntPtr process, uint flags, StringBuilder exeName, ref uint size);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool CloseHandle(IntPtr handle);
    }
}
