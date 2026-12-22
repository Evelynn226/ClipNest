#![windows_subsystem = "windows"]
mod files;
mod native;
mod paste;
mod store;
mod worker;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use store::{Settings, Store};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{
        IconExtWindows, MonitorHandleExtWindows, WindowBuilderExtWindows, WindowExtWindows,
    },
    window::{Icon, WindowBuilder},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{GetMonitorInfoW, MONITORINFO},
    UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
};
use worker::Job;
use wry::{WebViewBuilder, WebViewBuilderExtWindows};

enum Action {
    Ipc(String),
    Reply(Value),
    Show(bool),
    Toggle,
    SaveSize,
    Capture(u32),
    Quit,
}

#[cfg(feature = "preview")]
fn database(_: &Path) -> Result<Store> {
    use store::{Clip, now};
    let mut db = if std::env::args_os().any(|a| a == "--preview-persist") {
        Store::open(&std::env::temp_dir().join("GlassClip-ui-preview-1.1.db"))?
    } else {
        Store::open(Path::new(":memory:"))?
    };
    if db.list(&store::Query {
        kind: "all".into(),
        ..Default::default()
    })?["counts"]["all"]
        != 0
    {
        return Ok(db);
    }
    let s = Settings::default();
    for (i, sample) in [
        "Meet at the west entrance at 10:30.",
        "https://www.rust-lang.org/zh-CN/",
        "浅雾蓝  #BBD8F5    ·    鸢尾紫  #7771E7",
        "img",
        "周末散步路线\n从植物园北门出发，沿着湖边木栈道走到白色灯塔。",
    ]
    .into_iter()
    .enumerate()
    {
        let clip = if sample == "img" {
            let img = image::RgbaImage::from_fn(1280, 720, |x, y| {
                let a = x as f64 / 1280.;
                let b = y as f64 / 720.;
                image::Rgba(if b > 0.72 + 0.09 * (a * 7.).sin() {
                    [27, 70, 113, 255]
                } else if b > 0.58 + 0.11 * (a * 8. + 2.).sin() {
                    [60, 129, 171, 255]
                } else if (a - 0.68).powi(2) * 3.16 + (b - 0.38).powi(2) < 0.017 {
                    [255, 246, 208, 255]
                } else {
                    [
                        (107. + b * 210.) as u8,
                        (170. + b * 65.) as u8,
                        (248. - b * 60.) as u8,
                        255,
                    ]
                })
            });
            Clip::Image(img)
        } else {
            Clip::Text(sample.into())
        };
        let stamp = now() - [7800, 4600, 1600, 510, 60][i];
        match i {
            3 => db.insert_file(clip, &s, stamp, Path::new("湖畔日落.avif"))?,
            2 => db.insert_file(clip, &s, stamp, Path::new("配色方案.txt"))?,
            _ => db.insert(clip, &s, stamp)?,
        }
    }
    db.change(3, true)?;
    Ok(db)
}
#[cfg(not(feature = "preview"))]
fn database(dir: &Path) -> Result<Store> {
    std::fs::create_dir_all(dir).context("无法创建 data 文件夹，请移至可写目录")?;
    Store::open(&dir.join("history.db"))
}
fn main() {
    if let Err(e) = run() {
        native::alert(&format!("GlassClip 启动失败\n{e:#}"))
    }
}

