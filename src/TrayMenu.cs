using System;
using System.Runtime.InteropServices;

namespace TaskbarStudio
{
    internal struct TrayMenuItem
    {
        internal int Id;
        internal string Text;
        internal bool Checked;
        internal bool Enabled;
        internal bool IsSeparator;

        internal static TrayMenuItem Action(int id, string text, bool isChecked, bool enabled)
        {
            return new TrayMenuItem { Id = id, Text = text, Checked = isChecked, Enabled = enabled };
        }

        internal static TrayMenuItem Separator()
        {
            return new TrayMenuItem { IsSeparator = true };
        }
    }

    internal struct TrayMenuLayout
    {
        internal int Width;
        internal int Height;
        internal int PadX;
        internal int PadY;
        internal int RowHeight;
        internal int SeparatorHeight;
        internal int CheckWidth;
        internal int[] ItemTops;
        internal int[] ItemHeights;

        internal int HitTest(int x, int y, TrayMenuItem[] items)
        {
            if (items == null || ItemTops == null || x < 0 || x >= Width || y < 0 || y >= Height) return -1;
            for (int i = 0; i < items.Length && i < ItemTops.Length; i++)
            {
                if (items[i].IsSeparator) continue;
                int top = ItemTops[i];
                if (y >= top && y < top + ItemHeights[i]) return i;
            }
            return -1;
        }

        internal static void AnchorRect(int pointerX, int pointerY, int width, int height,
            int monLeft, int monTop, int monRight, int monBottom, int gap, out int x, out int y)
        {
            x = pointerX;
            if (x + width > monRight - gap) x = pointerX - width;
            if (x + width > monRight - gap) x = monRight - gap - width;
            if (x < monLeft + gap) x = monLeft + gap;

            // Default above the cursor when triggered from the bottom taskbar; flip below if near the top edge.
            y = pointerY - height - gap;
            if (y < monTop + gap) y = pointerY + gap;
            if (y + height > monBottom - gap) y = monBottom - gap - height;
            if (y < monTop + gap) y = monTop + gap;
        }
    }

    internal sealed class TrayMenu
    {
        private const string WindowClassName = "TaskbarStudio.TrayMenu";
        private const uint ColorBg = 0x000D0A0B;       // #0B0A0D true black canvas
        private const uint ColorBorder = 0x00403438;   // #383440 subtle hairline border
        private const uint ColorHover = 0x00301B21;    // #211B30 Mafium violet-tinted dark hover
        private const uint ColorHoverEdge = 0x00885162;// #625188 subtle hover edge
        private const uint ColorText = 0x00F2EEF2;     // #F2EEF2 primary ink
        private const uint ColorDisabled = 0x0075686D; // #6D6875 muted disabled text
        private const uint ColorCheck = 0x00E66B8D;    // #8D6BE6 Mafium cobalt-violet checkmark
        private const uint ColorSep = 0x00292124;      // #242129 hairline separator

        private static bool classRegistered;
        private static WindowProc activeProc;
        private static TrayMenu activeInstance;

        private readonly TrayMenuItem[] items;
        private readonly int dpi;
        private TrayMenuLayout layout;
        private IntPtr hwnd;
        private IntPtr font;
        private int hoveredIndex = -1;
        private bool trackingMouse;
        private bool closed;
        private int selectedId;

        private TrayMenu(TrayMenuItem[] items, int dpi)
        {
            this.items = items;
            this.dpi = dpi > 0 ? dpi : 96;
        }

        internal static int Show(IntPtr owner, int pointerX, int pointerY, TrayMenuItem[] items)
        {
            if (activeInstance != null)
            {
                activeInstance.closed = true;
                return 0;
            }
            if (items == null || items.Length == 0) return 0;
            IntPtr taskbar = Native.FindWindow("Shell_TrayWnd", null);
            int dpi = taskbar != IntPtr.Zero ? (int)Native.GetDpiForWindow(taskbar) : 96;
            if (dpi <= 0) dpi = 96;

            var menu = new TrayMenu(items, dpi);
            return menu.RunModal(owner, pointerX, pointerY);
        }

