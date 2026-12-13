using System;
using System.Globalization;
using System.IO;
using System.Security;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace TaskbarStudio
{
    internal struct RgbColor
    {
        internal static readonly RgbColor Black = new RgbColor(0, 0, 0);
        internal static readonly RgbColor White = new RgbColor(255, 255, 255);

        internal readonly byte R;
        internal readonly byte G;
        internal readonly byte B;

        internal RgbColor(byte r, byte g, byte b)
        {
            R = r;
            G = g;
            B = b;
        }
    }

    internal static class Palette
    {
        internal static readonly RgbColor DefaultAccent = new RgbColor(139, 104, 230);

        internal static bool TryParse(string input, out RgbColor color)
        {
            string hex = (input ?? string.Empty).Trim();
            if (hex.StartsWith("#", StringComparison.Ordinal)) hex = hex.Substring(1);
            int rgb;
            if (hex.Length == 6 && int.TryParse(hex, NumberStyles.AllowHexSpecifier,
                CultureInfo.InvariantCulture, out rgb))
            {
                color = new RgbColor((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
                return true;
            }
            color = default(RgbColor);
            return false;
        }

        internal static string ToHex(RgbColor color)
        {
            return string.Format("#{0:X2}{1:X2}{2:X2}", color.R, color.G, color.B);
        }

        internal static RgbColor Mix(RgbColor color, RgbColor other, double amount)
        {
            return new RgbColor(
                (byte)Math.Round(color.R + (other.R - color.R) * amount),
                (byte)Math.Round(color.G + (other.G - color.G) * amount),
                (byte)Math.Round(color.B + (other.B - color.B) * amount));
        }

        internal static RgbColor StartTint(RgbColor accent) { return Mix(accent, RgbColor.Black, .23); }

        internal static int ToAbgr(RgbColor color)
        {
            return unchecked((int)0xFF000000) | color.B << 16 | color.G << 8 | color.R;
        }

        internal static RgbColor FromAbgr(int value)
        {
            return new RgbColor((byte)value, (byte)(value >> 8), (byte)(value >> 16));
        }
    }

    internal sealed class ThemeStore
    {
        private const string Personalize = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        private const string ExplorerAccent = @"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
        private const string Dwm = @"Software\Microsoft\Windows\DWM";
        private const string Desktop = @"Control Panel\Desktop";
        private static readonly string[][] Settings = {
            new[] { Desktop, "AutoColorization" },
            new[] { ExplorerAccent, "AccentPalette" },
            new[] { ExplorerAccent, "AccentColorMenu" },
            new[] { ExplorerAccent, "StartColorMenu" },
            new[] { Dwm, "AccentColor" },
            new[] { Personalize, "SystemUsesLightTheme" },
            new[] { Personalize, "ColorPrevalence" }
        };

        private readonly RegistryKey root;
        private readonly string backupPath;

        internal ThemeStore(RegistryKey root, string backupPath)
        {
            this.root = root;
            this.backupPath = backupPath;
        }

        internal bool HasBackup { get { return File.Exists(backupPath); } }

        internal RgbColor ReadAccent()
        {
            object value = Read(Settings[2]);
            return value is int ? Palette.FromAbgr((int)value) : Palette.DefaultAccent;
        }

        internal bool ReadTransparency()
        {
            using (RegistryKey key = root.OpenSubKey(Personalize))
                return key == null || !object.Equals(key.GetValue("EnableTransparency"), 0);
        }

        internal bool ReadAppsLightTheme()
        {
            using (RegistryKey key = root.OpenSubKey(Personalize))
                return key == null || !object.Equals(key.GetValue("AppsUseLightTheme"), 0);
        }

        internal void SetTransparency(bool enabled)
        {
            using (RegistryKey key = root.CreateSubKey(Personalize))
                key.SetValue("EnableTransparency", enabled ? 1 : 0, RegistryValueKind.DWord);
        }

        internal void Apply(RgbColor accent)
        {
            object[] previous = Capture();
            RgbColor dark = Palette.StartTint(accent);
            RgbColor[] shades = {
                Palette.Mix(accent, RgbColor.White, .68), Palette.Mix(accent, RgbColor.White, .48),
                Palette.Mix(accent, RgbColor.White, .26), accent, dark,
                Palette.Mix(accent, RgbColor.Black, .42), Palette.Mix(accent, RgbColor.Black, .58)
            };
            byte[] existing = previous[1] as byte[];
            byte[] palette = existing != null && existing.Length >= 32 ? (byte[])existing.Clone() : new byte[32];
            for (int i = 0; i < shades.Length; i++)
            {
                palette[i * 4] = shades[i].R;
                palette[i * 4 + 1] = shades[i].G;
                palette[i * 4 + 2] = shades[i].B;
                palette[i * 4 + 3] = 0;
            }
            int abgr = Palette.ToAbgr(accent);
            object[] values = { 0, palette, abgr, Palette.ToAbgr(dark), abgr, 0, 1 };

            SaveBackup(previous);
            WriteWithRollback(values, previous);
        }

        internal void Undo()
        {
            object[] previous = LoadBackup();
            WriteWithRollback(previous, Capture());
            File.Delete(backupPath);
        }

        internal static void RefreshDesktop()
        {
            Task.Run((Action)Native.NotifyThemeChanged);
        }

        private object Read(string[] setting)
        {
            using (RegistryKey key = root.OpenSubKey(setting[0]))
                return key == null ? null : key.GetValue(setting[1]);
        }

        private object[] Capture()
        {
            return Array.ConvertAll(Settings, setting => {
                object value = Read(setting);
                if (value != null && !(value is int) && !(value is byte[]))
                    throw new InvalidDataException("Windows returned an unexpected format for " + setting[1] + ".");
                return value;
            });
        }

        private void Write(object[] values, bool attemptAll)
        {
            Exception firstError = null;
            for (int i = 0; i < Settings.Length; i++)
            {
                string[] setting = Settings[i];
                object value = values[i];
                try
                {
                    using (RegistryKey key = value == null ? root.OpenSubKey(setting[0], true) : root.CreateSubKey(setting[0]))
                    {
                        if (value == null)
                        {
                            if (key != null) key.DeleteValue(setting[1], false);
                        }
                        else key.SetValue(setting[1], value, value is int ? RegistryValueKind.DWord : RegistryValueKind.Binary);
                    }
                }
                catch (Exception error)
                {
                    if (!attemptAll || !IsWriteError(error)) throw;
                    if (firstError == null) firstError = error;
                }
            }
            if (firstError != null) throw new IOException("Some previous Windows colors could not be restored.", firstError);
        }

        private void WriteWithRollback(object[] values, object[] previous)
        {
            try { Write(values, false); }
            catch (Exception error)
            {
                if (!IsWriteError(error)) throw;
                Write(previous, true);
                throw;
            }
        }

        private static bool IsWriteError(Exception error)
        {
            return error is IOException || error is SecurityException || error is UnauthorizedAccessException;
        }

        private void SaveBackup(object[] values)
        {
            var sb = new StringBuilder(512);
            sb.AppendLine("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
            sb.AppendLine("<ThemeBackup>");
            for (int i = 0; i < Settings.Length; i++)
            {
                object value = values[i];
                string type = value == null ? "missing" : value is int ? "dword" : "binary";
                string data = value == null ? string.Empty
                    : value is byte[] ? Convert.ToBase64String((byte[])value)
                    : Convert.ToString(value, CultureInfo.InvariantCulture);
                sb.Append("  <Value name=\"").Append(Settings[i][1]).Append("\" kind=\"").Append(type).Append("\">")
                  .Append(data).AppendLine("</Value>");
            }
            sb.Append("</ThemeBackup>");
            LocalFiles.SaveText(sb.ToString(), backupPath);
        }

        private object[] LoadBackup()
        {
            string xml = File.ReadAllText(backupPath, Encoding.UTF8);
            var values = new object[Settings.Length];
            for (int i = 0; i < Settings.Length; i++)
            {
                string name = Settings[i][1];
                string kind, inner;
                if (!LocalFiles.TryReadValueElement(xml, name, out kind, out inner))
                    throw new InvalidDataException("The saved theme is missing " + name + ".");
                switch (kind)
                {
                    case "missing": break;
                    case "dword": values[i] = int.Parse(inner.Trim(), CultureInfo.InvariantCulture); break;
                    case "binary": values[i] = Convert.FromBase64String(inner.Trim()); break;
                    default: throw new InvalidDataException("The saved theme has an unrecognized value type.");
                }
            }
            return values;
        }
    }

    internal static class LocalFiles
    {
        internal static readonly string Folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TaskbarStudio");

        internal static void SaveText(string content, string path)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            string temp = path + ".tmp";
            try
            {
                File.WriteAllText(temp, content, new UTF8Encoding(false));
                if (File.Exists(path)) File.Replace(temp, path, null);
                else File.Move(temp, path);
            }
            finally
            {
                if (File.Exists(temp)) File.Delete(temp);
            }
        }

        internal static bool TryReadAttribute(string xml, string attributeName, out string value)
        {
            value = null;
            if (string.IsNullOrEmpty(xml)) return false;
            string token = " " + attributeName + "=\"";
            int idx = xml.IndexOf(token, StringComparison.Ordinal);
            if (idx < 0)
            {
                token = "\t" + attributeName + "=\"";
                idx = xml.IndexOf(token, StringComparison.Ordinal);
            }
            if (idx < 0) return false;
            int start = idx + token.Length;
            int end = xml.IndexOf('"', start);
            if (end < 0) return false;
            value = xml.Substring(start, end - start);
            return true;
        }

        internal static bool ReadBool(string xml, string attributeName, bool fallback)
        {
            string raw;
            bool parsed;
            return TryReadAttribute(xml, attributeName, out raw) && bool.TryParse(raw, out parsed) ? parsed : fallback;
        }

        internal static int ReadInt(string xml, string attributeName, int fallback)
        {
            string raw;
            int parsed;
            return TryReadAttribute(xml, attributeName, out raw)
                && int.TryParse(raw, NumberStyles.Integer, CultureInfo.InvariantCulture, out parsed) ? parsed : fallback;
        }

        internal static bool TryReadValueElement(string xml, string name, out string kind, out string innerText)
        {
            kind = null;
            innerText = string.Empty;
            if (string.IsNullOrEmpty(xml)) return false;

            int searchFrom = 0;
            while (searchFrom < xml.Length)
            {
                int tagStart = xml.IndexOf("<Value", searchFrom, StringComparison.Ordinal);
                if (tagStart < 0) return false;
                int tagEnd = xml.IndexOf('>', tagStart + 6);
                if (tagEnd < 0) return false;

                string header = xml.Substring(tagStart, tagEnd - tagStart + 1);
                string foundName;
                if (TryReadAttribute(header, "name", out foundName) && string.Equals(foundName, name, StringComparison.Ordinal))
                {
                    if (!TryReadAttribute(header, "kind", out kind)) return false;
                    if (header.EndsWith("/>", StringComparison.Ordinal))
                    {
                        innerText = string.Empty;
                        return true;
                    }
                    int closeTag = xml.IndexOf("</Value>", tagEnd + 1, StringComparison.Ordinal);
                    if (closeTag < 0) return false;
                    innerText = xml.Substring(tagEnd + 1, closeTag - (tagEnd + 1));
                    return true;
                }
                searchFrom = tagEnd + 1;
            }
            return false;
        }
    }
}
