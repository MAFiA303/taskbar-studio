using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace TaskbarStudio
{
    internal sealed class TaskbarLayout
    {
        internal IntPtr Window;
        internal uint ProcessId;
        internal ScreenRect Bounds;
        internal ScreenRect[] Sections;
        internal double Scale;
        internal string UnavailableReason;

        // Run on a background MTA thread. Native COM IUIAutomation reads Explorer's live layout in screen pixels
        // with AutomationElementMode_None batch caching and zero WPF/UIAutomationClient overhead.
        internal static TaskbarLayout Measure()
        {
            var layout = new TaskbarLayout { Window = Native.FindWindow("Shell_TrayWnd", null) };
            if (layout.Window == IntPtr.Zero)
            {
                layout.UnavailableReason = "Waiting for the Windows taskbar.";
                return layout;
            }
            Native.GetWindowThreadProcessId(layout.Window, out layout.ProcessId);
            layout.Bounds = Native.WindowBounds(layout.Window);
            layout.Scale = Math.Max(96u, Native.GetDpiForWindow(layout.Window)) / 96.0;
            if (layout.Bounds.IsEmpty || layout.Bounds.Width <= layout.Bounds.Height * 2)
            {
                layout.UnavailableReason = "Compact mode needs a horizontal primary taskbar.";
                return layout;
            }

            ScreenRect tray = Native.WindowBounds(Native.FindWindowEx(layout.Window, IntPtr.Zero, "TrayNotifyWnd", null));
            bool foundTray = IsControlOnBar(tray, layout.Bounds);
            bool foundApp = false;
            var sections = new List<ScreenRect>(16);

            if (!NativeUia.TryReadRepeaterChildren(layout.Window, layout.Bounds, sections, ref foundApp, ref foundTray))
            {
                layout.UnavailableReason = "Windows hasn't exposed the taskbar buttons yet. The full bar is visible.";
                return layout;
            }

            if (!foundApp || !foundTray)
            {
                layout.UnavailableReason = "Waiting for Windows to report the app buttons and tray. The full bar is visible.";
                return layout;
            }
            if (IsControlOnBar(tray, layout.Bounds)) sections.Add(tray);
            layout.Sections = FitSections(sections, layout.Bounds, Math.Round(14 * layout.Scale));
            return layout;
        }

        internal static void ReleaseSession()
        {
            NativeUia.Reset();
        }

        internal bool Fits(TaskbarPosition position)
        {
            return position != null && position.Window == Window && position.Scale == Scale
                && position.Bar.Left == Bounds.Left && position.Bar.Width == Bounds.Width && position.Bar.Height == Bounds.Height;
        }

        internal bool HasSectionAt(TaskbarPosition position, double screenX)
        {
            if (!Fits(position) || Sections == null) return false;
            double x = screenX - position.Bar.Left;
            foreach (ScreenRect section in Sections)
                if (x >= section.Left && x < section.Right) return true;
            return false;
        }

        internal static bool IsControlOnBar(ScreenRect item, ScreenRect bar)
        {
            return !item.IsEmpty && !bar.IsEmpty && item.Width >= 2 && item.Height >= 2
                && item.Width < bar.Width * .7 && item.IntersectsWith(bar);
        }

        private static ScreenRect[] FitSections(List<ScreenRect> items, ScreenRect bar, double padding)
        {
            items.Sort((first, second) => first.Left.CompareTo(second.Left));
            var sections = new List<ScreenRect>(4);
            foreach (ScreenRect item in items)
            {
                double left = Math.Max(0, Math.Floor(item.Left - bar.Left - padding));
                double right = Math.Min(bar.Width, Math.Ceiling(item.Right - bar.Left + padding));
                var region = new ScreenRect(left, 0, right - left, bar.Height);
                int last = sections.Count - 1;
                if (last >= 0 && sections[last].Right >= region.Left)
                    sections[last] = ScreenRect.Union(sections[last], region);
                else
                    sections.Add(region);
            }
            return sections.ToArray();
        }
    }

    internal static class NativeUia
    {
        private const int TreeScopeChildren = 2;
        private const int TreeScopeDescendants = 4;
        private const int UiaBoundingRectanglePropertyId = 30001;
        private const int UiaAutomationIdPropertyId = 30011;
        private const int UiaClassNamePropertyId = 30012;
        private const int AutomationElementModeNone = 0;
        private const int AutomationElementModeFull = 1;

        [StructLayout(LayoutKind.Sequential)]
        private struct UiaRect { internal int Left, Top, Right, Bottom; }

        [StructLayout(LayoutKind.Explicit, Size = 24)]
        private struct VariantBstr
        {
            [FieldOffset(0)] internal ushort Vt;
            [FieldOffset(8)] internal IntPtr BstrVal;
        }

        [DllImport("ole32.dll")]
        private static extern int CoCreateInstance(ref Guid clsid, IntPtr outer, uint clsctx, ref Guid iid, out IntPtr ppv);

        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate uint ReleaseDel(IntPtr self);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int ElemFromHandleDel(IntPtr self, IntPtr hwnd, out IntPtr elem);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int GetCondDel(IntPtr self, out IntPtr cond);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int CreateCacheReqDel(IntPtr self, out IntPtr req);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int CreatePropCondDel(IntPtr self, int propId, ref VariantBstr val, out IntPtr cond);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int AddPropDel(IntPtr self, int propId);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int PutCondDel(IntPtr self, IntPtr cond);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int PutIntDel(IntPtr self, int val);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int FindFirstCacheDel(IntPtr self, int scope, IntPtr cond, IntPtr req, out IntPtr found);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int FindAllCacheDel(IntPtr self, int scope, IntPtr cond, IntPtr req, out IntPtr arr);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int GetLenDel(IntPtr self, out int len);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int GetElemDel(IntPtr self, int idx, out IntPtr elem);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int GetBstrPtrDel(IntPtr self, out IntPtr bstr);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)] private delegate int GetRectDel(IntPtr self, out UiaRect rc);

        private static readonly object sync = new object();
        private static IntPtr uia;
        private static IntPtr rawCond;
        private static IntPtr trueCond;
        private static IntPtr repeaterCond;
        private static IntPtr repeaterCacheReq;
        private static IntPtr childCacheReq;
        private static IntPtr cachedRepeater;
        private static IntPtr cachedTaskbarHwnd;
        private static ElemFromHandleDel fnElemFromHandle;
        private static FindFirstCacheDel fnElemFindFirst;
        private static FindAllCacheDel fnElemFindAll;
        private static ReleaseDel fnElemRelease;
        private static GetLenDel fnArrGetLen;
        private static GetElemDel fnArrGetElem;
        private static ReleaseDel fnArrRelease;
        private static GetBstrPtrDel fnChildGetAid;
        private static GetBstrPtrDel fnChildGetCls;
        private static GetRectDel fnChildGetRect;

        private static T Slot<T>(IntPtr obj, int slot) where T : class
        {
            IntPtr vtbl = Marshal.ReadIntPtr(obj);
            IntPtr fn = Marshal.ReadIntPtr(vtbl, slot * IntPtr.Size);
            return Marshal.GetDelegateForFunctionPointer(fn, typeof(T)) as T;
        }

        private static void Release(ref IntPtr ptr)
        {
            IntPtr p = ptr;
            ptr = IntPtr.Zero;
            if (p != IntPtr.Zero) Slot<ReleaseDel>(p, 2)(p);
        }

        private static void ReleaseElem(ref IntPtr ptr)
        {
            IntPtr p = ptr;
            ptr = IntPtr.Zero;
            if (p == IntPtr.Zero) return;
            if (fnElemRelease == null) fnElemRelease = Slot<ReleaseDel>(p, 2);
            fnElemRelease(p);
        }

        private static void ReleaseArr(ref IntPtr ptr)
        {
            IntPtr p = ptr;
            ptr = IntPtr.Zero;
            if (p == IntPtr.Zero) return;
            if (fnArrRelease == null) fnArrRelease = Slot<ReleaseDel>(p, 2);
            fnArrRelease(p);
        }

        private static string ReadBstr(GetBstrPtrDel getter, IntPtr elem)
        {
            IntPtr bstr;
            if (getter(elem, out bstr) < 0 || bstr == IntPtr.Zero) return string.Empty;
            try { return Marshal.PtrToStringBSTR(bstr) ?? string.Empty; }
            finally { Marshal.FreeBSTR(bstr); }
        }

        private static bool EnsureInitialized()
        {
            if (uia != IntPtr.Zero && repeaterCond != IntPtr.Zero && repeaterCacheReq != IntPtr.Zero && childCacheReq != IntPtr.Zero)
                return true;

            ResetCore();

            Guid clsid8 = new Guid("e22ad333-b25f-460c-83d0-0581107395c9"); // CUIAutomation8
            Guid clsid7 = new Guid("ff48dba4-60ef-4201-aa87-54103eef594e"); // CUIAutomation fallback
            Guid iid = new Guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee");
            if ((CoCreateInstance(ref clsid8, IntPtr.Zero, 1, ref iid, out uia) < 0 || uia == IntPtr.Zero)
                && (CoCreateInstance(ref clsid7, IntPtr.Zero, 1, ref iid, out uia) < 0 || uia == IntPtr.Zero))
                return false;

            fnElemFromHandle = Slot<ElemFromHandleDel>(uia, 6);
            if (Slot<GetCondDel>(uia, 17)(uia, out rawCond) < 0 || rawCond == IntPtr.Zero) { ResetCore(); return false; }
            if (Slot<GetCondDel>(uia, 21)(uia, out trueCond) < 0 || trueCond == IntPtr.Zero) { ResetCore(); return false; }

            // TaskbarFrameRepeater is an ItemsRepeater (IsControlElement == false), so FindFirst MUST use RawViewCondition!
            if (Slot<CreateCacheReqDel>(uia, 20)(uia, out repeaterCacheReq) < 0 || repeaterCacheReq == IntPtr.Zero) { ResetCore(); return false; }
            Slot<PutCondDel>(repeaterCacheReq, 9)(repeaterCacheReq, rawCond);
            Slot<PutIntDel>(repeaterCacheReq, 11)(repeaterCacheReq, AutomationElementModeFull);

            if (Slot<CreateCacheReqDel>(uia, 20)(uia, out childCacheReq) < 0 || childCacheReq == IntPtr.Zero) { ResetCore(); return false; }
            var addProp = Slot<AddPropDel>(childCacheReq, 3);
            addProp(childCacheReq, UiaBoundingRectanglePropertyId);
            addProp(childCacheReq, UiaAutomationIdPropertyId);
            addProp(childCacheReq, UiaClassNamePropertyId);
            Slot<PutCondDel>(childCacheReq, 9)(childCacheReq, rawCond);
            Slot<PutIntDel>(childCacheReq, 11)(childCacheReq, AutomationElementModeNone);

            IntPtr bstr = Marshal.StringToBSTR("TaskbarFrameRepeater");
            try
            {
                var v = new VariantBstr { Vt = 8, BstrVal = bstr };
                if (Slot<CreatePropCondDel>(uia, 23)(uia, UiaAutomationIdPropertyId, ref v, out repeaterCond) < 0 || repeaterCond == IntPtr.Zero)
                {
                    ResetCore();
                    return false;
                }
            }
            finally
            {
                Marshal.FreeBSTR(bstr);
            }

            return true;
        }

        private static IntPtr FindRepeater(IntPtr taskbarHwnd)
        {
            IntPtr root = IntPtr.Zero;
            IntPtr bridgeRoot = IntPtr.Zero;
            IntPtr repeater = IntPtr.Zero;
            try
            {
                if (fnElemFromHandle(uia, taskbarHwnd, out root) >= 0 && root != IntPtr.Zero)
                {
                    if (fnElemFindFirst == null) fnElemFindFirst = Slot<FindFirstCacheDel>(root, 7);
                    fnElemFindFirst(root, TreeScopeDescendants, repeaterCond, repeaterCacheReq, out repeater);
                }
                if (repeater == IntPtr.Zero)
                {
                    IntPtr bridge = Native.FindWindowEx(taskbarHwnd, IntPtr.Zero, "Windows.UI.Composition.DesktopWindowContentBridge", null);
                    if (bridge != IntPtr.Zero && fnElemFromHandle(uia, bridge, out bridgeRoot) >= 0 && bridgeRoot != IntPtr.Zero)
                    {
                        if (fnElemFindFirst == null) fnElemFindFirst = Slot<FindFirstCacheDel>(bridgeRoot, 7);
                        fnElemFindFirst(bridgeRoot, TreeScopeDescendants, repeaterCond, repeaterCacheReq, out repeater);
                    }
                }
                return repeater;
            }
            finally
            {
                ReleaseElem(ref bridgeRoot);
                ReleaseElem(ref root);
            }
        }

        internal static bool TryReadRepeaterChildren(IntPtr taskbarHwnd, ScreenRect barBounds, List<ScreenRect> sections, ref bool foundApp, ref bool foundTray)
        {
            lock (sync)
            {
                if (!EnsureInitialized()) return false;

                IntPtr arr = IntPtr.Zero;
                try
                {
                    if (cachedRepeater != IntPtr.Zero && cachedTaskbarHwnd != taskbarHwnd)
                    {
                        ReleaseElem(ref cachedRepeater);
                        cachedTaskbarHwnd = IntPtr.Zero;
                    }

                    // Fast path: reuse the cached TaskbarFrameRepeater UIA element to skip the cross-process descendant tree walk.
                    if (cachedRepeater != IntPtr.Zero)
                    {
                        if (fnElemFindAll == null) fnElemFindAll = Slot<FindAllCacheDel>(cachedRepeater, 8);
                        if (fnElemFindAll(cachedRepeater, TreeScopeChildren, trueCond, childCacheReq, out arr) < 0 || arr == IntPtr.Zero)
                        {
                            ReleaseElem(ref cachedRepeater);
                            cachedTaskbarHwnd = IntPtr.Zero;
                        }
                    }

                    if (arr == IntPtr.Zero)
                    {
                        cachedRepeater = FindRepeater(taskbarHwnd);
                        if (cachedRepeater == IntPtr.Zero) return false;
                        cachedTaskbarHwnd = taskbarHwnd;
                        if (fnElemFindAll == null) fnElemFindAll = Slot<FindAllCacheDel>(cachedRepeater, 8);
                        if (fnElemFindAll(cachedRepeater, TreeScopeChildren, trueCond, childCacheReq, out arr) < 0 || arr == IntPtr.Zero)
                        {
                            ReleaseElem(ref cachedRepeater);
                            cachedTaskbarHwnd = IntPtr.Zero;
                            return false;
                        }
                    }

                    if (fnArrGetLen == null) fnArrGetLen = Slot<GetLenDel>(arr, 3);
                    if (fnArrGetElem == null) fnArrGetElem = Slot<GetElemDel>(arr, 4);

                    int len;
                    if (fnArrGetLen(arr, out len) < 0 || len <= 0)
                    {
                        ReleaseElem(ref cachedRepeater);
                        cachedTaskbarHwnd = IntPtr.Zero;
                        return false;
                    }

                    for (int i = 0; i < len; i++)
                    {
                        IntPtr child = IntPtr.Zero;
                        try
                        {
                            if (fnArrGetElem(arr, i, out child) < 0 || child == IntPtr.Zero) continue;
                            if (fnChildGetRect == null)
                            {
                                fnChildGetAid = Slot<GetBstrPtrDel>(child, 61);
                                fnChildGetCls = Slot<GetBstrPtrDel>(child, 62);
                                fnChildGetRect = Slot<GetRectDel>(child, 75);
                            }

                            UiaRect rc;
                            if (fnChildGetRect(child, out rc) < 0 || rc.Right <= rc.Left || rc.Bottom <= rc.Top) continue;
                            var rect = new ScreenRect(rc.Left, rc.Top, rc.Right - rc.Left, rc.Bottom - rc.Top);
                            if (!TaskbarLayout.IsControlOnBar(rect, barBounds)) continue;

                            if (!foundApp)
                            {
                                string aid = ReadBstr(fnChildGetAid, child);
                                if (aid.Length > 0)
                                    foundApp = aid == "StartButton" || aid.StartsWith("Appid:", StringComparison.Ordinal);
                            }

                            if (!foundTray)
                            {
                                string cls = ReadBstr(fnChildGetCls, child);
                                if (cls.Length > 0)
                                    foundTray = cls.StartsWith("SystemTray.", StringComparison.Ordinal);
                            }

                            sections.Add(rect);
                        }
                        finally
                        {
                            ReleaseElem(ref child);
                        }
                    }
                    return true;
                }
                catch
                {
                    ResetCore();
                    return false;
                }
                finally
                {
                    ReleaseArr(ref arr);
                }
            }
        }

        internal static void Reset()
        {
            lock (sync) { ResetCore(); }
        }

        private static void ResetCore()
        {
            ReleaseElem(ref cachedRepeater);
            cachedTaskbarHwnd = IntPtr.Zero;
            fnElemFromHandle = null;
            fnElemFindFirst = null;
            fnElemFindAll = null;
            fnElemRelease = null;
            fnArrGetLen = null;
            fnArrGetElem = null;
            fnArrRelease = null;
            fnChildGetAid = null;
            fnChildGetCls = null;
            fnChildGetRect = null;
            Release(ref repeaterCond);
            Release(ref repeaterCacheReq);
            Release(ref childCacheReq);
            Release(ref trueCond);
            Release(ref rawCond);
            Release(ref uia);
        }
    }

    internal sealed class CompactTaskbar
    {
        private const int RegionError = 0;
        private const int RegionUnion = 2;
        private const int RegionCopy = 5;
        private IntPtr styledWindow;
        private uint styledProcess;
        private IntPtr originalRegion;
        private IntPtr appliedRegion;
        private IntPtr probeRegion;
        private ScreenRect[] appliedSections;
        private int appliedRadius = -1;
        private double appliedBarWidth;

        internal void InvalidateCache()
        {
            appliedSections = null;
            appliedRadius = -1;
            appliedBarWidth = 0;
        }

        private bool IsAppliedRegionIntact(IntPtr window)
        {
            if (appliedRegion == IntPtr.Zero) return false;
            if (probeRegion == IntPtr.Zero) probeRegion = EmptyRegion();
            return Native.GetWindowRgn(window, probeRegion) != RegionError
                && Native.EqualRgn(probeRegion, appliedRegion);
        }

        private void SaveAppliedRegion(IntPtr source)
        {
            if (appliedRegion == IntPtr.Zero) appliedRegion = EmptyRegion();
            if (Native.CombineRgn(appliedRegion, source, IntPtr.Zero, RegionCopy) == RegionError)
            {
                Native.DeleteObject(appliedRegion);
                appliedRegion = IntPtr.Zero;
            }
        }

        internal bool Apply(TaskbarLayout layout, TaskbarPosition position, int cornerRadius)
        {
            if (!layout.Fits(position)) return false;
            if (styledWindow != IntPtr.Zero && (styledWindow != layout.Window || styledProcess != layout.ProcessId)) Restore();
            if (!SameWindow(layout.Window, layout.ProcessId)) return false;

            int radius = (int)Math.Round(cornerRadius * layout.Scale);
            if (styledWindow == layout.Window && appliedRadius == radius
                && appliedBarWidth == layout.Bounds.Width && SameSections(appliedSections, layout.Sections)
                && IsAppliedRegionIntact(layout.Window))
            {
                return false;
            }

            IntPtr next = EmptyRegion();
            IntPtr current = IntPtr.Zero;
            try
            {
                foreach (ScreenRect section in layout.Sections) AddSection(next, section, layout.Bounds.Width, radius);

                current = EmptyRegion();
                int existingType = Native.GetWindowRgn(layout.Window, current);
                if (existingType != RegionError && Native.EqualRgn(current, next))
                {
                    SaveAppliedRegion(next);
                    appliedSections = layout.Sections;
                    appliedRadius = radius;
                    appliedBarWidth = layout.Bounds.Width;
                    return false;
                }
                SaveAppliedRegion(next);
                if (Native.SetWindowRgn(layout.Window, next, true) == 0)
                    throw new Win32Exception("Windows could not apply the compact taskbar region.");
                next = IntPtr.Zero; // The window manager owns this region after SetWindowRgn succeeds.
                Native.ClearWindowGdiSurface(layout.Window);
                appliedSections = layout.Sections;
                appliedRadius = radius;
                appliedBarWidth = layout.Bounds.Width;
                if (styledWindow == IntPtr.Zero)
                {
                    styledWindow = layout.Window;
                    styledProcess = layout.ProcessId;
                    if (existingType != RegionError)
                    {
                        originalRegion = current;
                        current = IntPtr.Zero;
                    }
                }
                return true;
            }
            finally
            {
                if (next != IntPtr.Zero) Native.DeleteObject(next);
                if (current != IntPtr.Zero) Native.DeleteObject(current);
            }
        }

        private static bool SameSections(ScreenRect[] first, ScreenRect[] second)
        {
            if (first == null || second == null || first.Length != second.Length) return false;
            for (int i = 0; i < first.Length; i++)
            {
                if (first[i].Left != second[i].Left || first[i].Top != second[i].Top
                    || first[i].Width != second[i].Width || first[i].Height != second[i].Height)
                    return false;
            }
            return true;
        }

        internal void Restore()
        {
            InvalidateCache();
            if (appliedRegion != IntPtr.Zero) { Native.DeleteObject(appliedRegion); appliedRegion = IntPtr.Zero; }
            if (probeRegion != IntPtr.Zero) { Native.DeleteObject(probeRegion); probeRegion = IntPtr.Zero; }
            if (styledWindow == IntPtr.Zero) return;
            IntPtr restored = styledWindow;
            if (SameWindow(styledWindow, styledProcess))
            {
                if (Native.SetWindowRgn(styledWindow, originalRegion, true) == 0)
                    throw new Win32Exception("Windows could not restore the full-width taskbar.");
                Native.ClearWindowGdiSurface(restored);
            }
            else if (originalRegion != IntPtr.Zero)
                Native.DeleteObject(originalRegion);
            originalRegion = styledWindow = IntPtr.Zero;
        }

        private static bool SameWindow(IntPtr window, uint process)
        {
            uint current;
            return process != 0 && Native.GetWindowThreadProcessId(window, out current) != 0 && current == process;
        }

        private static IntPtr EmptyRegion()
        {
            IntPtr region = Native.CreateRectRgn(0, 0, 0, 0);
            if (region == IntPtr.Zero) throw new Win32Exception("Windows could not create the taskbar region.");
            return region;
        }

        private static void AddSection(IntPtr result, ScreenRect section, double barWidth, int radius)
        {
            int left = (int)section.Left;
            int right = (int)section.Right;
            int height = (int)section.Height;
            int corner = Math.Min(radius, Math.Min((right - left) / 2, height / 2));
            IntPtr piece = corner == 0 ? Native.CreateRectRgn(left, 0, right, height)
                : Native.CreateRoundRectRgn(left, 0, right, height, corner * 2, corner * 2);
            UnionPiece(result, piece);

            // Keep edge targets such as Show desktop accessible at the screen corner.
            if (corner > 0 && right == barWidth) UnionPiece(result, Native.CreateRectRgn(right - corner, 0, right, height));
            if (corner > 0 && left == 0) UnionPiece(result, Native.CreateRectRgn(0, 0, corner, height));
        }

        private static void UnionPiece(IntPtr result, IntPtr piece)
        {
            if (piece == IntPtr.Zero) throw new Win32Exception("Windows could not create a taskbar section.");
            try
            {
                if (Native.CombineRgn(result, result, piece, RegionUnion) == RegionError)
                    throw new Win32Exception("Windows could not combine the taskbar sections.");
            }
            finally { Native.DeleteObject(piece); }
        }
    }
}