        internal static TrayMenuLayout MeasureForTest(TrayMenuItem[] items, int dpi)
        {
            var menu = new TrayMenu(items, dpi);
            menu.CreateFont();
            try { return menu.ComputeLayout(); }
            finally { menu.DestroyFont(); }
        }

        internal static byte[] RenderPreviewBgra(TrayMenuItem[] items, int dpi, int hoverIndex, out int width, out int height)
        {
            var menu = new TrayMenu(items, dpi);
            menu.hoveredIndex = hoverIndex;
            menu.CreateFont();
            try
            {
                menu.layout = menu.ComputeLayout();
                width = menu.layout.Width;
                height = menu.layout.Height;
                IntPtr screenDc = GetDC(IntPtr.Zero);
                IntPtr memDc = CreateCompatibleDC(screenDc);
                var bmi = new BitmapInfoHeader
                {
                    Size = Marshal.SizeOf(typeof(BitmapInfoHeader)),
                    Width = width,
                    Height = -height,
                    Planes = 1,
                    BitCount = 32,
                    Compression = 0
                };
                IntPtr bits;
                IntPtr dib = CreateDIBSection(memDc, ref bmi, 0, out bits, IntPtr.Zero, 0);
                IntPtr oldBmp = SelectObject(memDc, dib);
                try
                {
                    menu.Paint(memDc, true);
                    var pixels = new byte[width * height * 4];
                    Marshal.Copy(bits, pixels, 0, pixels.Length);
                    // Ensure alpha channel is 0xFF for PNG preview encoding (GDI leaves alpha byte 0).
                    for (int i = 3; i < pixels.Length; i += 4) pixels[i] = 255;
                    return pixels;
                }
                finally
                {
                    SelectObject(memDc, oldBmp);
                    Native.DeleteObject(dib);
                    DeleteDC(memDc);
                    ReleaseDC(IntPtr.Zero, screenDc);
                }
            }
            finally { menu.DestroyFont(); }
        }

        private int Scale(int px) { return (px * dpi + 48) / 96; }

        private void CreateFont()
        {
            int height = -((19 * dpi + 72) / 144); // 9.5pt Segoe UI
            font = CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, "Segoe UI");
        }

        private void DestroyFont()
        {
            if (font != IntPtr.Zero)
            {
                Native.DeleteObject(font);
                font = IntPtr.Zero;
            }
        }

        private TrayMenuLayout ComputeLayout()
        {
            int padX = Scale(6);
            int padY = Scale(6);
            int rowH = Scale(32);
            int sepH = Scale(9);
            int checkW = Scale(26);
            int rightPad = Scale(18);
            int minW = Scale(188);

            int maxTextW = 0;
            IntPtr dc = GetDC(IntPtr.Zero);
            IntPtr oldFont = dc != IntPtr.Zero && font != IntPtr.Zero ? SelectObject(dc, font) : IntPtr.Zero;
            try
            {
                for (int i = 0; i < items.Length; i++)
                {
                    if (items[i].IsSeparator || string.IsNullOrEmpty(items[i].Text)) continue;
                    SizeNative size;
                    if (dc != IntPtr.Zero && GetTextExtentPoint32(dc, items[i].Text, items[i].Text.Length, out size))
                    {
                        if (size.Cx > maxTextW) maxTextW = size.Cx;
                    }
                }
            }
            finally
            {
                if (oldFont != IntPtr.Zero) SelectObject(dc, oldFont);
                if (dc != IntPtr.Zero) ReleaseDC(IntPtr.Zero, dc);
            }

            int width = Math.Max(minW, padX * 2 + checkW + maxTextW + rightPad);
            var tops = new int[items.Length];
            var heights = new int[items.Length];
            int y = padY;
            for (int i = 0; i < items.Length; i++)
            {
                tops[i] = y;
                heights[i] = items[i].IsSeparator ? sepH : rowH;
                y += heights[i];
            }
            int height = y + padY;

            return new TrayMenuLayout
            {
                Width = width,
                Height = height,
                PadX = padX,
                PadY = padY,
                RowHeight = rowH,
                SeparatorHeight = sepH,
                CheckWidth = checkW,
                ItemTops = tops,
                ItemHeights = heights
            };
        }

