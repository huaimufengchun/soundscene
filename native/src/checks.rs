use crate::model::{Backend, Config, Device, Res, Rules, Snapshot};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
struct Fake {
    state: RefCell<Snapshot>,
    fail_role: Cell<Option<usize>>,
    #[cfg(test)]
    fail_next_mute: Cell<bool>,
    #[cfg(test)]
    ignore_next_mute: Cell<bool>,
    #[cfg(test)]
    reads: Cell<usize>,
}
impl Fake {
    fn new() -> Self {
        let devices = [
            ("speaker", false, false),
            ("headset", false, true),
            ("mic", true, false),
            ("mic2", true, false),
        ]
        .into_iter()
        .map(|(id, input, muted)| Device {
            id: id.into(),
            name: id.into(),
            input,
            muted,
            volume: 0.42,
        })
        .collect();
        let defaults = |id: &str| std::array::from_fn(|_| Some(id.to_string()));
        Self {
            state: RefCell::new(Snapshot {
                devices,
                outputs: defaults("speaker"),
                inputs: defaults("mic"),
                recording: Vec::new(),
            }),
            fail_role: Cell::new(None),
            #[cfg(test)]
            fail_next_mute: Cell::new(false),
            #[cfg(test)]
            ignore_next_mute: Cell::new(false),
            #[cfg(test)]
            reads: Cell::new(0),
        }
    }
    fn capture(&self, on: bool) {
        self.state.borrow_mut().recording = if on { vec![123] } else { vec![] };
    }
}
impl Backend for Fake {
    fn read(&self) -> Res<Snapshot> {
        #[cfg(test)]
        self.reads.set(self.reads.get() + 1);
        Ok(self.state.borrow().clone())
    }
    fn mute(&self, id: &str) -> Res<bool> {
        Ok(self
            .state
            .borrow()
            .device(Some(id))
            .ok_or("设备缺失")?
            .muted)
    }
    fn set_mute(&self, id: &str, muted: bool) -> Res<()> {
        #[cfg(test)]
        if self.fail_next_mute.replace(false) {
            return Err("模拟临时静音错误".into());
        }
        #[cfg(test)]
        if self.ignore_next_mute.replace(false) {
            return Ok(());
        }
        self.state
            .borrow_mut()
            .devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or("设备缺失")?
            .muted = muted;
        Ok(())
    }
    fn set_default(&self, id: &str, input: bool, role: usize) -> Res<()> {
        if self.fail_role.get() == Some(role) {
            self.fail_role.set(None);
            return Err("模拟断开".into());
        }
        let mut s = self.state.borrow_mut();
        (if input { &mut s.inputs } else { &mut s.outputs })[role] = Some(id.into());
        Ok(())
    }
}
fn expect(p: bool, label: &str) -> Res<()> {
    if p {
        Ok(())
    } else {
        Err(label.to_string().into())
    }
}
fn configured_rules(dir: PathBuf) -> Rules {
    let mut cfg = Config::default();
    cfg.work.output_id = Some("speaker".into());
    cfg.game.output_id = Some("headset".into());
    Rules::new(dir, cfg)
}
fn scenarios(dir: &Path) -> Res<Vec<&'static str>> {
    let mut passed = Vec::new();
    let mut test = |name, case: fn(&Fake, &mut Rules) -> Res<()>| -> Res<()> {
        let folder = dir.join(passed.len().to_string());
        let audio = Fake::new();
        let mut rules = configured_rules(folder);
        case(&audio, &mut rules)?;
        passed.push(name);
        Ok(())
    };
    test(
        "game sets all roles, keeps mic and mutes speaker",
        |a, c| {
            c.apply(a, &mut a.read()?, true)?;
            let s = a.read()?;
            expect(
                s.outputs.iter().all(|id| id.as_deref() == Some("headset"))
                    && s.inputs.iter().all(|id| id.as_deref() == Some("mic"))
                    && a.mute("speaker")?
                    && !a.mute("headset")?,
                "game",
            )
        },
    )?;
    test("work restores speakers", |a, c| {
        c.apply(a, &mut a.read()?, true)?;
        c.apply(a, &mut a.read()?, false)?;
        expect(
            a.read()?
                .outputs
                .iter()
                .all(|v| v.as_deref() == Some("speaker"))
                && !a.mute("speaker")?,
            "work",
        )
    })?;
    test("missing output", |a, c| {
        c.config.game.output_id = Some("gone".into());
        expect(
            c.apply(a, &mut a.read()?, true).is_err() && !a.mute("speaker")?,
            "missing output",
        )
    })?;
    test("missing microphone", |a, c| {
        c.config.game.input_id = Some("gone".into());
        expect(
            c.apply(a, &mut a.read()?, true).is_err() && !a.mute("speaker")?,
            "missing input",
        )
    })?;
    test("partial switch rollback", |a, c| {
        a.fail_role.set(Some(1));
        expect(
            c.apply(a, &mut a.read()?, true).is_err()
                && a.read()?
                    .outputs
                    .iter()
                    .all(|v| v.as_deref() == Some("speaker"))
                && !a.mute("speaker")?
                && a.mute("headset")?,
            "rollback",
        )
    })?;
    test("capture start and 900 ms release", |a, c| {
        let t = Instant::now();
        a.capture(true);
        c.observe(a, &mut a.read()?, t)?;
        expect(a.mute("speaker")?, "mute")?;
        a.capture(false);
        c.observe(a, &mut a.read()?, t)?;
        c.observe(a, &mut a.read()?, t + Duration::from_millis(899))?;
        expect(c.quiet(), "early release")?;
        c.observe(a, &mut a.read()?, t + Duration::from_millis(901))?;
        expect(!a.mute("speaker")? && !c.quiet(), "end")
    })?;
    test("preserve pre-existing mute", |a, c| {
        a.set_mute("speaker", true)?;
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        c.release(a, &mut a.read()?)?;
        expect(a.mute("speaker")?, "pre-muted")
    })?;
    test("recording in game", |a, c| {
        c.apply(a, &mut a.read()?, true)?;
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        expect(!c.quiet() && !a.mute("headset")?, "game capture")
    })?;
    test("disable quiet", |a, c| {
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        c.config.auto_quiet = false;
        c.observe(a, &mut a.read()?, Instant::now())?;
        expect(!a.mute("speaker")?, "disable")
    })?;
    test("manual unmute override", |a, c| {
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        c.manual_mute(a, "speaker", false)?;
        c.observe(a, &mut a.read()?, Instant::now())?;
        expect(!a.mute("speaker")? && !c.quiet(), "override")
    })?;
    test("recover previous app's mute journal", |a, c| {
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        let mut r = Rules::new(c.dir.clone(), c.config.clone());
        r.load_recovery()?;
        r.restore_available(a, &mut a.read()?)?;
        expect(
            !a.mute("speaker")? && !r.dir.join("quiet-recovery.json").exists(),
            "recover",
        )
    })?;
    test("external unmute override", |a, c| {
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        a.set_mute("speaker", false)?;
        c.observe(a, &mut a.read()?, Instant::now())?;
        expect(!c.quiet() && !a.mute("speaker")?, "external")
    })?;
    test("external default switch releases mute", |a, c| {
        a.capture(true);
        c.observe(a, &mut a.read()?, Instant::now())?;
        a.set_default("headset", false, 1)?;
        c.observe(a, &mut a.read()?, Instant::now())?;
        expect(!a.mute("speaker")?, "default changed")
    })?;
    test("selected microphone and saved settings", |a, c| {
        c.config.game.input_id = Some("mic2".into());
        c.apply(a, &mut a.read()?, true)?;
        expect(
            a.read()?
                .inputs
                .iter()
                .all(|v| v.as_deref() == Some("mic2"))
                && Config::load(&c.dir)?.active_scene == "game",
            "mic & config",
        )
    })?;
    Ok(passed)
}
fn test_directory() -> Res<PathBuf> {
    let temp = std::env::temp_dir().join(format!(
        "soundscene-native-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&temp)?;
    Ok(temp)
}
pub fn run() -> Res<serde_json::Value> {
    let temp = test_directory()?;
    let result = scenarios(&temp);
    fs::remove_dir_all(&temp)?;
    let passed = result?;
    Ok(serde_json::json!({"Passed":passed.len(),"Tests":passed}))
}
#[cfg(test)]
mod tests;
