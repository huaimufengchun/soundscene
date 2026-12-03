use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

struct TestPanel(HWND);

impl Drop for TestPanel {
    fn drop(&mut self) {
        watch_mouse(null_mut(), false);
        unsafe { DestroyWindow(self.0) };
    }
}

fn outside_message(panel: HWND) -> Option<POINT> {
    let mut msg = MSG::default();
    (unsafe { PeekMessageW(&mut msg, panel, OUTSIDE_DOWN, OUTSIDE_DOWN, PM_REMOVE) } != 0)
        .then_some(POINT {
            x: msg.wParam as i32,
            y: msg.lParam as i32,
        })
}

#[test]
fn outside_press_dismisses_without_a_focus_change() {
    unsafe {
        // Exercise hit-testing on real HWNDs without activating a window or generating system input.
        let instance = GetModuleHandleW(null());
        let panel = TestPanel(CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            wide("Static").as_ptr(),
            null(),
            WS_POPUP,
            16,
            16,
            48,
            32,
            null_mut(),
            null_mut(),
            instance,
            null(),
        ));
        assert!(!panel.0.is_null());
        let child = CreateWindowExW(
            0,
            wide("Button").as_ptr(),
            null(),
            WS_VISIBLE | WS_CHILD,
            4,
            4,
            24,
            16,
            panel.0,
            null_mut(),
            instance,
            null(),
        );
        assert!(!child.is_null());
        assert_ne!(SetLayeredWindowAttributes(panel.0, 0, 1, LWA_ALPHA), 0);
        ShowWindow(panel.0, SW_SHOWNOACTIVATE);
        assert_ne!(GetForegroundWindow(), panel.0);
        watch_mouse(panel.0, false);
        let mut r = RECT::default();
        assert_ne!(GetWindowRect(child, &mut r), 0);
        let inside = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        let outside = POINT { x: -15, y: -12 };
        assert_eq!(WindowFromPoint(inside), child);

        // Press in a child, drag beyond the panel, then release.
        assert!(!mouse_event(WM_LBUTTONDOWN, inside));
        SetCapture(child);
        assert_eq!(GetCapture(), child);
        assert!(!mouse_event(WM_MOUSEMOVE, outside));
        assert!(!mouse_event(WM_RBUTTONDOWN, outside));
        assert!(!mouse_event(WM_LBUTTONUP, outside));
        ReleaseCapture();
        assert!(outside_message(panel.0).is_none());

        for button in [
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
        ] {
            assert!(
                !mouse_event(button, outside),
                "the original click must pass through"
            );
            let p = outside_message(panel.0).expect("outside press should notify the panel");
            assert_eq!((p.x, p.y), (outside.x, outside.y));
            assert!(should_dismiss(panel.0, null_mut(), false, Some(p)));
        }
        watch_mouse(null_mut(), false);
        assert!(!mouse_event(WM_LBUTTONDOWN, outside));
        assert!(outside_message(panel.0).is_none());
    }
}
