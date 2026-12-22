use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    ImageEncoder, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    ptr::{null, null_mut},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    HyperGlass,
    Acrylic,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub hotkey: String,
    pub mode: String,
    pub limit: u32,
    pub material: Material,
    pub acrylic_transparency: u8,
    pub acrylic_hue: u16,
    pub acrylic_saturation: u8,
    pub frost: u8,
    pub refraction: u8,
    pub saturation: u8,
    pub import_images: bool,
    pub import_text: bool,
    pub text_mb: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            hotkey: "Ctrl+Alt+V".into(),
            mode: "count".into(),
            limit: 200,
            material: Material::HyperGlass,
            acrylic_transparency: 54,
            acrylic_hue: 160,
            acrylic_saturation: 14,
            frost: 58,
            refraction: 58,
            saturation: 44,
            import_images: true,
            import_text: true,
            text_mb: 2.0,
        }
    }
}
impl Settings {
    pub(crate) fn from_saved(bytes: &[u8]) -> Result<Self> {
        let mut value: Value = serde_json::from_slice(bytes)?;
        // The old palette was tied to a material selector. Start the new one in
        // charcoal, then honor any theme chosen and saved in GlassClip.
        if value.get("effect").is_some() || value.get("live_glass").is_some() {
            value["theme"] = json!("dark");
        }
        Ok(serde_json::from_value(value)?)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.theme.as_str(), "system" | "light" | "dark"),
            "外观选项无效"
        );
        ensure!(
            self.acrylic_transparency <= 100
                && self.acrylic_hue <= 360
                && self.acrylic_saturation <= 100,
            "亚克力透明度和饱和度应为 0–100%，色调应为 0–360°"
        );
        ensure!(
            self.frost <= 100 && self.refraction <= 100 && self.saturation <= 100,
            "磨砂度、折射度和饱和度应为 0–100"
        );
        ensure!(
            (0.1..=16.0).contains(&self.text_mb),
            "文档上限应为 0.1–16 MB"
        );
        ensure!(
            match self.mode.as_str() {
                "count" => (1..=10000).contains(&self.limit),
                "days" => (1..=3650).contains(&self.limit),
                _ => false,
            },
            "保留范围为 1–10000 条或 1–3650 天"
        );
        Ok(())
    }
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Both calls allocate the output with LocalAlloc. Do not use machine-wide scope.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error()).context(if encrypt {
                "Windows 加密失败"
            } else {
                "无法解密，请使用原电脑上的 Windows 账户"
            });
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

pub enum Clip {
    Text(String),
    Image(RgbaImage),
}
fn png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )?;
    Ok(out)
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Query {
    pub kind: String,
    pub search: String,
    pub offset: usize,
    pub token: u64,
}

