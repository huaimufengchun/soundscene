use crate::{
    audio::{Audio, DEVICES, SESSIONS, Wake},
    model::{Backend, Config, Res, Rules, Snapshot},
};
use std::{
    path::PathBuf,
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
    pub saved: Option<(u64, bool)>,
}
pub enum Command {
    Refresh,
    Scene(bool),
    Mute(String),
    Volume(String, u8),
    Quiet(bool),
    Save(u64, Box<Config>, bool),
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
    let mut recovered = preview;
    let mut rescan = Instant::now();
    let mut refresh_sessions = Instant::now();
    let mut action_error = String::new();
    let mut saved = None;
    loop {
        let mut commands: Vec<_> = rx.try_iter().collect();
        if commands.iter().any(|c| matches!(c, Command::Quit)) {
            if !preview
                && let Some(a) = &audio
                && let Err(e) = rules.release(a)
            {
                crate::log(&format!("退出时恢复：{e}"));
            }
            post(hwnd, FINISHED);
            return;
        }
        let now = Instant::now();
        let flags = wake.take();
        let result = (|| -> Res<Snapshot> {
            if audio.is_none() {
                audio = Some(Audio::new(wake.clone())?);
                rescan = now + Duration::from_secs(60);
                refresh_sessions = now + Duration::from_secs(10);
            }
            let a = audio.as_mut().unwrap();
            if flags & DEVICES != 0 || now >= rescan {
                a.rebuild()?;
                rescan = now + Duration::from_secs(60);
                refresh_sessions = now + Duration::from_secs(10);
            } else if flags & SESSIONS != 0 || now >= refresh_sessions {
                a.refresh_sessions()?;
                refresh_sessions = now + Duration::from_secs(10);
            }
            if !recovered {
                rules.recover(a)?;
                recovered = true;
            }
            let mut state = a.read()?;
            if !preview {
                if rules.config.work.output_id.is_none() || rules.config.game.output_id.is_none() {
                    let mut cfg = rules.config.clone();
                    let mut changed = false;
                    for (profile, brand) in [(&mut cfg.work, "EDIFIER"), (&mut cfg.game, "HYPERX")]
                    {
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
                for command in commands.drain(..) {
                    if matches!(command, Command::Refresh) {
                        continue;
                    }
                    let save_id = if let Command::Save(id, _, _) = &command {
                        Some(*id)
                    } else {
                        None
                    };
                    let op = (|| -> Res<()> {
                        match command {
                            Command::Scene(game) => rules.apply(a, game)?,
                            Command::Mute(id) => rules.manual_mute(a, &id, !a.mute(&id)?)?,
                            Command::Volume(id, v) => a.set_volume(&id, f32::from(v) / 100.0)?,
                            Command::Quiet(value) => {
                                if !value {
                                    rules.release(a)?;
                                }
                                let mut cfg = rules.config.clone();
                                cfg.auto_quiet = value;
                                cfg.save(&rules.dir)?;
                                rules.config = cfg;
                            }
                            Command::Save(_, cfg, login) => {
                                if cfg.work.output_id.is_none()
                                    || cfg.game.output_id.is_none()
                                    || cfg.work.output_id == cfg.game.output_id
                                {
                                    return Err("请选择两个不同的输出设备。".into());
                                }
                                rules.release(a)?;
                                let was = crate::desktop::startup_enabled()?;
                                if was != login {
                                    crate::desktop::set_startup(login)?;
                                }
                                if let Err(e) = cfg.save(&rules.dir) {
                                    if was != login {
                                        crate::desktop::set_startup(was)?;
                                    }
                                    return Err(e);
                                }
                                rules.config = *cfg;
                            }
                            Command::Refresh | Command::Quit => (),
                        }
                        Ok(())
                    })();
                    if let Some(id) = save_id {
                        saved = Some((id, op.is_ok()));
                    }
                    action_error = op.err().map(|e| e.to_string()).unwrap_or_default();
                    state = a.read()?;
                }
                let was = rules.quiet();
                rules.observe(a, &state, now)?;
                if was != rules.quiet() {
                    state = a.read()?;
                }
            }
            Ok(state)
        })();
        let failed = result.is_err();
        {
            let mut view = shared.lock().unwrap();
            match result {
                Ok(state) => {
                    view.state = state;
                    view.ready = true;
                    view.error = action_error.clone();
                }
                Err(e) => {
                    view.ready = false;
                    view.error = format!("音频暂时不可用：{e}");
                    for c in &commands {
                        if let Command::Save(id, _, _) = c {
                            saved = Some((*id, false));
                        }
                    }
                }
            }
            view.config = rules.config.clone();
            view.quiet = rules.quiet();
            view.saved = saved;
        }
        post(hwnd, UPDATED);
        let sleep = if failed {
            rescan = Instant::now();
            Duration::from_secs(2)
        } else {
            let mut until = refresh_sessions.min(rescan);
            if let Some(deadline) = rules.deadline() {
                until = until.min(deadline);
            }
            let mut interval = until.saturating_duration_since(Instant::now());
            if !audio.as_ref().unwrap().reliable {
                interval = interval.min(Duration::from_millis(400));
            }
            interval
        };
        thread::park_timeout(sleep);
    }
}
