use super::*;
use windows_sys::Win32::System::StationsAndDesktops::*;

struct TestDesktop {
    original: HDESK,
    isolated: HDESK,
}
impl TestDesktop {
    fn enter() -> Self {
        unsafe {
            let thread = GetCurrentThreadId();
            let original = GetThreadDesktop(thread);
            let name = wide(&format!(
                "SoundScene-activation-{}-{thread}",
                std::process::id()
            ));
            let isolated = CreateDesktopW(
                name.as_ptr(),
                null(),
                null(),
                0,
                DESKTOP_CREATEWINDOW
                    | DESKTOP_CREATEMENU
                    | DESKTOP_READOBJECTS
                    | DESKTOP_WRITEOBJECTS,
                null(),
            );
            assert!(!isolated.is_null());
            let desktop = Self { original, isolated };
            assert_ne!(SetThreadDesktop(isolated), 0);
            desktop
        }
    }
}
impl Drop for TestDesktop {
    fn drop(&mut self) {
        unsafe {
            SetThreadDesktop(self.original);
            CloseDesktop(self.isolated);
        }
    }
}
struct TestGui(Gui);
impl Drop for TestGui {
    fn drop(&mut self) {
        let app = &mut self.0;
        app.closing = true;
        app.close_settings(false);
        app.hide();
        app.worker.join();
        unsafe { DestroyWindow(app.host) };
    }
}

#[test]
fn speaker_toggle_recovers_hidden_windows_and_retains_settings_edits() {
    let _desktop = TestDesktop::enter();
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        });
        let instance = GetModuleHandleW(null());
        let host = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        );
        assert!(!host.is_null());
        let worker = Worker::start(host as usize, std::env::temp_dir(), Config::default(), true);
        let mut fixture = TestGui(Gui::new(host, instance, worker, true, false, true));
        let app = &mut fixture.0;

        app.event(Event::Toggle).unwrap();
        assert_ne!(IsWindowVisible(app.panel), 0);
        ShowWindow(app.panel, SW_HIDE);
        app.event(Event::Toggle).unwrap();
        assert_ne!(IsWindowVisible(app.panel), 0);

        app.event(Event::Click(1007)).unwrap();
        ShowWindow(app.settings, SW_HIDE);
        assert_eq!(IsWindowVisible(app.panel), 0);
        assert_eq!(IsWindowEnabled(app.panel), 0);
        app.event(Event::Toggle).unwrap();
        assert!(app.settings.is_null());
        assert_ne!(IsWindowVisible(app.panel), 0);
        assert_ne!(IsWindowEnabled(app.panel), 0);

        app.event(Event::Click(1007)).unwrap();
        let settings = app.settings;
        let edited = !checked(settings, 2106);
        check(settings, 2106, edited);
        ShowWindow(settings, SW_HIDE);
        app.event(Event::Open).unwrap();
        assert_eq!(app.settings, settings);
        assert_ne!(IsWindowVisible(settings), 0);
        assert_eq!(checked(settings, 2106), edited);
        ShowWindow(settings, SW_MINIMIZE);
        app.event(Event::Toggle).unwrap();
        assert_eq!(IsIconic(settings), 0);
        assert_ne!(IsWindowVisible(settings), 0);
    }
}