pub struct Store {
    conn: Connection,
    seed: Vec<u8>,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA auto_vacuum=FULL; PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS prefs(k TEXT PRIMARY KEY,v BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS clips(
          id INTEGER PRIMARY KEY AUTOINCREMENT, stamp INTEGER NOT NULL,
          fingerprint BLOB UNIQUE NOT NULL, w INTEGER NOT NULL,h INTEGER NOT NULL,
          star INTEGER NOT NULL DEFAULT 0, preview BLOB NOT NULL, payload BLOB NOT NULL);
        CREATE INDEX IF NOT EXISTS recent ON clips(stamp DESC,id DESC);",
        )?;
        let seed = match conn
            .query_row("SELECT v FROM prefs WHERE k='key'", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?
        {
            Some(enc) => dpapi(&enc, false)?,
            None => {
                let mut key = vec![0; 32];
                ensure!(
                    unsafe {
                        BCryptGenRandom(
                            null_mut(),
                            key.as_mut_ptr(),
                            32,
                            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                        )
                    } == 0,
                    "Windows 随机数生成失败"
                );
                conn.execute("INSERT INTO prefs VALUES('key',?)", [dpapi(&key, true)?])?;
                key
            }
        };
        // Upgrade v1.0/v1.1 in place. Older rows lack the original name.
        let has_name: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('clips') WHERE name='filename')",
            [],
            |r| r.get(0),
        )?;
        if !has_name {
            conn.execute("ALTER TABLE clips ADD COLUMN filename BLOB", [])?;
        }
        Ok(Self { conn, seed })
    }
    // Keep geometry separate so saving a settings draft cannot undo a resize.
    pub fn window_size(&self) -> Result<[f64; 2]> {
        let raw = self
            .conn
            .query_row("SELECT v FROM prefs WHERE k='window_size'", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?;
        Ok(raw
            .and_then(|b| serde_json::from_slice::<[f64; 2]>(&b).ok())
            .filter(|[w, h]| *w >= 389. && *h >= 439.)
            .unwrap_or([484., 664.]))
    }
    pub fn save_window_size(&self, size: [f64; 2]) -> Result<()> {
        if size[0] >= 389. && size[1] >= 439. && self.window_size()? != size {
            self.conn.execute(
                "INSERT OR REPLACE INTO prefs VALUES('window_size',?)",
                [serde_json::to_vec(&size)?],
            )?;
        }
        Ok(())
    }
    pub fn settings(&self) -> Result<Settings> {
        let val = self
            .conn
            .query_row("SELECT v FROM prefs WHERE k='settings'", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?;
        let s: Settings = match val {
            Some(v) => Settings::from_saved(&v)?,
            None => Settings::default(),
        };
        s.validate()?;
        Ok(s)
    }
    pub fn configure(&mut self, s: &Settings) -> Result<()> {
        s.validate()?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO prefs VALUES('settings',?)",
            [serde_json::to_vec(s)?],
        )?;
        prune(&tx, s, now())?;
        tx.commit()?;
        Ok(())
    }
    pub fn cleanup(&self, s: &Settings) -> Result<usize> {
        prune(&self.conn, s, now())
    }
    pub fn insert(&mut self, clip: Clip, s: &Settings, stamp: i64) -> Result<()> {
        self.insert_named(clip, s, stamp, None)
    }
    pub fn insert_file(&mut self, clip: Clip, s: &Settings, stamp: i64, path: &Path) -> Result<()> {
        let name = path.file_name().context("文件名无效")?.to_string_lossy();
        self.insert_named(clip, s, stamp, Some(&name))
    }
    fn insert_named(
        &mut self,
        clip: Clip,
        s: &Settings,
        stamp: i64,
        name: Option<&str>,
    ) -> Result<()> {
        let (w, h, bytes, preview) = match clip {
            Clip::Text(t) => {
                ensure!(
                    !t.is_empty() && t.len() <= 16 * 1024 * 1024,
                    "仅支持 16 MB 以内的文本"
                );
                let short = t.chars().take(280).collect::<String>();
                (
                    0,
                    t.chars().count() as u32,
                    t.into_bytes(),
                    short.into_bytes(),
                )
            }
            Clip::Image(img) => {
                let (w, h) = img.dimensions();
                ensure!(
                    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 40_000_000,
                    "图片超过 4000 万像素"
                );
                let scale = (w as f64 / 220.).max(h as f64 / 144.).max(1.);
                let thumb = image::imageops::thumbnail(
                    &img,
                    ((w as f64 / scale) as u32).max(1),
                    ((h as f64 / scale) as u32).max(1),
                );
                (w, h, png(&img)?, png(&thumb)?)
            }
        };
        // Keep anonymous fingerprints compatible. Two files can share bytes but differ in name.
        let mut hasher = Sha256::new().chain_update(&self.seed);
        if let Some(name) = name {
            hasher.update(b"\xffCN-file");
            hasher.update((name.len() as u64).to_le_bytes());
            hasher.update(name.as_bytes());
        }
        let digest = hasher
            .chain_update(w.to_le_bytes())
            .chain_update(&bytes)
            .finalize();
        let filename = name.map(|n| dpapi(n.as_bytes(), true)).transpose()?;
        let hash: &[u8] = &digest;
        let payload = dpapi(&bytes, true)?;
        let preview = dpapi(&preview, true)?;
        let tx = self.conn.transaction()?;
        let star = tx
            .query_row("SELECT star FROM clips WHERE fingerprint=?", [hash], |r| {
                r.get::<_, i32>(0)
            })
            .optional()?
            .unwrap_or(0);
        tx.execute("INSERT OR REPLACE INTO clips(stamp,fingerprint,w,h,payload,preview,star,filename) VALUES(?,?,?,?,?,?,?,?)",
            params![stamp,hash,w,h,payload,preview,star,filename])?;
        prune(&tx, s, stamp)?;
        tx.commit()?;
        Ok(())
    }
    pub fn list(&self, q: &Query) -> Result<Value> {
        let (total, images, stars): (i64, i64, i64) = self.conn.query_row(
            "SELECT COUNT(*),COUNT(*) FILTER(WHERE w>0),COUNT(*) FILTER(WHERE star=1) FROM clips",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let needle = q.search.trim().to_lowercase();
        let mut stmt = self.conn.prepare(
            "SELECT id,stamp,w,h,star,preview,filename FROM clips
          WHERE (?1='all' OR (?1='text' AND w=0) OR (?1='image' AND w>0) OR (?1='star' AND star=1))
          ORDER BY stamp DESC,id DESC LIMIT ?2 OFFSET ?3",
        )?;
        let searching = !needle.is_empty();
        let mut rows = stmt.query(params![
            q.kind,
            if searching { -1 } else { 41 },
            if searching {
                0
            } else {
                i64::try_from(q.offset)?
            }
        ])?;
        let mut items = vec![];
        let mut skip = if searching { q.offset } else { 0 };
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let stamp: i64 = row.get(1)?;
            let w: u32 = row.get(2)?;
            let h: u32 = row.get(3)?;
            let star: bool = row.get(4)?;
            let preview = dpapi(row.get_ref(5)?.as_blob()?, false)?;
            let name = Self::filename(row.get(6)?)?;
            let label = if w == 0 {
                std::str::from_utf8(&preview)?.to_owned()
            } else {
                format!("图片 PNG {w} × {h}")
            };
            if searching
                && !name
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&needle)
                && !label.to_lowercase().contains(&needle)
                && (w != 0
                    || h <= 280
                    || !String::from_utf8(self.read(id)?.1)?
                        .to_lowercase()
                        .contains(&needle))
            {
                continue;
            }
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let thumb = if w > 0 {
                STANDARD.encode(preview)
            } else {
                String::new()
            };
            items.push(
                json!({"id":id,"stamp":stamp,"star":star,"name":name,"w":w,"h":h,"label":label,"thumb":thumb}),
            );
            if items.len() > 40 {
                break;
            }
        }
        let more = items.len() > 40;
        items.truncate(40);
        Ok(
            json!({"type":"list","counts":{"all":total,"text":total-images,"image":images,"star":stars},
            "items":items,"more":more,"token":q.token,"offset":q.offset}),
        )
    }
    fn filename(data: Option<Vec<u8>>) -> Result<Option<String>> {
        data.map(|blob| Ok(String::from_utf8(dpapi(&blob, false)?)?))
            .transpose()
    }
    pub fn title(&self, id: i64) -> Result<Option<String>> {
        Self::filename(
            self.conn
                .query_row("SELECT filename FROM clips WHERE id=?", [id], |r| r.get(0))?,
        )
    }
    pub fn read(&self, id: i64) -> Result<(bool, Vec<u8>)> {
        let (image, bytes): (bool, Vec<u8>) = self
            .conn
            .query_row("SELECT w>0,payload FROM clips WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .context("这条记录已不存在")?;
        Ok((image, dpapi(&bytes, false)?))
    }
    pub fn change(&self, id: i64, star: bool) -> Result<()> {
        self.conn.execute(
            if star {
                "UPDATE clips SET star=1-star WHERE id=?"
            } else {
                "DELETE FROM clips WHERE id=?"
            },
            [id],
        )?;
        Ok(())
    }
}
fn prune(conn: &Connection, s: &Settings, stamp: i64) -> Result<usize> {
    if s.mode == "days" {
        Ok(conn.execute(
            "DELETE FROM clips WHERE stamp<=?",
            [stamp - i64::from(s.limit) * 86400],
        )?)
    } else {
        Ok(conn.execute("DELETE FROM clips WHERE id IN (SELECT id FROM clips ORDER BY stamp DESC,id DESC LIMIT -1 OFFSET ?)",[s.limit])?)
    }
}