        private int RunModal(IntPtr owner, int pointerX, int pointerY)
        {
            IntPtr module = GetModuleHandle(null);
            if (!classRegistered)
            {
                activeProc = StaticWndProc;
                var wc = new WndClassEx
                {
                    Size = Marshal.SizeOf(typeof(WndClassEx)),
                    Style = 0x00020000, // CS_DROPSHADOW
                    Proc = activeProc,
                    Instance = module,
                    Cursor = LoadCursor(IntPtr.Zero, new IntPtr(32512)), // IDC_ARROW
                    ClassName = WindowClassName
                };
                if (RegisterClassEx(ref wc) != 0) classRegistered = true;
            }

            CreateFont();
            try
            {
                layout = ComputeLayout();
                int monLeft = 0, monTop = 0, monRight = GetSystemMetrics(0), monBottom = GetSystemMetrics(1);
                var pt = new PointNative { X = pointerX, Y = pointerY };
                IntPtr monitor = MonitorFromPoint(pt, 2);
                if (monitor != IntPtr.Zero)
                {
                    var mi = new MonitorInfoNative { Size = Marshal.SizeOf(typeof(MonitorInfoNative)) };
                    if (GetMonitorInfo(monitor, ref mi))
                    {
                        monLeft = mi.Monitor.Left;
                        monTop = mi.Monitor.Top;
                        monRight = mi.Monitor.Right;
                        monBottom = mi.Monitor.Bottom;
                    }
                }

                int x, y;
                TrayMenuLayout.AnchorRect(pointerX, pointerY, layout.Width, layout.Height,
                    monLeft, monTop, monRight, monBottom, Scale(6), out x, out y);

                activeInstance = this;
                const uint wsPopup = 0x80000000;
                const uint wsExTopmost = 0x00000008;
                const uint wsExToolWindow = 0x00000080;
                hwnd = CreateWindowEx(wsExTopmost | wsExToolWindow, WindowClassName, string.Empty,
                    wsPopup, x, y, layout.Width, layout.Height, owner, IntPtr.Zero, module, IntPtr.Zero);
                if (hwnd == IntPtr.Zero) return 0;

                ApplyDarkChrome(hwnd);
                if (owner != IntPtr.Zero) Native.SetForegroundWindow(owner);
                ShowWindow(hwnd, 5); // SW_SHOW
                Native.SetForegroundWindow(hwnd);
                SetFocus(hwnd);
                UpdateWindow(hwnd);

                MsgNative msg;
                while (!closed && GetMessage(out msg, IntPtr.Zero, 0, 0) > 0)
                {
                    TranslateMessage(ref msg);
                    DispatchMessage(ref msg);
                    if (msg.Message == 0x0012) // WM_QUIT
                    {
                        PostQuitMessage((int)msg.WParam.ToInt64());
                        break;
                    }
                }
                return selectedId;
            }
            finally
            {
                if (hwnd != IntPtr.Zero)
                {
                    DestroyWindow(hwnd);
                    hwnd = IntPtr.Zero;
                }
                if (activeInstance == this) activeInstance = null;
                DestroyFont();
            }
        }

        private static void ApplyDarkChrome(IntPtr window)
        {
            int dark = 1;
            int round = 2; // DWMWCP_ROUND
            int border = unchecked((int)ColorBorder);
            DwmSetWindowAttribute(window, 20, ref dark, sizeof(int));   // DWMWA_USE_IMMERSIVE_DARK_MODE
            DwmSetWindowAttribute(window, 33, ref round, sizeof(int));  // DWMWA_WINDOW_CORNER_PREFERENCE
            DwmSetWindowAttribute(window, 34, ref border, sizeof(int)); // DWMWA_BORDER_COLOR
        }

