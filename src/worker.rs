use crate::{
    Action,
    store::{Clip, Query, Store, now},
};
use anyhow::{Context, Result, ensure};
use arboard::{Clipboard, ImageData, SetExtWindows};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;
use serde_json::json;
use std::{
    borrow::Cow,
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
pub enum Job {
    Capture(u32),
    Size([f64; 2]),
    List(Query),
    Copy { id: i64, request: Option<u64> },
    Item(String, i64),
    Stop,
}

fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn excluded() -> Result<bool> {
    unsafe {
        for name in [
            c"ExcludeClipboardContentFromMonitorProcessing",
            c"Clipboard Viewer Ignore",
            c"ClipboardHistoryExclusion",
        ] {
            if IsClipboardFormatAvailable(RegisterClipboardFormatA(name.as_ptr().cast())) != 0 {
                return Ok(true);
            }
        }
        let flag = RegisterClipboardFormatA(c"CanIncludeInClipboardHistory".as_ptr().cast());
        if IsClipboardFormatAvailable(flag) == 0 {
            return Ok(false);
        }
        ensure!(OpenClipboard(null_mut()) != 0, "剪贴板正忙");
        let mem = GetClipboardData(flag);
        let mut skip = true;
        if !mem.is_null() && GlobalSize(mem) >= 4 {
            let p = GlobalLock(mem);
            if !p.is_null() {
                skip = p.cast::<u32>().read_unaligned() == 0;
                GlobalUnlock(mem);
            }
        }
        CloseClipboard();
        Ok(skip)
    }
}
enum Capture {
    Direct(Clip),
    Files(Vec<std::path::PathBuf>),
}
fn capture(seq: u32) -> Result<Option<Capture>> {
    let mut cb = Clipboard::new()?;
    for _ in 0..6 {
        if seq != sequence() {
            return Ok(None);
        }
        match excluded() {
            Ok(true) => return Ok(None),
            Err(_) => {
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
            _ => {}
        }
        let png = unsafe { RegisterClipboardFormatA(c"PNG".as_ptr().cast()) };
        let has = |fmt| unsafe { IsClipboardFormatAvailable(fmt) != 0 };
        // A shell copy can expose a thumbnail or path text in addition to CF_HDROP.
        // Handle only the real files in that case, even if all were filtered out.
        if has(15) {
            if let Ok(paths) = cb.get().file_list() {
                return Ok((seq == sequence()).then_some(Capture::Files(paths)));
            }
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        let img = has(17) || has(8) || has(png);
        let text = has(13);
        if !img && !text {
            return Ok(None);
        }
        if img && let Ok(pic) = cb.get_image() {
            let pixels = RgbaImage::from_raw(
                pic.width.try_into()?,
                pic.height.try_into()?,
                pic.bytes.into_owned(),
            )
            .context("图片格式无效")?;
            return Ok((seq == sequence()).then_some(Capture::Direct(Clip::Image(pixels))));
        }
        if text && let Ok(t) = cb.get_text() {
            return Ok(
                (seq == sequence() && !t.is_empty()).then_some(Capture::Direct(Clip::Text(t)))
            );
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    anyhow::bail!("无法读取剪贴板，可能正被占用")
}
pub fn decode(image: bool, bytes: Vec<u8>) -> Result<Clip> {
    Ok(if image {
        Clip::Image(
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.into_rgba8(),
        )
    } else {
        Clip::Text(String::from_utf8(bytes)?)
    })
}
fn copy(clip: Clip) -> Result<u32> {
    let mut cb = Clipboard::new()?;
    match clip {
        Clip::Text(t) => cb.set().exclude_from_cloud().text(t)?,
        Clip::Image(img) => cb.set().exclude_from_cloud().image(ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: Cow::Owned(img.into_raw()),
        })?,
    }
    Ok(sequence())
}
pub fn run(store: Arc<Mutex<Store>>, rx: Receiver<Job>, events: EventLoopProxy<Action>) {
    let mut own = None;
    let mut next = Instant::now() + Duration::from_secs(60);
    let db = || {
        store
            .lock()
            .map_err(|_| anyhow::anyhow!("数据库异常，请重新打开 GlassClip"))
    };
    let send = |v| {
        let _ = events.send_event(Action::Reply(v));
    };
    let changed = || send(json!({"type":"changed"}));
    loop {
        let result = (|| -> Result<bool> {
            if Instant::now() >= next {
                next = Instant::now() + Duration::from_secs(60);
                let db = db()?;
                if db.cleanup(&db.settings()?)? > 0 {
                    changed()
                }
            }
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) | Ok(Job::Stop) => return Ok(false),
                Ok(Job::Size(size)) => db()?.save_window_size(size)?,
                Ok(Job::List(query)) => send(db()?.list(&query)?),
                Ok(Job::Capture(seq)) => {
                    if Some(seq) != own
                        && let Some(clip) = std::panic::catch_unwind(|| capture(seq))
                            .map_err(|_| anyhow::anyhow!("剪贴板内容格式异常"))??
                    {
                        let settings = db()?.settings()?;
                        match clip {
                            Capture::Direct(clip) => {
                                db()?.insert(clip, &settings, now())?;
                                changed()
                            }
                            Capture::Files(paths) => {
                                let mut imported = 0;
                                let mut failed = 0;
                                for path in paths {
                                    let result = std::panic::catch_unwind(|| {
                                        crate::files::import(&path, &settings)
                                    });
                                    match result {
                                        Ok(Ok(Some(clip))) => {
                                            let mut db = db()?;
                                            let current = db.settings()?;
                                            db.insert_file(clip, &current, now(), &path)?;
                                            imported += 1;
                                        }
                                        Ok(Ok(None)) => {}
                                        _ => failed += 1,
                                    }
                                }
                                if imported > 0 {
                                    changed()
                                }
                                if failed > 0 {
                                    send(
                                        json!({"type":"error","message":format!("有 {failed} 个文件无法读取或解码")}),
                                    )
                                }
                            }
                        }
                    }
                }
                Ok(Job::Copy { id, request }) => {
                    let (image, bytes) = db()?.read(id)?;
                    let seq = copy(decode(image, bytes)?)?;
                    own = Some(seq);
                    send(json!({"type":"copied","request":request,"seq":seq}))
                }
                Ok(Job::Item(cmd, id)) => match cmd.as_str() {
                    "preview" => {
                        let (image, bytes) = db()?.read(id)?;
                        let body = if image {
                            STANDARD.encode(bytes)
                        } else {
                            String::from_utf8(bytes)?
                        };
                        send(
                            json!({"type":"preview","id":id,"image":image,"body":body,"name":db()?.title(id)?}),
                        )
                    }
                    "delete" | "star" => {
                        db()?.change(id, cmd == "star")?;
                        changed()
                    }
                    _ => {}
                },
            }
            Ok(true)
        })();
        match result {
            Ok(false) => break,
            Err(e) => send(json!({"type":"error","message":format!("{e:#}")})),
            _ => {}
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires permission to create a separate Windows window station"]
fn clipboard_roundtrip_isolated() -> Result<()> {
    // Use a dedicated process and a private window station with its own clipboard.
    // Never write to the interactive station, including on setup failure.
    use std::ptr::null;
    use windows_sys::Win32::System::StationsAndDesktops::*;
    if std::env::var_os("GLASSCLIP_TEST_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe()?)
            .env("GLASSCLIP_TEST_CHILD", "1")
            .args([
                "--exact",
                "--ignored",
                "worker::clipboard_roundtrip_isolated",
                "--nocapture",
            ])
            .status()?;
        ensure!(status.success(), "隔离剪贴板测试未通过");
        return Ok(());
    }
    unsafe {
        let original = GetProcessWindowStation();
        let name: Vec<_> = format!("GlassClipTest-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let station = CreateWindowStationW(name.as_ptr(), 0, 0x02000000, null());
        ensure!(
            !station.is_null() && station != original,
            "无法创建独立窗口站 {}",
            std::io::Error::last_os_error()
        );
        ensure!(
            SetProcessWindowStation(station) != 0 && GetProcessWindowStation() == station,
            "窗口站切换失败 {}",
            std::io::Error::last_os_error()
        );
        let desk = CreateDesktopW(
            windows_sys::w!("Test"),
            null(),
            null(),
            0,
            0x02000000,
            null(),
        );
        ensure!(
            !desk.is_null() && SetThreadDesktop(desk) != 0,
            "无法创建独立剪贴板 {}",
            std::io::Error::last_os_error()
        );
        ensure!(CountClipboardFormats() == 0, "测试剪贴板应为空");
    }
    let text = "剪贴板往返测试 🎨";
    let seq = copy(Clip::Text(text.into()))?;
    assert!(matches!(capture(seq)?,Some(Capture::Direct(Clip::Text(t))) if t==text));
    let img = RgbaImage::from_pixel(640, 480, image::Rgba([40, 50, 100, 178]));
    let seq = copy(Clip::Image(img.clone()))?;
    assert!(matches!(capture(seq)?,Some(Capture::Direct(Clip::Image(i))) if i==img));
    let fixtures = [
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/test.avif"),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md"),
    ];
    Clipboard::new()?.set().file_list(&fixtures)?;
    let seq = sequence();
    let Some(Capture::Files(paths)) = capture(seq)? else {
        panic!("missing file list")
    };
    assert_eq!(paths, fixtures);
    let s = crate::store::Settings::default();
    assert!(matches!(
        crate::files::import(&paths[0], &s)?,
        Some(Clip::Image(_))
    ));
    assert!(matches!(
        crate::files::import(&paths[1], &s)?,
        Some(Clip::Text(_))
    ));
    assert_eq!(Clipboard::new()?.get().file_list()?, fixtures);
    crate::native::register(null_mut(), 17, "Ctrl+Alt+V")?;
    crate::native::unregister(null_mut(), 17);
    Ok(())
}
