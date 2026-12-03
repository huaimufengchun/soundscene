use crate::model::{Res, wide};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND as ComHwnd,
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        Variant::VARIANT,
    },
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::PtInRect,
    System::{
        LibraryLoader::GetModuleHandleW, Registry::*, SystemInformation::*,
        SystemServices::VER_GREATER_EQUAL,
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, VK_SHIFT},
        Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect},
        WindowsAndMessaging::*,
    },
};

pub const TOGGLE: u32 = WM_APP + 3;
pub const BRIDGE_UPDATED: u32 = WM_APP + 4;
pub const OUTSIDE_DOWN: u32 = WM_APP + 6;
pub struct StartupEntry<'a>(pub(crate) &'a str);
pub const STARTUP: StartupEntry<'static> =
    StartupEntry(r"Software\Microsoft\Windows\CurrentVersion\Run");
impl StartupEntry<'_> {
    pub fn enabled(&self) -> Res<bool> {
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(self.0).as_ptr(),
                wide("SoundScene").as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if result != 0 {
            return Err(std::io::Error::from_raw_os_error(result as i32).into());
        }
        Ok(true)
    }
    pub fn apply(&self, change: Option<bool>) -> Res<Option<bool>> {
        let Some(on) = change else { return Ok(None) };
        let previous = self.enabled()?;
        if on == previous {
            return Ok(None);
        }
        let command = if on {
            Some(wide(&format!(
                "\"{}\" /background",
                std::env::current_exe()?.display()
            )))
        } else {
            None
        };
        let mut key = null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(self.0).as_ptr(),
                0,
                null(),
                0,
                KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            )
        };
        if status != 0 {
            return Err(std::io::Error::from_raw_os_error(status as i32).into());
        }
        let status = if let Some(value) = command {
            unsafe {
                RegSetValueExW(
                    key,
                    wide("SoundScene").as_ptr(),
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            }
        } else {
            unsafe { RegDeleteValueW(key, wide("SoundScene").as_ptr()) }
        };
        unsafe {
            RegCloseKey(key);
        }
        if status != 0 && status != ERROR_FILE_NOT_FOUND {
            return Err(std::io::Error::from_raw_os_error(status as i32).into());
        }
        Ok(Some(previous))
    }
}
#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "PascalCase")]
struct Target {
    root: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
static TARGETS: Mutex<Vec<Target>> = Mutex::new(Vec::new());
static TARGET_TIME: AtomicU64 = AtomicU64::new(0);
static HOST: AtomicUsize = AtomicUsize::new(0);
static PANEL: AtomicUsize = AtomicUsize::new(0);
static NATIVE_SPEAKER: AtomicBool = AtomicBool::new(false);
static SWALLOWED: AtomicBool = AtomicBool::new(false);
pub fn watch_mouse(panel: HWND, native_speaker: bool) {
    PANEL.store(panel as usize, Ordering::Release);
    NATIVE_SPEAKER.store(native_speaker, Ordering::Release);
}
pub fn connected() -> bool {
    let fresh =
        unsafe { GetTickCount64() }.saturating_sub(TARGET_TIME.load(Ordering::Acquire)) < 6500;
    fresh && TARGETS.lock().is_ok_and(|t| !t.is_empty())
}
fn on_speaker(p: POINT) -> bool {
    if unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0
        || unsafe { GetTickCount64() }.saturating_sub(TARGET_TIME.load(Ordering::Acquire)) >= 6500
    {
        return false;
    }
    let hit = TARGETS.try_lock().ok().and_then(|targets| {
        targets
            .iter()
            .find(|t| p.x >= t.left && p.x < t.right && p.y >= t.top && p.y < t.bottom)
            .copied()
    });
    hit.is_some_and(|t| unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } as usize == t.root)
}
fn mouse_event(msg: u32, point: POINT) -> bool {
    match msg {
        WM_LBUTTONUP if SWALLOWED.swap(false, Ordering::Relaxed) => {
            unsafe {
                PostMessageW(HOST.load(Ordering::Acquire) as HWND, TOGGLE, 0, 0);
            }
            true
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            // The system speaker owns the whole click, including the toggle on release.
            if msg == WM_LBUTTONDOWN && NATIVE_SPEAKER.load(Ordering::Acquire) && on_speaker(point)
            {
                SWALLOWED.store(true, Ordering::Relaxed);
                return true;
            }
            let panel = PANEL.load(Ordering::Acquire) as HWND;
            if !panel.is_null() && outside_panel(panel, point) {
                unsafe { PostMessageW(panel, OUTSIDE_DOWN, point.x as WPARAM, point.y as LPARAM) };
            }
            false
        }
        _ => false,
    }
}
fn outside_panel(panel: HWND, point: POINT) -> bool {
    unsafe {
        let capture = GetCapture();
        if !capture.is_null() && GetAncestor(capture, GA_ROOT) == panel {
            return false;
        }
        GetAncestor(WindowFromPoint(point), GA_ROOTOWNER) != panel
    }
}
unsafe extern "system" fn mouse(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    if code >= 0
        && mouse_event(msg as u32, unsafe {
            (*(param as *const MSLLHOOKSTRUCT)).pt
        })
    {
        return 1;
    }
    unsafe { CallNextHookEx(null_mut(), code, msg, param) }
}
pub fn hook(hwnd: HWND) -> HHOOK {
    HOST.store(hwnd as usize, Ordering::Release);
    SWALLOWED.store(false, Ordering::Relaxed);
    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null()), 0) }
}
unsafe extern "system" fn taskbars(hwnd: HWND, param: LPARAM) -> i32 {
    let mut class = [0u16; 96];
    let count = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    let name = String::from_utf16_lossy(&class[..count as usize]);
    if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
        unsafe {
            (*(param as *mut Vec<usize>)).push(hwnd as usize);
        }
    }
    1
}
fn locate(uia: &IUIAutomation) -> windows::core::Result<Vec<(usize, IUIAutomationElement)>> {
    let mut roots = Vec::<usize>::new();
    let mut result = Vec::new();
    unsafe {
        EnumWindows(Some(taskbars), (&mut roots as *mut Vec<usize>) as isize);
        let volume =
            uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("Volume"))?;
        let icon = uia.CreatePropertyCondition(
            UIA_AutomationIdPropertyId,
            &VARIANT::from("SystemTrayIcon"),
        )?;
        let mut condition = uia.CreateOrCondition(&volume, &icon)?;
        let mut os = OSVERSIONINFOEXW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOEXW>() as u32,
            dwBuildNumber: 22000,
            ..Default::default()
        };
        // Windows 10 also exposes legacy notification icons as unnamed-ID buttons.
        if VerifyVersionInfoW(
            &mut os,
            VER_BUILDNUMBER,
            VerSetConditionMask(0, VER_BUILDNUMBER, VER_GREATER_EQUAL as u8),
        ) == 0
        {
            let button = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )?;
            condition = uia.CreateOrCondition(&condition, &button)?;
        }
        for root in roots {
            let Ok(element) = uia.ElementFromHandle(ComHwnd(root as _)) else {
                continue;
            };
            let Ok(items) = element.FindAll(TreeScope_Descendants, &condition) else {
                continue;
            };
            for i in 0..items.Length().unwrap_or(0) {
                let Ok(node) = items.GetElement(i) else {
                    continue;
                };
                let id = node
                    .CurrentAutomationId()
                    .unwrap_or_default()
                    .to_string()
                    .to_lowercase();
                let name = node
                    .CurrentName()
                    .unwrap_or_default()
                    .to_string()
                    .to_lowercase();
                if id.contains("volume")
                    || ["扬声器", "音量", "speakers", "volume"]
                        .iter()
                        .any(|p| name.starts_with(p))
                {
                    result.push((root, node));
                }
            }
        }
    }
    Ok(result)
}
pub fn speaker_targets() -> serde_json::Value {
    let targets = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .and_then(|api: IUIAutomation| locate(&api));
    serde_json::json!(bounds(&targets.unwrap_or_default()))
}
fn bounds(found: &[(usize, IUIAutomationElement)]) -> Vec<Target> {
    let mut out = Vec::new();
    for (root, el) in found {
        unsafe {
            if IsWindow(*root as HWND) == 0 || !el.CurrentIsOffscreen().is_ok_and(|x| !x.as_bool())
            {
                continue;
            }
            let Ok(r) = el.CurrentBoundingRectangle() else {
                continue;
            };
            if (5..=100).contains(&(r.right - r.left)) && (5..=100).contains(&(r.bottom - r.top)) {
                out.push(Target {
                    root: *root,
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                });
            }
        }
    }
    out
}
pub struct Bridge {
    tx: mpsc::Sender<bool>,
    pub enabled: bool,
}
impl Bridge {
    pub fn start(hwnd: HWND) -> Self {
        let (tx, rx) = mpsc::channel();
        let window = hwnd as usize;
        thread::spawn(move || {
            let Ok(()) = (unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }) else {
                return;
            };
            bridge_loop(window, rx);
            unsafe {
                CoUninitialize();
            }
        });
        Self { tx, enabled: false }
    }
    pub fn enable(&mut self, value: bool) {
        if self.enabled != value {
            self.enabled = value;
            if !value {
                TARGET_TIME.store(0, Ordering::Release);
                TARGETS.lock().unwrap().clear();
            }
            let _ = self.tx.send(value);
        }
    }
}
fn bridge_loop(hwnd: usize, rx: mpsc::Receiver<bool>) {
    let mut enabled = false;
    let mut uia: Option<IUIAutomation> = None;
    let mut found = Vec::new();
    let mut discover = Instant::now();
    loop {
        if !enabled {
            uia = None;
            found.clear();
            match rx.recv() {
                Ok(v) => enabled = v,
                Err(_) => break,
            }
            discover = Instant::now();
            continue;
        }
        if uia.is_none() {
            uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        if let Some(api) = &uia {
            if Instant::now() >= discover {
                found = locate(api).unwrap_or_default();
                discover =
                    Instant::now() + Duration::from_secs(if found.is_empty() { 4 } else { 40 });
            }
            let current = bounds(&found);
            if current.is_empty() && !found.is_empty() {
                found.clear();
                discover = Instant::now();
            }
            let had = connected();
            let has = !current.is_empty();
            *TARGETS.lock().unwrap() = current;
            TARGET_TIME.store(unsafe { GetTickCount64() }, Ordering::Release);
            if had != has {
                unsafe {
                    PostMessageW(hwnd as HWND, BRIDGE_UPDATED, 0, 0);
                }
            }
        }
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(v) => enabled = v,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => (),
        }
    }
}
pub fn icon(instance: windows_sys::Win32::Foundation::HINSTANCE) -> HICON {
    unsafe { LoadIconW(instance, 1usize as _) }
}
pub fn tray(hwnd: HWND, add: bool, instance: windows_sys::Win32::Foundation::HINSTANCE) -> bool {
    use windows_sys::Win32::UI::Shell::*;
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = WM_APP + 5;
    data.hIcon = icon(instance);
    let tip = wide("声景 · 声音场景");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    unsafe { Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &data) != 0 }
}
fn on_tray_icon(host: HWND, point: POINT) -> bool {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: host,
        uID: 1,
        ..Default::default()
    };
    let mut rect = RECT::default();
    unsafe { Shell_NotifyIconGetRect(&id, &mut rect) == 0 && PtInRect(&rect, point) != 0 }
}
pub fn should_dismiss(panel: HWND, host: HWND, tray: bool, outside_press: Option<POINT>) -> bool {
    if let Some(point) = outside_press {
        // Our fallback tray icon will toggle the panel on button-up.
        return !tray || !on_tray_icon(host, point);
    }
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == panel {
            return false;
        }
        let mut cursor = POINT::default();
        !(tray
            && GetCursorPos(&mut cursor) != 0
            && GetAncestor(WindowFromPoint(cursor), GA_ROOT) == foreground
            && on_tray_icon(host, cursor))
    }
}
pub fn popup(hwnd: HWND) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        for (id, label) in [
            (1001, "工作场景"),
            (1002, "游戏场景"),
            (1007, "设备与偏好"),
            (2107, "退出声景"),
        ] {
            AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
        }
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        id as u32
    }
}

#[cfg(test)]
mod dismiss_tests;
