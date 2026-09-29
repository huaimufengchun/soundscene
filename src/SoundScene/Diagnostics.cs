using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using NAudio.CoreAudioApi;

namespace SoundScene;

public static class Diagnostics
{
    public static void Run(string command, string file)
    {
        object result = command switch
        {
            "--diagnose" => new { Audio = new AudioEngine().Read(), SpeakerTargets = TaskbarBridge.FindSpeakers(), Tray = TaskbarBridge.InspectTray() },
            "--self-test" => SelfTest(),
            "--test-audio" => HardwareTest(),
            "--benchmark" => Benchmark(),
            _ => throw new ArgumentException("Unknown diagnostic: " + command)
        };
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        File.WriteAllText(file, JsonSerializer.Serialize(result, Settings.Json));
    }
    private static object Benchmark()
    {
        using var audio = new AudioEngine();
        var process = System.Diagnostics.Process.GetCurrentProcess();
        var clock = System.Diagnostics.Stopwatch.StartNew();
        var cpu = process.TotalProcessorTime;
        for (int i = 0; i < 10; i++) audio.Read();
        var audioResult = new { WallMs = clock.ElapsedMilliseconds, CpuMs = (process.TotalProcessorTime - cpu).TotalMilliseconds };
        clock.Restart(); cpu = process.TotalProcessorTime;
        for (int i = 0; i < 3; i++) TaskbarBridge.FindSpeakers();
        return new { Audio10 = audioResult, Shell3 = new { WallMs = clock.ElapsedMilliseconds, CpuMs = (process.TotalProcessorTime - cpu).TotalMilliseconds } };
    }
    private static void Check(bool passed, string description)
    {
        if (!passed) throw new InvalidOperationException("FAIL: " + description);
    }
    public static object SelfTest()
    {
        var passed = new List<string>();
        string temp = Path.Combine(Path.GetTempPath(), "SoundScene-tests-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        void Test(string name, Action<FakeAudio, Settings, SceneController> test)
        {
            var audio = new FakeAudio();
            var config = new Settings { Work = new() { OutputId = "speaker", Name = "工作" }, Game = new() { OutputId = "headset", Name = "游戏" } };
            var controller = new SceneController(audio, config, Path.Combine(temp, passed.Count + ".json"));
            test(audio, config, controller);
            passed.Add(name);
        }
        Test("game selects all output roles and mutes speaker without changing mic", (a, s, c) =>
        {
            c.Apply("game");
            Check(a.Defaults.All(x => x == "headset") && a.Mutes["speaker"] && !a.Mutes["headset"] && a.InputDefaults.All(x => x == "mic"), "game switch");
        });
        Test("work restores speaker output", (a, s, c) => { c.Apply("game"); c.Apply("work"); Check(a.Defaults.All(x => x == "speaker") && !a.Mutes["speaker"], "work switch"); });
        Test("missing output makes no changes", (a, s, c) =>
        {
            s.Game.OutputId = "missing";
            try { c.Apply("game"); throw new Exception("did not reject"); } catch (InvalidOperationException) { }
            Check(a.Writes == 0, "unavailable output preflight");
        });
        Test("missing selected microphone makes no changes", (a, s, c) =>
        {
            s.Game.InputId = "missing";
            try { c.Apply("game"); throw new Exception("did not reject"); } catch (InvalidOperationException) { }
            Check(a.Writes == 0, "unavailable input preflight");
        });
        Test("partial default switch rolls back all roles and mutes", (a, s, c) =>
        {
            a.FailAtRole = 1;
            try { c.Apply("game"); throw new Exception("did not reject"); } catch (InvalidOperationException) { }
            Check(a.Defaults.All(x => x == "speaker") && !a.Mutes["speaker"] && a.Mutes["headset"], "transaction rollback");
        });
        Test("recording mutes speaker, waits through pauses, restores original level", (a, s, c) =>
        {
            var now = DateTimeOffset.UtcNow;
            a.Recording = true; c.Observe(a.Read(), now);
            Check(a.Mutes["speaker"] && c.Quiet, "start quiet");
            a.Recording = false; c.Observe(a.Read(), now.AddMilliseconds(50));
            c.Observe(a.Read(), now.AddMilliseconds(500)); Check(c.Quiet, "release debounce");
            c.Observe(a.Read(), now.AddSeconds(2)); Check(!a.Mutes["speaker"] && !c.Quiet && a.Volume == 0.42f, "restore");
        });
        Test("originally muted speaker stays muted", (a, s, c) =>
        {
            a.Mutes["speaker"] = true; a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow); c.Release(); Check(a.Mutes["speaker"], "preserve mute");
        });
        Test("game recording never mutes headset", (a, s, c) =>
        {
            c.Apply("game"); a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow); Check(!a.Mutes["headset"] && !c.Quiet, "game exception");
        });
        Test("disabling auto quiet restores immediately", (a, s, c) =>
        {
            a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow); s.AutoQuiet = false; c.Observe(a.Read(), DateTimeOffset.UtcNow); Check(!a.Mutes["speaker"] && !c.Quiet, "disable");
        });
        Test("manual unmute wins for the current recording", (a, s, c) =>
        {
            a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow); c.ManualMute("speaker", false); c.Observe(a.Read(), DateTimeOffset.UtcNow); Check(!a.Mutes["speaker"] && !c.Quiet, "manual override");
        });
        Test("crash recovery restores an owned mute", (a, s, c) =>
        {
            string path = Path.Combine(temp, "recovery.json");
            var first = new SceneController(a, s, path); a.Recording = true; first.Observe(a.Read(), DateTimeOffset.UtcNow);
            var restarted = new SceneController(a, s, path); restarted.Recover(); Check(!a.Mutes["speaker"] && !File.Exists(path), "recovery");
        });
        Test("external unmute is respected and clears quiet status", (a, s, c) =>
        {
            a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow);
            a.Mutes["speaker"] = false; c.Observe(a.Read(), DateTimeOffset.UtcNow);
            Check(!a.Mutes["speaker"] && !c.Quiet, "external manual override");
        });
        Test("changing output releases the work mute", (a, s, c) =>
        {
            a.Recording = true; c.Observe(a.Read(), DateTimeOffset.UtcNow); a.Defaults = ["headset", "headset", "headset"]; c.Observe(a.Read(), DateTimeOffset.UtcNow); Check(!a.Mutes["speaker"] && !c.Quiet, "external output switch");
        });
        foreach (string path in Directory.GetFiles(temp)) File.Delete(path);
        Directory.Delete(temp);
        return new { Passed = passed.Count, Tests = passed };
    }
    private static object HardwareTest()
    {
        using var audio = new AudioEngine();
        var original = audio.Read();
        var speaker = original.Outputs.Single(x => x.Name.Contains("EDIFIER"));
        var headset = original.Outputs.Single(x => x.Name.Contains("HyperX"));
        var config = new Settings { Work = new() { OutputId = speaker.Id }, Game = new() { OutputId = headset.Id } };
        var controller = new SceneController(audio, config, Path.Combine(Path.GetTempPath(), "SoundScene-hardware-quiet.json"));
        var passed = new List<string>();
        try
        {
            controller.Apply("game");
            var game = audio.Read();
            Check(game.OutputDefaults.All(x => x == headset.Id) && game.Outputs.Single(x => x.Id == speaker.Id).Muted && !game.Outputs.Single(x => x.Id == headset.Id).Muted, "real game outputs");
            Check(game.InputDefaults.SequenceEqual(original.InputDefaults), "microphone unchanged");
            passed.Add("HyperX becomes default for all three roles; EDIFIER muted; mic unchanged");
            controller.Apply("work");
            var work = audio.Read();
            Check(work.OutputDefaults.All(x => x == speaker.Id) && !work.Outputs.Single(x => x.Id == speaker.Id).Muted, "real work output");
            passed.Add("EDIFIER restored for all output roles");
            if (original.Recording.Count == 0)
            {
                // Samples are deliberately discarded and never written to disk.
                using var capture = new WasapiCapture();
                capture.DataAvailable += (_, _) => { };
                capture.StartRecording();
                AudioState active = audio.Read();
                for (int attempt = 0; attempt < 12 && active.Recording.Count == 0; attempt++) { Thread.Sleep(150); active = audio.Read(); }
                Check(active.Recording.Any(x => x.Pid == Environment.ProcessId), "real capture session detection");
                controller.Observe(active, DateTimeOffset.UtcNow);
                Check(audio.GetMute(speaker.Id) && controller.Quiet, "real recording mute");
                passed.Add("Live WASAPI capture detected and EDIFIER automatically muted (no recording saved)");
                capture.StopRecording();
                Thread.Sleep(350);
                var stopped = audio.Read();
                controller.Observe(stopped, DateTimeOffset.UtcNow);
                Thread.Sleep(1100);
                controller.Observe(audio.Read(), DateTimeOffset.UtcNow);
                Check(!audio.GetMute(speaker.Id) && !controller.Quiet, "real recording end restoration");
                passed.Add("Stopping capture restores EDIFIER mute state after debounce");
            }
            else passed.Add("Capture test skipped: another app is currently recording");
        }
        finally
        {
            var failures = new List<string>();
            try { controller.Release(); } catch (Exception ex) { failures.Add(ex.Message); }
            for (int role = 0; role < 3; role++)
            {
                try { if (original.OutputDefaults[role] != "") audio.SetDefault(original.OutputDefaults[role], false, role); } catch (Exception ex) { failures.Add(ex.Message); }
                try { if (original.InputDefaults[role] != "") audio.SetDefault(original.InputDefaults[role], true, role); } catch (Exception ex) { failures.Add(ex.Message); }
            }
            foreach (var device in original.Outputs)
                try { audio.SetMute(device.Id, device.Muted); } catch (Exception ex) { failures.Add(ex.Message); }
            if (failures.Count > 0) throw new InvalidOperationException("Hardware test restoration failed: " + string.Join("; ", failures));
        }
        var restored = audio.Read();
        Check(restored.OutputDefaults.SequenceEqual(original.OutputDefaults) && restored.InputDefaults.SequenceEqual(original.InputDefaults), "final original defaults");
        Check(original.Outputs.All(x => restored.Outputs.Any(y => y.Id == x.Id && y.Muted == x.Muted && Math.Abs(y.Volume - x.Volume) < 0.001)), "final mute and volume");
        passed.Add("All original defaults, mute states and volume levels restored");
        return new { Passed = passed.Count, Tests = passed, Restored = true };
    }
    private sealed class FakeAudio : IAudioBackend
    {
        public string[] Defaults = ["speaker", "speaker", "speaker"];
        public string[] InputDefaults = ["mic", "mic", "mic"];
        public Dictionary<string, bool> Mutes = new() { ["speaker"] = false, ["headset"] = true };
        public bool Recording;
        public float Volume = 0.42f;
        public int Writes, FailAtRole = -1;
        public AudioState Read() => new(
            Mutes.Select(x => new AudioDevice(x.Key, x.Key, false, x.Key == Defaults[1], x.Value, Volume)).ToList(),
            [new("mic", "mic", true, true, false, 1)], Recording ? [new(100, "Recorder")] : [], Defaults.ToArray(), InputDefaults.ToArray());
        public void SetDefault(string id, bool input, int role)
        {
            Writes++;
            if (FailAtRole == role) { FailAtRole = -1; throw new InvalidOperationException("Injected device failure"); }
            (input ? InputDefaults : Defaults)[role] = id;
        }
        public void SetMute(string id, bool muted) { Writes++; Mutes[id] = muted; }
        public bool GetMute(string id) => Mutes[id];
        public void SetVolume(string id, float volume) { Writes++; Volume = volume; }
    }
}
