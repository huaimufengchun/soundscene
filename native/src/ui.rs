use crate::{
    desktop, drawing,
    model::{Config, Res, wide},
    worker::{self, Command, Worker},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

const CLASS: &str = "SoundScene.Native.Host";
const QUERY_SPEAKER_CLICKS: u32 = WM_APP + 7;
#[cfg(test)]
mod activation_tests;
#[cfg(test)]
mod startup_tests;
pub(crate) const TBM_GETPOS: u32 = WM_USER;
#[derive(Clone, Copy)]
enum Event {
    Update,
    Bridge,
    Open,
    Toggle,
    Reposition(usize),
    Click(u32),
    Settings(u32),
    Dismiss(usize, Option<POINT>),
    Volume(u8),
    CommitVolume,
    Menu,
    Explorer,
    Quit,
    Finished,
}
thread_local! {
    static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};
    static EXPLORER:Cell<u32>=const{Cell::new(0)};
    static SPEAKER_CLICKS:Cell<u32>=const{Cell::new(0)};
}
fn enqueue(e: Event) {
    QUEUE.with_borrow_mut(|q| q.push_back(e));
}
unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        worker::UPDATED => enqueue(Event::Update),
        worker::FINISHED => enqueue(Event::Finished),
        desktop::TOGGLE => {
            SPEAKER_CLICKS.set(SPEAKER_CLICKS.get().wrapping_add(1));
            enqueue(Event::Toggle);
        }
        QUERY_SPEAKER_CLICKS => return SPEAKER_CLICKS.get() as isize,
        desktop::BRIDGE_UPDATED => enqueue(Event::Bridge),
        WM_HOTKEY => match w {
            1 => enqueue(Event::Click(1001)),
            2 => enqueue(Event::Click(1002)),
            3 => enqueue(Event::Toggle),
            _ => (),
        },
        m if m == WM_APP + 5 => match l as u32 {
            WM_LBUTTONUP => enqueue(Event::Toggle),
            WM_RBUTTONUP | WM_CONTEXTMENU => enqueue(Event::Menu),
            _ => (),
        },
        WM_TIMER if w == 1 => {
            unsafe {
                KillTimer(hwnd, 1);
            }
            enqueue(Event::CommitVolume);
        }
        WM_CLOSE => enqueue(Event::Quit),
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION if w != 0 => enqueue(Event::Quit),
        m if EXPLORER.get() != 0 && m == EXPLORER.get() => enqueue(Event::Explorer),
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}
unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if let Some(v) = drawing::message(hwnd, msg, w, l) {
        return v;
    }
    match msg {
        WM_INITDIALOG => {
            unsafe {
                SetWindowTextW(hwnd, wide("声景 · 声音控制").as_ptr());
                if l != 0 {
                    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                    SetWindowLongPtrW(
                        hwnd,
                        GWL_EXSTYLE,
                        ((ex & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW) as isize,
                    );
                }
            }
            1
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            enqueue(Event::Reposition(hwnd as usize));
            0
        }
        WM_COMMAND if (w >> 16) == BN_CLICKED as usize => {
            enqueue(Event::Click(w as u16 as u32));
            1
        }
        WM_CLOSE => {
            enqueue(Event::Click(IDCANCEL as u32));
            1
        }
        WM_ACTIVATE if w as u16 == WA_INACTIVE as u16 => {
            enqueue(Event::Dismiss(hwnd as usize, None));
            0
        }
        desktop::OUTSIDE_DOWN => {
            enqueue(Event::Dismiss(
                hwnd as usize,
                Some(POINT {
                    x: w as i32,
                    y: l as i32,
                }),
            ));
            1
        }
        WM_HSCROLL if !((l as HWND).is_null()) => {
            let v = unsafe { SendMessageW(l as HWND, TBM_GETPOS, 0, 0) }.clamp(0, 100) as u8;
            enqueue(Event::Volume(v));
            1
        }
        _ => 0,
    }
}
unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if let Some(v) = drawing::message(hwnd, msg, w, l) {
        return v;
    }
    match msg {
        WM_INITDIALOG => 1,
        WM_CLOSE => {
            enqueue(Event::Settings(IDCANCEL as u32));
            1
        }
        WM_COMMAND if w >> 16 == BN_CLICKED as usize => {
            enqueue(Event::Settings(w as u16 as u32));
            1
        }
        _ => 0,
    }
}
fn text(hwnd: HWND, id: i32, value: &str) {
    unsafe {
        let control = GetDlgItem(hwnd, id);
        let value = wide(value);
        let mut current = [0u16; 256];
        let count = GetWindowTextW(control, current.as_mut_ptr(), current.len() as i32) as usize;
        if value[..value.len() - 1] != current[..count] {
            SetWindowTextW(control, value.as_ptr());
            InvalidateRect(control, null(), 0);
        }
    }
}
fn check(hwnd: HWND, id: i32, on: bool) {
    unsafe {
        CheckDlgButton(hwnd, id, if on { BST_CHECKED } else { BST_UNCHECKED });
    }
}
fn checked(hwnd: HWND, id: i32) -> bool {
    unsafe { IsDlgButtonChecked(hwnd, id) == BST_CHECKED }
}
fn enable(hwnd: HWND, id: i32, on: bool) {
    unsafe {
        EnableWindow(GetDlgItem(hwnd, id), on as i32);
    }
}
fn error(hwnd: HWND, msg: &str) {
    unsafe {
        MessageBoxW(
            hwnd,
            wide(msg).as_ptr(),
            wide("声景").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
fn short(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.contains("edifier") {
        return "EDIFIER B2SW".into();
    }
    if lower.contains("hyperx") {
        return "HyperX Cloud III S".into();
    }
    name.split_once('(')
        .and_then(|(_, n)| n.strip_suffix(')'))
        .unwrap_or(name)
        .to_owned()
}
fn position(hwnd: HWND, center: bool) {
    unsafe {
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let mut rect: RECT = zeroed();
        if GetMonitorInfoW(monitor, &mut info) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let work = info.rcWork;
            let (left, top) = if center {
                (
                    (work.left + work.right - width) / 2,
                    (work.top + work.bottom - height) / 2,
                )
            } else {
                // The original flyout leaves ten physical pixels on both edges.
                (
                    (work.right - width - 10).max(work.left),
                    (work.bottom - height - 10).max(work.top),
                )
            };
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                left,
                top,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
fn show_dialog(hwnd: HWND, settings: bool) {
    unsafe {
        let minimized = IsIconic(hwnd) != 0;
        let reposition = !settings
            || minimized
            || IsWindowVisible(hwnd) == 0
            || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).is_null();
        if minimized {
            ShowWindow(hwnd, SW_RESTORE);
        }
        if reposition {
            position(hwnd, settings);
        }
        // A background launcher can supply SW_HIDE for the first ShowWindow call.
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
    }
}
fn combo(hwnd: HWND, id: i32, items: &[(Option<String>, String)], current: Option<&str>) {
    unsafe { SendDlgItemMessageW(hwnd, id, CB_RESETCONTENT, 0, 0) };
    let mut selected = usize::MAX;
    for (i, (key, label)) in items.iter().enumerate() {
        unsafe {
            SendDlgItemMessageW(hwnd, id, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
        }
        if key.as_deref() == current {
            selected = i;
        }
    }
    unsafe {
        SendDlgItemMessageW(hwnd, id, CB_SETCURSEL, selected, 0);
    }
}
fn choice(hwnd: HWND, id: i32, items: &[(Option<String>, String)]) -> Option<String> {
    let n = unsafe { SendDlgItemMessageW(hwnd, id, CB_GETCURSEL, 0, 0) };
    items.get(n as usize).and_then(|x| x.0.clone())
}
fn keep_offline(items: &mut Vec<(Option<String>, String)>, key: &Option<String>, scene: &str) {
    if key.is_some() && !items.iter().any(|(id, _)| id == key) {
        items.push((key.clone(), format!("{scene}原设备（未连接）")));
    }
}
#[derive(Default, PartialEq)]
struct SettingsForm {
    devices: [i32; 4],
    native_speaker: bool,
    startup: bool,
}
impl SettingsForm {
    fn read(h: HWND) -> Self {
        Self {
            devices: [2101, 2102, 2103, 2104]
                .map(|id| unsafe { SendDlgItemMessageW(h, id, CB_GETCURSEL, 0, 0) as i32 }),
            native_speaker: checked(h, 2105),
            startup: checked(h, 2106),
        }
    }
    fn audio_changed(&self, initial: &Self) -> bool {
        self.devices != initial.devices || self.native_speaker != initial.native_speaker
    }
    fn startup_change(&self, initial: &Self) -> Option<bool> {
        (self.startup != initial.startup).then_some(self.startup)
    }
    fn needs_settings_window(&self, h: HWND, saving: bool) -> bool {
        (unsafe { IsWindowVisible(h) != 0 }) || saving || Self::read(h) != *self
    }
}
struct Gui {
    host: HWND,
    instance: HINSTANCE,
    panel: HWND,
    settings: HWND,
    worker: Worker,
    bridge: desktop::Bridge,
    hook: HHOOK,
    tray: bool,
    preview: bool,
    present: bool,
    hotkeys_ok: bool,
    output: Option<String>,
    pending: Option<(String, u8)>,
    outputs: Vec<(Option<String>, String)>,
    inputs: Vec<(Option<String>, String)>,
    initial_form: SettingsForm,
    waiting_for_devices: bool,
    saving: Option<u64>,
    seq: u64,
    closing: bool,
}
impl Gui {
    fn new(
        host: HWND,
        instance: HINSTANCE,
        worker: Worker,
        preview: bool,
        present: bool,
        hotkeys_ok: bool,
    ) -> Self {
        Self {
            host,
            instance,
            panel: null_mut(),
            settings: null_mut(),
            worker,
            bridge: desktop::Bridge::start(host),
            hook: null_mut(),
            tray: false,
            preview,
            present,
            hotkeys_ok,
            output: None,
            pending: None,
            outputs: vec![],
            inputs: vec![],
            initial_form: SettingsForm::default(),
            waiting_for_devices: false,
            saving: None,
            seq: 0,
            closing: false,
        }
    }
    fn open(&mut self) -> Res<()> {
        unsafe {
            if !self.settings.is_null() {
                if self
                    .initial_form
                    .needs_settings_window(self.settings, self.saving.is_some())
                {
                    show_dialog(self.settings, true);
                    return Ok(());
                }
                // A hidden, unedited settings dialog should not take over a speaker click.
                self.close_settings(false);
            }
            if self.panel.is_null() {
                self.panel = CreateDialogParamW(
                    self.instance,
                    101usize as _,
                    null_mut(),
                    Some(panel_proc),
                    (self.present || self.preview) as isize,
                );
                if self.panel.is_null() {
                    return Err(std::io::Error::last_os_error().into());
                }
                SendDlgItemMessageW(self.panel, 1004, TBM_SETRANGE, 1, 100 << 16);
            }
            self.update();
            show_dialog(self.panel, false);
            self.bridge_ui();
            self.worker.send(Command::Refresh);
        }
        Ok(())
    }
    fn hide(&mut self) {
        if !self.panel.is_null() {
            let panel = std::mem::replace(&mut self.panel, null_mut());
            self.bridge_ui();
            unsafe {
                DestroyWindow(panel);
            }
            self.present = false;
        }
    }
    fn watched_panel(&self) -> HWND {
        if !self.preview
            && self.settings.is_null()
            && !self.panel.is_null()
            && unsafe { IsWindowVisible(self.panel) } != 0
        {
            self.panel
        } else {
            null_mut()
        }
    }
    fn bridge_ui(&mut self) {
        if self.preview || self.closing {
            return;
        }
        let speaker = self.bridge.enabled && desktop::connected();
        let panel = self.watched_panel();
        desktop::watch_mouse(panel, speaker);
        let need_hook = speaker || !panel.is_null();
        if need_hook && self.hook.is_null() {
            self.hook = desktop::hook(self.host);
        } else if !need_hook && !self.hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.hook);
            }
            self.hook = null_mut();
        }
        let show_tray = !speaker || self.hook.is_null();
        if self.tray != show_tray && desktop::tray(self.host, show_tray, self.instance) {
            self.tray = show_tray;
        }
        if !self.panel.is_null() {
            let status = if !self.hotkeys_ok {
                "部分快捷键已被占用"
            } else if !show_tray {
                "已连接系统喇叭"
            } else if self.tray {
                "托盘入口已启用"
            } else {
                "快捷键入口已启用"
            };
            text(self.panel, 116, status);
        }
    }
    fn update(&mut self) {
        let v = self.worker.view.lock().unwrap().clone();
        if !self.settings.is_null() && self.waiting_for_devices && v.ready {
            self.load_settings_devices(&v);
            self.initial_form.devices = SettingsForm::read(self.settings).devices;
        }
        if !self.preview {
            self.bridge.enable(v.config.native_speaker);
        }
        self.bridge_ui();
        if let Some(id) = self.saving
            && let Some((done, ok)) = v.saved
            && done == id
        {
            self.saving = None;
            if ok {
                self.close_settings(true);
            } else {
                enable(self.settings, IDOK, true);
                error(self.settings, &v.error);
            }
        }
        if self.panel.is_null() {
            return;
        }
        let h = self.panel;
        let st = &v.state;
        for (id, profile, key) in [
            (1001, &v.config.work, "工作"),
            (1002, &v.config.game, "游戏"),
        ] {
            let name = st
                .device(profile.output_id.as_deref())
                .map(|d| short(&d.name))
                .unwrap_or_else(|| "未连接".into());
            let active = profile.output_id.is_some() && st.outputs[1] == profile.output_id;
            let selected = if active { "\n当前使用" } else { "" };
            text(h, id, &format!("{key}\n{name}{selected}"));
            enable(h, id, !self.preview && v.ready);
        }
        let mode = if st.outputs[1].is_none() {
            "等待输出设备"
        } else if st.outputs[1] == v.config.work.output_id {
            "工作模式"
        } else if st.outputs[1] == v.config.game.output_id {
            "游戏模式"
        } else {
            "其他输出"
        };
        text(h, 111, mode);
        let output = st.output();
        let new_id = output.map(|d| d.id.clone());
        if new_id != self.output {
            self.pending = None;
            self.output = new_id;
        }
        text(
            h,
            112,
            &output
                .map(|d| short(&d.name))
                .unwrap_or_else(|| "没有可用的输出设备".into()),
        );
        text(
            h,
            1003,
            if output.is_some_and(|d| d.muted) {
                "取消静音"
            } else {
                "静音"
            },
        );
        let volume = self.pending.as_ref().map(|x| x.1).unwrap_or_else(|| {
            output
                .map(|d| (d.volume * 100.0).round() as u8)
                .unwrap_or(0)
        });
        text(h, 113, &format!("{volume}%"));
        unsafe {
            if self.pending.is_none()
                && SendDlgItemMessageW(h, 1004, TBM_GETPOS, 0, 0) != volume as isize
            {
                SendDlgItemMessageW(h, 1004, TBM_SETPOS, 1, volume as isize);
            }
        }
        enable(h, 1003, !self.preview && output.is_some());
        enable(h, 1004, !self.preview && output.is_some());
        let mic = st
            .device(st.inputs[1].as_deref())
            .map(|d| short(&d.name))
            .unwrap_or_else(|| "没有可用的麦克风".into());
        text(
            h,
            114,
            &if st.recording.is_empty() {
                mic
            } else {
                format!("{mic} · 正在使用")
            },
        );
        check(h, 1005, v.config.auto_quiet);
        enable(h, 1005, !self.preview);
        let status = if !v.error.is_empty() {
            &v.error
        } else if !v.ready {
            "正在连接音频设备…"
        } else if v.quiet {
            "录音中 · 结束后恢复音箱"
        } else if !v.config.auto_quiet {
            "已关闭，可手动控制工作音箱。"
        } else if mode == "游戏模式" {
            "游戏模式下，耳机照常播放。"
        } else {
            "工作音箱在录音时静音，结束后恢复。"
        };
        text(h, 115, status);
        if self.preview {
            text(h, 116, "只读预览");
        }
    }
    fn load_settings_devices(&mut self, v: &worker::View) {
        let h = self.settings;
        self.outputs = v
            .state
            .devices
            .iter()
            .filter(|d| !d.input)
            .map(|d| (Some(d.id.clone()), d.name.clone()))
            .collect();
        self.inputs = vec![(None, "保持当前麦克风".into())];
        self.inputs.extend(
            v.state
                .devices
                .iter()
                .filter(|d| d.input)
                .map(|d| (Some(d.id.clone()), d.name.clone())),
        );
        for (name, profile) in [("工作", &v.config.work), ("游戏", &v.config.game)] {
            keep_offline(&mut self.outputs, &profile.output_id, name);
            keep_offline(&mut self.inputs, &profile.input_id, name);
        }
        combo(h, 2101, &self.outputs, v.config.work.output_id.as_deref());
        combo(h, 2102, &self.inputs, v.config.work.input_id.as_deref());
        combo(h, 2103, &self.outputs, v.config.game.output_id.as_deref());
        combo(h, 2104, &self.inputs, v.config.game.input_id.as_deref());
        for id in [2101, 2102, 2103, 2104] {
            enable(h, id, v.ready);
        }
        self.waiting_for_devices = !v.ready;
    }
    fn open_settings(&mut self) -> Res<()> {
        if !self.settings.is_null() {
            show_dialog(self.settings, true);
            return Ok(());
        }
        if self.panel.is_null() {
            self.open()?;
        }
        let v = self.worker.view.lock().unwrap().clone();
        unsafe {
            let h = CreateDialogParamW(
                self.instance,
                102usize as _,
                null_mut(),
                Some(settings_proc),
                0,
            );
            if h.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            self.settings = h;
            check(h, 2105, v.config.native_speaker);
            match desktop::STARTUP.enabled() {
                Ok(on) => check(h, 2106, on),
                Err(_) => {
                    text(h, 2106, "开机自启动（无法读取）");
                    enable(h, 2106, false);
                }
            }
            self.load_settings_devices(&v);
            self.initial_form = SettingsForm::read(h);
            enable(h, IDOK, !self.preview);
            enable(h, 2107, !self.preview);
            EnableWindow(self.panel, 0);
            ShowWindow(self.panel, SW_HIDE);
            self.bridge_ui();
            show_dialog(h, true);
        }
        Ok(())
    }
    fn close_settings(&mut self, reopen: bool) {
        if self.settings.is_null() {
            return;
        }
        unsafe {
            EnableWindow(self.panel, 1);
            DestroyWindow(self.settings);
        }
        self.settings = null_mut();
        self.saving = None;
        if reopen {
            let _ = self.open();
        } else {
            self.hide();
        }
    }
    fn settings_click(&mut self, id: u32) {
        if self.settings.is_null() || self.saving.is_some() {
            return;
        }
        if id == IDCANCEL as u32 {
            self.close_settings(self.preview);
            return;
        }
        if self.preview {
            return;
        }
        if id == 2107 {
            self.quit();
            return;
        }
        if id != IDOK as u32 {
            return;
        }
        let h = self.settings;
        let form = SettingsForm::read(h);
        let startup = form.startup_change(&self.initial_form);
        if !form.audio_changed(&self.initial_form) {
            match desktop::STARTUP.apply(startup) {
                Ok(_) => self.close_settings(true),
                Err(e) => error(h, &format!("无法保存开机自启动设置：{e}")),
            }
            return;
        }
        let mut cfg = self.worker.view.lock().unwrap().config.clone();
        cfg.work.output_id = choice(h, 2101, &self.outputs);
        cfg.game.output_id = choice(h, 2103, &self.outputs);
        if cfg.work.output_id.is_none()
            || cfg.game.output_id.is_none()
            || cfg.work.output_id == cfg.game.output_id
        {
            error(h, "请选择两个不同的输出设备。");
            return;
        }
        cfg.work.input_id = choice(h, 2102, &self.inputs);
        cfg.game.input_id = choice(h, 2104, &self.inputs);
        cfg.native_speaker = form.native_speaker;
        self.seq += 1;
        self.saving = Some(self.seq);
        enable(h, IDOK, false);
        self.worker
            .send(Command::Save(self.seq, Box::new(cfg), startup));
    }
    fn quit(&mut self) {
        if !self.closing {
            self.closing = true;
            self.worker.send(Command::Quit);
        }
    }
    fn event(&mut self, e: Event) -> Res<bool> {
        if self.closing && !matches!(e, Event::Finished) {
            return Ok(true);
        }
        match e {
            Event::Finished => return Ok(false),
            Event::Quit => self.quit(),
            Event::Open => self.open()?,
            Event::Reposition(h) => {
                if !self.panel.is_null() && self.panel as usize == h {
                    position(self.panel, false);
                }
            }
            Event::Toggle => {
                if !self.settings.is_null() || unsafe { IsWindowVisible(self.panel) } == 0 {
                    self.open()?;
                } else {
                    self.hide();
                }
            }
            Event::Update => self.update(),
            Event::Bridge => self.bridge_ui(),
            Event::Explorer => {
                self.tray = false;
                self.bridge_ui();
            }
            Event::Menu => {
                let id = desktop::popup(self.host);
                if id != 0 {
                    enqueue(Event::Click(id));
                }
            }
            Event::Settings(id) => self.settings_click(id),
            Event::Dismiss(h, point) => {
                if self.watched_panel() as usize == h
                    && unsafe { IsWindowEnabled(self.panel) } != 0
                    && desktop::should_dismiss(self.panel, self.host, self.tray, point)
                {
                    self.hide();
                }
            }
            Event::Volume(value) => {
                if !self.preview
                    && let Some(id) = &self.output
                {
                    self.pending = Some((id.clone(), value));
                    text(self.panel, 113, &format!("{value}%"));
                    unsafe {
                        SetTimer(self.host, 1, 75, None);
                    }
                }
            }
            Event::CommitVolume => {
                if let Some((id, v)) = self.pending.take() {
                    self.worker.send(Command::Volume(id, v));
                }
            }
            Event::Click(id) => match id {
                2 => {
                    if self.preview {
                        self.quit();
                    } else {
                        self.hide();
                    }
                }
                1001 | 1002 if !self.preview => self.worker.send(Command::Scene(id == 1002)),
                1003 if !self.preview => {
                    if let Some(id) = &self.output {
                        self.worker.send(Command::Mute(id.clone()));
                    }
                }
                1005 if !self.preview => {
                    self.worker.send(Command::Quiet(checked(self.panel, 1005)))
                }
                1006 => {
                    unsafe {
                        ShellExecuteW(
                            self.host,
                            wide("open").as_ptr(),
                            wide("ms-settings:sound").as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                    }
                    self.hide();
                }
                1007 => self.open_settings()?,
                2107 if !self.preview => self.quit(),
                _ => (),
            },
        }
        Ok(true)
    }
}
pub fn panel_diagnostics() -> serde_json::Value {
    unsafe {
        let host = FindWindowW(wide(CLASS).as_ptr(), null());
        if host.is_null() {
            return serde_json::Value::Null;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(host, &mut owner);
        let dialog = |name: &str| {
            let title = wide(name);
            let class = wide("#32770");
            let mut window = null_mut();
            loop {
                window = FindWindowExW(null_mut(), window, class.as_ptr(), title.as_ptr());
                let mut process = 0;
                if window.is_null()
                    || (GetWindowThreadProcessId(window, &mut process) != 0 && process == owner)
                {
                    break window;
                }
            }
        };
        let panel = dialog("声景 · 声音控制");
        let settings = dialog("声景 · 设备与偏好");
        let mut clicks = 0;
        let responsive = SendMessageTimeoutW(
            host,
            QUERY_SPEAKER_CLICKS,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            300,
            &mut clicks,
        ) != 0;
        let mut info = serde_json::json!({"Visible":IsWindowVisible(panel)!=0, "HostResponsive":responsive, "SpeakerClicks":responsive.then_some(clicks),
            "SettingsOpen":!settings.is_null(), "SettingsVisible":IsWindowVisible(settings)!=0,
            "SettingsMinimized":IsIconic(settings)!=0});
        if panel.is_null() {
            return info;
        }
        let mut r = RECT::default();
        let mut screen = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetWindowRect(panel, &mut r) == 0
            || GetMonitorInfoW(
                MonitorFromWindow(panel, MONITOR_DEFAULTTONEAREST),
                &mut screen,
            ) == 0
        {
            return info;
        }
        let work = screen.rcWork;
        let ex = GetWindowLongPtrW(panel, GWL_EXSTYLE) as u32;
        info["Enabled"] = (IsWindowEnabled(panel) != 0).into();
        info["Bounds"] = serde_json::json!([r.left, r.top, r.right, r.bottom]);
        info["WorkArea"] = serde_json::json!([work.left, work.top, work.right, work.bottom]);
        info["RightGapPx"] = (work.right - r.right).into();
        info["BottomGapPx"] = (work.bottom - r.bottom).into();
        info["ToolWindow"] = (ex & WS_EX_TOOLWINDOW != 0).into();
        info
    }
}
pub fn request_quit() -> Res<()> {
    let hwnd = unsafe { FindWindowW(wide(CLASS).as_ptr(), null()) };
    if hwnd.is_null() {
        return Err("原生版未运行。".into());
    }
    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn launch(
    dir: PathBuf,
    config: Config,
    background: bool,
    present: bool,
    preview: bool,
) -> Res<()> {
    unsafe {
        let suffix = if preview { ".Preview" } else { "" };
        let signal = CreateEventW(
            null(),
            0,
            0,
            wide(&format!(r"Local\SoundScene.Show{suffix}")).as_ptr(),
        );
        if signal.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let _signal = Handle(signal);
        let m = CreateMutexW(
            null(),
            0,
            wide(&format!(r"Local\SoundScene.Instance{suffix}")).as_ptr(),
        );
        if m.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let _mutex = Handle(m);
        if existing {
            if !background && SetEvent(signal) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            return Ok(());
        }
        let instance = GetModuleHandleW(null());
        let class = wide(if preview {
            "SoundScene.Native.Preview"
        } else {
            CLASS
        });
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(host_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = desktop::icon(instance);
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let ic = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&ic);
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("SoundScene").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if host.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        EXPLORER.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        let mut hotkeys_ok = true;
        if !preview {
            for (id, key) in [(1, 0x31), (2, 0x32), (3, 0x41)] {
                hotkeys_ok &=
                    RegisterHotKey(host, id, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, key) != 0;
            }
        }
        let worker = Worker::start(host as usize, dir, config, preview);
        let mut app = Gui::new(host, instance, worker, preview, present, hotkeys_ok);
        if !background {
            enqueue(Event::Open);
        }
        let outcome = (|| -> Res<()> {
            loop {
                loop {
                    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
                    let Some(e) = e else {
                        break;
                    };
                    if !app.event(e)? {
                        return Ok(());
                    }
                }
                let wait = MsgWaitForMultipleObjectsEx(
                    1,
                    &signal,
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if wait == WAIT_OBJECT_0 {
                    enqueue(Event::Open);
                    continue;
                }
                if wait == WAIT_FAILED {
                    return Err(std::io::Error::last_os_error().into());
                }
                let mut msg: MSG = zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return Ok(());
                    }
                    let dialog = if !app.settings.is_null() {
                        app.settings
                    } else {
                        app.panel
                    };
                    if dialog.is_null() || IsDialogMessageW(dialog, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        })();
        app.closing = true;
        if !preview {
            desktop::watch_mouse(null_mut(), false);
        }
        if !app.hook.is_null() {
            UnhookWindowsHookEx(app.hook);
        }
        if app.tray {
            desktop::tray(host, false, instance);
        }
        if !preview {
            for n in 1..=3 {
                UnregisterHotKey(host, n);
            }
        }
        app.worker.join();
        app.close_settings(false);
        app.hide();
        DestroyWindow(host);
        outcome
    }
}
