using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Runtime.InteropServices;
using NAudio.CoreAudioApi;
using NAudio.CoreAudioApi.Interfaces;

namespace SoundScene;

public interface IAudioBackend
{
    AudioState Read();
    void SetDefault(string id, bool input, int role);
    void SetMute(string id, bool muted);
    bool GetMute(string id);
    void SetVolume(string id, float volume);
}

public sealed class AudioEngine : IAudioBackend, IDisposable
{
    private MMDeviceEnumerator? enumerator;
    private readonly Dictionary<string, DeviceConnection> connections = new();
    private long lastDeviceScan;
    private sealed class DeviceConnection : IDisposable
    {
        public MMDevice Device { get; }
        public string Id { get; }
        public string Name { get; }
        public bool Input { get; }
        public volatile bool SessionsDirty;
        public long LastSessionRefresh;
        public DeviceConnection(MMDevice device)
        {
            Device = device; Id = device.ID; Name = device.FriendlyName;
            Input = device.DataFlow == DataFlow.Capture;
            if (Input) device.AudioSessionManager.OnSessionCreated += (_, _) => SessionsDirty = true;
            LastSessionRefresh = Environment.TickCount64;
        }
        public void Dispose() => Device.Dispose();
    }
    private void EnsureDevices()
    {
        enumerator ??= new MMDeviceEnumerator();
        if (connections.Count > 0 && Environment.TickCount64 - lastDeviceScan < 2000) return;
        var seen = new HashSet<string>();
        foreach (var d in enumerator.EnumerateAudioEndPoints(DataFlow.All, DeviceState.Active))
        {
            string id = d.ID;
            seen.Add(id);
            if (connections.ContainsKey(id)) d.Dispose();
            else connections[id] = new DeviceConnection(d);
        }
        foreach (string id in connections.Keys.Where(x => !seen.Contains(x)).ToArray())
        { connections[id].Dispose(); connections.Remove(id); }
        lastDeviceScan = Environment.TickCount64;
    }
    public AudioState Read()
    {
        EnsureDevices();
        var outputs = new List<AudioDevice>();
        var inputs = new List<AudioDevice>();
        var recording = new Dictionary<int, CaptureApp>();
        string[] GetDefaults(DataFlow flow) => Enumerable.Range(0, 3).Select(r =>
        {
            try { using var d = enumerator!.GetDefaultAudioEndpoint(flow, (Role)r); return d.ID; }
            catch (COMException) { return ""; }
        }).ToArray();
        var outputDefaults = GetDefaults(DataFlow.Render);
        var inputDefaults = GetDefaults(DataFlow.Capture);
        foreach (var connection in connections.Values)
        {
                var device = connection.Device;
                bool input = connection.Input;
                var info = new AudioDevice(connection.Id, connection.Name, input,
                    connection.Id == (input ? inputDefaults : outputDefaults)[1],
                    device.AudioEndpointVolume.Mute, device.AudioEndpointVolume.MasterVolumeLevelScalar);
                (input ? inputs : outputs).Add(info);
                if (!input) continue;
                // Reading capture sessions never opens or records the microphone.
                if (connection.SessionsDirty || Environment.TickCount64 - connection.LastSessionRefresh > 5000)
                {
                    connection.SessionsDirty = false;
                    device.AudioSessionManager.RefreshSessions();
                    connection.LastSessionRefresh = Environment.TickCount64;
                }
                var sessions = device.AudioSessionManager.Sessions;
                for (int i = 0; i < sessions.Count; i++)
                {
                    using var session = sessions[i];
                    if (session.State != AudioSessionState.AudioSessionStateActive) continue;
                    int pid = (int)session.GetProcessID;
                    string name = "录音应用";
                    try { using var process = Process.GetProcessById(pid); name = process.ProcessName; }
                    catch (ArgumentException) { continue; }
                    recording[pid] = new(pid, name);
                }
        }
        return new(outputs, inputs, recording.Values.ToList(), outputDefaults, inputDefaults);
    }

    public void SetMute(string id, bool muted)
    {
        if (connections.TryGetValue(id, out var cached)) { cached.Device.AudioEndpointVolume.Mute = muted; return; }
        using var e = new MMDeviceEnumerator();
        using var d = e.GetDevice(id);
        d.AudioEndpointVolume.Mute = muted;
    }
    public bool GetMute(string id)
    {
        if (connections.TryGetValue(id, out var cached)) return cached.Device.AudioEndpointVolume.Mute;
        using var e = new MMDeviceEnumerator();
        using var d = e.GetDevice(id);
        return d.AudioEndpointVolume.Mute;
    }
    public void SetVolume(string id, float volume)
    {
        if (connections.TryGetValue(id, out var cached)) { cached.Device.AudioEndpointVolume.MasterVolumeLevelScalar = Math.Clamp(volume, 0, 1); return; }
        using var e = new MMDeviceEnumerator();
        using var d = e.GetDevice(id);
        d.AudioEndpointVolume.MasterVolumeLevelScalar = Math.Clamp(volume, 0, 1);
    }
    public void Dispose()
    {
        foreach (var d in connections.Values) d.Dispose();
        connections.Clear();
        enumerator?.Dispose();
        enumerator = null;
    }
    public void SetDefault(string id, bool input, int role)
    {
        using var e = new MMDeviceEnumerator();
        using var device = e.GetDevice(id);
        if (device.State != DeviceState.Active || (device.DataFlow == DataFlow.Capture) != input)
            throw new InvalidOperationException("设备当前不可用，请检查连接。");
        var policy = (IPolicyConfig)new PolicyConfigClient();
        try { Marshal.ThrowExceptionForHR(policy.SetDefaultEndpoint(id, role)); }
        finally { Marshal.ReleaseComObject(policy); }
    }

    // Windows has no public API for setting the default endpoint. This established
    // PolicyConfig COM interface is isolated here and every HRESULT is checked.
    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")]
    private class PolicyConfigClient { }
    [ComImport, Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPolicyConfig
    {
        [PreserveSig] int GetMixFormat(string id, out IntPtr format);
        [PreserveSig] int GetDeviceFormat(string id, int defaults, out IntPtr format);
        [PreserveSig] int ResetDeviceFormat(string id);
        [PreserveSig] int SetDeviceFormat(string id, IntPtr endpoint, IntPtr mix);
        [PreserveSig] int GetProcessingPeriod(string id, int defaults, IntPtr period, IntPtr min);
        [PreserveSig] int SetProcessingPeriod(string id, IntPtr period);
        [PreserveSig] int GetShareMode(string id, IntPtr mode);
        [PreserveSig] int SetShareMode(string id, IntPtr mode);
        [PreserveSig] int GetPropertyValue(string id, IntPtr key, IntPtr value);
        [PreserveSig] int SetPropertyValue(string id, IntPtr key, IntPtr value);
        [PreserveSig] int SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string id, int role);
        [PreserveSig] int SetEndpointVisibility(string id, int visible);
    }
}
