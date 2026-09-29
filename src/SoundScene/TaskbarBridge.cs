using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Automation;
using Forms = System.Windows.Forms;

namespace SoundScene;

public record SpeakerTarget(int Left, int Top, int Right, int Bottom, long Taskbar, string Name)
{
    public bool Contains(int x, int y) => x >= Left && x < Right && y >= Top && y < Bottom;
}

public sealed class TaskbarBridge : IDisposable
{
    private readonly Action open;
    private readonly Native.MouseProc callback;
    private SpeakerTarget[] targets = [];
    private long refreshed;
    private int scanning;
    private (SpeakerTarget Target, AutomationElement Element)[] tracked = [];
    private long lastDiscovery;
    private IntPtr hook;
    private uint threadId;
    private bool swallowed;
    private volatile bool disposed;
    private readonly Timer timer;
    public volatile bool Enabled = true;
    public bool Connected => hook != IntPtr.Zero && targets.Length > 0 && Environment.TickCount64 - Interlocked.Read(ref refreshed) < 6000;
    public SpeakerTarget[] Targets => targets;

    public TaskbarBridge(Action open)
    {
        this.open = open;
        callback = OnMouse;
        var thread = new Thread(() =>
        {
            threadId = Native.GetCurrentThreadId();
            hook = Native.SetWindowsHookEx(14, callback, Native.GetModuleHandle(null), 0);
            if (hook == IntPtr.Zero) { Log.Write("原生喇叭入口连接失败：" + Marshal.GetLastWin32Error()); return; }
            if (!disposed) Forms.Application.Run();
            Native.UnhookWindowsHookEx(hook);
        }) { IsBackground = true, Name = "SoundScene speaker click" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        timer = new Timer(_ => Refresh(), null, 0, 2000);
    }
    private void Refresh()
    {
        if (disposed || Interlocked.Exchange(ref scanning, 1) != 0) return;
        try
        {
            if (tracked.Length == 0 || Environment.TickCount64 - lastDiscovery > 30000)
            {
                tracked = DiscoverSpeakers();
                lastDiscovery = Environment.TickCount64;
            }
            var updated = new List<SpeakerTarget>();
            foreach (var (target, element) in tracked)
            {
                if (!Native.IsWindow((IntPtr)target.Taskbar)) continue;
                var r = element.Current.BoundingRectangle;
                if (r.IsEmpty || r.Width < 5 || r.Width > 100 || element.Current.IsOffscreen) continue;
                updated.Add(target with { Left = (int)r.Left, Top = (int)r.Top, Right = (int)r.Right, Bottom = (int)r.Bottom });
            }
            targets = updated.ToArray();
            if (targets.Length == 0) tracked = [];
            Interlocked.Exchange(ref refreshed, Environment.TickCount64);
        }
        catch (Exception e) { targets = []; tracked = []; Log.Write("任务栏入口扫描：" + e.Message); }
        finally { Interlocked.Exchange(ref scanning, 0); }
    }
    public static SpeakerTarget[] FindSpeakers()
        => DiscoverSpeakers().Select(x => x.Target).ToArray();
    private static (SpeakerTarget Target, AutomationElement Element)[] DiscoverSpeakers()
    {
        var found = new List<(SpeakerTarget Target, AutomationElement Element)>();
        Native.EnumWindows((handle, _) =>
        {
            var name = new StringBuilder(128);
            Native.GetClassName(handle, name, name.Capacity);
            if (name.ToString() is not ("Shell_TrayWnd" or "Shell_SecondaryTrayWnd")) return true;
            try
            {
                var root = AutomationElement.FromHandle(handle);
                Condition iconCondition = new OrCondition(
                    new PropertyCondition(AutomationElement.AutomationIdProperty, "SystemTrayIcon"),
                    new PropertyCondition(AutomationElement.AutomationIdProperty, "Volume"));
                // Win10's classic notification toolbar exposes buttons without the Win11 icon IDs.
                if (!OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
                    iconCondition = new OrCondition(iconCondition,
                        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button));
                var nodes = root.FindAll(TreeScope.Descendants, iconCondition);
                foreach (AutomationElement node in nodes)
                {
                    var item = node.Current;
                    string label = item.Name ?? "";
                    string id = item.AutomationId ?? "";
                    bool volume = id.Equals("Volume", StringComparison.OrdinalIgnoreCase)
                        || id.Contains("Volume", StringComparison.OrdinalIgnoreCase)
                        || label.StartsWith("扬声器", StringComparison.Ordinal)
                        || label.StartsWith("音量", StringComparison.Ordinal)
                        || label.StartsWith("Speakers", StringComparison.OrdinalIgnoreCase)
                        || label.StartsWith("Volume", StringComparison.OrdinalIgnoreCase);
                    var r = item.BoundingRectangle;
                    // Never take over the entire combined network/volume/power control.
                    if (!volume || item.IsOffscreen || r.IsEmpty || r.Width < 5 || r.Width > 100 || r.Height > 100) continue;
                    found.Add((new((int)r.Left, (int)r.Top, (int)r.Right, (int)r.Bottom, handle.ToInt64(), label), node));
                }
            }
            catch (ElementNotAvailableException) { }
            return true;
        }, IntPtr.Zero);
        return found.Distinct().ToArray();
    }
    public static object[] InspectTray()
    {
        var results = new List<object>();
        Native.EnumWindows((handle, _) =>
        {
            var name = new StringBuilder(128);
            Native.GetClassName(handle, name, name.Capacity);
            if (name.ToString() is not ("Shell_TrayWnd" or "Shell_SecondaryTrayWnd")) return true;
            var nodes = AutomationElement.FromHandle(handle).FindAll(TreeScope.Descendants, Condition.TrueCondition);
            foreach (AutomationElement node in nodes)
            {
                var c = node.Current;
                if (!c.ClassName.Contains("Tray", StringComparison.OrdinalIgnoreCase) && !c.AutomationId.Contains("Volume", StringComparison.OrdinalIgnoreCase)
                    && !(c.Name ?? "").StartsWith("扬声器") && !(c.Name ?? "").StartsWith("音量")) continue;
                results.Add(new { c.Name, c.AutomationId, c.ClassName, Bounds = c.BoundingRectangle.ToString(), c.IsOffscreen });
            }
            return true;
        }, IntPtr.Zero);
        return results.ToArray();
    }
    private IntPtr OnMouse(int code, IntPtr message, IntPtr data)
    {
        try
        {
            if (code >= 0)
            {
                int msg = message.ToInt32();
                if (msg == 0x202 && swallowed) // Complete the same swallowed click, even if settings change.
                {
                    swallowed = false;
                    open();
                    Log.Write("原生喇叭点击已接入");
                    return (IntPtr)1;
                }
                if (msg == 0x201 && Enabled && Connected && Native.GetAsyncKeyState(0x10) >= 0)
                {
                    var point = Marshal.PtrToStructure<Native.MouseData>(data).Point;
                    var target = targets.FirstOrDefault(x => x.Contains(point.X, point.Y));
                    if (target != null && Native.GetAncestor(Native.WindowFromPoint(point), 2).ToInt64() == target.Taskbar)
                    {
                        swallowed = true;
                        return (IntPtr)1;
                    }
                }
            }
        }
        catch (Exception e) { Log.Write("任务栏点击：" + e.Message); }
        return Native.CallNextHookEx(hook, code, message, data);
    }
    public void Dispose()
    {
        disposed = true;
        timer.Dispose();
        if (hook != IntPtr.Zero) Native.UnhookWindowsHookEx(hook);
        if (threadId != 0) Native.PostThreadMessage(threadId, 0x12, IntPtr.Zero, IntPtr.Zero);
    }
}

public static class Native
{
    public delegate bool EnumWindowProc(IntPtr handle, IntPtr parameter);
    public delegate IntPtr MouseProc(int code, IntPtr message, IntPtr data);
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct MouseData { public Point Point; public uint MouseDataValue, Flags, Time; public UIntPtr Extra; }
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr handle);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr handle, StringBuilder name, int max);
    [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr SetWindowsHookEx(int hook, MouseProc callback, IntPtr module, uint thread);
    [DllImport("user32.dll")] public static extern bool UnhookWindowsHookEx(IntPtr hook);
    [DllImport("user32.dll")] public static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr message, IntPtr data);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr handle, uint flags);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr GetModuleHandle(string? module);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool PostThreadMessage(uint thread, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll", SetLastError = true)] public static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);
}
