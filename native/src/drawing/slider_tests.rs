use super::*;
use crate::ui::TBM_GETPOS;
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT},
};

unsafe extern "system" fn test_dialog(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    message(hwnd, msg, w, l).unwrap_or((msg == WM_INITDIALOG) as isize)
}

struct Panel(HWND);
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Panel {
    fn create() -> Self {
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
            });
            let h = CreateDialogParamW(
                GetModuleHandleW(null()),
                101usize as _,
                null_mut(),
                Some(test_dialog),
                0,
            );
            assert!(
                !h.is_null(),
                "could not create the test dialog: {}",
                std::io::Error::last_os_error()
            );
            // Retain a real redirected window surface without activating or showing the test panel.
            SetWindowLongPtrW(
                h,
                GWL_EXSTYLE,
                GetWindowLongPtrW(h, GWL_EXSTYLE) | (WS_EX_LAYERED | WS_EX_NOACTIVATE) as isize,
            );
            assert_ne!(SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA), 0);
            ShowWindow(h, SW_SHOWNOACTIVATE);
            RedrawWindow(
                h,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
            Self(h)
        }
    }
}

// Read the actual incrementally painted surface. WM_PRINTCLIENT would request a
// brand new frame and mask stale pixels left at the previous thumb position.
fn pixels(hwnd: HWND) -> Vec<u32> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let source = GetDC(hwnd);
        let dc = CreateCompatibleDC(source);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.right,
                biHeight: -r.bottom,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(source, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bitmap.is_null() && !dc.is_null());
        let old = SelectObject(dc, bitmap);
        let copied = BitBlt(dc, 0, 0, r.right, r.bottom, source, 0, 0, SRCCOPY);
        GdiFlush();
        let data =
            std::slice::from_raw_parts(bits.cast::<u32>(), (r.right * r.bottom) as usize).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(hwnd, source);
        assert_ne!(copied, 0);
        data
    }
}

fn compare_to_full_frame(slider: HWND, expected: isize, action: &str) {
    unsafe {
        assert_eq!(SendMessageW(slider, TBM_GETPOS, 0, 0), expected, "{action}");
        UpdateWindow(slider);
        let incremental = pixels(slider);
        RedrawWindow(slider, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        let fresh = pixels(slider);
        let accent = rgb(Palette::read().accent);
        assert!(
            fresh.iter().any(|p| p & 0xffffff == accent),
            "test control did not render its thumb"
        );
        let stale = incremental
            .iter()
            .zip(fresh)
            .filter(|(a, b)| (**a ^ *b) & 0xffffff != 0)
            .count();
        assert_eq!(stale, 0, "{action} at {expected}% left stale slider pixels");
    }
}

fn thumb_center(slider: HWND) -> POINT {
    let mut r = RECT::default();
    unsafe {
        SendMessageW(slider, TBM_GETTHUMBRECT, 0, (&mut r as *mut RECT) as isize);
    }
    POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    }
}
fn mouse_position(p: POINT) -> LPARAM {
    ((p.y << 16) | p.x) as LPARAM
}

#[test]
fn incremental_volume_slider_matches_full_repaint() {
    let panel = Panel::create();
    unsafe {
        let slider = GetDlgItem(panel.0, 1004);
        SendMessageW(slider, TBM_SETRANGE, 1, 100 << 16);
        SendMessageW(slider, TBM_SETPOS, 1, 13);
        RedrawWindow(slider, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        for value in [11, 12, 11, 0, 100, 11] {
            SendMessageW(slider, TBM_SETPOS, 1, value);
            compare_to_full_frame(slider, value, "set position");
        }
        for (key, value) in [(VK_LEFT, 10), (VK_RIGHT, 11)] {
            SendMessageW(slider, WM_KEYDOWN, key as usize, 0);
            SendMessageW(slider, WM_KEYUP, key as usize, 0);
            compare_to_full_frame(slider, value, "arrow key");
        }
        let mut target_points = Vec::new();
        for value in [12, 11, 90, 0, 100, 11] {
            SendMessageW(slider, TBM_SETPOS, 1, value);
            UpdateWindow(slider);
            target_points.push((value, thumb_center(slider)));
        }
        SendMessageW(slider, TBM_SETPOS, 1, 13);
        RedrawWindow(slider, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        let start = thumb_center(slider);
        let mut mute_r = RECT::default();
        GetWindowRect(GetDlgItem(panel.0, 1003), &mut mute_r);
        let mut screen_point = start;
        ClientToScreen(slider, &mut screen_point);
        let offset = screen_point.y - (mute_r.top + mute_r.bottom) / 2;
        assert!(
            offset.abs() <= scaled(3, GetDpiForWindow(slider)),
            "thumb and mute button centers differ by {offset}px"
        );
        SendMessageW(slider, WM_LBUTTONDOWN, 1, mouse_position(start));
        for (value, point) in target_points {
            SendMessageW(slider, WM_MOUSEMOVE, 1, mouse_position(point));
            compare_to_full_frame(slider, value, "drag");
        }
        SendMessageW(
            slider,
            WM_LBUTTONUP,
            0,
            mouse_position(thumb_center(slider)),
        );
        compare_to_full_frame(slider, 11, "release");
    }
}
