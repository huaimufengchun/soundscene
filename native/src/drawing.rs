use crate::model::wide;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::Registry::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::*,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::GetFocus,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
#[cfg(test)]
mod slider_tests;

// All surfaces are ordinary dialog controls. Their native buttons, checkboxes and
// trackbar still own keyboard input, hit testing and UI Automation.
#[derive(Clone, Copy)]
struct Palette {
    paper: u32,
    ink: u32,
    muted: u32,
    line: u32,
    card: u32,
    tint: u32,
    accent: u32,
    selected: u32,
    on_selected: u32,
    selected_detail: u32,
    dark: bool,
}
const fn rgb(hex: u32) -> u32 {
    ((hex & 255) << 16) | (hex & 0xff00) | ((hex >> 16) & 255)
}
impl Palette {
    fn read() -> Self {
        unsafe {
            let mut contrast = HIGHCONTRASTW {
                cbSize: size_of::<HIGHCONTRASTW>() as u32,
                ..Default::default()
            };
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&mut contrast as *mut HIGHCONTRASTW).cast(),
                0,
            );
            if contrast.dwFlags & HCF_HIGHCONTRASTON != 0 {
                let paper = GetSysColor(COLOR_WINDOW);
                let ink = GetSysColor(COLOR_WINDOWTEXT);
                let accent = GetSysColor(COLOR_HIGHLIGHT);
                let on_selected = GetSysColor(COLOR_HIGHLIGHTTEXT);
                return Self {
                    paper,
                    ink,
                    muted: ink,
                    line: ink,
                    card: paper,
                    tint: paper,
                    accent,
                    selected: accent,
                    on_selected,
                    selected_detail: on_selected,
                    dark: false,
                };
            }
            let mut light = 1u32;
            let mut bytes = 4;
            let dark = RegGetValueW(
                HKEY_CURRENT_USER,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
                wide("AppsUseLightTheme").as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut light as *mut u32).cast(),
                &mut bytes,
            ) == 0
                && light == 0;
            if dark {
                Self {
                    paper: rgb(0x1b2323),
                    ink: rgb(0xecf4f1),
                    muted: rgb(0xb2c1bc),
                    line: rgb(0x43514d),
                    card: rgb(0x27312f),
                    tint: rgb(0x314540),
                    accent: rgb(0x86d8bc),
                    selected: rgb(0x255f52),
                    on_selected: rgb(0xffffff),
                    selected_detail: rgb(0xd0eee3),
                    dark,
                }
            } else {
                Self {
                    paper: rgb(0xfcfdfb),
                    ink: rgb(0x182e29),
                    muted: rgb(0x526961),
                    line: rgb(0xd6e1da),
                    card: rgb(0xf4f7f4),
                    tint: rgb(0xe2efe7),
                    accent: rgb(0x17644f),
                    selected: rgb(0x185c4e),
                    on_selected: rgb(0xffffff),
                    selected_detail: rgb(0xd6eee2),
                    dark,
                }
            }
        }
    }
}
struct Style {
    dpi: u32,
    p: Palette,
    title: HFONT,
    strong: HFONT,
    base: HFONT,
    small: HFONT,
    icon: HFONT,
}
impl Drop for Style {
    fn drop(&mut self) {
        for handle in [self.title, self.strong, self.base, self.small, self.icon] {
            if !handle.is_null() {
                unsafe {
                    DeleteObject(handle as _);
                }
            }
        }
    }
}
fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, GetStockObject(DC_BRUSH) as _);
    }
}
fn rounded(dc: HDC, r: RECT, diameter: i32, color: u32, edge: u32) {
    unsafe {
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, color);
        SetDCPenColor(dc, edge);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, diameter, diameter);
    }
}
fn label(dc: HDC, font: HFONT, value: &str, mut bounds: RECT, color: u32, align: u32) {
    unsafe {
        SelectObject(dc, font as _);
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(
            dc,
            wide(value).as_ptr(),
            -1,
            &mut bounds,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
        );
    }
}
fn caption(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..len as usize])
}
fn focus(dc: HDC, hwnd: HWND, mut bounds: RECT) {
    unsafe {
        if GetFocus() == hwnd
            && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0
        {
            InflateRect(&mut bounds, -3, -3);
            DrawFocusRect(dc, &bounds);
        }
    }
}
fn scaled(dip: i32, dpi: u32) -> i32 {
    (dip * dpi as i32 + 48) / 96
}
impl Style {
    fn px(&self, dip: i32) -> i32 {
        scaled(dip, self.dpi)
    }
    fn create(hwnd: HWND) -> Self {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let make = |height, weight, name: &str| {
            let mut log: LOGFONTW = unsafe { zeroed() };
            log.lfHeight = -scaled(height, dpi);
            log.lfWeight = weight;
            log.lfQuality = CLEARTYPE_QUALITY;
            let face = wide(name);
            log.lfFaceName[..face.len()].copy_from_slice(&face);
            unsafe { CreateFontIndirectW(&log) }
        };
        Self {
            dpi,
            p: Palette::read(),
            title: make(22, 600, "Microsoft YaHei UI"),
            strong: make(15, 600, "Microsoft YaHei UI"),
            base: make(13, 400, "Microsoft YaHei UI"),
            small: make(12, 400, "Microsoft YaHei UI"),
            icon: make(18, 400, "Segoe MDL2 Assets"),
        }
    }
    fn draw_scene(&self, d: &DRAWITEMSTRUCT, name: &str) {
        let (dc, r, p) = (d.hDC, d.rcItem, self.p);
        let mut lines = name.lines();
        let title = lines.next().unwrap_or("");
        let device = lines.next().unwrap_or("");
        let active = lines.next().is_some();
        let hot = d.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0;
        let (bg, edge, fg, detail) = if active {
            (p.selected, p.selected, p.on_selected, p.selected_detail)
        } else {
            (if hot { p.tint } else { p.card }, p.line, p.ink, p.muted)
        };
        let mid = (r.top + r.bottom) / 2;
        let left = r.left + self.px(50);
        let right = r.right - self.px(13);
        rounded(dc, r, self.px(16), bg, edge);
        let icon_bounds = rect(
            r.left + self.px(9),
            mid - self.px(16),
            r.left + self.px(41),
            mid + self.px(16),
        );
        let symbol = if d.CtlID == 1001 {
            "\u{e770}"
        } else {
            "\u{e7f6}"
        };
        if !active {
            rounded(dc, icon_bounds, self.px(11), p.tint, p.tint);
        }
        label(
            dc,
            self.icon,
            symbol,
            icon_bounds,
            if active { fg } else { p.accent },
            DT_CENTER,
        );
        label(
            dc,
            self.strong,
            title,
            rect(left, r.top, right - self.px(22), mid + self.px(2)),
            fg,
            DT_LEFT,
        );
        label(
            dc,
            self.small,
            device,
            rect(left, mid - self.px(2), right - self.px(73), r.bottom),
            detail,
            DT_LEFT,
        );
        if active {
            label(
                dc,
                self.icon,
                "\u{e73e}",
                rect(right - self.px(20), r.top, right, mid + self.px(2)),
                fg,
                DT_RIGHT,
            );
        }
        label(
            dc,
            self.small,
            if d.CtlID == 1001 {
                "Alt + Shift + 1"
            } else {
                "Alt + Shift + 2"
            },
            rect(right - self.px(94), mid - self.px(2), right, r.bottom),
            detail,
            DT_RIGHT,
        );
    }
    fn owner_draw(&self, d: &DRAWITEMSTRUCT) {
        let (dc, r, p) = (d.hDC, d.rcItem, self.p);
        let save = unsafe { SaveDC(dc) };
        fill(dc, r, p.paper);
        let name = caption(d.hwndItem);
        match d.CtlID {
            1001 | 1002 => self.draw_scene(d, &name),
            120 => {
                let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                let side = self.px(30);
                rounded(
                    dc,
                    rect(cx - side / 2, cy - side / 2, cx + side / 2, cy + side / 2),
                    self.px(15),
                    p.tint,
                    p.tint,
                );
                for (x, h) in [(-7, 7), (-3, 14), (1, 19), (5, 10)] {
                    let (x, h) = (cx + x * self.dpi as i32 / 96, self.px(h));
                    rounded(
                        dc,
                        rect(x, cy - h / 2, x + self.px(2).max(2), cy + (h + 1) / 2),
                        self.px(2),
                        p.accent,
                        p.accent,
                    );
                }
            }
            123 | 125 => fill(dc, rect(r.left, r.top, r.right, r.top + 1), p.line),
            _ => {
                let hot = d.itemState & (ODS_HOTLIGHT | ODS_SELECTED) != 0;
                let mut bg = if hot { p.tint } else { p.paper };
                let (value, font, color) = match d.CtlID {
                    2 => ("\u{e711}", self.icon, p.muted),
                    1003 => (
                        if name == "取消静音" {
                            "\u{e74f}"
                        } else {
                            "\u{e767}"
                        },
                        self.icon,
                        p.accent,
                    ),
                    1007 => {
                        bg = p.tint;
                        (name.as_str(), self.small, p.accent)
                    }
                    _ => (name.as_str(), self.small, p.muted),
                };
                rounded(dc, r, self.px(12), bg, bg);
                label(dc, font, value, r, color, DT_CENTER);
            }
        }
        if d.CtlType == ODT_BUTTON {
            focus(dc, d.hwndItem, r);
        }
        unsafe {
            RestoreDC(dc, save);
        }
    }
    fn custom_draw(&self, d: &NMCUSTOMDRAW) -> bool {
        if d.dwDrawStage != CDDS_PREPAINT || ![1004, 1005, 2105, 2106].contains(&d.hdr.idFrom) {
            return false;
        }
        let (dc, h, p) = (d.hdc, d.hdr.hwndFrom, self.p);
        let save = unsafe { SaveDC(dc) };
        let mut r = RECT::default();
        unsafe {
            GetClientRect(h, &mut r);
        }
        fill(dc, r, p.paper);
        if d.hdr.idFrom == 1004 {
            let mut channel = RECT::default();
            let mut thumb = RECT::default();
            unsafe {
                SendMessageW(
                    h,
                    TBM_GETCHANNELRECT,
                    0,
                    (&mut channel as *mut RECT) as isize,
                );
                SendMessageW(h, TBM_GETTHUMBRECT, 0, (&mut thumb as *mut RECT) as isize);
            }
            let x = (thumb.left + thumb.right) / 2;
            let cy = (thumb.top + thumb.bottom) / 2;
            let thick = self.px(2);
            rounded(
                dc,
                rect(channel.left, cy - thick, channel.right, cy + thick),
                thick * 2,
                p.line,
                p.line,
            );
            if x > channel.left {
                rounded(
                    dc,
                    rect(channel.left, cy - thick, x, cy + thick),
                    thick * 2,
                    p.accent,
                    p.accent,
                );
            }
            let radius = self
                .px(6)
                .min((thumb.right - thumb.left - 1) / 2)
                .min((thumb.bottom - thumb.top - 1) / 2)
                .max(1);
            rounded(
                dc,
                rect(x - radius, cy - radius, x + radius + 1, cy + radius + 1),
                radius * 2,
                p.accent,
                p.accent,
            );
        } else {
            let cy = (r.top + r.bottom) / 2;
            let on = unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) } == BST_CHECKED as isize;
            let track = rect(
                r.right - self.px(34),
                cy - self.px(9),
                r.right - 1,
                cy + self.px(9),
            );
            let bg = if on { p.accent } else { p.muted };
            rounded(dc, track, self.px(18), bg, bg);
            let knob = self.px(12);
            let start = if on {
                track.right - knob - self.px(3)
            } else {
                track.left + self.px(3)
            };
            rounded(
                dc,
                rect(start, cy - knob / 2, start + knob, cy + knob / 2),
                knob,
                p.paper,
                p.paper,
            );
            label(
                dc,
                if d.hdr.idFrom == 1005 {
                    self.strong
                } else {
                    self.base
                },
                &caption(h),
                rect(r.left, r.top, track.left - self.px(8), r.bottom),
                p.ink,
                DT_LEFT,
            );
        }
        focus(dc, h, r);
        unsafe {
            RestoreDC(dc, save);
        }
        true
    }
}
const RESTYLE: u32 = WM_APP + 31;
unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_PAINT && GetUpdateRect(hwnd, null_mut(), 0) != 0 {
            // The native control invalidates the old and new thumbs. Our value
            // also colors the rail between them, including on large jumps.
            InvalidateRect(hwnd, null(), 0);
        } else if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(slider_proc), id);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
