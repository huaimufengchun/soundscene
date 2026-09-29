using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;

namespace SoundScene;

public record AudioDevice(string Id, string Name, bool IsInput, bool IsDefault, bool Muted, float Volume)
{
    public override string ToString() => Name;
}
public record CaptureApp(int Pid, string Name);
public record AudioState(List<AudioDevice> Outputs, List<AudioDevice> Inputs, List<CaptureApp> Recording, string[] OutputDefaults, string[] InputDefaults);
public sealed class SceneConfig
{
    public string Name { get; set; } = "";
    public string? OutputId { get; set; }
    public string? InputId { get; set; }
}
public sealed class Settings
{
    public SceneConfig Work { get; set; } = new() { Name = "工作" };
    public SceneConfig Game { get; set; } = new() { Name = "游戏" };
    public bool AutoQuiet { get; set; } = true;
    public bool NativeSpeaker { get; set; } = true;
    public string ActiveScene { get; set; } = "";
    public static string DataDirectory => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "SoundScene");
    public static string FilePath => Path.Combine(DataDirectory, "settings.json");
    public static readonly JsonSerializerOptions Json = new() { WriteIndented = true };
    public static Settings Load()
    {
        if (!File.Exists(FilePath)) return new();
        try { return JsonSerializer.Deserialize<Settings>(File.ReadAllText(FilePath), Json) ?? new(); }
        catch (Exception e) { Log.Write("配置读取失败，保留原文件：" + e.Message); return new(); }
    }
    public void Save() => AtomicWrite(FilePath, this);
    public static void AtomicWrite<T>(string path, T value)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path + ".tmp", JsonSerializer.Serialize(value, Json));
        File.Move(path + ".tmp", path, true);
    }
}
public static class Log
{
    private static readonly object Gate = new();
    public static void Write(string text)
    {
        lock (Gate)
        {
            try
            {
                Directory.CreateDirectory(Settings.DataDirectory);
                string path = Path.Combine(Settings.DataDirectory, "app.log");
                if (File.Exists(path) && new FileInfo(path).Length > 1024 * 1024) File.Move(path, path + ".old", true);
                File.AppendAllText(path, DateTimeOffset.Now.ToString("u") + " " + text + Environment.NewLine);
            }
            catch { /* Logging must not interrupt restoring audio. */ }
        }
    }
}
