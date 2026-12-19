use anyhow::{Result, ensure};
use std::{cell::Cell, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::HWND,
    System::DataExchange::GetClipboardSequenceNumber,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    window: HWND,
    pid: u32,
}

impl Target {
    fn from_window(window: HWND) -> Option<Self> {
        unsafe {
            let mut pid = 0;
            if window.is_null()
                || window == GetDesktopWindow()
                || window == GetShellWindow()
                || IsWindowVisible(window) == 0
                || IsIconic(window) != 0
                || GetWindowThreadProcessId(window, &mut pid) == 0
                || pid == std::process::id()
            {
                return None;
            }
            let mut class = [0u16; 128];
            let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
            match String::from_utf16_lossy(&class[..n as usize]).as_str() {
                ""
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
                | "Progman"
                | "WorkerW" => None,
                _ => Some(Self { window, pid }),
            }
        }
    }
}

// The native window procedure and WebView IPC run on the same UI thread.
// Losing activation invalidates even a copy that is still decoding on the worker.
thread_local! {
    static TARGET: Cell<Option<Target>> = const { Cell::new(None) };
    static PENDING: Cell<Option<(u64, Target)>> = const { Cell::new(None) };
}

pub fn reset() {
    TARGET.set(None);
    PENDING.set(None);
}

pub fn remember(window: HWND) {
    TARGET.set(Target::from_window(window));
    PENDING.set(None);
}

pub fn before_activation(panel: HWND) {
    let window = unsafe { GetForegroundWindow() };
    if window != panel {
        remember(window);
    }
}

pub fn begin(request: Option<u64>) {
    PENDING.set(request.zip(TARGET.get()));
}

fn paste_keys() -> [INPUT; 4] {
    [
        (VK_CONTROL, 0),
        (VK_V, 0),
        (VK_V, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ]
    .map(|(key, flags)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    })
}

fn ready(target: Target, foreground: Option<Target>, seq: u32, current: u32, busy: bool) -> bool {
    foreground == Some(target) && seq != 0 && seq == current && !busy
}

pub fn perform(panel: HWND, request: u64, seq: u32) -> Result<()> {
    let Some((ticket, target)) = PENDING.take() else {
        anyhow::bail!("已复制，未找到原窗口。请切回目标应用按 Ctrl+V");
    };
    unsafe {
        ensure!(
            ticket == request
                && GetForegroundWindow() == panel
                && Target::from_window(target.window) == Some(target),
            "已复制，原窗口已变化。请手动粘贴"
        );
        ensure!(
            seq != 0 && GetClipboardSequenceNumber() == seq,
            "剪贴板已更新，已取消粘贴"
        );
        ensure!(
            SetForegroundWindow(target.window) != 0,
            "已复制，无法切回原窗口。请手动粘贴"
        );
        // A different input queue may need a moment to finish activation.
        for _ in 0..12 {
            let active = GetForegroundWindow();
            if !active.is_null() && active != panel {
                break;
            }
            thread::sleep(Duration::from_millis(4));
        }
        let busy = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_V]
            .iter()
            .any(|&key| GetAsyncKeyState(key as i32) < 0);
        ensure!(
            ready(
                target,
                Target::from_window(GetForegroundWindow()),
                seq,
                GetClipboardSequenceNumber(),
                busy
            ),
            "窗口、按键或剪贴板状态已变化，已取消自动粘贴"
        );
        let input = paste_keys();
        let sent = SendInput(4, input.as_ptr(), size_of::<INPUT>() as i32);
        if sent != 4 {
            // Release only keys whose down events were actually accepted.
            if sent > 0 {
                let release = if sent == 2 { &input[2..] } else { &input[3..] };
                SendInput(
                    release.len() as u32,
                    release.as_ptr(),
                    size_of::<INPUT>() as i32,
                );
            }
            anyhow::bail!("已复制，系统未能发送粘贴快捷键。请手动粘贴");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const TARGET_A: Target = Target {
        window: std::ptr::dangling_mut(),
        pid: 123,
    };

    #[test]
    fn switching_windows_or_copying_again_cancels_pending_paste() {
        TARGET.set(Some(TARGET_A));
        begin(Some(7));
        assert_eq!(PENDING.get(), Some((7, TARGET_A)));
        begin(None);
        assert!(PENDING.get().is_none());
        begin(Some(9));
        reset();
        assert!(PENDING.get().is_none());
        begin(Some(10));
        assert!(PENDING.get().is_none());
    }

    #[test]
    fn requires_original_foreground_and_matching_clipboard() {
        let a = Some(TARGET_A);
        assert!(ready(TARGET_A, a, 4, 4, false));
        assert!(!ready(TARGET_A, a, 4, 5, false));
        assert!(!ready(TARGET_A, a, 0, 0, false));
        assert!(!ready(TARGET_A, a, 4, 4, true));
        assert!(!ready(TARGET_A, None, 4, 4, false));
        assert!(!ready(
            TARGET_A,
            Some(Target {
                pid: 124,
                ..TARGET_A
            }),
            4,
            4,
            false
        ));
    }

    #[test]
    fn sends_one_ctrl_v_without_enter() {
        let keys = paste_keys().map(|input| {
            assert_eq!(input.r#type, INPUT_KEYBOARD);
            let k = unsafe { input.Anonymous.ki };
            (k.wVk, k.dwFlags)
        });
        assert_eq!(
            keys,
            [
                (VK_CONTROL, 0),
                (VK_V, 0),
                (VK_V, KEYEVENTF_KEYUP),
                (VK_CONTROL, KEYEVENTF_KEYUP)
            ]
        );
    }
}