        private static IntPtr StaticWndProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam)
        {
            TrayMenu current = activeInstance;
            if (current != null && (current.hwnd == IntPtr.Zero || current.hwnd == window))
                return current.WndProc(window, message, wParam, lParam);
            return DefWindowProc(window, message, wParam, lParam);
        }

        private IntPtr WndProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam)
        {
            switch (message)
            {
                case 0x0014: // WM_ERASEBKGND
                    return new IntPtr(1);
                case 0x000F: // WM_PAINT
                {
                    PaintStruct ps;
                    IntPtr dc = BeginPaint(window, out ps);
                    if (dc != IntPtr.Zero)
                    {
                        Paint(dc, false);
                        EndPaint(window, ref ps);
                    }
                    return IntPtr.Zero;
                }
                case 0x0200: // WM_MOUSEMOVE
                {
                    if (!trackingMouse)
                    {
                        var tme = new TrackMouseEventStruct
                        {
                            Size = Marshal.SizeOf(typeof(TrackMouseEventStruct)),
                            Flags = 0x00000002, // TME_LEAVE
                            Window = window
                        };
                        trackingMouse = TrackMouseEvent(ref tme);
                    }
                    int mx = (short)(lParam.ToInt64() & 0xFFFF);
                    int my = (short)((lParam.ToInt64() >> 16) & 0xFFFF);
                    int next = layout.HitTest(mx, my, items);
                    if (next >= 0 && !items[next].Enabled) next = -1;
                    if (next != hoveredIndex)
                    {
                        hoveredIndex = next;
                        InvalidateRect(window, IntPtr.Zero, false);
                    }
                    return IntPtr.Zero;
                }
                case 0x02A3: // WM_MOUSELEAVE
                    trackingMouse = false;
                    if (hoveredIndex != -1)
                    {
                        hoveredIndex = -1;
                        InvalidateRect(window, IntPtr.Zero, false);
                    }
                    return IntPtr.Zero;
                case 0x0202: // WM_LBUTTONUP
                {
                    int mx = (short)(lParam.ToInt64() & 0xFFFF);
                    int my = (short)((lParam.ToInt64() >> 16) & 0xFFFF);
                    int hit = layout.HitTest(mx, my, items);
                    if (hit >= 0 && items[hit].Enabled)
                    {
                        selectedId = items[hit].Id;
                        closed = true;
                    }
                    return IntPtr.Zero;
                }
                case 0x0100: // WM_KEYDOWN
                {
                    int vk = wParam.ToInt32();
                    if (vk == 0x1B) { closed = true; return IntPtr.Zero; } // VK_ESCAPE
                    if (vk == 0x26 || vk == 0x28) // VK_UP / VK_DOWN
                    {
                        MoveSelection(vk == 0x28 ? 1 : -1);
                        InvalidateRect(window, IntPtr.Zero, false);
                        return IntPtr.Zero;
                    }
                    if ((vk == 0x0D || vk == 0x20) && hoveredIndex >= 0 && items[hoveredIndex].Enabled)
                    {
                        selectedId = items[hoveredIndex].Id;
                        closed = true;
                        return IntPtr.Zero;
                    }
                    return IntPtr.Zero;
                }
                case 0x0006: // WM_ACTIVATE
                    if ((wParam.ToInt64() & 0xFFFF) == 0) closed = true; // WA_INACTIVE
                    return IntPtr.Zero;
                case 0x0008: // WM_KILLFOCUS
                case 0x001F: // WM_CANCELMODE
                    closed = true;
                    return IntPtr.Zero;
            }
            return DefWindowProc(window, message, wParam, lParam);
        }

        private void MoveSelection(int delta)
        {
            int count = items.Length;
            int start = hoveredIndex < 0 ? (delta > 0 ? -1 : count) : hoveredIndex;
            for (int step = 1; step <= count; step++)
            {
                int idx = (start + delta * step + count * 2) % count;
                if (!items[idx].IsSeparator && items[idx].Enabled)
                {
                    hoveredIndex = idx;
                    return;
                }
            }
        }

        private void Paint(IntPtr dc, bool drawOuterBorder)
        {
            IntPtr bgBrush = CreateSolidBrush(ColorBg);
            IntPtr hoverBrush = CreateSolidBrush(ColorHover);
            IntPtr hoverPen = CreatePen(0, 1, ColorHoverEdge);
            IntPtr sepBrush = CreateSolidBrush(ColorSep);
            var logBrush = new LogBrush { Style = 0, Color = ColorCheck };
            IntPtr checkPen = ExtCreatePen(0x00010000 | 0x00000000 | 0x00000000,
                Math.Max(2, Scale(2)), ref logBrush, 0, IntPtr.Zero); // PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND
            IntPtr oldFont = font != IntPtr.Zero ? SelectObject(dc, font) : IntPtr.Zero;
            int oldBkMode = SetBkMode(dc, 1); // TRANSPARENT

            try
            {
                var full = new RectNative { Left = 0, Top = 0, Right = layout.Width, Bottom = layout.Height };
                FillRect(dc, ref full, bgBrush);

                if (drawOuterBorder)
                {
                    IntPtr borderPen = CreatePen(0, 1, ColorBorder);
                    IntPtr prevPen = SelectObject(dc, borderPen);
                    IntPtr prevBrush = SelectObject(dc, GetStockObject(5)); // NULL_BRUSH
                    Rectangle(dc, 0, 0, layout.Width, layout.Height);
                    SelectObject(dc, prevBrush);
                    SelectObject(dc, prevPen);
                    Native.DeleteObject(borderPen);
                }

                int corner = Scale(6);
                int rowInset = Scale(5);

                for (int i = 0; i < items.Length; i++)
                {
                    int top = layout.ItemTops[i];
                    int h = layout.ItemHeights[i];

                    if (items[i].IsSeparator)
                    {
                        int lineY = top + h / 2;
                        var sepRect = new RectNative
                        {
                            Left = layout.PadX + Scale(6),
                            Top = lineY,
                            Right = layout.Width - layout.PadX - Scale(6),
                            Bottom = lineY + Math.Max(1, Scale(1))
                        };
                        FillRect(dc, ref sepRect, sepBrush);
                        continue;
                    }

                    if (i == hoveredIndex && items[i].Enabled)
                    {
                        IntPtr prevBrush = SelectObject(dc, hoverBrush);
                        IntPtr prevPen = SelectObject(dc, hoverPen);
                        RoundRect(dc, rowInset, top + Scale(1), layout.Width - rowInset, top + h - Scale(1), corner, corner);
                        SelectObject(dc, prevPen);
                        SelectObject(dc, prevBrush);
                    }

                    if (items[i].Checked)
                    {
                        int cx = layout.PadX + Scale(8);
                        int cy = top + h / 2;
                        var pts = new[]
                        {
                            new PointNative { X = cx, Y = cy },
                            new PointNative { X = cx + Scale(3), Y = cy + Scale(3) },
                            new PointNative { X = cx + Scale(9), Y = cy - Scale(4) }
                        };
                        IntPtr prevPen = SelectObject(dc, checkPen);
                        Polyline(dc, pts, pts.Length);
                        SelectObject(dc, prevPen);
                    }

                    SetTextColor(dc, items[i].Enabled ? ColorText : ColorDisabled);
                    var textRect = new RectNative
                    {
                        Left = layout.PadX + layout.CheckWidth,
                        Top = top,
                        Right = layout.Width - layout.PadX - Scale(8),
                        Bottom = top + h
                    };
                    // DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
                    DrawTextW(dc, items[i].Text, items[i].Text.Length, ref textRect, 0x00000000 | 0x00000004 | 0x00000020 | 0x00000800);
                }
            }
            finally
            {
                SetBkMode(dc, oldBkMode);
                if (oldFont != IntPtr.Zero) SelectObject(dc, oldFont);
                Native.DeleteObject(bgBrush);
                Native.DeleteObject(hoverBrush);
                Native.DeleteObject(hoverPen);
                Native.DeleteObject(sepBrush);
                Native.DeleteObject(checkPen);
            }
        }

        private delegate IntPtr WindowProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        private struct PointNative { internal int X, Y; }

        [StructLayout(LayoutKind.Sequential)]
        private struct SizeNative { internal int Cx, Cy; }

        [StructLayout(LayoutKind.Sequential)]
        private struct RectNative { internal int Left, Top, Right, Bottom; }

        [StructLayout(LayoutKind.Sequential)]
        private struct MonitorInfoNative { internal int Size; internal RectNative Monitor, Work; internal uint Flags; }

        [StructLayout(LayoutKind.Sequential)]
        private struct MsgNative
        {
            internal IntPtr Window;
            internal uint Message;
            internal IntPtr WParam, LParam;
            internal uint Time;
            internal int PtX, PtY;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct WndClassEx
        {
            internal int Size;
            internal uint Style;
            internal WindowProc Proc;
            internal int ClassExtra, WindowExtra;
            internal IntPtr Instance, Icon, Cursor, Background;
            internal string MenuName, ClassName;
            internal IntPtr SmallIcon;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct PaintStruct
        {
            internal IntPtr Hdc;
            internal int Erase;
            internal RectNative PaintRect;
            internal int Restore, IncUpdate;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)] internal byte[] Reserved;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct TrackMouseEventStruct
        {
            internal int Size;
            internal uint Flags;
            internal IntPtr Window;
            internal uint HoverTime;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct LogBrush { internal uint Style, Color; internal IntPtr Hatch; }

        [StructLayout(LayoutKind.Sequential)]
        private struct BitmapInfoHeader
        {
            internal int Size, Width, Height;
            internal short Planes, BitCount;
            internal uint Compression, SizeImage;
            internal int XPelsPerMeter, YPelsPerMeter;
            internal uint ClrUsed, ClrImportant;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetModuleHandle(string module);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern ushort RegisterClassEx(ref WndClassEx wc);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr LoadCursor(IntPtr inst, IntPtr name);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr CreateWindowEx(uint exStyle,
            string cls, string title, uint style, int x, int y, int w, int h,
            IntPtr parent, IntPtr menu, IntPtr inst, IntPtr param);
        [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr window, int cmd);
        [DllImport("user32.dll")] private static extern bool UpdateWindow(IntPtr window);
        [DllImport("user32.dll")] private static extern IntPtr SetFocus(IntPtr window);
        [DllImport("user32.dll")] private static extern bool InvalidateRect(IntPtr window, IntPtr rect, bool erase);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr DefWindowProc(IntPtr w, uint m, IntPtr wp, IntPtr lp);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetMessage(out MsgNative msg, IntPtr w, uint min, uint max);
        [DllImport("user32.dll")] private static extern bool TranslateMessage(ref MsgNative msg);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr DispatchMessage(ref MsgNative msg);
        [DllImport("user32.dll")] private static extern void PostQuitMessage(int code);
        [DllImport("user32.dll")] private static extern IntPtr BeginPaint(IntPtr window, out PaintStruct ps);
        [DllImport("user32.dll")] private static extern bool EndPaint(IntPtr window, ref PaintStruct ps);
        [DllImport("user32.dll")] private static extern bool TrackMouseEvent(ref TrackMouseEventStruct tme);
        [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("user32.dll")] private static extern int FillRect(IntPtr dc, ref RectNative rect, IntPtr brush);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int DrawTextW(IntPtr dc, string text, int len, ref RectNative rect, uint format);
        [DllImport("user32.dll")] private static extern int GetSystemMetrics(int index);
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromPoint(PointNative pt, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfoNative info);
        [DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(IntPtr window, int attr, ref int value, int size);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr CreateFontW(int h, int w, int esc, int ori, int weight,
            uint italic, uint underline, uint strike, uint charset, uint outPrec, uint clipPrec, uint quality, uint pitch, string face);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateSolidBrush(uint color);
        [DllImport("gdi32.dll")] private static extern IntPtr CreatePen(int style, int width, uint color);
        [DllImport("gdi32.dll")] private static extern IntPtr ExtCreatePen(uint penStyle, int width, ref LogBrush brush, uint styleCount, IntPtr style);
        [DllImport("gdi32.dll")] private static extern IntPtr GetStockObject(int fnObject);
        [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
        [DllImport("gdi32.dll")] private static extern int SetBkMode(IntPtr dc, int mode);
        [DllImport("gdi32.dll")] private static extern uint SetTextColor(IntPtr dc, uint color);
        [DllImport("gdi32.dll")] private static extern bool RoundRect(IntPtr dc, int l, int t, int r, int b, int w, int h);
        [DllImport("gdi32.dll")] private static extern bool Rectangle(IntPtr dc, int l, int t, int r, int b);
        [DllImport("gdi32.dll")] private static extern bool Polyline(IntPtr dc, PointNative[] pts, int count);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)] private static extern bool GetTextExtentPoint32(IntPtr dc, string str, int len, out SizeNative size);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapInfoHeader bmi, uint usage, out IntPtr bits, IntPtr section, uint offset);
    }
}
