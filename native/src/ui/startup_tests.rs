use super::*;
use crate::desktop::StartupEntry;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyW, RegGetValueW,
};

struct TestSettings {
    key: String,
    dialog: HWND,
    dir: PathBuf,
}

impl Drop for TestSettings {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.dialog);
            RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.key).as_ptr());
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn preferences_save_without_audio_devices_and_validate_device_edits() {
    let dialog = unsafe {
        CreateDialogParamW(
            GetModuleHandleW(null()),
            102usize as _,
            null_mut(),
            Some(settings_proc),
            0,
        )
    };
    assert!(!dialog.is_null());
    let name = format!(
        "SoundScene-StartupTest-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(&name);
    std::fs::create_dir(&dir).unwrap();
    let fixture = TestSettings {
        key: format!(r"Software\{name}"),
        dialog,
        dir,
    };
    let entry = StartupEntry(&fixture.key);
    let mut config = Config::default();
    check(dialog, 2105, config.native_speaker);
    let toggle = unsafe { GetDlgItem(dialog, 2106) };
    let mut caption = [0; 32];
    let len = unsafe { GetWindowTextW(toggle, caption.as_mut_ptr(), caption.len() as i32) };
    assert_eq!(
        String::from_utf16_lossy(&caption[..len as usize]),
        "开机自启动"
    );
    assert_eq!(unsafe { GetNextDlgTabItem(dialog, null_mut(), 0) }, toggle);
    let mut toggle_rect = RECT::default();
    let mut device_rect = RECT::default();
    unsafe {
        GetWindowRect(toggle, &mut toggle_rect);
        GetWindowRect(GetDlgItem(dialog, 2101), &mut device_rect);
    }
    assert!(toggle_rect.bottom < device_rect.top);

    for want in [true, false] {
        let previous = entry.enabled().unwrap();
        assert_ne!(previous, want);
        check(dialog, 2106, previous);
        let initial = SettingsForm::read(dialog);
        assert_eq!(initial.devices, [-1; 4]);
        unsafe { SendMessageW(toggle, BM_CLICK, 0, 0) };
        let form = SettingsForm::read(dialog);
        let change = form.changes(&initial, &[], &[]);
        assert_eq!(change.startup, Some(want));
        assert!(change.devices.is_none() && change.native_speaker.is_none());
        // Edits stay in the dialog until Save. Cancelling writes nothing.
        assert_eq!(entry.enabled().unwrap(), previous);
        change.save(&mut config, &fixture.dir, &entry).unwrap();
        assert_eq!(entry.enabled().unwrap(), want);
        assert_eq!(entry.apply(Some(want)).unwrap(), None);
        if want {
            let mut value = vec![0u16; 32768];
            let mut bytes = (value.len() * 2) as u32;
            let status = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    wide(&fixture.key).as_ptr(),
                    wide("SoundScene").as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    value.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            assert_eq!(status, 0);
            assert_eq!(
                String::from_utf16_lossy(&value[..bytes as usize / 2 - 1]),
                format!(
                    "\"{}\" /background",
                    std::env::current_exe().unwrap().display()
                )
            );
        }
    }
    let initial = SettingsForm::read(dialog);
    unsafe { SendDlgItemMessageW(dialog, 2105, BM_CLICK, 0, 0) };
    let changed = SettingsForm::read(dialog);
    let change = changed.changes(&initial, &[], &[]);
    assert!(change.devices.is_none());
    assert_eq!(change.startup, None);
    assert_eq!(change.native_speaker, Some(false));
    // These fields may have been updated by a shortcut while the dialog was open.
    config.active_scene = "game".into();
    config.auto_quiet = false;
    change.save(&mut config, &fixture.dir, &entry).unwrap();
    let saved = Config::load(&fixture.dir).unwrap();
    assert!(!saved.native_speaker && !saved.auto_quiet);
    assert_eq!(saved.active_scene, "game");
    assert!(saved.work.output_id.is_none() && saved.game.output_id.is_none());

    let initial = SettingsForm::read(dialog);
    check(dialog, 2105, true);
    check(dialog, 2106, true);
    let form = SettingsForm::read(dialog);
    let file_as_directory = fixture.dir.join("settings.json");
    assert!(
        form.changes(&initial, &[], &[])
            .save(&mut config, &file_as_directory, &entry)
            .is_err()
    );
    assert!(!entry.enabled().unwrap() && !config.native_speaker);

    let outputs = [(Some("speaker".to_owned()), "音箱".to_owned())];
    let mut edited = form;
    edited.devices[0] = 0;
    assert!(
        edited
            .changes(&initial, &outputs, &[])
            .save(&mut config, &fixture.dir, &entry)
            .is_err()
    );
    assert!(!entry.enabled().unwrap() && !config.native_speaker);
    edited.devices[2] = 0;
    assert!(
        edited
            .changes(&initial, &outputs, &[])
            .save(&mut config, &fixture.dir, &entry)
            .is_err()
    );
    let outputs = [
        (Some("speaker".to_owned()), "音箱".to_owned()),
        (Some("headset".to_owned()), "耳机".to_owned()),
    ];
    edited.devices[2] = 1;
    edited
        .changes(&initial, &outputs, &[])
        .save(&mut config, &fixture.dir, &entry)
        .unwrap();
    let saved = Config::load(&fixture.dir).unwrap();
    assert_eq!(saved.work.output_id.as_deref(), Some("speaker"));
    assert_eq!(saved.game.output_id.as_deref(), Some("headset"));
    assert!(saved.native_speaker && entry.enabled().unwrap());
}
