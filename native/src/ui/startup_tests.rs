use super::*;
use crate::desktop::StartupEntry;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyW, RegGetValueW,
};

struct TestSettings {
    key: String,
    dialog: HWND,
}

impl Drop for TestSettings {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.dialog);
            RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.key).as_ptr());
        }
    }
}

#[test]
fn startup_switch_saves_without_any_audio_devices() {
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
    let fixture = TestSettings {
        key: format!(
            r"Software\SoundScene-StartupTest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ),
        dialog,
    };
    let entry = StartupEntry(&fixture.key);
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
        assert_eq!(form.startup_change(&initial), Some(want));
        assert!(!form.audio_changed(&initial));
        // Edits stay in the dialog until Save. Cancelling writes nothing.
        assert_eq!(entry.enabled().unwrap(), previous);
        assert_eq!(
            entry.apply(form.startup_change(&initial)).unwrap(),
            Some(previous)
        );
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
    assert!(changed.audio_changed(&initial));
    assert_eq!(changed.startup_change(&initial), None);
    assert_eq!(entry.apply(None).unwrap(), None);
}
