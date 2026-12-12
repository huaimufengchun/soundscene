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
struct RecoveryRecord {
    device_id: String,
    was_muted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    also_restore: Vec<String>,
}
// Only outputs that were unmuted before SoundScene took over need restoration.
struct MuteRecovery {
    file: PathBuf,
    devices: Vec<String>,
}
impl MuteRecovery {
    fn store(&mut self, devices: Vec<String>) -> Res<()> {
        if let Some((first, others)) = devices.split_first() {
            atomic_write(
                &self.file,
                &RecoveryRecord {
                    device_id: first.clone(),
                    was_muted: false,
                    also_restore: others.to_vec(),
                },
            )?;
        } else {
            match fs::remove_file(&self.file) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        self.devices = devices;
        Ok(())
    }
    fn track(&mut self, id: &str, track: bool) -> Res<()> {
        if self.devices.iter().any(|d| d == id) == track {
            return Ok(());
        }
        let mut devices = self.devices.clone();
        if track {
            devices.push(id.to_owned());
        } else {
            devices.retain(|d| d != id);
        }
        self.store(devices)
    }
    fn load(&mut self) -> Res<()> {
        let bytes = match fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let record: RecoveryRecord =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))?;
        self.devices = record.also_restore;
        if !record.was_muted {
            self.devices.insert(0, record.device_id);
        }
        if self.devices.is_empty() {
            self.store(Vec::new())?;
        }
        Ok(())
    }
    fn restore(&mut self, audio: &impl Backend, device: &mut Device) -> Res<()> {
        if self.devices.contains(&device.id) {
            device.muted = audio.mute(&device.id)?;
            set_quiet_mute(audio, device, false)?;
            self.track(&device.id, false)?;
        }
        Ok(())
    }
}
fn set_quiet_mute(audio: &impl Backend, device: &mut Device, muted: bool) -> Res<()> {
    if device.muted != muted {
        audio.set_mute(&device.id, muted)?;
        device.muted = audio.mute(&device.id)?;
        if device.muted != muted {
            return Err("音箱静音状态尚未生效，将重试。".into());
        }
    }
    Ok(())
}
#[derive(PartialEq)]
enum QuietPhase {
    Applying,
    Muted,
    Overridden,
}
struct QuietTarget {
    id: String,
    phase: QuietPhase,
}
pub struct Rules {
    pub config: Config,
    pub dir: PathBuf,
    current: Option<QuietTarget>,
    recovery: MuteRecovery,
    idle_since: Option<Instant>,
}
impl Rules {
    pub fn new(dir: PathBuf, config: Config) -> Self {
        Self {
            recovery: MuteRecovery {
                file: dir.join("quiet-recovery.json"),
                devices: Vec::new(),
            },
            config,
            dir,
            current: None,
            idle_since: None,
        }
    }
    pub fn load_recovery(&mut self) -> Res<()> {
        self.recovery.load()
    }
    pub fn restore_available(&mut self, audio: &impl Backend, state: &mut Snapshot) -> Res<()> {
        if self.recovery.devices.is_empty() {
            return Ok(());
        }
        let mut result = Ok(());
        for device in &mut state.devices {
            if self.current.as_ref().is_none_or(|t| t.id != device.id)
                && let Err(e) = self.recovery.restore(audio, device)
            {
                result = Err(e);
            }
        }
        result
    }
    pub fn quiet(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|t| t.phase == QuietPhase::Muted)
    }
    pub fn finish(&mut self, audio: &impl Backend) -> Res<()> {
        if self.recovery.devices.is_empty() {
            return Ok(());
        }
        self.current = None;
        self.restore_available(audio, &mut audio.read()?)
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.idle_since.map(|t| t + Duration::from_millis(900))
    }
    pub fn release(&mut self, audio: &impl Backend, state: &mut Snapshot) -> Res<()> {
        self.idle_since = None;
        if let Some(target) = self.current.take()
            && let Some(device) = state.devices.iter_mut().find(|d| d.id == target.id)
        {
            self.recovery.restore(audio, device)?;
        }
        Ok(())
    }
    pub fn observe(&mut self, audio: &impl Backend, state: &mut Snapshot, now: Instant) -> Res<()> {
        let work = self.config.work.output_id.as_ref();
        let selected =
            self.config.auto_quiet && work.is_some() && work == state.outputs[1].as_ref();
        if self
            .current
            .as_ref()
            .is_some_and(|t| !selected || Some(&t.id) != work)
        {
            self.release(audio, state)?;
        }
        if !selected {
            return Ok(());
        }
        if state.recording.is_empty() {
            if self.current.is_some() {
                let since = *self.idle_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_millis(900) {
                    self.release(audio, state)?;
                }
            }
            return Ok(());
        }
        self.idle_since = None;
        let Some(device) = state
            .devices
            .iter_mut()
            .find(|d| Some(&d.id) == state.outputs[1].as_ref())
        else {
            return Ok(());
        };
        if self.current.is_none() {
            device.muted = audio.mute(&device.id)?;
            if !device.muted {
                self.recovery.track(&device.id, true)?;
            }
        }
        let target = self.current.get_or_insert_with(|| QuietTarget {
            id: device.id.clone(),
            phase: QuietPhase::Applying,
        });
        match target.phase {
            QuietPhase::Applying => {
                set_quiet_mute(audio, device, true)?;
                target.phase = QuietPhase::Muted;
            }
            QuietPhase::Muted if !device.muted => {
                self.recovery.track(&device.id, false)?;
                target.phase = QuietPhase::Overridden;
            }
            _ => (),
        }
        Ok(())
    }
    pub fn manual_mute(&mut self, audio: &impl Backend, id: &str, muted: bool) -> Res<()> {
        audio.set_mute(id, muted)?;
        self.recovery.track(id, false)?;
        if let Some(target) = &mut self.current
            && target.id == id
        {
            target.phase = QuietPhase::Overridden;
        }
        Ok(())
    }
    pub fn apply(&mut self, audio: &impl Backend, state: &mut Snapshot, game: bool) -> Res<()> {
        let profile = self.config.profile(game).clone();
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
        if self
            .current
            .as_ref()
            .is_some_and(|t| t.phase != QuietPhase::Overridden)
        {
            self.release(audio, state)?;
        }
        // Settle any old mute on endpoints this transaction will take over.
        for device in &mut state.devices {
            if device.id == id || (game && Some(&device.id) == self.config.work.output_id.as_ref())
            {
                self.recovery.restore(audio, device)?;
            }
        }
        let before = state;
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
        self.current = None;
        self.idle_since = None;
        Ok(())
    }
}
