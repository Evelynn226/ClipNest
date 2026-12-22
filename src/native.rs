use crate::{
    Action,
    store::{Material, Settings},
};
use anyhow::{Context, Result, bail, ensure};
use std::time::{Duration, Instant};
use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
};
use tao::{event_loop::EventLoopProxy, platform::windows::WindowExtWindows, window::Window};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::*};

static EVENTS: OnceLock<EventLoopProxy<Action>> = OnceLock::new();
static RESTART: OnceLock<u32> = OnceLock::new();
const TRAY: u32 = WM_APP + 113;
const REOPEN: u32 = WM_APP + 114;
pub const CLASS: &str = if cfg!(feature = "preview") {
    "GlassClipPreviewWin"
} else {
    // Keep the legacy mutex and class to prevent two processes sharing history.db.
    "ClipNestWin1"
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn alert(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("GlassClip").as_ptr(),
            MB_ICONERROR,
        );
    }
}

pub fn first_instance(silent: bool) -> Result<bool> {
    unsafe {
        // The process owns this handle for its full lifetime.
        let mutex = CreateMutexW(null(), 0, wide(&format!(r"Local\{CLASS}")).as_ptr());
        if mutex.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return Ok(true);
        }
        if !silent {
            for _ in 0..30 {
                let hwnd = FindWindowW(wide(CLASS).as_ptr(), null());
                if !hwnd.is_null() {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    AllowSetForegroundWindow(pid);
                    PostMessageW(hwnd, REOPEN, 0, 0);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        CloseHandle(mutex);
    }
    Ok(false)
}

fn notify(hwnd: HWND, op: u32) -> bool {
    unsafe {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(GetModuleHandleW(null()), 32512 as *const u16),
            ..Default::default()
        };
        let tip = wide("GlassClip  |  右键打开菜单");
        n.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(op, &n) != 0
    }
}
fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (i, name) in [(1, "打开 GlassClip"), (2, "设置"), (3, "退出 GlassClip")] {
            if i == 3 {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            AppendMenuW(menu, MF_STRING, i, wide(name).as_ptr());
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        crate::paste::before_activation(hwnd);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match choice {
            1 => send(Action::Show(false)),
            2 => send(Action::Show(true)),
            3 => send(Action::Quit),
            _ => {}
        }
    }
}
fn send(a: Action) {
    if let Some(proxy) = EVENTS.get() {
        let _ = proxy.send_event(a);
    }
}
unsafe extern "system" fn handler(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _id: usize,
    _data: usize,
) -> isize {
    match msg {
        WM_MOUSEACTIVATE | WM_ACTIVATE => {
            if msg == WM_MOUSEACTIVATE {
                crate::paste::before_activation(hwnd);
            } else if wp as u32 & 0xffff == WA_INACTIVE {
                crate::paste::reset();
            } else if lp != 0 {
                crate::paste::remember(lp as HWND);
            }
            return unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        }
        WM_EXITSIZEMOVE => {
            send(Action::SaveSize);
            return unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        }
        WM_HOTKEY => send(Action::Toggle),
        WM_CLIPBOARDUPDATE => send(Action::Capture(unsafe { GetClipboardSequenceNumber() })),
        REOPEN => send(Action::Show(false)),
        TRAY => match lp as u32 {
            WM_LBUTTONUP => send(Action::Show(false)),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
        _ if RESTART.get() == Some(&msg) => {
            notify(hwnd, NIM_ADD);
        }
        _ => return unsafe { DefSubclassProc(hwnd, msg, wp, lp) },
    }
    0
}
pub fn attach(hwnd: HWND, events: EventLoopProxy<Action>) -> Result<bool> {
    let _ = EVENTS.set(events);
    unsafe {
        let _ = RESTART.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        ensure!(
            SetWindowSubclass(hwnd, Some(handler), 1, 0) != 0,
            "无法初始化窗口消息"
        );
        if !cfg!(feature = "preview") {
            ensure!(AddClipboardFormatListener(hwnd) != 0, "无法订阅剪贴板更新");
        }
    }
    Ok(notify(hwnd, NIM_ADD))
}
pub fn detach(hwnd: HWND, key: i32) {
    unsafe {
        if key != 0 {
            UnregisterHotKey(hwnd, key);
        }
        RemoveClipboardFormatListener(hwnd);
        RemoveWindowSubclass(hwnd, Some(handler), 1);
        notify(hwnd, NIM_DELETE);
    }
}
fn parse(key: &str) -> Result<(u32, u32)> {
    let mut parts = key.split('+');
    let letter = parts.next_back().unwrap_or_default();
    let mut mods = 0;
    for part in parts {
        let m = match part {
            "Alt" => MOD_ALT,
            "Ctrl" => MOD_CONTROL,
            "Shift" => MOD_SHIFT,
            "Win" => MOD_WIN,
            _ => bail!("无效的修饰键"),
        };
        ensure!(mods & m == 0, "修饰键重复");
        mods |= m;
    }
    ensure!(mods != 0, "请同时按住 Ctrl、Alt、Shift 或 Win");
    let code = match letter {
        "Space" => VK_SPACE as u32,
        x if x.len() == 1
            && (x.as_bytes()[0].is_ascii_uppercase() || x.as_bytes()[0].is_ascii_digit()) =>
        {
            x.as_bytes()[0] as u32
        }
        x if x.starts_with('F') && matches!(x[1..].parse::<u32>(), Ok(1..=12)) => {
            VK_F1 as u32 + x[1..].parse::<u32>()? - 1
        }
        _ => bail!("请选择字母、数字、空格或 F1–F12"),
    };
    Ok((mods | MOD_NOREPEAT, code))
}
pub fn register(hwnd: HWND, id: i32, key: &str) -> Result<()> {
    let (mods, code) = parse(key)?;
    ensure!(
        unsafe { RegisterHotKey(hwnd, id, mods, code) } != 0,
        "快捷键 {key} 已被占用或系统保留，请在设置中更换"
    );
    Ok(())
}
pub fn unregister(hwnd: HWND, id: i32) {
    if id != 0 {
        unsafe {
            UnregisterHotKey(hwnd, id);
        }
    }
}

pub fn bounds(hwnd: HWND) -> Result<RECT> {
    let mut rect = RECT::default();
    ensure!(
        unsafe { GetWindowRect(hwnd, &mut rect) } != 0,
        "无法获取窗口尺寸"
    );
    Ok(rect)
}
pub fn resize(hwnd: HWND, mut r: RECT, edge: &str, dx: f64, dy: f64, scale: f64) -> Result<()> {
    let physical = |v: f64| (v.clamp(-32768., 32768.) * scale).round() as i32;
    let (dx, dy) = (physical(dx), physical(dy));
    if edge.contains('w') {
        r.left = (r.left + dx).min(r.right - physical(390.))
    }
    if edge.contains('e') {
        r.right = (r.right + dx).max(r.left + physical(390.))
    }
    if edge.contains('n') {
        r.top = (r.top + dy).min(r.bottom - physical(440.))
    }
    if edge.contains('s') {
        r.bottom = (r.bottom + dy).max(r.top + physical(440.))
    }
    ensure!(
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0,
        "窗口大小调整失败"
    );
    Ok(())
}

pub fn look(s: &crate::store::Settings) -> rf_glass::LookParams {
    rf_glass::LookParams {
        frost: s.frost.into(),
        refraction: s.refraction.into(),
        saturation: s.saturation.into(),
        tint: 49.,
    }
}

// Track the preview independently of saved settings: hiding a settings draft does
// not discard it. Only the main thread changes window composition.
pub struct Backdrop {
    pub style: Settings,
    pub dark: bool,
    acrylic: bool,
    fresh_after: Option<u64>,
    checking_since: Instant,
    pub next_check: Option<Instant>,
    status: &'static str,
}

impl Backdrop {
    pub fn new(style: &Settings, win: &Window) -> Self {
        Self {
            style: style.clone(),
            dark: style.theme == "dark"
                || (style.theme == "system" && win.theme() == tao::window::Theme::Dark),
            acrylic: false,
            fresh_after: None,
            checking_since: Instant::now(),
            next_check: None,
            status: "off",
        }
    }

    pub fn hide(&mut self) {
        // rf-glass idles hidden windows and closes unused monitor sessions after
        // its grace period. Keep the device and composition target for shown().
        self.next_check = None;
        self.fresh_after = None;
        self.status = "off";
    }

    fn detach_glass(&mut self, win: &Window) {
        self.hide();
        if !matches!(rf_glass::state(win.hwnd()), rf_glass::GlassState::Off) {
            rf_glass::detach(win.hwnd());
        }
    }

    pub fn clear(&mut self, win: &Window) {
        self.detach_glass(win);
        if self.acrylic {
            let _ = window_vibrancy::clear_acrylic(win);
            self.acrylic = false;
        }
    }

    pub fn apply(&mut self, win: &Window, reopening: bool) -> &'static str {
        if !win.is_visible() {
            return "off";
        }
        let hwnd = win.hwnd();
        unsafe {
            let set = |key: u32, n: u32| {
                DwmSetWindowAttribute(hwnd as HWND, key, &n as *const _ as _, 4);
            };
            set(DWMWA_USE_IMMERSIVE_DARK_MODE as u32, self.dark as u32);
            set(DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND as u32);
        }
        if self.style.material == Material::Acrylic {
            self.detach_glass(win);
            // Win11's system backdrop ignores the color argument. Apply the
            // user tint in the transparent WebView on both Windows versions.
            if !self.acrylic {
                self.acrylic = window_vibrancy::apply_acrylic(win, Some((0, 0, 0, 1))).is_ok();
            }
            self.status = if self.acrylic { "acrylic" } else { "failed" };
            return self.status;
        }
        if self.acrylic {
            self.clear(win);
        }
        rf_glass::set_look(look(&self.style));
        let attached = matches!(
            rf_glass::state(hwnd),
            rf_glass::GlassState::Starting | rf_glass::GlassState::Running
        );
        if !attached {
            self.detach_glass(win);
            if !rf_glass::attach(hwnd, self.dark) {
                self.detach_glass(win);
                self.status = "failed";
                return self.status;
            }
        } else {
            rf_glass::set_dark(hwnd, self.dark);
        }
        if reopening || !attached {
            // Running can mean the last frame before hiding. Do not reveal
            // that old desktop texture, even after an extended time away.
            self.fresh_after = Some(if attached {
                rf_glass::present_seq(hwnd)
            } else {
                0
            });
            self.checking_since = Instant::now();
            rf_glass::shown(hwnd);
        }
        self.check(win)
    }

    fn check(&mut self, win: &Window) -> &'static str {
        let hwnd = win.hwnd();
        let status = match rf_glass::state(hwnd) {
            rf_glass::GlassState::Running
                if self.fresh_after != Some(rf_glass::present_seq(hwnd)) =>
            {
                self.fresh_after = None;
                "running"
            }
            rf_glass::GlassState::Starting | rf_glass::GlassState::Running => "starting",
            _ => {
                self.detach_glass(win);
                "failed"
            }
        };
        let delay = match status {
            "starting" if self.checking_since.elapsed() < Duration::from_secs(1) => Some(8),
            "starting" => Some(200),
            "running" => Some(2000),
            _ => None,
        };
        self.next_check = delay.map(|ms| Instant::now() + Duration::from_millis(ms));
        self.status = status;
        status
    }

    pub fn poll(&mut self, win: &Window) -> Option<&'static str> {
        if Instant::now() < self.next_check? {
            return None;
        }
        let old = self.status;
        let status = self.check(win);
        (old != status).then_some(status)
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "GlassClip";
fn startup_cmd() -> Result<String> {
    Ok(format!(
        "\"{}\" --silent",
        std::env::current_exe()?.display()
    ))
}
pub fn startup() -> bool {
    if cfg!(feature = "preview") {
        return false;
    }
    let result = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|reg| reg.get_value::<String, _>(NAME));
    matches!((result,startup_cmd()),(Ok(a),Ok(b)) if a==b)
}
pub fn set_startup(value: bool) -> Result<()> {
    ensure!(!cfg!(feature = "preview"), "预览模式不会更改开机设置");
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN)
        .context("无法访问当前用户启动项")?;
    if value {
        key.set_value(NAME, &startup_cmd()?)?
    } else if startup() {
        key.delete_value(NAME)?
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkeys() {
        assert_eq!(
            parse("Ctrl+Alt+V").unwrap(),
            (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 86)
        );
        assert!(parse("Alt+F12").is_ok());
        for key in ["Ctrl+Ctrl+V", "Shift+", "A", "Win+F13", "Ctrl+🐈"] {
            assert!(parse(key).is_err())
        }
    }
    #[test]
    fn registry_command_is_quoted() {
        let cmd = startup_cmd().unwrap();
        assert!(cmd.starts_with('"') && cmd.ends_with("\" --silent"));
    }
}
