use eframe::egui::ColorImage;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Godot PCK v3. Only the index and requested resources enter memory.
pub(crate) struct Pack {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    entries: HashMap<String, (u64, u64)>,
}

fn word(buf: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        buf.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn wide(buf: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        buf.get(offset..offset + 8)?.try_into().ok()?,
    ))
}

impl Pack {
    pub(crate) fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        let size = meta.len();
        let mut header = [0; 40];
        file.read_exact(&mut header).ok()?;
        if &header[..4] != b"GDPC" || word(&header, 4)? != 3 || word(&header, 20)? & 1 != 0 {
            return None;
        }
        let base = wide(&header, 24)?;
        let offset = wide(&header, 32)?;
        if size.checked_sub(offset)? > 64 * 1024 * 1024 {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut reader = BufReader::new(file);
        let mut bytes = [0; 4];
        reader.read_exact(&mut bytes).ok()?;
        let count = u32::from_le_bytes(bytes);
        if count > 500_000 {
            return None;
        }
        let mut entries = HashMap::with_capacity(count as usize);
        for _ in 0..count {
            reader.read_exact(&mut bytes).ok()?;
            let length = u32::from_le_bytes(bytes) as usize;
            if length == 0 || length > 8192 {
                return None;
            }
            let mut name = vec![0; length];
            reader.read_exact(&mut name).ok()?;
            let mut entry = [0; 36];
            reader.read_exact(&mut entry).ok()?;
            if word(&entry, 32)? & 1 != 0 {
                continue;
            }
            let start = base.checked_add(wide(&entry, 0)?)?;
            let len = wide(&entry, 8)?;
            if start.checked_add(len)? > size {
                return None;
            }
            let name = std::str::from_utf8(&name).ok()?.trim_end_matches('\0');
            entries.insert(name.to_owned(), (start, len));
        }
        Some(Self {
            path: path.to_owned(),
            size,
            modified: meta.modified().ok(),
            entries,
        })
    }

    fn current(&self) -> bool {
        fs::metadata(&self.path)
            .is_ok_and(|m| m.len() == self.size && m.modified().ok() == self.modified)
    }

    pub(crate) fn read(&self, name: &str, max: u64) -> Option<Vec<u8>> {
        let &(start, length) = self.entries.get(name)?;
        if length > max {
            return None;
        }
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut bytes = vec![0; length as usize];
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    fn import_target(&self, resource: &str) -> Option<String> {
        let import = self.read(&format!("{resource}.import"), 65536)?;
        std::str::from_utf8(&import).ok()?.lines().find_map(|line| {
            let (key, val) = line.trim().split_once('=')?;
            if key != "path" && key != "path.bptc" {
                return None;
            }
            val.trim_matches('"')
                .strip_prefix("res://")
                .map(str::to_owned)
        })
    }

    fn texture(&self, resource: &str) -> Option<ColorImage> {
        let target = self.import_target(resource)?;
        decode(&self.read(&target, 32 << 20)?)
    }

    fn atlas_region(&self, tres_path: &str) -> Option<ColorImage> {
        let bytes = self.read(tres_path, 65536)?;
        let text = std::str::from_utf8(&bytes).ok()?;
        let mut atlas_res: Option<&str> = None;
        let mut region: Option<[usize; 4]> = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if atlas_res.is_none()
                && trimmed.starts_with("[ext_resource")
                && trimmed.contains("path=\"res://")
            {
                if let Some(rest) = trimmed.split("path=\"res://").nth(1) {
                    atlas_res = rest.split('"').next();
                }
            } else if let Some(rest) = trimmed.strip_prefix("region = Rect2(") {
                let nums: Vec<usize> = rest
                    .trim_end_matches(')')
                    .split(',')
                    .filter_map(|s| {
                        s.trim()
                            .parse::<f32>()
                            .ok()
                            .map(|v| v.max(0.0).round() as usize)
                    })
                    .collect();
                if nums.len() == 4 {
                    region = Some([nums[0], nums[1], nums[2], nums[3]]);
                }
            }
        }
        let atlas_path = atlas_res?;
        let [rx, ry, rw, rh] = region?;
        if rw == 0 || rh == 0 {
            return None;
        }
        let target = self.import_target(atlas_path)?;
        let data = self.read(&target, 64 << 20)?;
        decode_region(&data, rx, ry, rw, rh)
    }

