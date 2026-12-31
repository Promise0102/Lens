// From MoFeng2223/BrimDeck 3c2494d, src/BrimDeck/Native/WeChatReader.cs. Apache-2.0.
// Lens keeps only the read-only window and list reader. Native code supplies
// the signed process ids. No accessibility change, window action or chat input.
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Automation;
using BrimDeck.Core.Notices;

namespace BrimDeck.Native;

internal sealed class WeChatReader
{
    public readonly record struct Window(nint Handle, int Pid, bool Visible);

    private static readonly string[] Titles = ["微信", "Weixin", "WeChat"];
    private AutomationElement? _list;
    private nint _listWindow;

    // Cheaply re-validates a previously found main window without OS process enumeration or EnumWindows.
    public static Window? Validate(Window cached)
    {
        if (cached.Handle == 0 || !IsWindow(cached.Handle)) return null;
        if (GetWindowThreadProcessId(cached.Handle, out uint pid) == 0 || (int)pid != cached.Pid || GetWindow(cached.Handle, 4) != 0) return null;
        return new Window(cached.Handle, cached.Pid, IsWindowVisible(cached.Handle));
    }

    // The main windows of the WeChats that run, one for each process (several may run at once, each signed in to its own
    // account), in the order Windows lists them. A main window is a top-level Qt window of Weixin.exe or WeChat.exe with WeChat's
    // title, as large as the main window is (the sign-in window and WeChat's helper windows carry the same title); of one
    // process, a visible one before a hidden one. The title is read from what Windows keeps (InternalGetWindowText), which does
    // not wait for a WeChat that hangs.
    public static IReadOnlyList<Window> FindMains(IReadOnlySet<int> pids)
    {
        if (pids.Count == 0) return [];
        var found = new List<Window>();
        var text = new StringBuilder(64);
        EnumWindows((window, _) =>
        {
            GetWindowThreadProcessId(window, out uint pid);
            if (!pids.Contains((int)pid) || GetWindow(window, 4) != 0) return true;
            text.Clear(); GetClassName(window, text, text.Capacity);
            string kind = text.ToString();
            if (!kind.StartsWith("Qt", StringComparison.Ordinal) || kind.Contains("Tray", StringComparison.Ordinal)) return true;
            text.Clear(); InternalGetWindowText(window, text, text.Capacity);
            if (!Titles.Contains(text.ToString())) return true;
            var placement = new WINDOWPLACEMENT { Length = Marshal.SizeOf<WINDOWPLACEMENT>() };
            if (!GetWindowPlacement(window, ref placement) || placement.Normal.Right - placement.Normal.Left < 400 || placement.Normal.Bottom - placement.Normal.Top < 300) return true;
            bool visible = IsWindowVisible(window);
            int same = found.FindIndex(other => other.Pid == (int)pid);
            if (same < 0) found.Add(new Window(window, (int)pid, visible));
            else if (visible && !found[same].Visible) found[same] = new Window(window, (int)pid, visible);
            return true;
        }, 0);
        return found;
    }

    public static bool InFront(int pid)
    {
        GetWindowThreadProcessId(GetForegroundWindow(), out uint front);
        return front == (uint)pid;
    }

    // The rows of the chat list that are in view (WeChat makes rows only for those); null when the list is not there (another
    // page of WeChat is open, the window is in the tray).
    public IReadOnlyList<WeChatRow>? Rows(nint window)
    {
        try
        {
            if (List(window) is not { } list) return null;
            var request = new CacheRequest { TreeScope = TreeScope.Element, AutomationElementMode = AutomationElementMode.None };
            request.Add(AutomationElement.NameProperty); request.Add(AutomationElement.AutomationIdProperty); request.Add(SelectionItemPattern.IsSelectedProperty);
            AutomationElementCollection found;
            using (request.Activate()) found = list.FindAll(TreeScope.Children, Condition.TrueCondition);
            var rows = new List<WeChatRow>(found.Count);
            foreach (AutomationElement element in found)
                if (WeChatRows.Parse(element.Cached.AutomationId, element.Cached.Name, element.GetCachedPropertyValue(SelectionItemPattern.IsSelectedProperty, true) is true) is { } row) rows.Add(row);
            if (rows.Count == 0) _list = null;
            return rows;
        }
        catch (Exception ex) when (Gone(ex)) { _list = null; return null; }
    }

    private AutomationElement? List(nint window)
    {
        if (_list is not null && _listWindow == window) return _list;
        _listWindow = window;
        return _list = AutomationElement.FromHandle(window).FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, WeChatRows.ListId));
    }

    // What UI Automation throws when the element, the window or WeChat itself went away or does not answer.
    private static bool Gone(Exception ex) => ex is ElementNotAvailableException or ElementNotEnabledException or InvalidOperationException or COMException or TimeoutException or ArgumentException or Win32Exception;

    private delegate bool EnumProc(nint window, nint data);
    [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct WINDOWPLACEMENT { public int Length, Flags, Show, MinX, MinY, MaxX, MaxY; public RECT Normal; }
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc proc, nint data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(nint window, out uint processId);
    [DllImport("user32.dll")] private static extern nint GetWindow(nint window, uint relation);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int InternalGetWindowText(nint window, StringBuilder text, int count);
    [DllImport("user32.dll")] private static extern bool GetWindowPlacement(nint window, ref WINDOWPLACEMENT placement);
    [DllImport("user32.dll")] private static extern bool IsWindow(nint window);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(nint window);
    [DllImport("user32.dll")] private static extern nint GetForegroundWindow();
}
