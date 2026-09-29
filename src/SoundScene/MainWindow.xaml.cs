using System;
using System.Diagnostics;
using System.Linq;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace SoundScene;

public partial class MainWindow : Window
{
    private App OwnerApp => App.CurrentApp;
    private bool updating, settingsOpen;
    private string? outputId;
    private HwndSource? source;
    private readonly DispatcherTimer volumeDebounce;
    private string? pendingVolumeId;
    private float pendingVolume;
    private string? hotkeyWarning;
    public MainWindow()
    {
        InitializeComponent();
        QuietToggle.IsChecked = OwnerApp.Config.AutoQuiet;
        Deactivated += (_, _) => { if (!settingsOpen && !OwnerApp.Preview) Hide(); };
        SourceInitialized += (_, _) =>
        {
            var handle = new WindowInteropHelper(this).Handle;
            if (OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
            {
                int corners = 2;
                Native.DwmSetWindowAttribute(handle, 33, ref corners, sizeof(int));
            }
            source = HwndSource.FromHwnd(handle);
            source.AddHook(MessageHook);
            bool first = Native.RegisterHotKey(handle, 1, 0x4005, 0x31);
            bool second = Native.RegisterHotKey(handle, 2, 0x4005, 0x32);
            bool panel = Native.RegisterHotKey(handle, 3, 0x4005, 0x41);
            if (!first || !second || !panel) hotkeyWarning = "部分快捷键已被其他程序占用，仍可点击喇叭切换。";
        };
        Closed += (_, _) => { var h = new WindowInteropHelper(this).Handle; for (int i = 1; i <= 3; i++) Native.UnregisterHotKey(h, i); };
        volumeDebounce = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(90) };
        volumeDebounce.Tick += async (_, _) =>
        {
            volumeDebounce.Stop();
            string? id = pendingVolumeId;
            float volume = pendingVolume;
            if (id != null) await OwnerApp.Perform(() => OwnerApp.Audio.SetVolume(id, volume));
        };
    }
    public void Open()
    {
        if (OwnerApp.State != null) Update(OwnerApp.State);
        Show();
        UpdateLayout();
        Position();
        Native.SetForegroundWindow(new WindowInteropHelper(this).Handle);
        Activate();
        if (hotkeyWarning != null) ShowError(hotkeyWarning);
    }
    public void Toggle() { if (IsVisible) Hide(); else Open(); }
    private void Position()
    {
        // Screen coordinates from UI Automation are physical pixels. Use the current
        // monitor DPI instead of applying primary-monitor scaling to a second display.
        var screen = Forms.Screen.FromPoint(Forms.Cursor.Position);
        var area = screen.WorkingArea;
        var handle = new WindowInteropHelper(this).Handle;
        SetPosition(handle, area.Right - 10, area.Bottom - 10);
    }
    private void SetPosition(IntPtr handle, int right, int bottom)
    {
        var dpi = VisualTreeHelper.GetDpi(this);
        int width = (int)Math.Ceiling(ActualWidth * dpi.DpiScaleX);
        int height = (int)Math.Ceiling(ActualHeight * dpi.DpiScaleY);
        SetWindowPos(handle, IntPtr.Zero, right - width, bottom - height, 0, 0, 0x0015);
    }
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
    private IntPtr MessageHook(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool handled)
    {
        if (msg == 0x312)
        {
            handled = true;
            int id = w.ToInt32();
            if (id == 3) Toggle();
            else Dispatcher.BeginInvoke(async () => await OwnerApp.ApplyScene(id == 1 ? "work" : "game"));
        }
        if (msg == 0x2E0 && IsVisible) Dispatcher.BeginInvoke(Position, DispatcherPriority.Loaded);
        return IntPtr.Zero;
    }
    public void Update(AudioState state)
    {
        updating = true;
        try
        {
            var output = state.Outputs.FirstOrDefault(x => x.IsDefault);
            var input = state.Inputs.FirstOrDefault(x => x.IsDefault);
            outputId = output?.Id;
            bool work = output != null && output.Id == OwnerApp.Config.Work.OutputId;
            bool game = output != null && output.Id == OwnerApp.Config.Game.OutputId;
            WorkCheck.Visibility = work ? Visibility.Visible : Visibility.Collapsed;
            GameCheck.Visibility = game ? Visibility.Visible : Visibility.Collapsed;
            WorkButton.SetResourceReference(BackgroundProperty, work ? "SoftAccent" : "Card");
            GameButton.SetResourceReference(BackgroundProperty, game ? "SoftAccent" : "Card");
            WorkButton.SetResourceReference(System.Windows.Controls.Control.BorderBrushProperty, work ? "Accent" : "Line");
            GameButton.SetResourceReference(System.Windows.Controls.Control.BorderBrushProperty, game ? "Accent" : "Line");
            WorkName.Text = ShortName(state.Outputs.FirstOrDefault(x => x.Id == OwnerApp.Config.Work.OutputId)?.Name, "未连接");
            GameName.Text = ShortName(state.Outputs.FirstOrDefault(x => x.Id == OwnerApp.Config.Game.OutputId)?.Name, "未连接");
            bool speakerMuted = state.Outputs.FirstOrDefault(x => x.Id == OwnerApp.Config.Work.OutputId)?.Muted == true;
            SceneHint.Text = work ? "工作模式" : game ? (speakerMuted ? "游戏模式 · 音箱静音" : "游戏模式") : "当前使用其他设备";
            OutputName.Text = ShortName(output?.Name, "没有可用的输出设备");
            OutputName.ToolTip = output?.Name;
            VolumeLabel.Text = output == null ? "—" : Math.Round(output.Volume * 100).ToString();
            if (!VolumeSlider.IsMouseCaptureWithin && !VolumeSlider.IsKeyboardFocusWithin && !volumeDebounce.IsEnabled)
                VolumeSlider.Value = (output?.Volume ?? 0) * 100;
            VolumeSlider.IsEnabled = MuteButton.IsEnabled = output != null;
            MuteButton.Content = output?.Muted == true ? "\uE74F" : "\uE767";
            MicrophoneName.Text = ShortName(input?.Name, "没有可用的麦克风");
            MicDot.Fill = new SolidColorBrush(state.Recording.Count > 0 ? Color.FromRgb(61, 161, 114) : Color.FromRgb(182, 189, 202));
            QuietToggle.IsChecked = OwnerApp.Config.AutoQuiet;
            QuietStatus.Text = OwnerApp.Controller.Quiet ? "正在录音 · 音箱已安静，结束后自动恢复"
                : !OwnerApp.Config.AutoQuiet ? "已关闭 · 你可以手动控制音箱"
                : game ? "游戏模式不静音耳机，语音与游戏声音照常"
                : "工作模式下，录音时静音，结束后恢复";
            if (state.Recording.Count > 0) QuietStatus.ToolTip = "正在使用麦克风：" + string.Join("、", state.Recording.Select(x => x.Name));
            else QuietStatus.ToolTip = null;
            bool connected = OwnerApp.Bridge?.Connected == true && OwnerApp.Config.NativeSpeaker;
            ConnectionText.Text = connected ? "已连接系统喇叭" : OwnerApp.Config.NativeSpeaker ? "喇叭连接中 · 快捷键可用" : "托盘入口已启用";
            ConnectionDot.Fill = new SolidColorBrush(connected ? Color.FromRgb(99, 166, 136) : Color.FromRgb(192, 155, 82));
        }
        finally { updating = false; }
    }
    public static string ShortName(string? full, string fallback = "")
    {
        if (full == null) return fallback;
        if (full.Contains("EDIFIER")) return "EDIFIER B2SW";
        if (full.Contains("HyperX")) return "HyperX Cloud III S";
        int start = full.IndexOf('('), end = full.LastIndexOf(')');
        return start >= 0 && end > start ? full.Substring(start + 1, end - start - 1) : full;
    }
    public void ShowError(string text) { ErrorText.Text = text; ErrorText.Visibility = Visibility.Visible; }
    public void ClearError() { ErrorText.Visibility = Visibility.Collapsed; }
    private async void WorkClick(object sender, RoutedEventArgs e) => await OwnerApp.ApplyScene("work");
    private async void GameClick(object sender, RoutedEventArgs e) => await OwnerApp.ApplyScene("game");
    private async void MuteClick(object sender, RoutedEventArgs e)
    {
        string? id = outputId;
        if (id != null) await OwnerApp.Perform(() => OwnerApp.Controller.ManualMute(id, !OwnerApp.Audio.GetMute(id)));
    }
    private void VolumeChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (updating || outputId == null) return;
        pendingVolumeId = outputId;
        pendingVolume = (float)e.NewValue / 100;
        VolumeLabel.Text = Math.Round(e.NewValue).ToString();
        volumeDebounce.Stop();
        volumeDebounce.Start();
    }
    private async void QuietChanged(object sender, RoutedEventArgs e)
    {
        bool enabled = QuietToggle.IsChecked == true;
        await OwnerApp.Perform(() => { OwnerApp.Config.AutoQuiet = enabled; if (!enabled) OwnerApp.Controller.Release(); OwnerApp.Config.Save(); });
    }
    private void ClosePanel(object sender, RoutedEventArgs e) => Hide();
    private void OnKeyDown(object sender, KeyEventArgs e) { if (e.Key == Key.Escape) Hide(); }
    private void SystemSettingsClick(object sender, RoutedEventArgs e) { Process.Start(new ProcessStartInfo("ms-settings:sound") { UseShellExecute = true }); Hide(); }
    private void SettingsClick(object sender, RoutedEventArgs e) => OpenSettings();
    public void OpenSettings()
    {
        if (settingsOpen) return;
        settingsOpen = true;
        Hide();
        try { new SettingsWindow().ShowDialog(); }
        finally { settingsOpen = false; }
    }
}