    fn material(&self, file: &str) -> Option<[f32; 3]> {
        let bytes = self.read(file, 64 << 10)?;
        let text = std::str::from_utf8(&bytes).ok()?;
        let mut values = [1.; 3];
        for (i, key) in ["h", "s", "v"].iter().enumerate() {
            let name = format!("shader_parameter/{key}");
            if let Some(v) = text
                .lines()
                .filter_map(|s| s.split_once('='))
                .find(|(k, _)| k.trim() == name)
            {
                values[i] = v.1.trim().parse().ok()?;
            }
        }
        Some(values)
    }
}

fn decode(data: &[u8]) -> Option<ColorImage> {
    if data.get(..4)? != b"GST2" {
        return None;
    }
    match word(data, 36)? {
        1 | 2 => {
            let length = word(data, 52)? as usize;
            let mut reader =
                image::ImageReader::new(Cursor::new(data.get(56..56usize.checked_add(length)?)?))
                    .with_guessed_format()
                    .ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 << 20);
            reader.limits(limits);
            let img = reader.decode().ok()?.into_rgba8();
            Some(ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                &img,
            ))
        }
        0 if word(data, 48)? == 22 => {
            let width = u16::from_le_bytes(data.get(40..42)?.try_into().ok()?) as usize;
            let height = u16::from_le_bytes(data.get(42..44)?.try_into().ok()?) as usize;
            let pixels = width.checked_mul(height)?;
            if pixels == 0 || pixels > 16_777_216 {
                return None;
            }
            let mut rgba = vec![0; pixels * 4];
            let mut source = data.get(52..)?.as_chunks::<16>().0.iter();
            let mut tile = [0; 64];
            for y in (0..height).step_by(4) {
                for x in (0..width).step_by(4) {
                    bcdec_rs::bc7(source.next()?, &mut tile, 16);
                    let len = (width - x).min(4) * 4;
                    for row in 0..(height - y).min(4) {
                        let dst = ((y + row) * width + x) * 4;
                        rgba[dst..dst + len].copy_from_slice(&tile[row * 16..row * 16 + len]);
                    }
                }
            }
            Some(ColorImage::from_rgba_unmultiplied([width, height], &rgba))
        }
        _ => None,
    }
}

/// Decodes only the requested sub-rectangle from a GST2 texture (fast BC7 tile decoding for large atlases).
fn decode_region(data: &[u8], rx: usize, ry: usize, rw: usize, rh: usize) -> Option<ColorImage> {
    if data.get(..4)? != b"GST2" {
        return None;
    }
    if rw == 0 || rh == 0 {
        return None;
    }
    match word(data, 36)? {
        1 | 2 => {
            let full = decode(data)?;
            let [fw, fh] = full.size;
            if rx >= fw || ry >= fh {
                return None;
            }
            let cw = rw.min(fw - rx);
            let ch = rh.min(fh - ry);
            let pixels_len = cw.checked_mul(ch)?;
            if pixels_len == 0 || pixels_len > 16_777_216 {
                return None;
            }
            let mut pixels = Vec::with_capacity(pixels_len);
            for y in 0..ch {
                let row = (ry + y) * fw + rx;
                pixels.extend_from_slice(&full.pixels[row..row + cw]);
            }
            Some(ColorImage {
                size: [cw, ch],
                pixels,
            })
        }
        0 if word(data, 48)? == 22 => {
            let width = u16::from_le_bytes(data.get(40..42)?.try_into().ok()?) as usize;
            let height = u16::from_le_bytes(data.get(42..44)?.try_into().ok()?) as usize;
            if width == 0 || height == 0 || rx >= width || ry >= height {
                return None;
            }
            let cw = rw.min(width - rx);
            let ch = rh.min(height - ry);
            let pixels_len = cw.checked_mul(ch)?;
            if pixels_len == 0 || pixels_len > 16_777_216 {
                return None;
            }
            let bytes_len = pixels_len.checked_mul(4)?;
            let blocks_x = width.div_ceil(4);
            let blocks_data = data.get(52..)?;
            let mut rgba = vec![0u8; bytes_len];
            let mut tile = [0u8; 64];
            let bx0 = rx / 4;
            let by0 = ry / 4;
            let bx1 = (rx + cw - 1) / 4;
            let by1 = (ry + ch - 1) / 4;
            for by in by0..=by1 {
                for bx in bx0..=bx1 {
                    let block_idx = by * blocks_x + bx;
                    let start = block_idx.checked_mul(16)?;
                    let block = blocks_data.get(start..start + 16)?;
                    bcdec_rs::bc7(block, &mut tile, 16);
                    for ty in 0..4 {
                        let py = by * 4 + ty;
                        if py < ry || py >= ry + ch {
                            continue;
                        }
                        for tx in 0..4 {
                            let px = bx * 4 + tx;
                            if px < rx || px >= rx + cw {
                                continue;
                            }
                            let src = (ty * 4 + tx) * 4;
                            let dst = ((py - ry) * cw + (px - rx)) * 4;
                            rgba[dst..dst + 4].copy_from_slice(&tile[src..src + 4]);
                        }
                    }
                }
            }
            Some(ColorImage::from_rgba_unmultiplied([cw, ch], &rgba))
        }
        _ => None,
    }
}

