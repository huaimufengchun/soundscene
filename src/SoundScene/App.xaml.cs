using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

namespace SoundScene;

public partial class App : Application
{
    public Settings Config { get; private set; } = null!;
    public AudioState? State { get; private set; }
    public AudioEngine Audio { get; } = new();
    public SceneController Controller { get; private set; } = null!;
    public TaskbarBridge Bridge { get; private set; } = null!;
    public MainWindow Panel { get; private set; } = null!;
    public SemaphoreSlim Gate { get; } = new(1, 1);
    private Mutex? instance;
    private EventWaitHandle? openSignal;
    private RegisteredWaitHandle? signalWait;
    private DispatcherTimer? poll;
    private Forms.NotifyIcon? fallback;
    private bool polling, closing;
    public bool Preview { get; private set; }
    public static App CurrentApp => (App)Current;

    protected override async void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        if (e.Args.Length > 0 && e.Args[0].StartsWith("--"))
        {
            string file = e.Args.Length > 1 ? Path.GetFullPath(e.Args[1]) : Path.Combine(Environment.CurrentDirectory, "diagnostic.json");
            try { await Task.Run(() => Diagnostics.Run(e.Args[0], file)); Shutdown(0); }
            catch (Exception ex) { Directory.CreateDirectory(Path.GetDirectoryName(file)!); File.WriteAllText(file, ex.ToString()); Shutdown(1); }
            return;
        }
        instance = new Mutex(true, "Local\\SoundScene.Instance", out bool created);
        openSignal = new EventWaitHandle(false, EventResetMode.AutoReset, "Local\\SoundScene.Show");
        if (!created) { openSignal.Set(); Shutdown(); return; }
        DispatcherUnhandledException += (_, error) =>
        {
            Log.Write(error.Exception.ToString());
            Panel?.ShowError("操作未完成：" + error.Exception.Message);
            error.Handled = true;
        };
        ApplyTheme();
        Preview = e.Args.Contains("/preview");
        Config = Settings.Load();
        Controller = new(Audio, Config);
        try
        {
            await Task.Run(() =>
            {
                Controller.Recover();
                State = Audio.Read();
            });
        }
        catch (Exception ex) { Log.Write(ex.ToString()); }
        if (State != null)
        {
            Config.Work.OutputId ??= State.Outputs.FirstOrDefault(d => d.Name.Contains("EDIFIER", StringComparison.OrdinalIgnoreCase))?.Id;
            Config.Game.OutputId ??= State.Outputs.FirstOrDefault(d => d.Name.Contains("HyperX", StringComparison.OrdinalIgnoreCase))?.Id;
            Config.Save();
        }
        Panel = new MainWindow();
        if (Preview) Panel.ShowInTaskbar = true;
        MainWindow = Panel;
        _ = new System.Windows.Interop.WindowInteropHelper(Panel).EnsureHandle();
        Bridge = new TaskbarBridge(() => Dispatcher.BeginInvoke(() => Panel.Toggle()));
        Bridge.Enabled = Config.NativeSpeaker;
        signalWait = ThreadPool.RegisterWaitForSingleObject(openSignal, (_, _) => Dispatcher.BeginInvoke(() => Panel.Open()), null, Timeout.Infinite, false);
        fallback = new Forms.NotifyIcon { Text = "声景 · 点击切换音频", Icon = System.Drawing.Icon.ExtractAssociatedIcon(Environment.ProcessPath!) };
        fallback.MouseClick += (_, args) => { if (args.Button == Forms.MouseButtons.Left) Dispatcher.BeginInvoke(() => Panel.Toggle()); };
        var menu = new Forms.ContextMenuStrip();
        menu.Items.Add("工作 · EDIFIER", null, (_, _) => Dispatcher.BeginInvoke(async () => await ApplyScene("work")));
        menu.Items.Add("游戏 · HyperX", null, (_, _) => Dispatcher.BeginInvoke(async () => await ApplyScene("game")));
        menu.Items.Add("设备与偏好", null, (_, _) => Dispatcher.BeginInvoke(() => Panel.OpenSettings()));
        menu.Items.Add("退出", null, (_, _) => Dispatcher.BeginInvoke(async () => await Quit()));
        fallback.ContextMenuStrip = menu;
        poll = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(400) };
        poll.Tick += async (_, _) => await Poll();
        poll.Start();
        if (!e.Args.Contains("/background")) Panel.Open();
        Log.Write("声景启动");
        await Poll();
        string? snapshot = e.Args.FirstOrDefault(x => x.StartsWith("/snapshot=", StringComparison.Ordinal));
        if (snapshot != null)
        {
            Panel.UpdateLayout();
            var bitmap = new System.Windows.Media.Imaging.RenderTargetBitmap((int)(Panel.ActualWidth * 2), (int)(Panel.ActualHeight * 2), 192, 192, PixelFormats.Pbgra32);
            bitmap.Render(Panel);
            var encoder = new System.Windows.Media.Imaging.PngBitmapEncoder();
            encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(bitmap));
            string path = snapshot.Substring("/snapshot=".Length);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            using var output = File.Create(path);
            encoder.Save(output);
        }
    }
    private async Task Poll()
    {
        if (polling || closing) return;
        polling = true;
        await Gate.WaitAsync();
        try
        {
            State = await Task.Run(() =>
            {
                var state = Audio.Read();
                bool previousQuiet = Controller.Quiet;
                Controller.Observe(state, DateTimeOffset.UtcNow);
                return previousQuiet != Controller.Quiet ? Audio.Read() : state;
            });
            Panel.Update(State);
            fallback!.Visible = !Config.NativeSpeaker || !Bridge.Connected;
        }
        catch (Exception e) { Panel.ShowError("音频设备暂时不可用：" + e.Message); }
        finally { Gate.Release(); polling = false; }
    }
    public async Task<bool> Perform(Action action)
    {
        await Gate.WaitAsync();
        try
        {
            await Task.Run(action);
            State = await Task.Run(Audio.Read);
            Panel.ClearError();
            Panel.Update(State);
            return true;
        }
        catch (Exception e) { Log.Write(e.ToString()); Panel.ShowError(e.Message); return false; }
        finally { Gate.Release(); }
    }
    public async Task ApplyScene(string key)
    {
        await Perform(() => { Controller.Apply(key); Config.Save(); Controller.Observe(Audio.Read(), DateTimeOffset.UtcNow); });
    }
    public async Task Quit()
    {
        if (closing) return;
        closing = true;
        poll?.Stop();
        Bridge?.Dispose();
        fallback?.Dispose();
        await Gate.WaitAsync();
        try { await Task.Run(() => Controller?.Release()); }
        catch (Exception e) { Log.Write("退出时恢复失败，将在下次启动重试：" + e.Message); }
        finally { Gate.Release(); Shutdown(); }
    }
    protected override void OnExit(ExitEventArgs e)
    {
        Bridge?.Dispose();
        fallback?.Dispose();
        signalWait?.Unregister(null);
        openSignal?.Dispose();
        instance?.Dispose();
        Audio.Dispose();
        base.OnExit(e);
    }
    public static bool StartupEnabled()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
        return key?.GetValue("SoundScene") != null;
    }
    public static void SetStartup(bool enabled)
    {
        using var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
        if (enabled) key.SetValue("SoundScene", "\"" + Environment.ProcessPath + "\" /background");
        else key.DeleteValue("SoundScene", false);
    }
    private void ApplyTheme()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        if (key?.GetValue("AppsUseLightTheme") is not int light || light != 0) return;
        foreach (var pair in new[] { ("Surface", "#23252C"), ("Card", "#2D3038"), ("Text", "#F2F3F7"), ("Muted", "#A3ADBE"), ("Line", "#393E49"), ("Accent", "#8BACFF"), ("SoftAccent", "#2A3650") })
            Resources[pair.Item1] = new SolidColorBrush((Color)ColorConverter.ConvertFromString(pair.Item2));
    }
}
