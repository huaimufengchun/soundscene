use super::*;

struct TestDir(PathBuf);
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn setup() -> (TestDir, Fake, Rules) {
    let dir = TestDir(test_directory().unwrap());
    let rules = configured_rules(dir.0.clone());
    (dir, Fake::new(), rules)
}

#[test]
fn sound_rules() {
    super::run().unwrap();
}

#[test]
fn offline_recovery_survives_a_second_recording_and_restart() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    audio.capture(true);
    rules.observe(&audio, &mut audio.read()?, Instant::now())?;
    let speaker = audio.state.borrow_mut().devices.remove(0);
    assert_eq!(speaker.id, "speaker");
    assert!(speaker.muted);
    audio.state.borrow_mut().outputs = std::array::from_fn(|_| Some("headset".into()));
    audio.capture(false);

    let mut restarted = Rules::new(rules.dir.clone(), rules.config.clone());
    restarted.load_recovery()?;
    let mut state = audio.read()?;
    restarted.restore_available(&audio, &mut state)?;
    restarted.apply(&audio, &mut state, true)?;
    assert!(!audio.mute("headset")?);
    restarted.config.work.output_id = Some("headset".into());
    restarted.config.game.output_id = Some("speaker".into());
    audio.capture(true);
    restarted.observe(&audio, &mut audio.read()?, Instant::now())?;
    assert!(audio.mute("headset")?);

    let mut again = Rules::new(restarted.dir.clone(), restarted.config);
    again.load_recovery()?;
    again.restore_available(&audio, &mut audio.read()?)?;
    assert!(!audio.mute("headset")?);
    assert!(again.dir.join("quiet-recovery.json").exists());
    audio.state.borrow_mut().devices.push(speaker);
    again.restore_available(&audio, &mut audio.read()?)?;
    assert!(!audio.mute("speaker")?);
    assert!(!again.dir.join("quiet-recovery.json").exists());
    Ok(())
}

#[test]
fn unplug_during_recording_releases_the_active_target() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    audio.capture(true);
    rules.observe(&audio, &mut audio.read()?, Instant::now())?;
    let speaker = audio.state.borrow_mut().devices.remove(0);
    audio.state.borrow_mut().outputs = std::array::from_fn(|_| Some("headset".into()));
    let mut state = audio.read()?;
    rules.observe(&audio, &mut state, Instant::now())?;
    assert!(!rules.quiet());
    rules.apply(&audio, &mut state, true)?;
    audio.state.borrow_mut().devices.push(speaker);
    rules.restore_available(&audio, &mut audio.read()?)?;
    assert!(!audio.mute("speaker")? && !audio.mute("headset")?);
    Ok(())
}

#[test]
fn failed_mute_is_retried_before_recognizing_a_manual_override() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    let now = Instant::now();
    audio.capture(true);
    audio.fail_next_mute.set(true);
    assert!(rules.observe(&audio, &mut audio.read()?, now).is_err());
    assert!(!rules.quiet() && !audio.mute("speaker")?);
    // A successful call can still leave the endpoint in its previous state.
    audio.ignore_next_mute.set(true);
    assert!(
        rules
            .observe(&audio, &mut audio.read()?, now + Duration::from_secs(1))
            .is_err()
    );
    assert!(!rules.quiet() && rules.dir.join("quiet-recovery.json").exists());
    let mut retry = audio.read()?;
    rules.restore_available(&audio, &mut retry)?;
    rules.observe(&audio, &mut retry, now + Duration::from_secs(2))?;
    assert!(rules.quiet() && audio.mute("speaker")?);
    audio.set_mute("speaker", false)?;
    for seconds in [3, 60] {
        rules.observe(
            &audio,
            &mut audio.read()?,
            now + Duration::from_secs(seconds),
        )?;
        assert!(!rules.quiet() && !audio.mute("speaker")?);
    }
    assert!(!rules.dir.join("quiet-recovery.json").exists());
    Ok(())
}

#[test]
fn scene_uses_the_supplied_snapshot_and_rolls_back_the_released_mute() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    audio.capture(true);
    rules.observe(&audio, &mut audio.read()?, Instant::now())?;
    audio.reads.set(0);
    audio.fail_role.set(Some(1));
    assert!(rules.apply(&audio, &mut audio.read()?, true).is_err());
    let after = audio.read()?;
    assert_eq!(audio.reads.get(), 2);
    assert!(
        after
            .outputs
            .iter()
            .all(|role| role.as_deref() == Some("speaker"))
    );
    assert!(!audio.mute("speaker")? && audio.mute("headset")?);
    audio.reads.set(0);
    rules.apply(&audio, &mut audio.read()?, true)?;
    let after = audio.read()?;
    assert_eq!(audio.reads.get(), 2);
    assert!(
        after
            .outputs
            .iter()
            .all(|role| role.as_deref() == Some("headset"))
    );
    Ok(())
}

#[test]
fn failed_scene_switch_preserves_manual_unmute_during_recording() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    audio.capture(true);
    rules.observe(&audio, &mut audio.read()?, Instant::now())?;
    rules.manual_mute(&audio, "speaker", false)?;
    audio.fail_role.set(Some(1));
    assert!(rules.apply(&audio, &mut audio.read()?, true).is_err());
    rules.observe(&audio, &mut audio.read()?, Instant::now())?;
    assert!(!rules.quiet() && !audio.mute("speaker")?);
    Ok(())
}

#[test]
fn legacy_journal_with_bom_preserves_pre_existing_mute() -> Res<()> {
    let (_dir, audio, mut rules) = setup();
    let journal = rules.dir.join("quiet-recovery.json");
    for was_muted in [true, false] {
        fs::write(
            &journal,
            format!("\u{feff}{{\"DeviceId\":\"speaker\",\"WasMuted\":{was_muted}}}"),
        )?;
        audio.set_mute("speaker", true)?;
        rules.load_recovery()?;
        rules.restore_available(&audio, &mut audio.read()?)?;
        assert_eq!(audio.mute("speaker")?, was_muted);
        assert!(!journal.exists());
    }
    Ok(())
}
