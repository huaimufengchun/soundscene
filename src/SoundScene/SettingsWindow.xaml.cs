using System;
using System.Linq;
using System.Windows;

namespace SoundScene;

public partial class SettingsWindow : Window
{
    private record Option(string? Id, string Name) { public override string ToString() => Name; }
    public SettingsWindow()
    {
        InitializeComponent();
        var app = App.CurrentApp;
        var state = app.State;
        var outputs = state?.Outputs.Select(x => new Option(x.Id, x.Name)).ToList() ?? [];
        var inputs = state?.Inputs.Select(x => new Option(x.Id, x.Name)).ToList() ?? [];
        inputs.Insert(0, new(null, "保持当前麦克风"));
        WorkOutput.ItemsSource = outputs;
        GameOutput.ItemsSource = outputs;
        WorkInput.ItemsSource = inputs;
        GameInput.ItemsSource = inputs;
        WorkOutput.SelectedItem = outputs.FirstOrDefault(x => x.Id == app.Config.Work.OutputId);
        GameOutput.SelectedItem = outputs.FirstOrDefault(x => x.Id == app.Config.Game.OutputId);
        WorkInput.SelectedItem = inputs.FirstOrDefault(x => x.Id == app.Config.Work.InputId);
        GameInput.SelectedItem = inputs.FirstOrDefault(x => x.Id == app.Config.Game.InputId);
        NativeClick.IsChecked = app.Config.NativeSpeaker;
        Startup.IsChecked = App.StartupEnabled();
    }
    private async void SaveClick(object sender, RoutedEventArgs e)
    {
        if (WorkOutput.SelectedItem is not Option work || GameOutput.SelectedItem is not Option game)
        { MessageBox.Show(this, "请选择两套输出设备。", "声景"); return; }
        if (work.Id == game.Id) { MessageBox.Show(this, "工作和游戏请选择不同的输出设备。", "声景"); return; }
        var app = App.CurrentApp;
        string? workInput = (WorkInput.SelectedItem as Option)?.Id;
        string? gameInput = (GameInput.SelectedItem as Option)?.Id;
        bool native = NativeClick.IsChecked == true, startup = Startup.IsChecked == true;
        bool saved = await app.Perform(() =>
        {
            app.Controller.Release();
            app.Config.Work.OutputId = work.Id;
            app.Config.Game.OutputId = game.Id;
            app.Config.Work.InputId = workInput;
            app.Config.Game.InputId = gameInput;
            app.Config.NativeSpeaker = native;
            app.Bridge.Enabled = native;
            App.SetStartup(startup);
            app.Config.Save();
        });
        if (!saved) { MessageBox.Show(this, "设置保存未完成，请检查设备连接后重试。", "声景"); return; }
        Close();
        app.Panel.Open();
    }
    private void CancelClick(object sender, RoutedEventArgs e) => Close();
    private async void QuitClick(object sender, RoutedEventArgs e) { Close(); await App.CurrentApp.Quit(); }
}