fn work_area(
    m: &tao::monitor::MonitorHandle,
) -> (PhysicalPosition<i32>, tao::dpi::PhysicalSize<u32>) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(m.hmonitor() as _, &mut info) } == 0 {
        return (m.position(), m.size());
    }
    let r = info.rcWork;
    (
        PhysicalPosition::new(r.left, r.top),
        tao::dpi::PhysicalSize::new((r.right - r.left) as u32, (r.bottom - r.top) as u32),
    )
}
fn run() -> Result<()> {
    let silent = std::env::args_os().any(|a| a == "--silent");
    if !native::first_instance(silent)? {
        return Ok(());
    }
    let dir = std::env::current_exe()?
        .parent()
        .context("无法确定程序目录")?
        .join("data");
    let db = database(&dir)?;
    let mut prefs = db.settings()?;
    db.cleanup(&prefs)?;
    let [mut width, mut height] = db.window_size()?;
    let store = Arc::new(Mutex::new(db));
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let proxy = events.create_proxy();
    if let Some(m) = events.primary_monitor() {
        let area = work_area(&m).1.to_logical::<f64>(m.scale_factor());
        width = width.clamp(390., area.width.max(390.));
        height = height.clamp(440., area.height.max(440.));
    }
    let win = WindowBuilder::new()
        .with_title("GlassClip")
        .with_window_classname(native::CLASS)
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(390., 440.))
        .with_visible(false)
        .with_focused(false)
        .with_transparent(true)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_drag_and_drop(false)
        .with_skip_taskbar(true)
        .build(&events)?;
    let hwnd = win.hwnd() as HWND;
    if let Some(m) = win.current_monitor() {
        let (p, size) = work_area(&m);
        let w = win.outer_size();
        win.set_outer_position(PhysicalPosition::new(
            p.x + size.width.saturating_sub(w.width) as i32 / 2,
            p.y + size.height.saturating_sub(w.height) as i32 / 2,
        ));
    }
    let tray = native::attach(hwnd, proxy.clone())?;
    let mut warning = String::new();
    let mut key = match native::register(hwnd, 1, &prefs.hotkey) {
        Ok(()) => 1,
        Err(e) => {
            warning = e.to_string();
            0
        }
    };
    if !tray {
        warning.push_str(" 托盘图标不可用，可双击程序重新呼出。")
    }
    let html = include_str!("../ui/index.html")
        .replace("/*CSS*/", include_str!("../ui/style.css"))
        .replace("/*JS*/", include_str!("../ui/app.js"))
        .replace(
            "__LOGO__",
            &STANDARD.encode(include_bytes!("../assets/logo.png")),
        );
    let ipc = proxy.clone();
    let mut context = wry::WebContext::new(Some(std::env::temp_dir().join(native::CLASS)));
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_transparent(true)
        .with_focused(false)
        .with_incognito(true)
        .with_devtools(false)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_hotkeys_zoom(false)
        .with_navigation_handler({
            let first = std::cell::Cell::new(true);
            move |url| {
                first.replace(false) && (url == "about:blank" || url.starts_with("data:text/html"))
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            let _ = ipc.send_event(Action::Ipc(req.into_body()));
        })
        .with_html(html)
        .build(&win)
        .context("无法启动 WebView2，请检查 Microsoft Edge WebView2 运行时")?;
    let (tx, rx) = mpsc::channel();
    let bg = store.clone();
    let sender = proxy.clone();
    let mut handle = Some(thread::spawn(move || worker::run(bg, rx, sender)));
    let mut paused = false;
    let mut ready = false;
    let mut resize_origin = None;
    let mut initial = !silent;
    let mut backdrop = native::Backdrop::new(&prefs, &win);

    let event_handler = move |ev: Event<'_, Action>,
                              _: &tao::event_loop::EventLoopWindowTarget<Action>,
                              flow: &mut ControlFlow| {
        *flow = ControlFlow::Wait;
        let send = |v: Value| {
            let _ = web.evaluate_script(&format!("window.receive({v})"));
        };
        let show = |settings: bool, warning: &mut String, backdrop: &mut native::Backdrop| {
            let reopening = !win.is_visible();
            paste::before_activation(hwnd);
            win.set_visible(true);
            win.set_minimized(false);
            let status = backdrop.apply(&win, reopening);
            unsafe {
                SetForegroundWindow(hwnd);
            }
            win.set_focus();
            let _ = web.focus();
            send(
                json!({"type":"show","status":status,"settings":settings,"warning":std::mem::take(warning)}),
            )
        };
        let hide = |backdrop: &mut native::Backdrop| {
            paste::reset();
            win.set_visible(false);
            backdrop.hide();
            send(json!({"type":"hidden"}))
        };
        let remember_size = || -> Result<()> {
            if !win.is_minimized() && !win.is_maximized() {
                let size = win.inner_size().to_logical::<f64>(win.scale_factor());
                tx.send(Job::Size([size.width, size.height]))?;
            }
            Ok(())
        };
        let result = (|| -> Result<()> {
            match ev {
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                } => hide(&mut backdrop),
                Event::UserEvent(a) => match a {
                    Action::Quit => *flow = ControlFlow::Exit,
                    Action::SaveSize => remember_size()?,
                    Action::Capture(seq) if !paused => tx.send(Job::Capture(seq))?,
                    Action::Capture(_) => {}
                    Action::Reply(v) => {
                        if win.is_visible() {
                            send(v)
                        } else if v["type"] == "error" {
                            warning = v["message"].as_str().unwrap_or_default().to_string()
                        }
                    }
                    Action::Show(settings) => {
                        if ready {
                            show(settings, &mut warning, &mut backdrop)
                        } else {
                            initial = true
                        }
                    }
                    Action::Toggle => {
                        if win.is_visible() && unsafe { GetForegroundWindow() } == hwnd {
                            hide(&mut backdrop)
                        } else if ready {
                            show(false, &mut warning, &mut backdrop)
                        } else {
                            initial = true
                        }
                    }
                    Action::Ipc(body) => {
                        let v: Value = serde_json::from_str(&body)?;
                        let cmd = v["cmd"].as_str().unwrap_or_default();
                        match cmd {
                            "ready" => {
                                ready = true;
                                send(
                                    json!({"type":"init","prefs":prefs,"startup":native::startup(),"registered":key!=0,
                                        "doubleClickMs":unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() }}),
                                );
                                if initial {
                                    show(false, &mut warning, &mut backdrop)
                                }
                            }
                            "hide" => hide(&mut backdrop),
                            "quit" => *flow = ControlFlow::Exit,
                            "startResize" => {
                                resize_origin = if win.is_maximized() {
                                    None
                                } else {
                                    Some(native::bounds(hwnd)?)
                                };
                            }
                            "resize" => {
                                if let Some(rect) = resize_origin {
                                    let edge = v["edge"].as_str().context("窗口边缘无效")?;
                                    let dx = v["dx"].as_f64().unwrap_or_default();
                                    let dy = v["dy"].as_f64().unwrap_or_default();
                                    native::resize(hwnd, rect, edge, dx, dy, win.scale_factor())?;
                                }
                            }
                            "endResize" => {
                                if resize_origin.take().is_some() {
                                    remember_size()?
                                }
                            }
                            "drag" => {
                                let _ = win.drag_window();
                            }
                            "top" => {
                                win.set_always_on_top(!win.is_always_on_top());
                                send(json!({"type":"top","value":win.is_always_on_top()}))
                            }
                            "pause" => {
                                paused = !paused;
                                send(json!({"type":"paused","value":paused}))
                            }
                            "list" => {
                                tx.send(Job::List(serde_json::from_value(v["query"].clone())?))?
                            }
                            "copy" => {
                                let id = v["id"].as_i64().context("无效记录")?;
                                let request = v["request"].as_u64();
                                paste::begin(request);
                                tx.send(Job::Copy { id, request })?;
                            }
                            "paste" => {
                                let request = v["request"].as_u64().context("无效请求")?;
                                let seq = serde_json::from_value(v["seq"].clone())?;
                                ensure!(
                                    key == 0 || prefs.hotkey != "Ctrl+V",
                                    "已复制。请将呼出快捷键改为 Ctrl+V 以外的组合，才能直接粘贴"
                                );
                                paste::perform(hwnd, request, seq)?;
                                if !win.is_always_on_top() {
                                    send(json!({"type":"resetSearch"}));
                                    hide(&mut backdrop);
                                }
                            }
                            "star" | "delete" | "preview" => tx.send(Job::Item(
                                cmd.into(),
                                v["id"].as_i64().context("无效记录")?,
                            ))?,
                            "material" => {
                                let dark = v["dark"].as_bool().unwrap_or(true);
                                let style: Settings = serde_json::from_value(v["style"].clone())?;
                                style.validate()?;
                                backdrop.style = style;
                                backdrop.dark = dark;
                                let status = backdrop.apply(&win, false);
                                send(json!({"type":"glassStatus","status":status}))
                            }
                            "save" => {
                                let new: Settings = serde_json::from_value(v["prefs"].clone())?;
                                new.validate()?;
                                let startup = v["startup"].as_bool().context("启动设置无效")?;
                                let old = native::startup();
                                let replace = new.hotkey != prefs.hotkey || key == 0;
                                let next = if key == 1 { 2 } else { 1 };
                                if replace {
                                    native::register(hwnd, next, &new.hotkey)?
                                }
                                let save = (|| -> Result<()> {
                                    if old != startup {
                                        native::set_startup(startup)?
                                    }
                                    let mut db = store
                                        .lock()
                                        .map_err(|_| anyhow::anyhow!("数据库不可用"))?;
                                    db.configure(&new)?;
                                    Ok(())
                                })();
                                if let Err(e) = save {
                                    if replace {
                                        native::unregister(hwnd, next)
                                    }
                                    if old != native::startup() {
                                        let _ = native::set_startup(old);
                                    }
                                    return Err(e);
                                }
                                if replace {
                                    native::unregister(hwnd, key);
                                    key = next
                                }
                                prefs = new;
                                send(json!({"type":"saved","prefs":prefs,"startup":startup}))
                            }
                            _ => ensure!(false, "无效操作"),
                        }
                    }
                },
                Event::MainEventsCleared => {
                    if let Some(status) = backdrop.poll(&win) {
                        send(json!({"type":"glassStatus","status":status}));
                    }
                }
                Event::LoopDestroyed => {
                    let _ = remember_size();
                    backdrop.clear(&win);
                    native::detach(hwnd, key);
                    let _ = tx.send(Job::Stop);
                    if let Some(worker) = handle.take() {
                        let _ = worker.join();
                    }
                }
                _ => {}
            }
            Ok(())
        })();
        if let Some(deadline) = backdrop.next_check
            && matches!(*flow, ControlFlow::Wait)
        {
            *flow = ControlFlow::WaitUntil(deadline);
        }
        if let Err(e) = result {
            send(json!({"type":"error","message":format!("{e:#}")}))
        }
    };
    events.run(event_handler)
}

#[cfg(test)]
mod tests;
