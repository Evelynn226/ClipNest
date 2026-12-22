//! Manual Windows benchmark: brief non-activating test window, no clipboard or image output.
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    thread::sleep(Duration::from_millis(1));
}

fn main() {
    unsafe {
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            w!("GlassClip · HyperGlass timing"),
            WS_POPUP,
            80,
            90,
            484,
            664,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!window.is_null());
        let h = window as isize;
        rf_glass::set_look(rf_glass::LookParams {
            frost: 58.,
            refraction: 58.,
            saturation: 44.,
            tint: 49.,
        });
        for (index, (case, wait_ms)) in [
            ("attach", 0),
            ("attach", 800),
            ("attach", 800),
            ("attach", 800),
            ("resume", 800),
            ("resume", 800),
            ("resume", 800),
            ("resume", 6500),
            ("resume", 6500),
        ]
        .into_iter()
        .enumerate()
        {
            let until = Instant::now() + Duration::from_millis(wait_ms);
            while Instant::now() < until {
                pump();
            }
            let before = rf_glass::present_seq(h);
            let start = Instant::now();
            ShowWindow(window, SW_SHOWNOACTIVATE);
            if case == "attach" {
                assert!(rf_glass::attach(h, true));
            }
            rf_glass::shown(h);
            while rf_glass::present_seq(h) == before {
                if let rf_glass::GlassState::Failed(e) = rf_glass::state(h) {
                    panic!("{e}");
                }
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "timeout: {:?}",
                    rf_glass::state(h)
                );
                pump();
            }
            println!(
                "{} after {} ms: {:.1} ms to present, {:?} seq {} -> {}",
                case,
                wait_ms,
                start.elapsed().as_secs_f64() * 1000.,
                rf_glass::capture_mode(),
                before,
                rf_glass::present_seq(h)
            );
            let end = Instant::now() + Duration::from_millis(130);
            while Instant::now() < end {
                pump();
            }
            ShowWindow(window, SW_HIDE);
            if index < 3 {
                rf_glass::detach(h);
            }
        }
        rf_glass::detach(h);
        DestroyWindow(window);
    }
}
