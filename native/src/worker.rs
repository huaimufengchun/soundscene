use crate::{
    audio::{Audio, DEVICES, POLL_INTERVAL, SESSIONS, Wake},
    desktop::StartupEntry,
    model::{Backend, Config, Res, Rules, Snapshot},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const UPDATED: u32 = WM_APP + 1;
pub const FINISHED: u32 = WM_APP + 2;
#[derive(Default, Clone)]
pub struct View {
    pub state: Snapshot,
    pub config: Config,
    pub quiet: bool,
    pub ready: bool,
    pub error: String,
    pub saved: Option<(u64, Result<(), String>)>,
}
pub struct DeviceChoices {
    pub work_output: Option<String>,
    pub work_input: Option<String>,
    pub game_output: Option<String>,
    pub game_input: Option<String>,
}
pub struct SettingsChange {
    pub devices: Option<DeviceChoices>,
    pub native_speaker: Option<bool>,
    pub startup: Option<bool>,
}
impl SettingsChange {
    pub fn save(self, config: &mut Config, dir: &Path, startup: &StartupEntry) -> Res<()> {
        if self.devices.is_none() && self.native_speaker.is_none() {
            startup.apply(self.startup)?;
            return Ok(());
        }
        let mut next = config.clone();
        if let Some(devices) = self.devices {
            if devices.work_output.is_none()
                || devices.game_output.is_none()
                || devices.work_output == devices.game_output
            {
                return Err("请选择两个不同的输出设备。".into());
            }
            next.work.output_id = devices.work_output;
            next.work.input_id = devices.work_input;
            next.game.output_id = devices.game_output;
            next.game.input_id = devices.game_input;
        }
        if let Some(on) = self.native_speaker {
            next.native_speaker = on;
        }
        let previous = startup.apply(self.startup)?;
        if let Err(e) = next.save(dir) {
            startup.apply(previous)?;
            return Err(e);
        }
        *config = next;
        Ok(())
    }
}
pub enum Command {
    Refresh,
    Scene(bool),
    Mute(String),
    Volume(String, u8),
    Quiet(bool),
    Save(u64, SettingsChange),
    Quit,
}
pub struct Worker {
    tx: mpsc::Sender<Command>,
    join: Option<thread::JoinHandle<()>>,
    pub view: Arc<Mutex<View>>,
}
impl Worker {
    pub fn start(hwnd: usize, dir: PathBuf, config: Config, preview: bool) -> Self {
        let view = Arc::new(Mutex::new(View {
            config: config.clone(),
            ..Default::default()
        }));
        let (tx, rx) = mpsc::channel();
        let shared = view.clone();
        let join = thread::spawn(move || {
            if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() } {
                shared.lock().unwrap().error = e.to_string();
                crate::log(&e.to_string());
                post(hwnd, FINISHED);
                return;
            }
            run(hwnd, Rules::new(dir, config), preview, &shared, rx);
            unsafe {
                CoUninitialize();
            }
        });
        Self {
            tx,
            join: Some(join),
            view,
        }
    }
    pub fn send(&self, cmd: Command) {
        if self.tx.send(cmd).is_ok()
            && let Some(t) = &self.join
        {
            t.thread().unpark();
        }
    }
    pub fn join(&mut self) {
        self.send(Command::Quit);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
fn post(hwnd: usize, msg: u32) {
    unsafe {
        PostMessageW(hwnd as _, msg, 0, 0);
    }
}
fn run(
    hwnd: usize,
    mut rules: Rules,
    preview: bool,
    shared: &Mutex<View>,
    rx: mpsc::Receiver<Command>,
) {
    let wake = Wake::new();
    let mut audio: Option<Audio> = None;
    let mut recovery_loaded = preview;
    let mut rescan = Instant::now();
    let mut action_error = String::new();
    let mut saved = None;
    loop {
        let commands: Vec<_> = rx.try_iter().collect();
        if commands.iter().any(|c| matches!(c, Command::Quit)) {
            if !preview
                && let Some(a) = &audio
                && let Err(e) = rules.finish(a)
            {
                crate::log(&format!("退出时恢复：{e}"));
            }
            post(hwnd, FINISHED);
            return;
        }
        let now = Instant::now();
        let flags = wake.take();
        let mut result = (|| -> Res<Snapshot> {
            if audio.is_none() {
                audio = Some(Audio::new(wake.clone())?);
                rescan = now + Duration::from_secs(60);
            }
            let a = audio.as_mut().unwrap();
            if flags & DEVICES != 0 || now >= rescan {
                a.rebuild()?;
                rescan = now + Duration::from_secs(60);
            } else {
                a.refresh_sessions(now, flags & SESSIONS != 0)?;
            }
            if !recovery_loaded {
                rules.load_recovery()?;
                recovery_loaded = true;
            }
            let state = a.read()?;
            if !preview
                && (rules.config.work.output_id.is_none() || rules.config.game.output_id.is_none())
            {
                let mut cfg = rules.config.clone();
                let mut changed = false;
                for (profile, brand) in [(&mut cfg.work, "EDIFIER"), (&mut cfg.game, "HYPERX")] {
                    if profile.output_id.is_none()
                        && let Some(d) = state
                            .devices
                            .iter()
                            .find(|d| !d.input && d.name.to_uppercase().contains(brand))
                    {
                        profile.output_id = Some(d.id.clone());
                        changed = true;
                    }
                }
                if changed {
                    cfg.save(&rules.dir)?;
                    rules.config = cfg;
                }
            }
            Ok(state)
        })();
        let mut quiet_error = None;
        if !preview {
            if let (Some(a), Ok(state)) = (&audio, &mut result)
                && let Err(e) = rules.restore_available(a, state)
            {
                quiet_error = Some(e.to_string());
            }
            for command in commands {
                if let Command::Save(id, change) = command {
                    let outcome = change
                        .save(&mut rules.config, &rules.dir, &crate::desktop::STARTUP)
                        .map_err(|e| e.to_string());
                    action_error = outcome.as_ref().err().cloned().unwrap_or_default();
                    saved = Some((id, outcome));
                    continue;
                }
                let (Some(a), Ok(state)) = (&audio, &mut result) else {
                    continue;
                };
                if matches!(command, Command::Refresh) {
                    continue;
                }
                let op = (|| -> Res<()> {
                    match command {
                        Command::Scene(game) => rules.apply(a, state, game)?,
                        Command::Mute(id) => rules.manual_mute(a, &id, !a.mute(&id)?)?,
                        Command::Volume(id, v) => a.set_volume(&id, f32::from(v) / 100.0)?,
                        Command::Quiet(value) => {
                            let mut cfg = rules.config.clone();
                            cfg.auto_quiet = value;
                            cfg.save(&rules.dir)?;
                            rules.config = cfg;
                            if !value {
                                rules.release(a, state)?;
                            }
                        }
                        Command::Refresh | Command::Save(..) | Command::Quit => unreachable!(),
                    }
                    Ok(())
                })();
                action_error = op.err().map(|e| e.to_string()).unwrap_or_default();
                result = a.read();
            }
            if let (Some(a), Ok(state)) = (&audio, &mut result)
                && let Err(e) = rules.observe(a, state, now)
            {
                quiet_error = Some(e.to_string());
            }
        }
        let failed = result.is_err();
        {
            let mut view = shared.lock().unwrap();
            match result {
                Ok(state) => {
                    view.state = state;
                    view.ready = true;
                    view.error = quiet_error.as_ref().unwrap_or(&action_error).clone();
                }
                Err(e) => {
                    view.ready = false;
                    view.error = format!("音频暂时不可用：{e}");
                }
            }
            view.config = rules.config.clone();
            view.quiet = rules.quiet();
            view.saved.clone_from(&saved);
        }
        post(hwnd, UPDATED);
        let sleep = if failed {
            rescan = Instant::now();
            Duration::from_secs(2)
        } else {
            let a = audio.as_ref().unwrap();
            let mut until = a.next_session_scan().unwrap_or(rescan).min(rescan);
            if let Some(deadline) = rules.deadline() {
                until = until.min(deadline);
            }
            let mut interval = until.saturating_duration_since(Instant::now());
            if !a.reliable {
                interval = interval.min(POLL_INTERVAL);
            }
            if quiet_error.is_some() {
                interval = interval.min(Duration::from_secs(2));
            }
            interval
        };
        thread::park_timeout(sleep);
    }
}
