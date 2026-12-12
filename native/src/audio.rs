use crate::model::{Backend, Device, Res, Snapshot, wide};
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{ERROR_NOT_FOUND, PROPERTYKEY},
        Media::Audio::{
            Endpoints::{
                IAudioEndpointVolume, IAudioEndpointVolumeCallback,
                IAudioEndpointVolumeCallback_Impl,
            },
            *,
        },
        System::Com::{
            CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
            StructuredStorage::PropVariantToStringAlloc,
        },
    },
    core::{
        BOOL, ComObject, GUID, HRESULT, Interface, PCWSTR, PWSTR, Ref, Result as WinResult,
        implement,
    },
};

pub const STATE: u8 = 1;
pub const SESSIONS: u8 = 2;
pub const DEVICES: u8 = 4;
pub const POLL_INTERVAL: Duration = Duration::from_millis(400);
#[derive(Clone)]
pub struct Wake {
    dirty: Arc<AtomicU8>,
    thread: thread::Thread,
}
impl Wake {
    pub fn new() -> Self {
        Self {
            dirty: Arc::new(AtomicU8::new(0)),
            thread: thread::current(),
        }
    }
    fn mark(&self, flag: u8) -> WinResult<()> {
        self.dirty.fetch_or(flag, Ordering::Release);
        self.thread.unpark();
        Ok(())
    }
    pub fn take(&self) -> u8 {
        self.dirty.swap(0, Ordering::AcqRel)
    }
}
#[implement(
    IMMNotificationClient,
    IAudioEndpointVolumeCallback,
    IAudioSessionNotification,
    IAudioSessionEvents
)]
struct Changed(Wake);
impl IMMNotificationClient_Impl for Changed_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> WinResult<()> {
        self.0.mark(DEVICES)
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> WinResult<()> {
        self.0.mark(DEVICES)
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> WinResult<()> {
        self.0.mark(DEVICES)
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> WinResult<()> {
        self.0.mark(STATE)
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> WinResult<()> {
        if key.fmtid == PKEY_Device_FriendlyName.fmtid && key.pid == PKEY_Device_FriendlyName.pid {
            self.0.mark(DEVICES)
        } else {
            Ok(())
        }
    }
}
impl IAudioEndpointVolumeCallback_Impl for Changed_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> WinResult<()> {
        self.0.mark(STATE)
    }
}
impl IAudioSessionNotification_Impl for Changed_Impl {
    fn OnSessionCreated(&self, _: Ref<'_, IAudioSessionControl>) -> WinResult<()> {
        self.0.mark(SESSIONS)
    }
}
impl IAudioSessionEvents_Impl for Changed_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> WinResult<()> {
        self.0.mark(STATE)
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> WinResult<()> {
        self.0.mark(SESSIONS)
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> WinResult<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> WinResult<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> WinResult<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> WinResult<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> WinResult<()> {
        Ok(())
    }
}

struct Callbacks {
    device: IMMNotificationClient,
    volume: IAudioEndpointVolumeCallback,
    created: IAudioSessionNotification,
    session: IAudioSessionEvents,
}
#[derive(Default)]
struct Registrations(Vec<Box<dyn FnOnce()>>);
impl Drop for Registrations {
    fn drop(&mut self) {
        for unregister in self.0.drain(..).rev() {
            unregister();
        }
    }
}
struct SessionSchedule {
    interval: Duration,
    next: Instant,
}
impl SessionSchedule {
    fn new(created_notifications: bool, now: Instant) -> Self {
        Self {
            interval: if created_notifications {
                Duration::from_secs(10)
            } else {
                POLL_INTERVAL
            },
            next: now,
        }
    }
    fn due(&mut self, now: Instant, notified: bool) -> bool {
        if !notified && now < self.next {
            return false;
        }
        self.next = now + self.interval;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inputs_missing_creation_notifications_scan_at_the_poll_interval() {
        let start = Instant::now();
        let mut healthy = SessionSchedule::new(true, start);
        let mut fallback = SessionSchedule::new(false, start);
        assert!(healthy.due(start, false) && fallback.due(start, false));
        for ms in [100, 200, 399] {
            let t = start + Duration::from_millis(ms);
            assert!(!healthy.due(t, false) && !fallback.due(t, false));
        }
        for n in 1..25 {
            let t = start + POLL_INTERVAL * n;
            assert!(!healthy.due(t, false));
            assert!(fallback.due(t, false));
        }
        let ten_seconds = start + Duration::from_secs(10);
        assert!(healthy.due(ten_seconds, false) && fallback.due(ten_seconds, false));
        assert!(healthy.due(ten_seconds + Duration::from_millis(5), true));
    }
}
struct CaptureSessions {
    manager: IAudioSessionManager2,
    schedule: SessionSchedule,
    controls: Vec<IAudioSessionControl>,
    notifications: Registrations,
}
struct Endpoint {
    id: String,
    name: String,
    input: bool,
    volume: IAudioEndpointVolume,
    capture: Option<CaptureSessions>,
    _notifications: Registrations,
}

fn owned_string(value: PWSTR) -> String {
    let text = unsafe { String::from_utf16_lossy(value.as_wide()) };
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    text
}
pub struct Audio {
    enumerator: IMMDeviceEnumerator,
    endpoints: Vec<Endpoint>,
    callbacks: Callbacks,
    _device_notifications: Registrations,
    pub reliable: bool,
}
impl Audio {
    pub fn new(wake: Wake) -> Res<Self> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let callback = ComObject::new(Changed(wake));
            let callbacks = Callbacks {
                device: callback.to_interface(),
                volume: callback.to_interface(),
                created: callback.to_interface(),
                session: callback.to_interface(),
            };
            let mut guards = Registrations::default();
            let listener = callbacks.device.clone();
            let source = e.clone();
            source.RegisterEndpointNotificationCallback(&listener)?;
            guards.0.push(Box::new(move || {
                if source
                    .UnregisterEndpointNotificationCallback(&listener)
                    .is_err()
                {
                    std::mem::forget(listener);
                }
            }));
            let mut audio = Self {
                enumerator: e,
                endpoints: Vec::new(),
                callbacks,
                _device_notifications: guards,
                reliable: true,
            };
            audio.rebuild()?;
            Ok(audio)
        }
    }
    pub fn rebuild(&mut self) -> Res<()> {
        // Drop registrations on the previous handles before subscribing the same client again.
        self.endpoints.clear();
        let mut endpoints = Vec::new();
        self.reliable = true;
        unsafe {
            for (input, flow) in [(false, eRender), (true, eCapture)] {
                let devices = self
                    .enumerator
                    .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
                for n in 0..devices.GetCount()? {
                    let device = devices.Item(n)?;
                    let id = owned_string(device.GetId()?);
                    let name = device
                        .OpenPropertyStore(STGM_READ)
                        .and_then(|p| p.GetValue(&PKEY_Device_FriendlyName))
                        .and_then(|v| PropVariantToStringAlloc(&v))
                        .map(owned_string)
                        .unwrap_or_else(|_| id.clone());
                    let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                    let mut registrations = Registrations::default();
                    let source = volume.clone();
                    let cb = self.callbacks.volume.clone();
                    if source.RegisterControlChangeNotify(&cb).is_ok() {
                        registrations.0.push(Box::new(move || {
                            let _ = source.UnregisterControlChangeNotify(&cb);
                        }));
                    } else {
                        self.reliable = false;
                    }
                    let capture = if input {
                        let m: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                        let source = m.clone();
                        let cb = self.callbacks.created.clone();
                        let subscribed = source.RegisterSessionNotification(&cb).is_ok();
                        if subscribed {
                            registrations.0.push(Box::new(move || {
                                let _ = source.UnregisterSessionNotification(&cb);
                            }));
                        } else {
                            self.reliable = false;
                        }
                        Some(CaptureSessions {
                            manager: m,
                            schedule: SessionSchedule::new(subscribed, Instant::now()),
                            controls: Vec::new(),
                            notifications: Registrations::default(),
                        })
                    } else {
                        None
                    };
                    endpoints.push(Endpoint {
                        id,
                        name,
                        input,
                        volume,
                        capture,
                        _notifications: registrations,
                    });
                }
            }
        }
        self.endpoints = endpoints;
        self.refresh_sessions(Instant::now(), true)
    }
    pub fn next_session_scan(&self) -> Option<Instant> {
        self.endpoints
            .iter()
            .filter_map(|d| d.capture.as_ref().map(|c| c.schedule.next))
            .min()
    }
    pub fn refresh_sessions(&mut self, now: Instant, notified: bool) -> Res<()> {
        for capture in self.endpoints.iter_mut().filter_map(|d| d.capture.as_mut()) {
            if !capture.schedule.due(now, notified) {
                continue;
            }
            // Release previous registrations before re-registering the same client on existing sessions.
            capture.notifications = Registrations::default();
            let mut sessions = Vec::new();
            unsafe {
                let list = capture.manager.GetSessionEnumerator()?;
                for i in 0..list.GetCount()? {
                    let session = list.GetSession(i)?;
                    let source = session.clone();
                    let cb = self.callbacks.session.clone();
                    if source.RegisterAudioSessionNotification(&cb).is_ok() {
                        capture.notifications.0.push(Box::new(move || {
                            let _ = source.UnregisterAudioSessionNotification(&cb);
                        }));
                    } else {
                        self.reliable = false;
                    }
                    sessions.push(session);
                }
            }
            capture.controls = sessions;
        }
        Ok(())
    }
    fn defaults(&self, flow: EDataFlow) -> Res<[Option<String>; 3]> {
        let mut ids = Default::default();
        let list: &mut [Option<String>; 3] = &mut ids;
        for (role, slot) in list.iter_mut().enumerate() {
            unsafe {
                match self
                    .enumerator
                    .GetDefaultAudioEndpoint(flow, ERole(role as i32))
                {
                    Ok(d) => *slot = Some(owned_string(d.GetId()?)),
                    Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(ids)
    }
    fn volume(&self, id: &str) -> Res<IAudioEndpointVolume> {
        if let Some(d) = self.endpoints.iter().find(|d| d.id == id) {
            return Ok(d.volume.clone());
        }
        unsafe {
            Ok(self
                .enumerator
                .GetDevice(PCWSTR(wide(id).as_ptr()))?
                .Activate(CLSCTX_ALL, None)?)
        }
    }
    pub fn set_volume(&self, id: &str, volume: f32) -> Res<()> {
        unsafe {
            self.volume(id)?
                .SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), std::ptr::null())?;
        }
        Ok(())
    }
}
impl Backend for Audio {
    fn read(&self) -> Res<Snapshot> {
        let mut state = Snapshot {
            outputs: self.defaults(eRender)?,
            inputs: self.defaults(eCapture)?,
            ..Default::default()
        };
        unsafe {
            for d in &self.endpoints {
                state.devices.push(Device {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    input: d.input,
                    muted: d.volume.GetMute()?.as_bool(),
                    volume: d.volume.GetMasterVolumeLevelScalar()?,
                });
                let Some(capture) = &d.capture else { continue };
                for s in &capture.controls {
                    if s.GetState()? == AudioSessionStateActive {
                        let pid = s.cast::<IAudioSessionControl2>()?.GetProcessId()?;
                        if !state.recording.contains(&pid) {
                            state.recording.push(pid);
                        }
                    }
                }
            }
        }
        Ok(state)
    }
    fn mute(&self, id: &str) -> Res<bool> {
        unsafe { Ok(self.volume(id)?.GetMute()?.as_bool()) }
    }
    fn set_mute(&self, id: &str, muted: bool) -> Res<()> {
        unsafe {
            self.volume(id)?.SetMute(muted, std::ptr::null())?;
        }
        Ok(())
    }
    fn set_default(&self, id: &str, input: bool, role: usize) -> Res<()> {
        if !self
            .endpoints
            .iter()
            .any(|d| d.id == id && d.input == input)
        {
            return Err("音频设备已断开。".into());
        }
        let policy: IPolicyConfig = unsafe {
            CoCreateInstance(
                &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
                None,
                CLSCTX_ALL,
            )?
        };
        unsafe {
            (policy.vtable().set_default)(
                policy.as_raw(),
                PCWSTR(wide(id).as_ptr()),
                ERole(role as i32),
            )
            .ok()?;
        }
        Ok(())
    }
}
// Same IPolicyConfig interface used by the original SoundScene; SetDefaultEndpoint follows ten methods.
windows_core::imp::define_interface!(
    IPolicyConfig,
    PolicyVtable,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
#[repr(C)]
pub struct PolicyVtable {
    base: windows_core::IUnknown_Vtbl,
    preceding_methods: [usize; 10],
    set_default: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
}
