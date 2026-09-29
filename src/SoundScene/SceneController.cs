using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace SoundScene;

public sealed class QuietLease
{
    public string DeviceId { get; set; } = "";
    public bool WasMuted { get; set; }
}

public sealed class SceneController
{
    private readonly IAudioBackend audio;
    private readonly Settings settings;
    private readonly string journal;
    private QuietLease? lease;
    private DateTimeOffset? idleSince;
    private bool userOverride;
    public bool Quiet => lease != null;
    public SceneController(IAudioBackend audio, Settings settings, string? journal = null)
    {
        this.audio = audio;
        this.settings = settings;
        this.journal = journal ?? Path.Combine(Settings.DataDirectory, "quiet-recovery.json");
    }
    public void Recover()
    {
        if (!File.Exists(journal)) return;
        lease = JsonSerializer.Deserialize<QuietLease>(File.ReadAllText(journal));
        Release();
    }
    public void Observe(AudioState state, DateTimeOffset now)
    {
        bool work = settings.Work.OutputId != null && state.OutputDefaults[1] == settings.Work.OutputId;
        bool shouldQuiet = settings.AutoQuiet && work && state.Recording.Count > 0;
        if (!shouldQuiet)
        {
            if (!work || !settings.AutoQuiet) { Release(); userOverride = false; return; }
            if (idleSince == null) idleSince = now;
            if (now - idleSince.Value >= TimeSpan.FromMilliseconds(900)) { Release(); userOverride = false; }
            return;
        }
        idleSince = null;
        if (lease != null && !audio.GetMute(lease.DeviceId))
        {
            lease = null;
            userOverride = true;
            if (File.Exists(journal)) File.Delete(journal);
        }
        if (lease != null || userOverride) return;
        bool muted = audio.GetMute(settings.Work.OutputId!);
        // Persist before changing the endpoint so relaunch can repair an interrupted recording.
        lease = new() { DeviceId = settings.Work.OutputId!, WasMuted = muted };
        Settings.AtomicWrite(journal, lease);
        try { if (!muted) audio.SetMute(lease.DeviceId, true); }
        catch { lease = null; File.Delete(journal); throw; }
    }
    public void Release()
    {
        if (lease == null) return;
        // Do not undo an explicit external unmute or alter volume levels.
        if (!lease.WasMuted && audio.GetMute(lease.DeviceId)) audio.SetMute(lease.DeviceId, false);
        lease = null;
        idleSince = null;
        if (File.Exists(journal)) File.Delete(journal);
    }
    public void ManualMute(string id, bool muted)
    {
        if (lease?.DeviceId == id)
        {
            // Explicit user input takes precedence over automatic restoration.
            lease = null;
            userOverride = true;
            if (File.Exists(journal)) File.Delete(journal);
        }
        audio.SetMute(id, muted);
    }
    public void Apply(string key)
    {
        var profile = key == "game" ? settings.Game : settings.Work;
        var before = audio.Read();
        if (profile.OutputId == null || !before.Outputs.Any(x => x.Id == profile.OutputId))
            throw new InvalidOperationException("请先在设置中选择已连接的" + profile.Name + "输出设备。");
        if (profile.InputId != null && !before.Inputs.Any(x => x.Id == profile.InputId))
            throw new InvalidOperationException(profile.Name + "模式的麦克风未连接，已保留当前设备。");
        if (settings.Work.OutputId == settings.Game.OutputId)
            throw new InvalidOperationException("工作与游戏模式需要选择不同的输出设备。");
        Release();
        before = audio.Read();
        try
        {
            // Silence the work speaker before moving defaults, including apps pinned to it.
            if (key == "game" && before.Outputs.Any(x => x.Id == settings.Work.OutputId)) audio.SetMute(settings.Work.OutputId!, true);
            for (int role = 0; role < 3; role++)
            {
                audio.SetDefault(profile.OutputId, false, role);
                if (profile.InputId != null) audio.SetDefault(profile.InputId, true, role);
            }
            audio.SetMute(profile.OutputId, false);
            settings.ActiveScene = key;
            userOverride = false;
        }
        catch (Exception switchError)
        {
            var failures = new List<string>();
            for (int role = 0; role < 3; role++)
            {
                try { if (before.OutputDefaults[role] != "") audio.SetDefault(before.OutputDefaults[role], false, role); }
                catch (Exception e) { failures.Add(e.Message); }
                try { if (before.InputDefaults[role] != "") audio.SetDefault(before.InputDefaults[role], true, role); }
                catch (Exception e) { failures.Add(e.Message); }
            }
            foreach (var d in before.Outputs)
                try { audio.SetMute(d.Id, d.Muted); } catch (Exception e) { failures.Add(e.Message); }
            throw new InvalidOperationException(failures.Count == 0 ? "切换失败，已恢复原设备。" : "切换未完成，部分设备恢复失败，请检查连接。", switchError);
        }
    }
}
