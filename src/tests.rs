use super::*;
use crate::store::{Clip, Query, now};
use image::{Rgba, RgbaImage};

fn all() -> Query {
    Query {
        kind: "all".into(),
        ..Default::default()
    }
}
fn temp_db() -> Result<Store> {
    Store::open(Path::new(":memory:"))
}
#[test]
fn encrypted_reopen_and_restore() -> Result<()> {
    let path = std::env::temp_dir().join(format!(
        "glassclip-test-{}-{}.db",
        std::process::id(),
        now()
    ));
    assert!(!path.exists());
    let s = Settings {
        theme: "dark".into(),
        material: store::Material::Acrylic,
        acrylic_transparency: 76,
        acrylic_hue: 218,
        acrylic_saturation: 50,
        frost: 25,
        refraction: 88,
        text_mb: 1.5,
        import_images: false,
        hotkey: "Ctrl+Shift+L".into(),
        mode: "days".into(),
        limit: 15,
        ..Default::default()
    };
    let sample = "测试密文 ⋅ GlassClip-text-74fd82c3009f\n第二行";
    let img = RgbaImage::from_fn(513, 285, |x, y| Rgba([x as u8, y as u8, 60, 182]));
    {
        let mut db = Store::open(&path)?;
        assert_eq!(db.window_size()?, [484., 664.]);
        db.save_window_size([823.2, 547.5])?;
        db.save_window_size([0., 0.])?;
        db.configure(&s)?;
        db.insert(Clip::Text(sample.into()), &s, now())?;
        db.insert(Clip::Image(img.clone()), &s, now())?;
    }
    let raw = std::fs::read(&path)?;
    for pattern in [
        b"\x89PNG\r\n\x1a\n".as_slice(),
        b"GlassClip-text-74fd82c3009f",
    ] {
        assert!(!raw.windows(pattern.len()).any(|p| p == pattern));
    }
    {
        let db = Store::open(&path)?;
        assert_eq!(s, db.settings()?);
        assert_eq!(db.window_size()?, [823.2, 547.5]);
        assert_eq!(db.cleanup(&s)?, 0);
        assert_eq!(db.read(1)?.1, sample.as_bytes());
        let (pic, bytes) = db.read(2)?;
        let Clip::Image(restored) = worker::decode(pic, bytes)? else {
            panic!()
        };
        assert_eq!(restored, img);
        let list = db.list(&all())?;
        assert_eq!(list["counts"]["all"], 2);
        assert!(!list["items"][0]["thumb"].as_str().unwrap().is_empty());
        assert_eq!(list["items"][1]["label"], sample);
    }
    std::fs::remove_file(path)?;
    Ok(())
}
#[test]
fn count_duplicate_favorite_and_delete() -> Result<()> {
    let mut db = temp_db()?;
    let mut s = Settings {
        limit: 2,
        ..Default::default()
    };
    for t in ["A", "B"] {
        db.insert(Clip::Text(t.into()), &s, now())?
    }
    db.change(1, true)?;
    db.insert(Clip::Text("A".into()), &s, now())?;
    let list = db.list(&all())?;
    assert_eq!(list["items"][0]["star"], true);
    assert_eq!(list["counts"]["all"], 2);
    db.insert(Clip::Text("C".into()), &s, now())?;
    assert!(db.read(2).is_err());
    s.limit = 1;
    db.configure(&s)?;
    assert_eq!(db.list(&all())?["counts"]["star"], 0);
    db.change(4, false)?;
    assert_eq!(db.list(&all())?["counts"]["all"], 0);
    s.limit = 0;
    assert!(db.configure(&s).is_err());
    assert_eq!(db.settings()?.limit, 1);
    Ok(())
}
#[test]
fn expiry_search_and_pagination() -> Result<()> {
    let mut db = temp_db()?;
    let s = Settings::default();
    let start = now();
    db.insert(Clip::Text("expired".into()), &s, start - 86400)?;
    db.insert(
        Clip::Text(format!("{}Needle", "拾".repeat(360))),
        &s,
        start - 86000,
    )?;
    for i in 0..40 {
        db.insert(Clip::Text(format!("sample {i}")), &s, start)?
    }
    db.configure(&Settings {
        mode: "days".into(),
        limit: 1,
        ..s
    })?;
    assert_eq!(db.list(&all())?["more"], true);
    assert_eq!(
        db.list(&Query {
            offset: 40,
            ..all()
        })?["items"][0]["id"],
        2
    );
    assert_eq!(
        db.list(&Query {
            search: "needle".into(),
            ..all()
        })?["items"][0]["id"],
        2
    );
    assert!(db.read(1).is_err());
    Ok(())
}
#[test]
fn old_materials_are_retired_without_losing_history_preferences() -> Result<()> {
    for effect in ["solid", "acrylic", "glass"] {
        let s = Settings::from_saved(&serde_json::to_vec(&json!({
            "theme":"system","effect":effect,"live_glass":false,"frost":32,
            "mode":"days","limit":9,"hotkey":"Alt+J","import_images":false
        }))?)?;
        assert_eq!(s.theme, "dark");
        assert_eq!((s.frost, s.limit), (32, 9));
        assert_eq!(s.hotkey, "Alt+J");
        assert!(!s.import_images);
        let saved = serde_json::to_value(&s)?;
        assert!(saved.get("effect").is_none() && saved.get("live_glass").is_none());
    }
    let mut db = temp_db()?;
    for theme in ["system", "light", "dark"] {
        db.configure(&Settings {
            theme: theme.into(),
            ..Settings::default()
        })?;
        assert_eq!(db.settings()?.theme, theme);
    }
    Ok(())
}