fn slug(name: &str) -> String {
    name.rsplit('.')
        .next()
        .unwrap_or(name)
        .split('-')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn tint(image: &mut ColorImage, [h, s, v]: [f32; 3]) {
    if (h - 1.).abs() + (s - 1.).abs() + (v - 1.).abs() < 0.0001 {
        return;
    }
    let (sin, cos) = ((1. - h) * std::f32::consts::TAU).sin_cos();
    for pixel in &mut image.pixels {
        let [r, g, b, a] = pixel.to_srgba_unmultiplied();
        if a == 0 {
            continue;
        }
        let to_linear = |c: u8| {
            let c = c as f32 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
        let y = (0.2989 * r + 0.587 * g + 0.114 * b) * v;
        let i = 0.5959 * r - 0.2744 * g - 0.3216 * b;
        let q = 0.2115 * r - 0.5229 * g + 0.3114 * b;
        let (i, q) = ((i * cos - q * sin) * s * v, (i * sin + q * cos) * s * v);
        let srgb = |x: f32| {
            let x = x.clamp(0., 1.);
            (255.
                * if x <= 0.0031308 {
                    12.92 * x
                } else {
                    1.055 * x.powf(1. / 2.4) - 0.055
                })
            .round() as u8
        };
        *pixel = eframe::egui::Color32::from_rgba_unmultiplied(
            srgb(y + 0.956 * i + 0.621 * q),
            srgb(y - 0.272 * i - 0.647 * q),
            srgb(y - 1.106 * i + 1.703 * q),
            a,
        );
    }
}

pub struct GameArt {
    pack: Option<Pack>,
    checked: Option<Instant>,
}

/// Installed-game labels are useful for replays and modded screens that supply only a model ID.
#[derive(Default)]
pub struct ItemTitles {
    names: HashMap<String, String>,
    locale: String,
    checked: Option<Instant>,
    stamp: Option<(PathBuf, SystemTime)>,
}

impl ItemTitles {
    fn refresh(&mut self, locale: &str) {
        if self.locale == locale
            && self
                .checked
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        self.checked = Some(Instant::now());
        let stamp = super::game::game_dir()
            .and_then(|r| super::game::pack_path(&r))
            .and_then(|p| Some((p.clone(), fs::metadata(p).ok()?.modified().ok()?)));
        if self.locale == locale && self.stamp == stamp {
            return;
        }
        self.names.clear();
        self.locale = locale.into();
        self.stamp = stamp;
        let Some(pack) = self.stamp.as_ref().and_then(|(p, _)| Pack::open(p)) else {
            return;
        };
        for (kind, table) in [
            ("card", "cards"),
            ("relic", "relics"),
            ("potion", "potions"),
        ] {
            let Some(bytes) = pack.read(&format!("localization/{locale}/{table}.json"), 8 << 20)
            else {
                continue;
            };
            if let Ok(rows) = serde_json::from_slice::<HashMap<String, String>>(&bytes) {
                self.names
                    .extend(rows.into_iter().filter_map(|(key, title)| {
                        Some((format!("{kind}:{}", key.strip_suffix(".title")?), title))
                    }));
            }
        }
    }

    pub fn fill_missing(&mut self, frame: &mut serde_json::Value) {
        let locale = if matches!(frame["language"].as_str(), Some("en" | "eng")) {
            "eng"
        } else {
            "kor"
        };
        for (path, default_kind) in [
            ("/options", ""),
            ("/run/deck", "card"),
            ("/run/hand", "card"),
            ("/run/relics", "relic"),
            ("/run/potions", "potion"),
        ] {
            let Some(rows) = frame.pointer_mut(path).and_then(|v| v.as_array_mut()) else {
                continue;
            };
            for row in rows.iter_mut().filter(|v| v.is_object()) {
                let Some(id) = row["modelId"].as_str().or_else(|| row["id"].as_str()) else {
                    continue;
                };
                if row["name"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s != id)
                {
                    continue;
                }
                let kind = row["kind"].as_str().unwrap_or(default_kind);
                if !matches!(kind, "card" | "relic" | "potion") {
                    continue;
                }
                self.refresh(locale);
                if let Some(title) = self.names.get(&format!("{kind}:{id}")) {
                    row["name"] = title.clone().into();
                }
            }
        }
    }
}

impl GameArt {
    pub fn new() -> Self {
        Self {
            pack: None,
            checked: None,
        }
    }

    pub fn image(&mut self, key: &str) -> Option<ColorImage> {
        if self
            .checked
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.checked = Some(Instant::now());
            if self.pack.as_ref().is_none_or(|p| !p.current()) {
                self.pack = super::game::game_dir()
                    .and_then(|r| super::game::pack_path(&r))
                    .and_then(|p| Pack::open(&p));
            }
        }
        let pack = self.pack.as_ref()?;
        let parts: Vec<_> = key.split(':').collect();
        let base = "images/packed/common_ui/card";
        let path = match parts.as_slice() {
            ["art", color, id] => {
                let name = slug(id);
                let color = slug(color);
                for prefix in ["", "beta/"] {
                    for folder in [
                        color.as_str(),
                        "ironclad",
                        "silent",
                        "regent",
                        "necrobinder",
                        "defect",
                        "colorless",
                        "event",
                        "token",
                        "curse",
                        "status",
                        "quest",
                    ] {
                        if let Some(img) = pack.texture(&format!(
                            "images/packed/card_portraits/{folder}/{prefix}{name}.png"
                        )) {
                            return Some(img);
                        }
                    }
                }
                return None;
            }
            ["item", "RELIC", id] => format!("images/relics/{}.png", slug(id)),
            ["item", "POTION", id] => {
                let id = slug(id);
                return pack
                    .texture(&format!("images/potions/large/{id}.png"))
                    .or_else(|| pack.texture(&format!("images/potions/{id}.png")));
            }
            ["energy", "star"] => "images/packed/sprite_fonts/star_icon.png".into(),
            ["energy", id] => format!("images/packed/sprite_fonts/{}_energy_icon.png", slug(id)),
            ["intent", "buff"] => "images/packed/intents/intent_buff.png".into(),
            ["intent", "debuff"] => "images/packed/intents/intent_debuff.png".into(),
            ["intent", "debuffstrong"] | ["intent", "debuff_strong"] => {
                return pack
                    .texture("images/packed/intents/debuff/intent_megadebuff_00.png")
                    .or_else(|| pack.texture("images/packed/intents/intent_debuff.png"));
            }
            ["intent", "carddebuff"] | ["intent", "card_debuff"] => {
                "images/packed/intents/intent_card_debuff.png".into()
            }
            ["intent", "statuscard"] | ["intent", "status_card"] => {
                "images/packed/intents/intent_status_card.png".into()
            }
            ["intent", "defend"] => "images/packed/intents/intent_defend.png".into(),
            ["intent", "heal"] => "images/packed/intents/intent_heal.png".into(),
            ["intent", "summon"] => "images/packed/intents/intent_summon.png".into(),
            ["intent", "sleep"] => "images/packed/intents/intent_sleep.png".into(),
            ["intent", "stun"] => "images/packed/intents/intent_stun.png".into(),
            ["intent", "escape"] => "images/packed/intents/intent_escape.png".into(),
            ["intent", "deathblow"] | ["intent", "death_blow"] => {
                "images/packed/intents/intent_death_blow.png".into()
            }
            ["intent", "hidden"] => "images/packed/intents/intent_hidden.png".into(),
            ["intent", "unknown"] => "images/packed/intents/intent_unknown.png".into(),
            ["intent", level] => format!(
                "images/packed/intents/attack/intent_attack_{}.png",
                level.parse::<u8>().ok()?.clamp(1, 5)
            ),
            ["power", id] => {
                let s = slug(id);
                let with_suffix = if s.ends_with("_power") {
                    s.clone()
                } else {
                    format!("{s}_power")
                };
                return pack
                    .atlas_region(&format!(
                        "images/atlases/power_atlas.sprites/{with_suffix}.tres"
                    ))
                    .or_else(|| {
                        pack.atlas_region(&format!("images/atlases/power_atlas.sprites/{s}.tres"))
                    });
            }
            ["ui", "heart"] => {
                return pack
                    .atlas_region("images/atlases/ui_atlas.sprites/top_bar/top_bar_heart.tres");
            }
            ["ui", "block"] => "images/ui/combat/block.png".into(),
            ["ui", "deck"] => {
                return pack
                    .atlas_region("images/atlases/ui_atlas.sprites/top_bar/top_bar_deck.tres");
            }
            ["ui", "gold"] => "images/packed/sprite_fonts/gold_icon.png".into(),
            ["ui", "potion"] => "images/packed/sprite_fonts/potion_icon.png".into(),
            ["ui", "card"] => "images/packed/sprite_fonts/card_icon.png".into(),
            ["ui", "quill"] => {
                return pack.atlas_region("images/atlases/ui_atlas.sprites/cursor_quill.tres");
            }
            ["ui", "reticle"] => "images/ui/combat/combat_reticle.png".into(),
            ["enchant", id] => format!("images/enchantments/{}.png", slug(id)),
            ["emblem", id] => format!("images/ui/top_panel/character_icon_{}.png", slug(id)),
            ["ascension"] => "images/packed/common_ui/top_bar/top_bar_ascension.png".into(),
            ["layer", id] => {
                let fields: Vec<_> = id.split('_').collect();
                let (path, material) = match fields.as_slice() {
                    ["frame", "quest"] => (format!("{base}/card_frame_quest_s.png"), None),
                    ["frame", kind, color] => {
                        let color = match *color {
                            "ironclad" => "red",
                            "silent" => "green",
                            "defect" => "blue",
                            "necrobinder" => "pink",
                            "regent" => "orange",
                            "fool" => "yellow",
                            _ => "colorless",
                        };
                        (
                            format!("{base}/card_frame_{}_s.png", slug(kind)),
                            Some(format!(
                                "materials/cards/frames/card_frame_{color}_mat.tres"
                            )),
                        )
                    }
                    ["border", kind, rarity] => (
                        format!("{base}/card_portrait_border_{}_s.png", slug(kind)),
                        Some(format!(
                            "materials/cards/banners/card_banner_{}_mat.tres",
                            slug(rarity)
                        )),
                    ),
                    ["banner", "ancient"] => (format!("{base}/ancient_banner.png"), None),
                    ["banner", rarity] => (
                        format!("{base}/card_banner.png"),
                        Some(format!(
                            "materials/cards/banners/card_banner_{}_mat.tres",
                            slug(rarity)
                        )),
                    ),
                    ["type", "plaque", rarity] => (
                        "images/ui/cards/card_portrait_border_plaque2.png".into(),
                        Some(format!(
                            "materials/cards/banners/card_banner_{}_mat.tres",
                            slug(rarity)
                        )),
                    ),
                    ["cost", "star"] => ("images/ui/combat/energy_star.png".into(), None),
                    ["cost", color] => (format!("{base}/energy_{}.png", slug(color)), None),
                    ["enchantment", "badge"] => (format!("{base}/card_enchant_s.png"), None),
                    _ => return None,
                };
                let mut img = pack.texture(&path)?;
                if let Some(params) = material.and_then(|p| pack.material(&p)) {
                    tint(&mut img, params);
                }
                return Some(img);
            }
            _ => return None,
        };
        pack.texture(&path)
    }
}
