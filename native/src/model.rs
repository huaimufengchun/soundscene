use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub fn data_dir() -> Res<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("缺少本地应用数据目录")?)
            .join("SoundScene"),
    )
}
pub fn atomic_write<T: Serialize>(file: &Path, value: &T) -> Res<()> {
    fs::create_dir_all(file.parent().ok_or("配置路径无效")?)?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> Res<()> {
        let mut stream = fs::File::create(&temp)?;
        stream.write_all(&serde_json::to_vec_pretty(value)?)?;
        stream.sync_all()?;
        drop(stream);
        fs::rename(&temp, file)?;
        Ok(())
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Profile {
    pub name: String,
    pub output_id: Option<String>,
    pub input_id: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Config {
    pub work: Profile,
    pub game: Profile,
    pub auto_quiet: bool,
    pub native_speaker: bool,
    pub active_scene: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            work: Profile {
                name: "工作".into(),
                ..Default::default()
            },
            game: Profile {
                name: "游戏".into(),
                ..Default::default()
            },
            auto_quiet: true,
            native_speaker: true,
            active_scene: String::new(),
            extra: Default::default(),
        }
    }
}
impl Config {
    pub fn load(dir: &Path) -> Res<Self> {
        match fs::read(dir.join("settings.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(
                bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes),
            )?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, dir: &Path) -> Res<()> {
        atomic_write(&dir.join("settings.json"), self)
    }
    pub fn profile(&self, game: bool) -> &Profile {
        if game { &self.game } else { &self.work }
    }
}
#[derive(Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub input: bool,
    pub muted: bool,
    pub volume: f32,
}
#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    pub devices: Vec<Device>,
    pub outputs: [Option<String>; 3],
    pub inputs: [Option<String>; 3],
    pub recording: Vec<u32>,
}
impl Snapshot {
    pub fn device(&self, id: Option<&str>) -> Option<&Device> {
        self.devices.iter().find(|d| Some(d.id.as_str()) == id)
    }
    pub fn output(&self) -> Option<&Device> {
        self.device(self.outputs[1].as_deref())
    }
}
pub trait Backend {
    fn read(&self) -> Res<Snapshot>;
    fn mute(&self, id: &str) -> Res<bool>;
    fn set_mute(&self, id: &str, muted: bool) -> Res<()>;
    fn set_default(&self, id: &str, input: bool, role: usize) -> Res<()>;
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Lease {
    device_id: String,
    was_muted: bool,
}
pub struct Rules {
    pub config: Config,
    pub dir: PathBuf,
    lease: Option<Lease>,
    idle_since: Option<Instant>,
    overridden: bool,
}
impl Rules {
    pub fn new(dir: PathBuf, config: Config) -> Self {
        Self {
            config,
            dir,
            lease: None,
            idle_since: None,
            overridden: false,
        }
    }
    fn journal(&self) -> PathBuf {
        self.dir.join("quiet-recovery.json")
    }
    fn forget(&mut self) -> Res<()> {
        match fs::remove_file(self.journal()) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        self.lease = None;
        Ok(())
    }
    pub fn recover(&mut self, audio: &impl Backend) -> Res<()> {
        match fs::read(self.journal()) {
            Ok(bytes) => {
                self.lease = Some(serde_json::from_slice(
                    bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes),
                )?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        }
        self.release(audio)
    }
    pub fn quiet(&self) -> bool {
        self.lease.is_some()
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.idle_since.map(|t| t + Duration::from_millis(900))
    }
    pub fn release(&mut self, audio: &impl Backend) -> Res<()> {
        if let Some(lease) = &self.lease {
            if !lease.was_muted && audio.mute(&lease.device_id)? {
                audio.set_mute(&lease.device_id, false)?;
            }
            self.forget()?;
        }
        self.idle_since = None;
        Ok(())
    }
    pub fn observe(&mut self, audio: &impl Backend, state: &Snapshot, now: Instant) -> Res<()> {
        let work = self.config.work.output_id.as_deref();
        if !self.config.auto_quiet || work.is_none() || work != state.outputs[1].as_deref() {
            self.release(audio)?;
            self.overridden = false;
            return Ok(());
        }
        if state.recording.is_empty() {
            if self.quiet() || self.overridden {
                let since = *self.idle_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_millis(900) {
                    self.release(audio)?;
                    self.overridden = false;
                }
            }
            return Ok(());
        }
        self.idle_since = None;
        if let Some(lease) = &self.lease {
            if !audio.mute(&lease.device_id)? {
                self.forget()?;
                self.overridden = true;
            }
        } else if !self.overridden {
            let id = self.config.work.output_id.as_ref().unwrap();
            let lease = Lease {
                device_id: id.clone(),
                was_muted: audio.mute(id)?,
            };
            atomic_write(&self.journal(), &lease)?;
            self.lease = Some(lease);
            let l = self.lease.as_ref().unwrap();
            if !l.was_muted {
                audio.set_mute(&l.device_id, true)?;
            }
        }
        Ok(())
    }
    pub fn manual_mute(&mut self, audio: &impl Backend, id: &str, muted: bool) -> Res<()> {
        audio.set_mute(id, muted)?;
        if self.lease.as_ref().is_some_and(|l| l.device_id == id) {
            self.forget()?;
            self.overridden = true;
        }
        Ok(())
    }
    pub fn apply(&mut self, audio: &impl Backend, game: bool) -> Res<()> {
        let profile = self.config.profile(game).clone();
        let state = audio.read()?;
        let id = profile
            .output_id
            .as_deref()
            .ok_or("请先在设备与偏好中选择输出设备。")?;
        if state.device(Some(id)).is_none_or(|d| d.input) {
            return Err("场景输出设备未连接。".into());
        }
        if let Some(input) = profile.input_id.as_deref()
            && state.device(Some(input)).is_none_or(|d| !d.input)
        {
            return Err("场景麦克风未连接。".into());
        }
        if self.config.work.output_id == self.config.game.output_id {
            return Err("工作和游戏需要选择不同的输出。".into());
        }
        let before = if self.quiet() {
            self.release(audio)?;
            audio.read()?
        } else {
            state
        };
        let mut next = self.config.clone();
        next.active_scene = if game { "game" } else { "work" }.into();
        let perform = || -> Res<()> {
            if game && let Some(d) = before.device(self.config.work.output_id.as_deref()) {
                audio.set_mute(&d.id, true)?;
            }
            for role in 0..3 {
                audio.set_default(id, false, role)?;
                if let Some(input) = profile.input_id.as_deref() {
                    audio.set_default(input, true, role)?;
                }
            }
            audio.set_mute(id, false)?;
            next.save(&self.dir)?;
            Ok(())
        };
        if let Err(e) = perform() {
            let mut failed = false;
            for role in 0..3 {
                for (input, defaults) in [(false, &before.outputs), (true, &before.inputs)] {
                    if let Some(old) = &defaults[role] {
                        failed |= audio.set_default(old, input, role).is_err();
                    }
                }
            }
            for device in before.devices.iter().filter(|d| {
                !d.input && (d.id == id || Some(&d.id) == self.config.work.output_id.as_ref())
            }) {
                failed |= audio.set_mute(&device.id, device.muted).is_err();
            }
            return Err(format!(
                "切换失败，{}：{e}",
                if failed {
                    "部分设备需检查"
                } else {
                    "已还原设备"
                }
            )
            .into());
        }
        self.config = next;
        self.overridden = false;
        self.idle_since = None;
        Ok(())
    }
}