#[test]
fn upgrade_settings_and_validate_bounds() -> Result<()> {
    let mut s: Settings = serde_json::from_str(
        r#"{"theme":"dark","mode":"days","limit":21,"hotkey":"Ctrl+Shift+P","effect":"glass"}"#,
    )?;
    assert_eq!(s.text_mb, 2.);
    assert!(s.import_text && s.import_images);
    assert_eq!((s.frost, s.refraction), (58, 58));
    assert_eq!(s.hotkey, "Ctrl+Shift+P");
    s.validate()?;
    s.text_mb = 16.1;
    assert!(s.validate().is_err());
    s.text_mb = 0.1;
    s.refraction = 101;
    assert!(s.validate().is_err());
    s.refraction = 0;
    s.frost = 100;
    s.validate()
}

#[test]
fn document_content_encoding_and_limits() -> Result<()> {
    use std::fs;
    let base = std::env::temp_dir().join(format!(
        "GlassClip-文本测试-{}-{}",
        std::process::id(),
        now()
    ));
    fs::create_dir(&base)?;
    let mut prefs = Settings {
        text_mb: 0.5,
        ..Default::default()
    };
    let html = "<html><b>样例</b></html>";
    let utf16: Vec<u8> = std::iter::once(0xfeff)
        .chain(html.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let gbk = encoding_rs::GBK.encode(html).0.into_owned();
    for (ext, bytes, expected) in [
        ("HTML", utf16, html),
        ("htm", gbk, html),
        ("json", b"\xef\xbb\xbf{\"a\":1}".to_vec(), r#"{"a":1}"#),
        ("md", "版本 • 1.1".as_bytes().to_vec(), "版本 • 1.1"),
    ] {
        let p = base.join(format!("文档.{ext}"));
        fs::write(&p, bytes)?;
        let Some(Clip::Text(t)) = files::import(&p, &prefs)? else {
            panic!("Skipped {ext}")
        };
        assert_eq!(t, expected);
        fs::remove_file(&p)?;
    }
    let p = base.join("边界.txt");
    fs::write(&p, vec![b'x'; 524288])?;
    assert!(matches!(files::import(&p, &prefs)?, Some(Clip::Text(_))));
    fs::write(&p, vec![b'x'; 524289])?;
    assert!(files::import(&p, &prefs)?.is_none());
    fs::write(&p, b"binary\0file")?;
    assert!(files::import(&p, &prefs)?.is_none());
    prefs.import_text = false;
    fs::write(&p, b"abc")?;
    assert!(files::import(&p, &prefs)?.is_none());
    assert!(files::import(&base.join("skip.exe"), &prefs)?.is_none());
    assert!(files::import(Path::new(r"\\example.invalid\share\test.png"), &prefs)?.is_none());
    fs::remove_file(&p)?;
    fs::remove_dir(&base)?;
    Ok(())
}

#[test]
fn local_images_to_encrypted_history() -> Result<()> {
    use std::fs;
    let base = std::env::temp_dir().join(format!(
        "GlassClip-图片测试-{}-{}",
        std::process::id(),
        now()
    ));
    fs::create_dir(&base)?;
    let mut db = temp_db()?;
    let s = Settings::default();
    let img = image::RgbImage::from_pixel(46, 31, image::Rgb([31, 62, 93]));
    for ext in ["jpg", "PNG", "webp", "bmp", "gif", "tiff", "avif"] {
        let path = base.join(format!("样图.{ext}"));
        if ext == "avif" {
            fs::write(&path, include_bytes!("../assets/test.avif"))?
        } else {
            img.save(&path)?
        }
        assert!(
            files::import(
                &path,
                &Settings {
                    import_images: false,
                    ..s.clone()
                }
            )?
            .is_none()
        );
        let clip = files::import(&path, &s)?.context("missing image")?;
        fs::remove_file(path)?;
        let Clip::Image(buf) = &clip else { panic!() };
        assert_eq!(buf.dimensions(), (46, 31));
        if ext == "avif" {
            assert!(buf.get_pixel(0, 0)[3].abs_diff(197) < 4)
        }
        db.insert(clip, &s, now())?;
        let list = db.list(&all())?;
        let id = list["items"][0]["id"].as_i64().unwrap();
        let (image, blob) = db.read(id)?;
        assert!(image);
        assert!(matches!(worker::decode(image, blob)?, Clip::Image(_)));
    }
    fs::remove_dir(base)?;
    Ok(())
}
#[test]
fn filenames_upgrade_search_and_stay_encrypted() -> Result<()> {
    let path = std::env::temp_dir().join(format!(
        "glassclip-name-{}-{}.db",
        std::process::id(),
        now()
    ));
    assert!(!path.exists());
    let s = Settings::default();
    let stamp = now();
    {
        let mut db = Store::open(&path)?;
        db.insert(Clip::Text("旧记录".into()), &s, stamp)?;
        db.change(1, true)?;
    }
    // Recreate the previous schema with an actual encrypted record.
    rusqlite::Connection::open(&path)?.execute("ALTER TABLE clips DROP COLUMN filename", [])?;
    {
        let mut db = Store::open(&path)?;
        assert_eq!(db.title(1)?, None);
        assert_eq!(db.read(1)?.1, "旧记录".as_bytes());
        assert_eq!(db.list(&all())?["items"][0]["star"], true);
        for name in ["备份.JSON", "备份.JSON", "备份2.JSON"] {
            db.insert_file(
                Clip::Text("unique sample body".into()),
                &s,
                stamp,
                Path::new(name),
            )?;
        }
        db.insert_file(
            Clip::Image(RgbaImage::new(32, 16)),
            &s,
            stamp,
            Path::new(r"C:\private-path-00093\湖畔-SecretImage-9812.AVIF"),
        )?;
        db.insert(Clip::Text("unique sample body".into()), &s, stamp)?;
        assert_eq!(db.list(&all())?["counts"]["all"], 5);
        assert!(db.title(6)?.is_none());
        assert_eq!(db.title(5)?.as_deref(), Some("湖畔-SecretImage-9812.AVIF"));
    }
    {
        let db = Store::open(&path)?;
        let find = |s: &str| {
            db.list(&Query {
                search: s.into(),
                ..all()
            })
        };
        assert_eq!(
            find("备份.json")?["items"][0]["label"],
            "unique sample body"
        );
        assert_eq!(find("unique sample")?["items"].as_array().unwrap().len(), 3);
        assert_eq!(
            find("secretimage")?["items"][0]["name"],
            "湖畔-SecretImage-9812.AVIF"
        );
        assert_eq!(find("private-path")?["items"], json!([]));
    }
    let bytes = std::fs::read(&path)?;
    for word in [
        "SecretImage-9812",
        "private-path-00093",
        "备份.JSON",
        "unique sample body",
    ] {
        assert!(!bytes.windows(word.len()).any(|v| v == word.as_bytes()));
    }
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn hyperglass_renders_offscreen_without_screen_capture() -> Result<()> {
    let mut src = vec![];
    for y in 0..240 {
        for x in 0..320 {
            src.extend_from_slice(&[
                y as u8,
                if x % 35 < 12 { 240 } else { 80 },
                (x + y) as u8,
                255,
            ]);
        }
    }
    let render = |s: &Settings| {
        rf_glass::render_offscreen_look(
            (&src, 320, 240),
            (32, 30, 256, 180),
            10.,
            1.,
            true,
            &native::look(s),
            false,
            &[vec![]],
        )
        .map_err(anyhow::Error::msg)
    };
    let s = Settings::default();
    assert_eq!(s.theme, "dark");
    let frame = render(&s)?;
    assert_eq!(frame[0].len(), 256 * 180 * 4);
    for alt in [
        Settings {
            refraction: 0,
            ..s.clone()
        },
        Settings {
            frost: 0,
            ..s.clone()
        },
        Settings {
            saturation: 0,
            ..s.clone()
        },
    ] {
        assert!(frame[0] != render(&alt)?[0]);
    }
    Ok(())
}

#[test]
fn acrylic_migration_and_bounds() -> Result<()> {
    use store::Material;
    let mut s =
        Settings::from_saved(br#"{"theme":"light","frost":28,"refraction":82,"saturation":32}"#)?;
    assert_eq!(s.material, Material::HyperGlass);
    assert_eq!(s.theme, "light");
    assert_eq!(
        (s.acrylic_transparency, s.acrylic_hue, s.acrylic_saturation),
        (54, 160, 14)
    );
    assert!(serde_json::from_str::<Settings>(r#"{"material":"solid"}"#).is_err());
    s.material = Material::Acrylic;
    for (t, h, c, ok) in [
        (0, 0, 0, true),
        (100, 360, 100, true),
        (101, 20, 50, false),
        (25, 361, 60, false),
        (50, 200, 101, false),
    ] {
        s.acrylic_transparency = t;
        s.acrylic_hue = h;
        s.acrylic_saturation = c;
        assert_eq!(s.validate().is_ok(), ok);
    }
    assert_eq!((s.frost, s.refraction, s.saturation), (28, 82, 32));
    Ok(())
}