fn install(hwnd: HWND) {
    unsafe {
        let next = Box::new(Style::create(hwnd));
        let prev =
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(next) as isize) as *mut Style;
        let style = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Style);
        for (ids, font) in [
            (&[110, 113, 210][..], style.title),
            (&[112, 211, 212][..], style.strong),
            (&[114][..], style.base),
            (&[111, 115, 116, 121, 122, 124][..], style.small),
        ] {
            for id in ids {
                SendDlgItemMessageW(hwnd, *id, WM_SETFONT, font as usize, 0);
            }
        }
        let corners = DWMWCP_ROUND;
        let dark = style.p.dark as i32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corners as *const i32).cast(),
            4,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            4,
        );
        if !prev.is_null() {
            drop(Box::from_raw(prev));
        }
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
}
pub fn message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                install(hwnd);
                let slider = GetDlgItem(hwnd, 1004);
                if !slider.is_null() {
                    SetWindowSubclass(slider, Some(slider_proc), 1, 0);
                }
                return None;
            }
            WM_DPICHANGED | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_SETTINGCHANGE => {
                PostMessageW(hwnd, RESTYLE, 0, 0);
                return None;
            }
            RESTYLE => {
                install(hwnd);
                return Some(1);
            }
            WM_NCDESTROY => {
                let old = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut Style;
                if !old.is_null() {
                    drop(Box::from_raw(old));
                }
                return None;
            }
            _ => (),
        }
        let style = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Style).as_ref()?;
        match msg {
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let dc = w as HDC;
                let id = if l == 0 { 0 } else { GetDlgCtrlID(l as HWND) };
                let color = match id {
                    110 | 112 | 113 | 114 | 210 | 211 | 212 => style.p.ink,
                    111 | 116 => style.p.accent,
                    _ => style.p.muted,
                };
                SetTextColor(dc, color);
                SetBkMode(dc, TRANSPARENT as i32);
                SetBkColor(dc, style.p.paper);
                SetDCBrushColor(dc, style.p.paper);
                Some(GetStockObject(DC_BRUSH) as isize)
            }
            WM_DRAWITEM if l != 0 => {
                style.owner_draw(&*(l as *const DRAWITEMSTRUCT));
                Some(1)
            }
            WM_NOTIFY
                if l != 0
                    && (*(l as *const NMHDR)).code == NM_CUSTOMDRAW
                    && style.custom_draw(&*(l as *const NMCUSTOMDRAW)) =>
            {
                SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as i32, CDRF_SKIPDEFAULT as isize);
                Some(1)
            }
            _ => None,
        }
    }
}
