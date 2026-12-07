use crate::{
    PRODUCT,
    config::{Config, Hotkey},
    diagnostics::{directory, log},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    fs, io,
    mem::size_of,
    ptr::null_mut,
    rc::Rc,
    sync::mpsc::Sender,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{
        HiDpi::GetDpiForWindow,
        Input::{Ime::*, KeyboardAndMouse::*},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const TRAY_MESSAGE: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const SUBCLASS_ID: usize = 1;
pub const DEFAULT_WIDTH: i32 = 402;
pub const COMPACT_HEIGHT: i32 = 44;

pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> io::Result<Option<Self>> {
        // Names are scoped to a Windows session, not to the EXE's path.
        let name = wide(r"Local\Noban.ChatOverlay.Singleton");
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            let error = GetLastError();
            if mutex.is_null() {
                return Err(io::Error::from_raw_os_error(error as i32));
            }
            let guard = Self(mutex);
            Ok((error != ERROR_ALREADY_EXISTS).then_some(guard))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub enum Event {
    Hotkey,
    Preview,
    Settings,
    Confirm,
    Dismiss,
    Exit,
    SavePosition,
}

#[derive(Clone)]
pub struct Desktop {
    hwnd: HWND,
    bridge: Rc<Bridge>,
}

pub struct HotkeyPause {
    desktop: Desktop,
    previously_active: [Option<Hotkey>; 2],
}

impl Drop for HotkeyPause {
    fn drop(&mut self) {
        if unsafe { IsWindow(self.desktop.hwnd) } != 0 {
            self.desktop.register_hotkeys(self.previously_active);
        }
    }
}

enum WindowAction {
    Show { anchor: HWND, activate: bool },
    Raise,
    FitHeight,
    Hide,
    SwitchToGame(HWND),
    RemoveTray,
}

struct Bridge {
    actions: RefCell<Vec<WindowAction>>,
    content_height: Cell<i32>,
    events: Sender<Event>,
    shortcut_label: RefCell<String>,
    active_hotkeys: Cell<[Option<Hotkey>; 2]>,
    taskbar_created: u32,
    composing: Cell<bool>,
    ime_key: Cell<bool>,
    pending: Cell<u16>,
}

impl Desktop {
    pub fn attach(
        window: &gpui::Window,
        events: Sender<Event>,
        config: &Config,
    ) -> anyhow::Result<Self> {
        let hotkeys = config.hotkeys()?;
        let raw_handle = HasWindowHandle::window_handle(window)
            .map_err(|error| anyhow::anyhow!("无法取得窗口句柄：{error:?}"))?;
        let RawWindowHandle::Win32(handle) = raw_handle.as_raw() else {
            anyhow::bail!("无法取得 Win32 窗口句柄");
        };
        let hwnd = handle.hwnd.get() as HWND;
        let bridge = Rc::new(Bridge {
            actions: RefCell::new(Vec::new()),
            content_height: Cell::new(COMPACT_HEIGHT),
            events,
            shortcut_label: RefCell::new(String::new()),
            active_hotkeys: Cell::new([None, None]),
            taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
            composing: Cell::new(false),
            ime_key: Cell::new(false),
            pending: Cell::new(0),
        });
        let raw = Rc::into_raw(bridge.clone());
        unsafe {
            if SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, raw as usize) == 0 {
                drop(Rc::from_raw(raw));
                return Err(io::Error::last_os_error().into());
            }
            // Explorer may be unelevated while this window is elevated.
            let allowed = ChangeWindowMessageFilterEx(hwnd, TRAY_MESSAGE, MSGFLT_ALLOW, null_mut());
            if allowed == 0 {
                log(format_args!(
                    "tray message filter: {:?}",
                    io::Error::last_os_error().raw_os_error()
                ));
            }
            if bridge.taskbar_created != 0 {
                ChangeWindowMessageFilterEx(hwnd, bridge.taskbar_created, MSGFLT_ALLOW, null_mut());
            }
        }
        let desktop = Self { hwnd, bridge };
        let active = desktop.register_hotkeys(hotkeys);
        desktop.update_shortcut_label(config, active);
        add_tray(hwnd, &desktop.bridge);
        Ok(desktop)
    }

    fn register_hotkeys(&self, hotkeys: [Option<Hotkey>; 2]) -> [Option<Hotkey>; 2] {
        let [primary, backup] = hotkeys;
        let active = [
            primary.filter(|hotkey| register(self.hwnd, 1, *hotkey)),
            backup.filter(|hotkey| register(self.hwnd, 2, *hotkey)),
        ];
        self.bridge.active_hotkeys.set(active);
        active
    }

    pub fn pause_hotkeys(&self) -> HotkeyPause {
        self.unregister_hotkeys();
        HotkeyPause {
            desktop: self.clone(),
            previously_active: self.bridge.active_hotkeys.replace([None, None]),
        }
    }

    fn unregister_hotkeys(&self) {
        unsafe {
            UnregisterHotKey(self.hwnd, 1);
            UnregisterHotKey(self.hwnd, 2);
        }
    }

    fn update_shortcut_label(&self, config: &Config, active: [Option<Hotkey>; 2]) {
        let label = [config.primary.as_str(), config.backup.as_str()]
            .into_iter()
            .zip(active)
            .filter_map(|(name, key)| key.map(|_| name))
            .collect::<Vec<_>>()
            .join(" / ");
        *self.bridge.shortcut_label.borrow_mut() = if label.is_empty() {
            "快捷键未注册".into()
        } else {
            label
        };
    }

    pub fn apply_hotkeys(&self, next: &Config) -> anyhow::Result<()> {
        let requested = next.hotkeys()?;
        let previous = self.bridge.active_hotkeys.get();
        if requested != previous {
            self.unregister_hotkeys();
            let active = self.register_hotkeys(requested);
            if active != requested {
                self.unregister_hotkeys();
                self.register_hotkeys(previous);
                anyhow::bail!(
                    "{}注册失败，可能已被占用。",
                    if active[0] != requested[0] {
                        "主快捷键"
                    } else {
                        "备用快捷键"
                    }
                );
            }
        }
        self.update_shortcut_label(next, requested);
        let data = fill_tray(self.hwnd, &self.bridge);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        Ok(())
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    // Win32 can synchronously call GPUI's move/resize callbacks. Apply window
    // changes after releasing the GPUI App borrow, never from a view update.
    pub fn configure_frame(&self) {
        let hwnd = self.hwnd;
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (style & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                style & !((WS_MAXIMIZEBOX | WS_CAPTION) as isize),
            );
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
            let icon = app_icon();
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
        }
    }

    pub fn apply_window_actions(&self) {
        let actions = self.bridge.actions.take();
        for action in actions {
            match action {
                WindowAction::Show { anchor, activate } => {
                    if activate || foreground() == anchor {
                        self.show_now(anchor, activate);
                    }
                }
                WindowAction::Raise => self.raise_now(),
                WindowAction::FitHeight => self.fit_height_now(),
                WindowAction::Hide => unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                },
                WindowAction::SwitchToGame(game) => {
                    if foreground() == self.hwnd {
                        unsafe {
                            let switched = SetForegroundWindow(game) != 0;
                            log(format_args!("send: foreground request accepted={switched}"));
                            ShowWindow(self.hwnd, SW_HIDE);
                        }
                    }
                }
                WindowAction::RemoveTray => unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &tray_data(self.hwnd));
                },
            }
        }
    }

    pub fn remove_tray(&self) {
        self.bridge
            .actions
            .borrow_mut()
            .push(WindowAction::RemoveTray);
    }

    pub fn switch_to_game(&self, game: HWND) {
        self.bridge
            .actions
            .borrow_mut()
            .push(WindowAction::SwitchToGame(game));
    }

    pub fn composing(&self) -> bool {
        self.bridge.ime_key.get() || self.bridge.composing.get() || has_composition(self.hwnd)
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    pub fn show(&self, anchor: HWND, activate: bool) {
        self.bridge
            .actions
            .borrow_mut()
            .push(WindowAction::Show { anchor, activate });
    }

    pub fn raise(&self) {
        self.bridge.actions.borrow_mut().push(WindowAction::Raise);
    }

    pub fn hide(&self) {
        self.bridge.actions.borrow_mut().push(WindowAction::Hide);
    }

    fn show_now(&self, anchor: HWND, activate: bool) {
        self.place(anchor);
        unsafe {
            ShowWindow(
                self.hwnd,
                if activate { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
            if activate {
                if SetForegroundWindow(self.hwnd) == 0 && foreground() != self.hwnd {
                    log("overlay shown but activation was refused");
                }
            } else {
                self.raise_now();
            }
        }
    }

    fn raise_now(&self) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    pub fn set_content_height(&self, height: i32) {
        if self.bridge.content_height.replace(height) != height {
            self.bridge
                .actions
                .borrow_mut()
                .push(WindowAction::FitHeight);
        }
    }

    pub fn save_position(&self) {
        self.bridge
            .actions
            .borrow_mut()
            .push(WindowAction::FitHeight);
        let Some(bounds) = rect(self.hwnd) else {
            return;
        };
        let Some(dir) = directory() else { return };
        if fs::create_dir_all(&dir).is_ok() {
            let value = format!(
                "{},{},{},{}",
                bounds.left, bounds.top, bounds.right, bounds.bottom
            );
            if let Err(e) = fs::write(dir.join("rust-window.txt"), value) {
                log(format_args!("save position: {:?}", e.raw_os_error()));
            }
        }
    }

    fn outer_height(&self) -> i32 {
        let logical = self.bridge.content_height.get();
        let mut client = RECT::default();
        let frame = match rect(self.hwnd) {
            Some(outer) if unsafe { GetClientRect(self.hwnd, &mut client) } != 0 => {
                ((outer.bottom - outer.top) - (client.bottom - client.top)).max(0)
            }
            _ => 0,
        };
        to_device_pixels(self.hwnd, logical) + frame
    }

    fn fit_height_now(&self) {
        if !self.visible() {
            return;
        }
        let Some(rect) = rect(self.hwnd) else { return };
        let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        let Some(area) = work_area(monitor) else {
            return;
        };
        let height = self.outer_height().min(area.bottom - area.top);
        if rect.bottom - rect.top == height {
            return;
        }
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                rect.left,
                rect.top.clamp(area.top, area.bottom - height),
                rect.right - rect.left,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    fn place(&self, anchor: HWND) {
        let mut cursor = POINT::default();
        let anchor_monitor = unsafe {
            if anchor.is_null() {
                GetCursorPos(&mut cursor);
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST)
            }
        };
        let Some(anchor_area) = work_area(anchor_monitor) else {
            return;
        };
        let saved = load_position();
        let saved_area =
            saved.and_then(|r| work_area(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }));
        let area = saved_area.unwrap_or(anchor_area);
        let width = saved
            .map_or_else(
                || to_device_pixels(self.hwnd, DEFAULT_WIDTH),
                |r| r.right - r.left,
            )
            .max(1)
            .min(area.right - area.left);
        let height = self.outer_height().max(1).min(area.bottom - area.top);
        let (x, y) = match (saved, saved_area) {
            (Some(r), Some(_)) => (r.left, r.top),
            _ => {
                let center = rect(anchor).unwrap_or(area);
                (
                    (center.left + center.right - width) / 2,
                    (center.top + center.bottom - height) / 2,
                )
            }
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                x.clamp(area.left, area.right - width),
                y.clamp(area.top, area.bottom - height),
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

fn register(hwnd: HWND, id: i32, hotkey: Hotkey) -> bool {
    let ok = unsafe {
        RegisterHotKey(
            hwnd,
            id,
            hotkey.modifiers | MOD_NOREPEAT,
            u32::from(hotkey.key),
        ) != 0
    };
    let error = (!ok)
        .then(|| io::Error::last_os_error().raw_os_error())
        .flatten();
    log(format_args!("hotkey slot {id}: ok={ok} error={error:?}"));
    ok
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // Callbacks can re-enter (e.g. the tray menu runs a nested Windows loop).
    let raw = data as *const Bridge;
    let bridge = unsafe {
        Rc::increment_strong_count(raw);
        Rc::from_raw(raw)
    };
    let emit = |event| {
        let _ = bridge.events.send(event);
    };
    match message {
        WM_HOTKEY if wparam == 1 || wparam == 2 => {
            emit(Event::Hotkey);
            return 0;
        }
        TRAY_MESSAGE => {
            match lparam as u32 {
                WM_LBUTTONUP => emit(Event::Preview),
                WM_RBUTTONUP => {
                    if let Some(event) = tray_menu(hwnd) {
                        emit(event);
                    }
                }
                _ => {}
            }
            return 0;
        }
        WM_CLOSE => {
            emit(Event::Dismiss);
            return 0;
        }
        WM_EXITSIZEMOVE => emit(Event::SavePosition),
        WM_IME_STARTCOMPOSITION => {
            bridge.composing.set(true);
            bridge.pending.set(0);
        }
        WM_IME_COMPOSITION => bridge.pending.set(0),
        WM_IME_ENDCOMPOSITION => {
            bridge.composing.set(false);
            bridge.pending.set(0);
        }
        WM_KILLFOCUS => {
            bridge.composing.set(false);
            bridge.pending.set(0);
        }
        // GPUI translates VK_PROCESSKEY into the physical keystroke. Never
        // bind its Enter action: IME-owned Enter would look like normal Enter.
        WM_KEYDOWN if wparam == VK_PROCESSKEY as usize => {
            bridge.pending.set(0);
            if unsafe { ImmGetVirtualKey(hwnd) } == u32::from(VK_RETURN) && lparam & (1 << 30) == 0
            {
                log("IME: Enter belongs to input method");
            }
            // GPUI maps VK_PROCESSKEY to the physical key before invoking its
            // handlers. Keep IME-owned arrows out of history navigation.
            let previous = bridge.ime_key.replace(true);
            let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            bridge.ime_key.set(previous);
            return result;
        }
        WM_KEYDOWN if matches!(wparam as u16, VK_RETURN | VK_ESCAPE) => {
            if !bridge.composing.get() && !has_composition(hwnd) {
                if lparam & (1 << 30) == 0
                    && ![VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                        .into_iter()
                        .any(down)
                {
                    bridge.pending.set(wparam as u16);
                }
                return 0;
            }
            if wparam == VK_RETURN as usize && lparam & (1 << 30) == 0 {
                log("IME: Enter ignored during composition");
            }
        }
        WM_KEYUP if matches!(wparam as u16, VK_RETURN | VK_ESCAPE) => {
            if bridge.pending.replace(0) == wparam as u16
                && !bridge.composing.get()
                && !has_composition(hwnd)
            {
                emit(if wparam as u16 == VK_RETURN {
                    Event::Confirm
                } else {
                    Event::Dismiss
                });
                return 0;
            }
        }
        WM_NCDESTROY => unsafe {
            UnregisterHotKey(hwnd, 1);
            UnregisterHotKey(hwnd, 2);
            Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
            RemoveWindowSubclass(hwnd, Some(subclass), id);
            drop(Rc::from_raw(raw)); // release the window's reference
        },
        _ if message != 0 && message == bridge.taskbar_created => add_tray(hwnd, &bridge),
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn has_composition(hwnd: HWND) -> bool {
    unsafe {
        let ime = ImmGetContext(hwnd);
        if ime.is_null() {
            return false;
        }
        let active = ImmGetCompositionStringW(ime, GCS_COMPSTR, null_mut(), 0) > 0;
        ImmReleaseContext(hwnd, ime);
        active
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    }
}

fn fill_tray(hwnd: HWND, bridge: &Bridge) -> NOTIFYICONDATAW {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY_MESSAGE;
    data.hIcon = app_icon();
    let tip = wide(&format!("{PRODUCT} · {}", bridge.shortcut_label.borrow()));
    let count = tip.len().min(data.szTip.len() - 1);
    data.szTip[..count].copy_from_slice(&tip[..count]);
    data
}

fn add_tray(hwnd: HWND, bridge: &Bridge) {
    let data = fill_tray(hwnd, bridge);
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        log(format_args!(
            "tray add failed: {:?}",
            io::Error::last_os_error().raw_os_error()
        ));
    }
}

fn app_icon() -> HICON {
    unsafe {
        let icon = LoadIconW(GetModuleHandleW(std::ptr::null()), 101_usize as *const u16);
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

fn to_device_pixels(hwnd: HWND, logical: i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    (logical * if dpi == 0 { 96 } else { dpi as i32 } + 48) / 96
}

fn tray_menu(hwnd: HWND) -> Option<Event> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        AppendMenuW(menu, MF_STRING, 1, wide("设置").as_ptr());
        AppendMenuW(menu, MF_STRING, 2, wide("退出").as_ptr());
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match command {
            1 => Some(Event::Settings),
            2 => Some(Event::Exit),
            _ => None,
        }
    }
}

pub fn show_fatal(message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide(PRODUCT).as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    (!hwnd.is_null() && unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcWork)
}

fn load_position() -> Option<RECT> {
    let data = fs::read_to_string(directory()?.join("rust-window.txt")).ok()?;
    let values: Vec<i32> = data
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [left, top, right, bottom] = values.as_slice() else {
        return None;
    };
    if !values.iter().all(|v| (-100_000..=100_000).contains(v)) || left >= right || top >= bottom {
        return None;
    }
    Some(RECT {
        left: *left,
        top: *top,
        right: *right,
        bottom: *bottom,
    })
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

fn identity(hwnd: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    (thread, pid)
}

fn is_game(pid: u32) -> bool {
    let mut name = [0u16; 1024];
    let mut size = name.len() as u32;
    let found = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut size);
        CloseHandle(process);
        ok != 0
    };
    found
        && String::from_utf16_lossy(&name[..size as usize])
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("heroes_x64.exe"))
}

fn focus(thread: u32) -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(thread, &mut info) } != 0 && info.flags & !GUI_CARETBLINKING == 0 {
        info.hwndFocus
    } else {
        null_mut()
    }
}

#[derive(Clone, Copy)]
pub struct Game {
    pub hwnd: HWND,
    tid: u32,
    pid: u32,
    focus: HWND,
}

impl Game {
    pub fn identify(hwnd: HWND) -> Option<Self> {
        if hwnd.is_null() {
            return None;
        }
        let (tid, pid) = identity(hwnd);
        (tid != 0 && is_game(pid)).then(|| Self {
            hwnd,
            tid,
            pid,
            focus: null_mut(),
        })
    }

    pub fn exists(&self) -> bool {
        identity(self.hwnd) == (self.tid, self.pid)
    }

    pub fn minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd) != 0 }
    }

    pub fn refresh(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(self.exists() && foreground() == self.hwnd, "游戏窗口已变更");
        self.focus = focus(self.tid);
        self.require()
    }

    pub fn require(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.focus.is_null()
                && self.exists()
                && foreground() == self.hwnd
                && focus(self.tid) == self.focus
                && foreground() == self.hwnd,
            "游戏窗口或焦点已变更"
        );
        anyhow::ensure!(
            ![
                VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN, VK_ESCAPE, VK_LBUTTON,
                VK_RBUTTON
            ]
            .into_iter()
            .any(down),
            "检测到按键或鼠标仍按住"
        );
        Ok(())
    }

    pub fn capture_focus(&mut self) -> bool {
        self.focus = focus(self.tid);
        !self.focus.is_null() && self.exists() && foreground() == self.hwnd
    }

    pub fn press(&self, key: u16, ctrl: bool) -> anyhow::Result<()> {
        self.require()?;
        let mut strokes = Vec::with_capacity(4);
        if ctrl {
            strokes.push(stroke(VK_LCONTROL, false));
        }
        strokes.extend([stroke(key, false), stroke(key, true)]);
        if ctrl {
            strokes.push(stroke(VK_LCONTROL, true));
        }
        let cb = size_of::<INPUT>() as i32;
        let count = unsafe { SendInput(strokes.len() as u32, strokes.as_ptr(), cb) };
        if count as usize == strokes.len() {
            return Ok(());
        }
        let error = io::Error::last_os_error().raw_os_error();
        // Release only keys Windows reported accepting, without retrying an action.
        let mut release = Vec::new();
        if (!ctrl && count == 1) || (ctrl && count == 2) {
            release.push(stroke(key, true));
        }
        if ctrl && count > 0 {
            release.push(stroke(VK_LCONTROL, true));
        }
        if !release.is_empty() {
            unsafe { SendInput(release.len() as u32, release.as_ptr(), cb) };
        }
        log(format_args!(
            "SendInput: accepted={count}/{} win32={error:?}",
            strokes.len()
        ));
        anyhow::bail!("Windows 没有完整接收按键，未重试")
    }
}

fn stroke(key: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                ..Default::default()
            },
        },
    }
}
