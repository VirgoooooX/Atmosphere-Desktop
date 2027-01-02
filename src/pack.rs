use serde::Deserialize;
use std::{io::Cursor, path::PathBuf, sync::Arc, time::SystemTime};
pub const SYSTEM: &str = "@system";
#[cfg(test)]
pub static BUILTIN: &[u8] = include_bytes!("../assets/scenes/mountain.atmos");
#[cfg(test)]
pub static LIGHTHOUSE: &[u8] = include_bytes!("../assets/scenes/lighthouse-coast.atmos");
#[cfg(test)]
pub static ALPINE_MEADOW: &[u8] = include_bytes!("../assets/scenes/alpine-meadow.atmos");

#[cfg(test)]
pub struct BuiltinScene {
    pub id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub bytes: &'static [u8],
}
#[cfg(test)]
pub static BUILTINS: [BuiltinScene; 1] = [BuiltinScene {
    id: "mountain",
    name: "山谷林海",
    version: 5,
    bytes: BUILTIN,
}];
pub fn same_scene(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Default geographic location binding for official scenes whose manifest
/// does not already declare a `location` field.
pub fn default_location(id: &str) -> Option<crate::weather::City> {
    let key = id;
    let (name, latitude, longitude) = if key.eq_ignore_ascii_case("mountain") {
        ("吉林长白山二道白河镇", 42.400, 128.110)
    } else if key.eq_ignore_ascii_case("alpine-meadow") {
        ("新疆伊犁那拉提镇", 43.255, 84.006)
    } else if key.eq_ignore_ascii_case("lighthouse-coast") {
        ("山东威海荣成成山头", 37.396, 122.707)
    } else if key.eq_ignore_ascii_case("forbidden-city-corner-tower") {
        ("北京市东城区", 39.920, 116.397)
    } else {
        return None;
    };
    Some(crate::weather::City {
        name: name.to_owned(),
        latitude,
        longitude,
        timezone: "Asia/Shanghai".to_owned(),
    })
}
#[test]
fn custom_single_image_and_default_locations_work() {
    // 1. Default locations for all 4 official scenes must be valid.
    for id in [
        "mountain",
        "alpine-meadow",
        "lighthouse-coast",
        "forbidden-city-corner-tower",
    ] {
        let loc = default_location(id).expect(id);
        assert!(valid_location(&loc), "invalid default location for {id}");
    }
    assert!(default_location("custom-12345678").is_none());

    // 2. Build a valid 64x64 24-bit BMP in memory and package as format 7 .atmos.
    let (w, h) = (64u32, 64u32);
    let row_bytes = w * 3;
    let pixel_bytes = row_bytes * h;
    let file_size = 54 + pixel_bytes;
    let mut bmp = vec![0u8; file_size as usize];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&file_size.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    bmp[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    for chunk in bmp[54..].chunks_exact_mut(3) {
        chunk.copy_from_slice(&[0x33, 0x66, 0x99]); // BGR
    }

    let atmos = build_custom_single_image("custom-testbmp1", "测试单图", &bmp).unwrap();
    let (m, parts) = parse(&atmos).unwrap();
    assert_eq!(m.format, CUSTOM_SINGLE_FORMAT);
    assert_eq!(m.id, "custom-testbmp1");
    assert_eq!(m.name, "测试单图");
    assert!(!parts[0].is_empty());
    let (dw, dh, rgba) = decode_for_format(m.format, parts[0], false).unwrap();
    assert_eq!((dw, dh), (64, 64));
    assert_eq!(rgba.len(), 64 * 64 * 4);
    assert_eq!(&rgba[..4], &[0x99, 0x66, 0x33, 0xFF]);
}

#[test]
fn builtin_catalog_integrity() {
    assert!(same_scene("MOUNTAIN", "mountain"));
    assert!(!same_scene("mountain", ""));
    assert!(!same_scene(SYSTEM, "mountain"));
    assert!(default_location(SYSTEM).is_none());
    for entry in &BUILTINS {
        let (m, layers) = parse(entry.bytes).unwrap();
        assert_eq!(
            (m.id.as_str(), m.name.as_str(), m.version),
            (entry.id, entry.name, entry.version)
        );
        assert!(matches!(
            (entry.id, m.format),
            ("mountain", 3) | ("lighthouse-coast", 5) | ("alpine-meadow", 5)
        ));
        if m.format == 5 {
            let maps = depth_attachments(entry.bytes, &m);
            assert!(maps.iter().all(Option::is_some));
            let parsed: Vec<_> = maps
                .iter()
                .map(|entry| {
                    let (raw, crc) = entry.unwrap();
                    crate::depth::DepthMap::parse(raw, crc).unwrap()
                })
                .collect();
            for map in &parsed {
                assert_eq!((map.width, map.height), (960, 540));
                assert!(map.same_calibration(&parsed[0]));
            }
            assert_eq!(
                parsed[0].codes.iter().filter(|&&q| q < 65535).count(),
                if entry.id == "lighthouse-coast" {
                    262933
                } else {
                    432544
                }
            );
        } else {
            assert!(depth_attachment(entry.bytes, &m).is_none());
        }
        if m.format >= 3 {
            for (i, b) in layers.into_iter().enumerate() {
                if i == ATLAS || i >= 22 {
                    assert!(b.is_empty());
                    continue;
                }
                assert!(!b.is_empty(), "embedded layer {i}");
                let mask = [FIELD, SKY, SNOW_SKY].contains(&i);
                let (w, h, _) = decode(b, mask).unwrap();
                assert_eq!((w, h), (3840, 2160));
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub id: String,
    pub name: String,
    pub version: u32,
    pub exposure: f32,
    layers: Vec<String>,
    #[serde(default)]
    masks: Vec<String>,
    lengths: Vec<usize>,
    // Preserve old strict schemas. Format 4 deliberately accepts malformed optional
    // metadata as opaque JSON; valid image layers must remain usable without depth.
    #[serde(default, deserialize_with = "optional_depth")]
    depth: Option<serde_json::Value>,
    // Format 6 is the only version allowed to declare weather metadata or a
    // second independently complete, measured frozen-state visual package.
    #[serde(default, deserialize_with = "optional_location")]
    pub location: Option<crate::weather::City>,
    #[serde(default, deserialize_with = "optional_frozen")]
    frozen: Option<FrozenDescriptor>,
    #[serde(default)]
    pub seasons: Option<Seasons>,
    #[serde(default)]
    pub effects: Option<SceneEffects>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassDropsMode {
    #[default]
    Fullscreen,
    Mask,
    Off,
}
fn default_true() -> bool {
    true
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneEffects {
    #[serde(default)]
    pub glass_drops: GlassDropsMode,
    #[serde(default = "default_true")]
    pub petals: bool,
    #[serde(default = "default_true")]
    pub leaves: bool,
    #[serde(default = "default_true")]
    pub fireflies: bool,
    #[serde(default = "default_true")]
    pub dust: bool,
    #[serde(default = "default_true")]
    pub fog: bool,
    #[serde(default = "default_true")]
    pub cloud_shadows: bool,
    #[serde(default = "default_true")]
    pub lightning: bool,
}
impl Default for SceneEffects {
    fn default() -> Self {
        Self {
            glass_drops: GlassDropsMode::Fullscreen,
            petals: true,
            leaves: true,
            fireflies: true,
            dust: true,
            fog: true,
            cloud_shadows: true,
            lightning: true,
        }
    }
}
impl SceneEffects {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeasonMode {
    #[default]
    Blend,
    Discrete,
}
fn default_schedule() -> [u32; 4] {
    [301, 601, 901, 1201]
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Seasons {
    pub mode: SeasonMode,
    pub schedule: [u32; 4],
}
impl<'de> serde::Deserialize<'de> for Seasons {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            #[serde(default)]
            mode: SeasonMode,
            #[serde(default)]
            schedule: Option<[u32; 4]>,
        }
        let wire = Wire::deserialize(d)?;
        if wire.mode == SeasonMode::Blend && wire.schedule.is_some() {
            return Err(serde::de::Error::custom("schedule requires discrete mode"));
        }
        let result = Self {
            mode: wire.mode,
            schedule: wire.schedule.unwrap_or_else(default_schedule),
        };
        if !result.valid() {
            return Err(serde::de::Error::custom("invalid season schedule"));
        }
        Ok(result)
    }
}
impl Seasons {
    fn valid(&self) -> bool {
        self.schedule.windows(2).all(|p| p[0] < p[1])
            && self
                .schedule
                .iter()
                .all(|&d| chrono::NaiveDate::from_ymd_opt(2025, d / 100, d % 100).is_some())
            && (self.mode == SeasonMode::Discrete || self.schedule == default_schedule())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrozenDescriptor {
    length: usize,
    crc32: u32,
    policy: crate::freeze::Policy,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Location {
    name: String,
    latitude: f64,
    longitude: f64,
    timezone: String,
}
fn optional_location<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::weather::City>, D::Error> {
    let c = Location::deserialize(d)?;
    Ok(Some(crate::weather::City {
        name: c.name,
        latitude: c.latitude,
        longitude: c.longitude,
        timezone: c.timezone,
    }))
}
fn optional_frozen<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<FrozenDescriptor>, D::Error> {
    FrozenDescriptor::deserialize(d).map(Some)
}
impl Manifest {
    pub fn slot_mask(&self) -> u32 {
        self.layers
            .iter()
            .chain(self.masks.iter())
            .filter_map(|n| slot_name(n))
            .fold(0, |a, i| a | (1 << i))
    }
    pub fn is_legacy_single(&self) -> bool {
        self.format == 7
            && self.layers == ["clear"]
            && self.masks.is_empty()
            && self.depth.is_none()
            && self.frozen.is_none()
            && self.location.is_none()
            && self.seasons.is_none()
            && self.effects.is_none()
    }
    pub fn resolved_effects(&self) -> SceneEffects {
        self.effects.unwrap_or_default()
    }
    pub fn editable_custom(&self) -> bool {
        self.format == 7
            && self.depth.is_none()
            && self.frozen.is_none()
            && self.location.is_none()
            && self.exposure == 1.0
    }
    #[cfg(test)]
    pub fn has_frozen(&self) -> bool {
        self.frozen.is_some()
    }
    pub fn freeze_policy(&self) -> Option<crate::freeze::Policy> {
        self.frozen.as_ref().map(|f| f.policy.clone())
    }
    pub(crate) fn layer_span(&self, target_idx: usize) -> Option<(usize, usize)> {
        if self.lengths.is_empty() {
            return None;
        }
        let idx = if self.format == 7 {
            self.layers
                .iter()
                .chain(self.masks.iter())
                .position(|n| slot_name(n) == Some(target_idx))?
        } else if target_idx < self.lengths.len() {
            target_idx
        } else {
            0
        };
        let offset = self
            .lengths
            .iter()
            .take(idx)
            .try_fold(0usize, |a, &b| a.checked_add(b))?;
        let len = *self.lengths.get(idx)?;
        Some((offset, len))
    }
}
/// A scene declares a precise provider request point and an IANA-style timezone,
/// never a query string or geocoding result assumed to be a particular city.
pub fn valid_location(c: &crate::weather::City) -> bool {
    let tz = &c.timezone;
    let valid_tz = tz == "UTC"
        || tz == "GMT"
        || (tz.len() <= 80
            && tz.contains('/')
            && tz.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'+')
            }));
    !c.name.trim().is_empty()
        && c.name.len() <= 160
        && !c.name.contains(char::is_control)
        && c.latitude.is_finite()
        && (-90.0..=90.0).contains(&c.latitude)
        && c.longitude.is_finite()
        && (-180.0..=180.0).contains(&c.longitude)
        && valid_tz
}

fn optional_depth<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(d).map(Some)
}
pub const FIELD: usize = 7;
pub const SKY: usize = 8;
pub const ATLAS: usize = 9;
pub const RICH_START: usize = 10;
pub const SNOW_SKY: usize = 21;
pub const WEATHER: usize = 26;
pub const GLASS: usize = 27;
pub fn is_alpha_mask(i: usize) -> bool {
    matches!(i, SKY | SNOW_SKY | WEATHER | GLASS)
}
pub fn is_color_layer(i: usize) -> bool {
    !matches!(i, FIELD | SKY | SNOW_SKY | WEATHER | GLASS | ATLAS)
}
pub const PARTS: usize = 28;
pub const SLOT_NAMES: [&str; PARTS] = [
    "clear",
    "spring",
    "autumn",
    "winter",
    "snow",
    "mist",
    "night",
    "snowfield",
    "sky",
    "atlas",
    "snow-thin",
    "snow-medium",
    "snow-overcast",
    "snow-night",
    "snow-thin-overcast",
    "snow-medium-overcast",
    "snow-thin-night",
    "snow-medium-night",
    "overcast",
    "winter-overcast",
    "winter-night",
    "snow-sky",
    "spring-overcast",
    "spring-night",
    "autumn-overcast",
    "autumn-night",
    "weather",
    "glass",
];
pub fn slot_name(name: &str) -> Option<usize> {
    SLOT_NAMES.iter().position(|n| *n == name)
}
fn valid_v7_slots(m: &Manifest) -> bool {
    let has = |i| m.slot_mask() & (1u32 << i) != 0;
    if !has(0)
        || !m
            .layers
            .iter()
            .all(|n| slot_name(n).is_some_and(is_color_layer))
        || !m
            .masks
            .iter()
            .all(|n| slot_name(n).is_some_and(is_alpha_mask))
    {
        return false;
    }
    if m.effects
        .is_some_and(|e| e.glass_drops == GlassDropsMode::Mask && !has(GLASS) && !has(WEATHER))
    {
        return false;
    }
    for (base, extra) in [
        (1, &[22, 23][..]),
        (2, &[24, 25]),
        (3, &[19, 20]),
        (4, &[12, 13]),
        (10, &[14, 16]),
        (11, &[15, 17]),
    ] {
        if !has(base) && extra.iter().any(|&i| has(i)) {
            return false;
        }
    }
    !has(SNOW_SKY) || (has(SKY) && [4, 10, 11].iter().any(|&i| has(i)))
}
pub const CUSTOM_SINGLE_FORMAT: u32 = 7;
const MAX_DEPTH_BLOB: usize = 96 + 3 * 3840 * 2160;
pub const RICH_LAYERS: [&str; 11] = [
    "snow-thin",
    "snow-medium",
    "snow-overcast",
    "snow-night",
    "snow-thin-overcast",
    "snow-medium-overcast",
    "snow-thin-night",
    "snow-medium-night",
    "overcast",
    "winter-overcast",
    "winter-night",
];
pub fn parse(bytes: &[u8]) -> Result<(Manifest, [&[u8]; PARTS]), String> {
    parse_inner(bytes, true)
}
fn parse_inner(bytes: &[u8], allow_extended: bool) -> Result<(Manifest, [&[u8]; PARTS]), String> {
    let bad = "场景格式、尺寸或校验值无效";
    if !(10..=64 * 1024 * 1024).contains(&bytes.len())
        || crc32fast::hash(&bytes[4..]).to_le_bytes() != bytes[..4]
    {
        return Err(bad.into());
    }
    let end = bytes
        .iter()
        .take(4096)
        .enumerate()
        .skip(4)
        .find(|(_, b)| **b == 10)
        .ok_or(bad)?
        .0;
    let m: Manifest = serde_json::from_slice(&bytes[4..end]).map_err(|_| bad)?;
    let is_custom = m.format == CUSTOM_SINGLE_FORMAT;
    if !matches!(m.format, 1..=7)
        || (!allow_extended && m.format != 5)
        || (!matches!(m.format, 6 | 7) && (m.location.is_some() || m.frozen.is_some()))
        || (m.format == 6 && m.location.is_none() && m.frozen.is_none())
        || m.location.as_ref().is_some_and(|c| !valid_location(c))
        || m.frozen.as_ref().is_some_and(|f| {
            !f.policy.valid() || f.policy.freeze_hours < 24 || f.policy.thaw_hours < 24
        })
        || (m.format < 4 && m.depth.is_some())
        || (!is_custom && (m.seasons.is_some() || m.effects.is_some()))
        || m.seasons.is_some_and(|s| !s.valid())
        || m.version == 0
        || m.id.is_empty()
        || m.id.len() > 48
        || !m.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == 45)
        || m.name.trim().is_empty()
        || m.name.len() > 100
        || m.name.contains(char::is_control)
        || !(0.5..=1.5).contains(&m.exposure)
        || (!is_custom
            && !m.layers.iter().take(7).eq([
                "clear", "spring", "autumn", "winter", "snow", "mist", "night",
            ]))
        || m.lengths.len() != m.layers.len() + m.masks.len()
    {
        return Err(bad.into());
    }
    match m.format {
        1 if m.layers.len() == 8 && m.layers[7] == "snowfield" && m.masks.is_empty() => (),
        2 if m.layers.len() == 7 => (),
        3 | 4 | 5 | 6
            if m.layers.len() == 7 + RICH_LAYERS.len()
                && m.layers.iter().skip(7).map(String::as_str).eq(RICH_LAYERS)
                && m.masks.len() == 3
                && ["snowfield", "sky", "snow-sky"]
                    .iter()
                    .all(|x| m.masks.iter().any(|y| y == *x)) => {}
        CUSTOM_SINGLE_FORMAT if valid_v7_slots(&m) => {}
        _ => return Err(bad.into()),
    }
    let mut rest = &bytes[end + 1..];
    let mut parts = [&[][..]; PARTS];
    for (i, &len) in m.lengths.iter().enumerate() {
        let slot = if is_custom {
            slot_name(if i < m.layers.len() {
                &m.layers[i]
            } else {
                &m.masks[i - m.layers.len()]
            })
            .ok_or(bad)?
        } else if i < m.layers.len() {
            if m.format >= 3 && i >= 7 {
                RICH_START + i - 7
            } else {
                i
            }
        } else {
            match m.masks[i - m.layers.len()].as_str() {
                "sky" => SKY,
                "snowfield" => FIELD,
                "snow-sky" if m.format >= 3 => SNOW_SKY,
                _ => return Err(bad.into()),
            }
        };
        if len == 0 || !parts[slot].is_empty() {
            return Err(bad.into());
        }
        (parts[slot], rest) = rest.split_at_checked(len).ok_or(bad)?;
    }
    // Per-anchor bounds are checked below; format5 still has the strict overall 64MiB cap.
    if (m.format < 4 && !rest.is_empty()) || (m.format == 4 && rest.len() > MAX_DEPTH_BLOB) {
        return Err(bad.into());
    }
    if is_custom {
        let primary_dims = custom_header_dimensions(parts[0]).ok_or(bad)?;
        if !m.is_legacy_single() {
            if primary_dims.0 > 3840 || primary_dims.1 > 2160 {
                return Err(bad.into());
            }
            for data in parts.iter().filter(|data| !data.is_empty()) {
                let d = image_webp::WebPDecoder::new(Cursor::new(*data)).map_err(|_| bad)?;
                if d.is_animated() || d.dimensions() != primary_dims || orientation(data) != 1 {
                    return Err(bad.into());
                }
            }
        }
        if m.depth.is_none() && m.frozen.is_none() && !rest.is_empty() {
            return Err(bad.into());
        }
        if m.depth.is_some() {
            let maps = depth_attachments(bytes, &m);
            let descriptors = m
                .depth
                .as_ref()
                .and_then(|d| d.get("anchors"))
                .and_then(|a| a.as_array())
                .ok_or(bad)?;
            if maps[0].is_none() || maps.iter().flatten().count() != descriptors.len() {
                return Err(bad.into());
            }
            let mut reference = None;
            for (i, item) in maps.iter().enumerate() {
                if let Some((blob, crc)) = item {
                    if parts[[0, 10, 11, 4][i]].is_empty() {
                        return Err(bad.into());
                    }
                    let map = crate::depth::DepthMap::parse(blob, *crc).map_err(|_| bad)?;
                    // v7 depth calibration must describe the same aspect. Do
                    // not map a 16:9 survey onto an arbitrary crop/photo.
                    if u64::from(map.width) * u64::from(primary_dims.1)
                        != u64::from(map.height) * u64::from(primary_dims.0)
                    {
                        return Err(bad.into());
                    }
                    if reference.as_ref().is_some_and(|r| !map.same_calibration(r)) {
                        return Err(bad.into());
                    }
                    if reference.is_none() {
                        reference = Some(map)
                    }
                }
            }
        }
        if m.frozen.is_some() {
            if m.slot_mask() & ((1 << 22) | (1 << 23) | (1 << 24) | (1 << 25)) != 0
                || parts[3].is_empty()
                || m.depth.is_none()
            {
                return Err(bad.into());
            }
            validate_extended(bytes, &m, &parts, rest).ok_or(bad)?;
        }
    }
    if m.format == 6 {
        // Unlike optional legacy depth, an advertised state may not be partly
        // valid. No recursive packages, no trailing unbound bytes, no silently
        // dropping a broken frozen attachment or its geometry.
        validate_extended(bytes, &m, &parts, rest).ok_or(bad)?;
    }
    Ok((m, parts))
}

fn primary_end(bytes: &[u8], m: &Manifest) -> Option<usize> {
    if matches!(m.format, 6 | 7) {
        bytes
            .len()
            .checked_sub(m.frozen.as_ref().map_or(0, |f| f.length))
    } else {
        Some(bytes.len())
    }
}
/// Access the already validated distinct format5 frozen payload. Caller passes
/// the Manifest from successful parse(bytes), never untrusted header metadata.
pub fn frozen_package<'a>(bytes: &'a [u8], m: &Manifest) -> Option<&'a [u8]> {
    if !matches!(m.format, 6 | 7) {
        return None;
    }
    let f = m.frozen.as_ref()?;
    let nested = bytes.get(primary_end(bytes, m)?..)?;
    if nested.len() < 10 || crc32fast::hash(nested) != f.crc32 {
        return None;
    }
    Some(nested)
}

fn validate_extended(
    bytes: &[u8],
    m: &Manifest,
    parts: &[&[u8]; PARTS],
    rest: &[u8],
) -> Option<()> {
    // WebP headers must correspond to runtime-supported dimensions. Actual
    // pixels are decoded by the bounded scene worker, not all at import/header read.
    let image_headers_ok = |layers: &[&[u8]; PARTS]| {
        layers.iter().enumerate().all(|(i, b)| {
            i == ATLAS
                || i >= 22
                || (m.format == 7 && i == FIELD && b.is_empty())
                || image_webp::WebPDecoder::new(Cursor::new(*b))
                    .ok()
                    .is_some_and(|d| {
                        let dims = d.dimensions();
                        !d.is_animated()
                            && (dims == (3840, 2160) || (i == FIELD && dims == (640, 360)))
                    })
        })
    };
    if !image_headers_ok(parts) {
        return None;
    }
    let primary_maps = depth_attachments(bytes, m);
    let Some(_) = m.frozen else {
        return if m.depth.is_none() && rest.is_empty()
            || m.depth.is_some() && primary_maps.iter().flatten().count() > 0
        {
            Some(())
        } else {
            None
        };
    };
    let nested = frozen_package(bytes, m)?;
    if nested.len() > rest.len() {
        return None;
    }
    let (inner, inner_parts) = parse_inner(nested, false).ok()?;
    if inner.id != m.id || inner.name != m.name || inner.version != m.version
        || inner.exposure != m.exposure || !image_headers_ok(&inner_parts)
        // Authored non-winter frames are carried verbatim, not regenerated.
        // Rendering this alternate is a winter-only atomic selection.
        || [0, 1, 2, 5, 6, RICH_START + 8].iter().any(|&i| parts[i] != inner_parts[i])
    {
        return None;
    }
    let frozen_maps = depth_attachments(nested, &inner);
    let mut reference = None;
    for (liquid, solid) in primary_maps.into_iter().zip(frozen_maps) {
        let (raw_l, crc_l) = liquid?;
        let (raw_s, crc_s) = solid?;
        let l = crate::depth::DepthMap::parse(raw_l, crc_l).ok()?;
        let s = crate::depth::DepthMap::parse(raw_s, crc_s).ok()?;
        if !s.same_calibration(&l)
            || reference.as_ref().is_some_and(|r| !s.same_calibration(r))
            // At least some true projected liquid water becomes solid ground.
            // Other unrelated water surfaces may legitimately remain liquid.
            || !l.semantic.iter().zip(&s.semantic)
                .any(|(&liquid, &solid)| liquid == crate::depth::WATER && solid == crate::depth::GROUND)
        {
            return None;
        }
        if reference.is_none() {
            reference = Some(l);
        }
    }
    Some(())
}

/// Returns a strictly described optional raw attachment, and a CRC over the exact
/// ordered image/mask bytes (not the manifest or outer CRC). Caller must use the
/// Manifest from successful parse(bytes). The underlying ATDP parser validates all
/// dimensions, calibration, payload CRC and this image-geometry binding before use.
/// Invalid optional metadata/bytes never break the already-validated image scene.
pub fn depth_attachment<'a>(bytes: &'a [u8], m: &Manifest) -> Option<(&'a [u8], u32)> {
    if m.format != 4 {
        return None;
    }
    let obj = m.depth.as_ref()?.as_object()?;
    if obj.len() != 3
        || obj.get("encoding")?.as_str()? != "ATDP1"
        || obj.get("geometry")?.as_str()? != "clear-no-snow"
    {
        return None;
    }
    let len = usize::try_from(obj.get("length")?.as_u64()?).ok()?;
    if !(96..=MAX_DEPTH_BLOB).contains(&len) {
        return None;
    }
    let start = bytes
        .iter()
        .take(4096)
        .enumerate()
        .skip(4)
        .find(|(_, b)| **b == 10)?
        .0
        + 1;
    let image_len = m
        .lengths
        .iter()
        .try_fold(0usize, |acc, &n| acc.checked_add(n))?;
    let end = start.checked_add(image_len)?;
    let image_data = bytes.get(start..end)?;
    let attachment = bytes.get(end..)?;
    if attachment.len() != len {
        return None;
    }
    Some((attachment, crc32fast::hash(image_data)))
}
/// Format4 compatibility: one clear map. Format5: strict ordered descriptor table,
/// each ATDP1 blob independently CRC-bound to its snow anchor and shared ordered
/// image/mask payload. Malformed lengths invalidate all offsets; an individual
/// bad blob CRC invalidates only its own anchor. Missing anchors remain None.
pub fn depth_attachments<'a>(bytes: &'a [u8], m: &Manifest) -> [Option<(&'a [u8], u32)>; 4] {
    if m.format == 4 {
        return [depth_attachment(bytes, m), None, None, None];
    }
    fn parse_many<'a>(bytes: &'a [u8], m: &Manifest) -> Option<[Option<(&'a [u8], u32)>; 4]> {
        if !matches!(m.format, 5 | 6 | 7) {
            return None;
        }
        let obj = m.depth.as_ref()?.as_object()?;
        if obj.len() != 2 || obj.get("encoding")?.as_str()? != "ATDP1-Anchors" {
            return None;
        }
        let desc = obj.get("anchors")?.as_array()?;
        if desc.is_empty() || desc.len() > 4 {
            return None;
        }
        let start = bytes
            .iter()
            .take(4096)
            .enumerate()
            .skip(4)
            .find(|(_, b)| **b == 10)?
            .0
            + 1;
        let image_len = m
            .lengths
            .iter()
            .try_fold(0usize, |a, &n| a.checked_add(n))?;
        let end = start.checked_add(image_len)?;
        let crc = crc32fast::hash(bytes.get(start..end)?);
        let mut rest = bytes.get(end..primary_end(bytes, m)?)?;
        let mut prev = None;
        let mut out = [None; 4];
        for entry in desc {
            let d = entry.as_object()?;
            if d.len() != 3 {
                return None;
            }
            let snow = u8::try_from(d.get("snow")?.as_u64()?).ok()?;
            let index = match snow {
                0 => 0,
                25 => 1,
                50 => 2,
                100 => 3,
                _ => return None,
            };
            if prev.is_some_and(|i| i >= index) {
                return None;
            }
            prev = Some(index);
            let len = usize::try_from(d.get("length")?.as_u64()?).ok()?;
            if !(96..=MAX_DEPTH_BLOB).contains(&len) {
                return None;
            }
            let anchor_crc = u32::try_from(d.get("crc32")?.as_u64()?).ok()?;
            let (blob, tail) = rest.split_at_checked(len)?;
            rest = tail;
            let mut bound = crc32fast::Hasher::new();
            bound.update(&[snow]);
            bound.update(blob);
            if bound.finalize() == anchor_crc {
                out[index] = Some((blob, crc));
            }
        }
        if !rest.is_empty() {
            return None;
        }
        Some(out)
    }
    parse_many(bytes, m).unwrap_or([None; 4])
}

/// Weights exactly match scene.hlsl authoredSnow(), independent of weather kind.
/// Format4 must retain the old clear-only policy (no true depth when snow >0).
pub fn depth_anchor_mix(amount: f32, multi: bool) -> Option<(usize, usize, f32)> {
    if !amount.is_finite() {
        return None;
    }
    let a = amount.clamp(0., 1.);
    if a == 0. {
        return Some((0, 0, 0.));
    }
    if !multi {
        return None;
    }
    if a == 0.25 {
        return Some((1, 1, 0.));
    }
    if a == 0.5 {
        return Some((2, 2, 0.));
    }
    if a == 1. {
        return Some((3, 3, 0.));
    }
    if a < 0.25 {
        Some((0, 1, a / 0.25))
    } else if a < 0.5 {
        Some((1, 2, (a - 0.25) / 0.25))
    } else {
        Some((2, 3, (a - 0.5) / 0.5))
    }
}
/// Return a primary actual support and optional secondary evidence. Both
/// visible anchors are required for an interior blend; no contact if either is
/// missing. At a negligible residual weight use the dominant endpoint alone.
pub fn depth_contact_pair(
    a: usize,
    b: usize,
    mix: f32,
    has_a: bool,
    has_b: bool,
) -> (Option<usize>, Option<usize>) {
    if has_a && mix <= 0.000001 {
        (Some(a), None)
    } else if has_b && mix >= 1. - 0.000001 {
        (Some(b), None)
    } else if has_a && has_b && a != b {
        if mix <= 0.5 {
            (Some(a), Some(b))
        } else {
            (Some(b), Some(a))
        }
    } else {
        (None, None)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ByteSlice {
    pub offset: u64,
    pub len: usize,
}

#[derive(Clone)]
pub enum BackingData {
    Static(&'static [u8]),
    File {
        path: PathBuf,
        len: u64,
        modified: Option<SystemTime>,
    },
    Owned(Arc<[u8]>),
}

/// Compact (< 1 KiB) byte-range index into an `.atmos` scene package.
/// Allows on-demand disk seeking for individual WebP layers and depth blobs
/// without keeping the entire 30-50 MiB `.atmos` file resident in RAM.
#[derive(Clone)]
pub struct SceneBacking {
    pub data: BackingData,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub parts: [Option<ByteSlice>; PARTS],
    pub depths: [Option<(ByteSlice, u32)>; 4],
}

impl SceneBacking {
    pub fn build(
        outer: &[u8],
        selected: &[u8],
        m: &Manifest,
        layers: &[&[u8]; PARTS],
        data: BackingData,
    ) -> Self {
        let base = outer.as_ptr() as usize;
        let to_slice = |sub: &[u8]| -> Option<ByteSlice> {
            if sub.is_empty() {
                return None;
            }
            let ptr = sub.as_ptr() as usize;
            let offset = ptr.checked_sub(base)?;
            if offset.checked_add(sub.len())? > outer.len() {
                return None;
            }
            Some(ByteSlice {
                offset: offset as u64,
                len: sub.len(),
            })
        };
        let mut parts = [None; PARTS];
        for (i, sub) in layers.iter().enumerate() {
            if m.format >= 3 && i == FIELD {
                continue;
            }
            parts[i] = to_slice(sub);
        }
        let depths = depth_attachments(selected, m)
            .map(|entry| entry.and_then(|(blob, crc)| to_slice(blob).map(|slice| (slice, crc))));
        Self {
            data,
            format: m.format,
            width: if m.format == 7 {
                fit_custom_dimensions_from_bytes(layers[0]).0
            } else {
                3840
            },
            height: if m.format == 7 {
                fit_custom_dimensions_from_bytes(layers[0]).1
            } else {
                2160
            },
            parts,
            depths,
        }
    }

    pub fn available_layers(&self) -> u32 {
        let mut mask = 0u32;
        for (i, slot) in self.parts.iter().enumerate() {
            if slot.is_some() {
                mask |= 1u32 << i;
            }
        }
        mask
    }

    pub fn available_depths(&self) -> u8 {
        let mut mask = 0u8;
        for (i, slot) in self.depths.iter().enumerate() {
            if slot.is_some() {
                mask |= 1u8 << i;
            }
        }
        mask
    }

    fn read_slice(&self, slice: ByteSlice) -> std::io::Result<Vec<u8>> {
        use std::io::Error;
        let from_memory = |bytes: &[u8]| {
            let start = slice.offset as usize;
            let end = start
                .checked_add(slice.len)
                .ok_or_else(|| Error::other("场景索引偏移溢出"))?;
            bytes
                .get(start..end)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| Error::other("场景索引越界"))
        };
        match &self.data {
            BackingData::Static(bytes) => from_memory(bytes),
            BackingData::Owned(bytes) => from_memory(bytes),
            BackingData::File {
                path,
                len,
                modified,
            } => {
                use std::io::{Read, Seek, SeekFrom};
                let mut file = std::fs::File::open(path)?;
                let meta = file.metadata()?;
                if meta.len() != *len || meta.modified().ok() != *modified {
                    return Err(Error::other("场景文件已变化，需要重新加载"));
                }
                file.seek(SeekFrom::Start(slice.offset))?;
                let mut buf = vec![0u8; slice.len];
                file.read_exact(&mut buf)?;
                Ok(buf)
            }
        }
    }

    pub fn decode_layer(&self, index: usize) -> std::io::Result<Option<(u32, u32, Vec<u8>)>> {
        let Some(slice) = self.parts.get(index).copied().flatten() else {
            return Ok(None);
        };
        let raw = self.read_slice(slice)?;
        let (w, h, mut pixels) = decode_for_format(
            self.format,
            &raw,
            index == FIELD || (self.format == 7 && is_alpha_mask(index)),
        )
        .map_err(std::io::Error::other)?;
        crate::gpu::prepare_pixels(index, self.format, w, h, &mut pixels);
        Ok(Some((w, h, pixels)))
    }

    pub fn decode_depth(&self, anchor: usize) -> std::io::Result<Option<crate::depth::DepthMap>> {
        let Some((slice, crc)) = self.depths.get(anchor).copied().flatten() else {
            return Ok(None);
        };
        let raw = self.read_slice(slice)?;
        let mut map = crate::depth::DepthMap::parse(&raw, crc).map_err(std::io::Error::other)?;
        map.crop_centered = self.format == 7;
        if self.format == 7
            && let Some(mask_slice) = self.parts[WEATHER]
        {
            let mask_raw = self.read_slice(mask_slice)?;
            let (mw, mh, mp) =
                decode_for_format(7, &mask_raw, true).map_err(std::io::Error::other)?;
            map.apply_weather_mask(mw, mh, &mp, 4);
        }
        Ok(Some(map))
    }
}

// Old raw single-image packages remain byte-for-byte unchanged on disk.
// Composite any transparent source against the same fixed black preview
// backdrop, before resizing to avoid coloured transparency fringes.
fn composite_custom(mut p: Vec<u8>, mask: bool) -> Vec<u8> {
    for px in p.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if mask {
            let l = (77 * px[0] as u32 + 150 * px[1] as u32 + 29 * px[2] as u32 + 128) / 256;
            let c = ((l * a + 127) / 255) as u8;
            px.copy_from_slice(&[c, c, c, 255]);
        } else if a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
            px[3] = 255;
        }
    }
    p
}
pub fn decode_for_format(
    format: u32,
    data: &[u8],
    mask: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    if format == CUSTOM_SINGLE_FORMAT {
        if let Ok(mut d) = image_webp::WebPDecoder::new(Cursor::new(data)) {
            let (w, h) = d.dimensions();
            if !d.is_animated()
                && w > 0
                && h > 0
                && w <= 3840
                && h <= 2160
                && orientation(data) == 1
            {
                let transform = mask || d.has_alpha();
                let (w, h, p) = decode_webp_rgba(&mut d, w, h)?;
                return Ok((
                    w,
                    h,
                    if transform {
                        composite_custom(p, mask)
                    } else {
                        p
                    },
                ));
            }
        }
        let (w, h, p) = decode_custom_image(data, mask)?;
        let (w, h, p) = orient_rgba(w, h, p, orientation(data));
        let (tw, th) = fit_custom_dimensions(w, h);
        return Ok((
            tw,
            th,
            if (tw, th) == (w, h) {
                p
            } else {
                downscale_rgba_bilinear(&p, w, h, tw, th)
            },
        ));
    }
    decode(data, mask)
}

pub fn decode(data: &[u8], mask: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    if dec.is_animated()
        || (!mask && (w, h) != (3840, 2160))
        || (mask && (w, h) != (640, 360) && (w, h) != (3840, 2160))
    {
        return Err(format!("无效图层 {w}×{h}"));
    }
    decode_webp_rgba(&mut dec, w, h)
}

pub fn custom_image_dimensions(data: &[u8]) -> Result<(u32, u32), String> {
    let (w, h) = custom_header_dimensions(data).ok_or("不支持的图片或尺寸")?;
    Ok(if orientation(data) >= 5 {
        fit_custom_dimensions(h, w)
    } else {
        fit_custom_dimensions(w, h)
    })
}
fn fit_custom_dimensions_from_bytes(bytes: &[u8]) -> (u32, u32) {
    custom_header_dimensions(bytes)
        .map(|(w, h)| {
            if orientation(bytes) >= 5 {
                fit_custom_dimensions(h, w)
            } else {
                fit_custom_dimensions(w, h)
            }
        })
        .unwrap_or((3840, 2160))
}
fn custom_header_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if let Ok(d) = image_webp::WebPDecoder::new(Cursor::new(data)) {
        let (w, h) = d.dimensions();
        return (!d.is_animated() && w > 0 && h > 0 && w <= 12000 && h <= 12000).then_some((w, h));
    }
    if data.len() > 32 * 1024 * 1024
        || !(data.starts_with(b"BM")
            || data.starts_with(b"\xff\xd8")
            || data.starts_with(b"\x89PNG\r\n\x1a\n"))
    {
        return None;
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut pos = 8usize;
        while pos.checked_add(12).is_some_and(|p| p <= data.len()) {
            let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            if &data[pos + 4..pos + 8] == b"acTL" {
                return None;
            }
            pos = pos.checked_add(12)?.checked_add(len)?;
        }
    }
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| {
            let f: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = f.CreateStream().ok()?;
            stream.InitializeFromMemory(data).ok()?;
            let d = f
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                .ok()?;
            if d.GetFrameCount().ok()? != 1 {
                return None;
            }
            let frame = d.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            (w >= 64 && h >= 64 && w <= 12000 && h <= 12000).then_some((w, h))
        })();
        if hr.is_ok() {
            CoUninitialize()
        };
        result
    }
}
fn fit_before_orientation(w: u32, h: u32, o: u16) -> (u32, u32) {
    if o >= 5 {
        let (h, w) = fit_custom_dimensions(h, w);
        (w, h)
    } else {
        fit_custom_dimensions(w, h)
    }
}
fn fit_custom_dimensions(w: u32, h: u32) -> (u32, u32) {
    const MAX_W: f64 = 3840.0;
    const MAX_H: f64 = 2160.0;
    if w <= 3840 && h <= 2160 {
        return (w, h);
    }
    let scale = (MAX_W / w as f64).min(MAX_H / h as f64);
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}

pub fn downscale_rgba_bilinear(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let i00 = ((y0 * sw + x0) * 4) as usize;
            let i10 = ((y0 * sw + x1) * 4) as usize;
            let i01 = ((y1 * sw + x0) * 4) as usize;
            let i11 = ((y1 * sw + x1) * 4) as usize;
            let out = ((y * dw + x) * 4) as usize;
            for c in 0..4 {
                let top = src[i00 + c] as f32 * (1.0 - fx) + src[i10 + c] as f32 * fx;
                let bot = src[i01 + c] as f32 * (1.0 - fx) + src[i11 + c] as f32 * fx;
                dst[out + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    dst
}

fn decode_custom_image(data: &[u8], mask: bool) -> Result<(u32, u32, Vec<u8>), String> {
    if data.len() > 32 * 1024 * 1024 {
        return Err("图片文件不能超过 32 MB".into());
    }
    // WebP fast path via bundled decoder
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        let mut dec = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
        let (w, h) = dec.dimensions();
        if dec.is_animated() || w < 64 || h < 64 || w > 12000 || h > 12000 {
            return Err(format!("不支持的图片尺寸或动图 {w}×{h}"));
        }
        if u64::from(w) * u64::from(h) * 4 > 128 * 1024 * 1024 {
            return Err("图片像素预算过大，请先缩小".into());
        }
        // Straight-alpha interpolation would bleed hidden RGB into both
        // photo edges and mask coverage. Composite before the first resize.
        let rgba = composite_custom(decode_webp_rgba(&mut dec, w, h)?.2, mask);
        let (tw, th) = fit_before_orientation(w, h, orientation(data));
        if (tw, th) != (w, h) {
            return Ok((tw, th, downscale_rgba_bilinear(&rgba, w, h, tw, th)));
        }
        return Ok((w, h, rgba));
    }
    let (w, h, pixels) = decode_with_wic(data)?;
    Ok((w, h, composite_custom(pixels, mask)))
}

fn decode_with_wic(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    decode_wic(data, false)
}
pub fn desktop_image(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h, p) = decode_wic(data, true)?;
    Ok(orient_rgba(w, h, p, orientation(data)))
}
fn decode_wic(data: &[u8], desktop: bool) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::core::Interface;

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _guard = ComGuard(hr.is_ok());
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("无法初始化图像解码器：{e}"))?;
        let stream = factory
            .CreateStream()
            .map_err(|e| format!("创建图像流失败：{e}"))?;
        stream
            .InitializeFromMemory(data)
            .map_err(|e| format!("读取图像数据失败：{e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|_| "不支持或已损坏的图片格式（支持 JPG / PNG / WebP / BMP）".to_string())?;
        if decoder.GetFrameCount().map_err(|e| e.to_string())? != 1 {
            return Err("不支持多帧或动画图片".into());
        }
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("读取图像帧失败：{e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|e| format!("读取图像尺寸失败：{e}"))?;
        if desktop {
            if w == 0 || h == 0 || w > 32768 || h > 32768 || w as u64 * h as u64 > 64_000_000 {
                return Err("系统图片尺寸超出限制".into());
            }
        } else if w < 64 || h < 64 || w > 12000 || h > 12000 {
            return Err(format!(
                "图片尺寸需在 64×64 至 12000×12000 之间（当前 {w}×{h}）"
            ));
        }
        let (tw, th) = if desktop {
            (w, h)
        } else {
            fit_before_orientation(w, h, orientation(data))
        };
        let source: IWICBitmapSource = if (tw, th) != (w, h) {
            let scaler = factory
                .CreateBitmapScaler()
                .map_err(|e| format!("创建图像缩放器失败：{e}"))?;
            scaler
                .Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
                .map_err(|e| format!("缩放图像失败：{e}"))?;
            scaler.cast().map_err(|e| e.to_string())?
        } else {
            frame.cast().map_err(|e| e.to_string())?
        };
        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("创建像素格式转换器失败：{e}"))?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("转换图像格式失败：{e}"))?;
        let stride = tw.checked_mul(4).ok_or("图像尺寸溢出")?;
        let total = (stride as usize)
            .checked_mul(th as usize)
            .ok_or("图像缓冲区溢出")?;
        let mut pixels = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .map_err(|e| format!("读取像素数据失败：{e}"))?;
        Ok((tw, th, pixels))
    }
}

pub fn depth_anchor_mix_sparse(amount: f32, mask: u8) -> Option<(usize, usize, f32)> {
    if !amount.is_finite() {
        return None;
    }
    let values = [0., 0.25, 0.5, 1.];
    let a = amount.clamp(0., 1.);
    let mut prev = 0;
    for j in 1..4 {
        if mask & (1 << j) == 0 {
            continue;
        }
        if a <= values[j] {
            if a == values[j] {
                return Some((j, j, 0.));
            }
            if a == values[prev] {
                return Some((prev, prev, 0.));
            }
            return Some((prev, j, (a - values[prev]) / (values[j] - values[prev])));
        }
        prev = j;
    }
    Some((prev, prev, 0.))
}

/// TIFF orientation from an EXIF payload. Every read is bounded and malformed
/// metadata never authorizes an allocation or invalid transform.
fn tiff_orientation(t: &[u8]) -> Option<u16> {
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16at = |o: usize| {
        let b: [u8; 2] = t.get(o..o.checked_add(2)?)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32at = |o: usize| {
        let b: [u8; 4] = t.get(o..o.checked_add(4)?)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16at(2)? != 42 {
        return None;
    }
    let offset = u32at(4)? as usize;
    let count = u16at(offset)? as usize;
    for i in 0..count {
        let o = offset.checked_add(2 + i * 12)?;
        if u16at(o)? == 0x112 && u16at(o + 2)? == 3 && u32at(o + 4)? == 1 {
            let v = u16at(o + 8)?;
            return (1..=8).contains(&v).then_some(v);
        }
    }
    None
}
fn orientation(data: &[u8]) -> u16 {
    let from_exif = |b: &[u8]| tiff_orientation(b.strip_prefix(b"Exif\0\0").unwrap_or(b));
    if data.starts_with(b"\xff\xd8") {
        let mut p = 2usize;
        while p + 4 <= data.len() && data[p] == 255 {
            let marker = data[p + 1];
            if marker == 0xda || marker == 0xd9 {
                break;
            }
            let len = u16::from_be_bytes([data[p + 2], data[p + 3]]) as usize;
            if len < 2 || p + 2 + len > data.len() {
                break;
            }
            if marker == 0xe1 && data[p + 4..p + 2 + len].starts_with(b"Exif\0\0") {
                return from_exif(&data[p + 4..p + 2 + len]).unwrap_or(1);
            }
            p += 2 + len;
        }
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        let mut p = 12usize;
        while p + 8 <= data.len() {
            let len = u32::from_le_bytes(data[p + 4..p + 8].try_into().unwrap()) as usize;
            let Some(end) = p.checked_add(8 + len) else {
                break;
            };
            if end > data.len() {
                break;
            }
            if &data[p..p + 4] == b"EXIF" {
                return from_exif(&data[p + 8..end]).unwrap_or(1);
            }
            p = end + (len & 1);
        }
    } else if data.starts_with(b"\x89PNG") {
        let mut p = 8usize;
        while p + 12 <= data.len() {
            let len = u32::from_be_bytes(data[p..p + 4].try_into().unwrap()) as usize;
            let Some(end) = p.checked_add(12 + len) else {
                break;
            };
            if end > data.len() {
                break;
            }
            if &data[p + 4..p + 8] == b"eXIf" {
                return from_exif(&data[p + 8..end - 4]).unwrap_or(1);
            }
            p = end;
        }
    }
    1
}
fn orient_rgba(w: u32, h: u32, pixels: Vec<u8>, o: u16) -> (u32, u32, Vec<u8>) {
    if o == 1 {
        return (w, h, pixels);
    }
    let (dw, dh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut dst = vec![0; pixels.len()];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (h - 1 - y, x),
                7 => (h - 1 - y, w - 1 - x),
                8 => (y, w - 1 - x),
                _ => (x, y),
            };
            let src = ((y * w + x) * 4) as usize;
            let out = ((v * dw + u) * 4) as usize;
            dst[out..out + 4].copy_from_slice(&pixels[src..src + 4]);
        }
    }
    (dw, dh, dst)
}
pub fn encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out)
        .encode(rgba, w, h, image_webp::ColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}
pub fn may_contain_photo_metadata(data: &[u8]) -> bool {
    !data.starts_with(b"RIFF")
        || data.get(8..12) != Some(b"WEBP")
        || data
            .windows(4)
            .any(|b| matches!(b, b"EXIF" | b"XMP " | b"ICCP"))
}

pub fn normalize_custom_image(
    data: &[u8],
    mask: bool,
    target: Option<(u32, u32)>,
) -> Result<(u32, u32, Vec<u8>), String> {
    if data.len() > 32 * 1024 * 1024 || custom_header_dimensions(data).is_none() {
        return Err("不支持的图片或尺寸".into());
    }
    if !mask {
        if let Ok(mut d) = image_webp::WebPDecoder::new(Cursor::new(data)) {
            let (w, h) = d.dimensions();
            // No metadata-bearing extended chunks, no alpha, dimensions already exact.
            if !d.is_animated()
                && w >= 64
                && h >= 64
                && !d.has_alpha()
                && fit_custom_dimensions(w, h) == (w, h)
                && target.is_none_or(|t| t == (w, h))
                && !may_contain_photo_metadata(data)
            {
                decode_webp_rgba(&mut d, w, h)?;
                return Ok((w, h, data.to_vec()));
            }
        }
    }
    let (w, h, p) = decode_custom_image(data, mask)?;
    let (w, h, mut p) = orient_rgba(w, h, p, orientation(data));
    let (dw, dh) = target.unwrap_or_else(|| fit_custom_dimensions(w, h));
    if dw == 0 || dh == 0 || dw > 3840 || dh > 2160 {
        return Err("目标尺寸无效".into());
    }
    let (mut cw, mut ch) = (w, h);
    if w as u64 * dh as u64 != h as u64 * dw as u64 {
        if mask && target.is_some() {
            return Err("遮罩必须与主图画幅一致".into());
        }
        if w as u64 * dh as u64 > h as u64 * dw as u64 {
            cw = ((h as u64 * dw as u64) / dh as u64).max(1) as u32;
        } else {
            ch = ((w as u64 * dh as u64) / dw as u64).max(1) as u32;
        }
    }
    if (cw, ch) != (w, h) {
        let x = (w - cw) / 2;
        let y = (h - ch) / 2;
        let mut cut = Vec::with_capacity((cw * ch * 4) as usize);
        for j in y..y + ch {
            let a = ((j * w + x) * 4) as usize;
            cut.extend_from_slice(&p[a..a + (cw * 4) as usize]);
        }
        p = cut;
    }
    if (cw, ch) != (dw, dh) {
        p = downscale_rgba_bilinear(&p, cw, ch, dw, dh)
    }
    let encoded = encode_rgba(dw, dh, &p)?;
    Ok((dw, dh, encoded))
}
pub fn thumbnail(data: &[u8]) -> Result<Vec<u8>, String> {
    thumbnail_at(data, 512)
}
pub fn thumbnail_at(data: &[u8], limit: u32) -> Result<Vec<u8>, String> {
    let (w, h, p) = decode_for_format(7, data, false)?;
    let s = (limit.clamp(1, 512) as f64 / (w.max(h) as f64)).min(1.);
    let dw = (w as f64 * s).round().max(1.) as u32;
    let dh = (h as f64 * s).round().max(1.) as u32;
    let p = if (dw, dh) == (w, h) {
        p
    } else {
        downscale_rgba_bilinear(&p, w, h, dw, dh)
    };
    encode_rgba(dw, dh, &p)
}
pub fn build_custom_scene(
    id: &str,
    name: &str,
    version: u32,
    layers: &[(usize, Vec<u8>)],
    seasons: Option<Seasons>,
) -> Result<Vec<u8>, String> {
    build_custom_scene_with_effects(id, name, version, layers, seasons, None)
}
pub fn build_custom_scene_with_effects(
    id: &str,
    name: &str,
    version: u32,
    layers: &[(usize, Vec<u8>)],
    seasons: Option<Seasons>,
    effects: Option<SceneEffects>,
) -> Result<Vec<u8>, String> {
    let effects = effects.filter(|e| !e.is_default());
    let raw_single =
        layers.len() == 1 && layers[0].0 == 0 && seasons.is_none() && effects.is_none();
    let mut ordered: Vec<_> = layers.iter().collect();
    ordered.sort_by_key(|(i, _)| (!is_color_layer(*i), *i));
    let mut names = Vec::new();
    let mut masks = Vec::new();
    let mut lengths = Vec::new();
    let mut total = 0usize;
    for (i, b) in &ordered {
        let n = SLOT_NAMES.get(*i).ok_or("无效图层")?;
        if *i == FIELD || *i == ATLAS {
            return Err("保留图层不可写入".into());
        }
        if raw_single {
            if custom_header_dimensions(b).is_none() {
                return Err("无效单图".into());
            }
        } else {
            let decoder = image_webp::WebPDecoder::new(Cursor::new(b.as_slice()))
                .map_err(|e| e.to_string())?;
            if decoder.is_animated() {
                return Err("不支持动画".into());
            }
        }
        if is_color_layer(*i) {
            names.push(*n)
        } else {
            masks.push(*n)
        }
        total = total.checked_add(b.len()).ok_or("文件大小溢出")?;
        if total > 64 * 1024 * 1024 {
            return Err("场景包超过64MiB".into());
        }
        lengths.push(b.len());
    }
    let mut m = serde_json::json!({"format":7,"id":id,"name":name.trim(),"version":version,"exposure":1.0,"layers":names,"masks":masks,"lengths":lengths});
    if let Some(seasons) = seasons {
        m["seasons"] = if seasons.mode == SeasonMode::Blend {
            serde_json::json!({"mode":"blend"})
        } else {
            serde_json::to_value(seasons).map_err(|e| e.to_string())?
        };
    }
    if let Some(effects) = effects {
        m["effects"] = serde_json::to_value(effects).map_err(|e| e.to_string())?;
    }
    let header = m.to_string();
    let mut out = Vec::with_capacity(total + header.len() + 5);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(header.as_bytes());
    out.push(10);
    for (_, b) in ordered {
        out.extend_from_slice(b)
    }
    let crc = crc32fast::hash(&out[4..]);
    out[..4].copy_from_slice(&crc.to_le_bytes());
    parse(&out)?;
    Ok(out)
}
#[test]
fn all_exif_orientations_and_date_contract() {
    let src: Vec<_> = (1u8..=6).flat_map(|x| [x, 0, 0, 255]).collect();
    let expected = [
        [1, 2, 3, 4, 5, 6],
        [2, 1, 4, 3, 6, 5],
        [6, 5, 4, 3, 2, 1],
        [5, 6, 3, 4, 1, 2],
        [1, 3, 5, 2, 4, 6],
        [5, 3, 1, 6, 4, 2],
        [6, 4, 2, 5, 3, 1],
        [2, 4, 6, 1, 3, 5],
    ];
    for o in 1..=8 {
        let (w, h, p) = orient_rgba(2, 3, src.clone(), o);
        assert_eq!((w, h), if o >= 5 { (3, 2) } else { (2, 3) });
        assert_eq!(
            p.chunks_exact(4).map(|x| x[0]).collect::<Vec<_>>(),
            expected[(o - 1) as usize]
        );
    }
    assert!(
        serde_json::from_str::<Seasons>(r#"{"mode":"blend","schedule":[301,601,901,1201]}"#)
            .is_err()
    );
    assert!(
        serde_json::from_str::<Seasons>(r#"{"mode":"discrete","schedule":[229,601,901,1201]}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<Seasons>(r#"{"mode":"discrete"}"#).is_ok());
    assert_eq!(fit_before_orientation(2160, 3840, 6), (2160, 3840));
}
#[test]
fn v7_transparent_webp_composites_before_first_resize() {
    let pixels = [0, 0, 255, 255, 255, 0, 0, 0].repeat(3840 * 128);
    let raw = encode_rgba(7680, 128, &pixels).unwrap();
    let (w, h, rgba) = decode_for_format(7, &raw, false).unwrap();
    assert_eq!((w, h), (3840, 64));
    assert_eq!(&rgba[..4], &[0, 0, 128, 255]);
    for mask in [false, true] {
        let (_, _, encoded) = normalize_custom_image(&raw, mask, None).unwrap();
        let (_, _, decoded) = decode_for_format(7, &encoded, mask).unwrap();
        let expected = if mask {
            [15, 15, 15, 255]
        } else {
            [0, 0, 128, 255]
        };
        assert!(decoded.chunks_exact(4).all(|pixel| pixel == expected));
        assert!(!may_contain_photo_metadata(&encoded));
    }
    assert!(may_contain_photo_metadata(include_bytes!(
        "../tests/fixtures/format7/orientation-6.jpg"
    )));
    assert!(may_contain_photo_metadata(b"RIFF0000WEBPEXIF"));
}

#[test]
fn v7_sparse_roundtrip_and_dependencies() {
    let p = encode_rgba(64, 64, &vec![255; 64 * 64 * 4]).unwrap();
    let bytes = build_custom_scene(
        "test-scene",
        "test",
        1,
        &[
            (23, p.clone()),
            (0, p.clone()),
            (1, p.clone()),
            (10, p.clone()),
            (8, p.clone()),
        ],
        Some(Seasons {
            mode: SeasonMode::Discrete,
            schedule: default_schedule(),
        }),
    )
    .unwrap();
    let (m, slots) = parse(&bytes).unwrap();
    assert_eq!(
        m.slot_mask(),
        (1 << 0) | (1 << 1) | (1 << 8) | (1 << 10) | (1 << 23)
    );
    assert_eq!(slots[23], p);
    assert!(slots[22].is_empty());
    assert!(
        build_custom_scene("test", "test", 1, &[(23, p.clone()), (0, p.clone())], None).is_err()
    );
    assert!(
        build_custom_scene("test", "test", 1, &[(0, p.clone()), (0, p.clone())], None).is_err()
    );
    assert_eq!(depth_anchor_mix_sparse(0.625, 0b1011), Some((1, 3, 0.5)));
}

#[test]
fn v7_effects_and_occlusion_masks_contract() {
    let p = encode_rgba(64, 64, &vec![255; 64 * 64 * 4]).unwrap();
    let custom = SceneEffects {
        glass_drops: GlassDropsMode::Mask,
        petals: false,
        leaves: false,
        fireflies: false,
        dust: false,
        fog: false,
        cloud_shadows: false,
        lightning: false,
    };
    // Mask mode without weather or glass mask must be rejected.
    assert!(
        build_custom_scene_with_effects(
            "no-mask-invalid",
            "invalid",
            1,
            &[(0, p.clone())],
            None,
            Some(custom),
        )
        .is_err()
    );
    // Weather mask alone satisfies glassDrops=mask.
    let weather_only = build_custom_scene_with_effects(
        "window-scene",
        "窗景",
        1,
        &[(0, p.clone()), (WEATHER, p.clone())],
        None,
        Some(custom),
    )
    .unwrap();
    let (m, slots) = parse(&weather_only).unwrap();
    assert_eq!(m.slot_mask(), (1 << 0) | (1 << WEATHER));
    assert_eq!(m.resolved_effects(), custom);
    assert!(!m.is_legacy_single());
    assert_eq!(slots[WEATHER], p);
    assert!(slots[GLASS].is_empty());

    // Independent glass + weather masks roundtrip cleanly.
    let both = build_custom_scene_with_effects(
        "half-open-window",
        "半开窗",
        1,
        &[(0, p.clone()), (WEATHER, p.clone()), (GLASS, p.clone())],
        None,
        Some(custom),
    )
    .unwrap();
    let (m2, slots2) = parse(&both).unwrap();
    assert_eq!(m2.slot_mask(), (1 << 0) | (1 << WEATHER) | (1 << GLASS));
    assert_eq!(slots2[GLASS], p);

    // Default effects are omitted so legacy single-image behavior is preserved.
    let default_pack = build_custom_scene_with_effects(
        "default-effects",
        "默认",
        1,
        &[(0, p.clone())],
        None,
        Some(SceneEffects::default()),
    )
    .unwrap();
    let (m3, _) = parse(&default_pack).unwrap();
    assert!(m3.effects.is_none());
    assert!(m3.is_legacy_single());

    // Unknown fields inside effects are rejected.
    assert!(serde_json::from_str::<SceneEffects>(r#"{"unknownField":true}"#).is_err());
    // Partial effects object fills omitted fields with true / fullscreen defaults.
    let partial: SceneEffects =
        serde_json::from_str(r#"{"glassDrops":"off","fireflies":false}"#).unwrap();
    assert_eq!(partial.glass_drops, GlassDropsMode::Off);
    assert!(!partial.fireflies);
    assert!(
        partial.petals
            && partial.leaves
            && partial.dust
            && partial.fog
            && partial.cloud_shadows
            && partial.lightning
    );
}
pub fn build_custom_single_image(
    id: &str,
    name: &str,
    image_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    if id.is_empty() || id.len() > 48 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("无效的自定义壁纸 ID".into());
    }
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.len() > 100 || clean_name.contains(char::is_control) {
        return Err("无效的自定义壁纸名称".into());
    }
    // Only validate bounded static headers here. The existing background scene
    // loader validates pixels before staging, so avoid decoding the same source
    // in the picker callback and then again in the worker.
    if image_bytes.len() > 32 * 1024 * 1024 || custom_header_dimensions(image_bytes).is_none() {
        return Err("不支持的图片或尺寸".into());
    }
    let manifest = serde_json::json!({
        "format": CUSTOM_SINGLE_FORMAT,
        "id": id,
        "name": clean_name,
        "version": 1,
        "exposure": 1.0,
        "layers": ["clear"],
        "lengths": [image_bytes.len()],
    })
    .to_string();
    let mut out = Vec::with_capacity(4 + manifest.len() + 1 + image_bytes.len());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(manifest.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(image_bytes);
    let crc = crc32fast::hash(&out[4..]);
    out[..4].copy_from_slice(&crc.to_le_bytes());
    // Self-verify roundtrip parse.
    parse(&out)?;
    Ok(out)
}
#[cfg(test)]
pub fn decode_preview(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    if dec.is_animated() || w == 0 || h == 0 || w > 1280 || h > 720 {
        return Err(format!("无效预览图 {w}×{h}"));
    }
    decode_webp_rgba(&mut dec, w, h)
}
fn decode_webp_rgba<R: std::io::BufRead + std::io::Seek>(
    dec: &mut image_webp::WebPDecoder<R>,
    w: u32,
    h: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    dec.set_memory_limit(128 << 20);
    let mut pixels = vec![0; (w * h * 4) as usize];
    let n = dec.output_buffer_size().ok_or("WebP")?;
    dec.read_image(&mut pixels[..n])
        .map_err(|e| e.to_string())?;
    if !dec.has_alpha() {
        for i in (0..n / 3).rev() {
            pixels.copy_within(i * 3..i * 3 + 3, i * 4);
            pixels[i * 4 + 3] = 255;
        }
    }
    Ok((w, h, pixels))
}
#[test]
fn integrity() {
    assert!(parse(&BUILTIN[..500]).is_err());
    let (manifest, layers) = parse(BUILTIN).unwrap();
    assert_eq!(
        (manifest.format, manifest.id.as_str(), manifest.version),
        (3, "mountain", 5)
    );
    // Full layer decoding is covered by builtin_catalog_integrity.
    assert_eq!(
        crate::update::sha256(layers[SKY]).unwrap(),
        "9d461c73d513d25e90d885ce3358cebbc3a6c10dce2c7c63b6e46f18bab7da2b"
    );
    assert_eq!(layers[SNOW_SKY], layers[SKY]);
}

#[test]
fn optional_masks() {
    fn sample(format: u32, masks: &[&str]) -> Vec<u8> {
        let mut layers = vec![
            "clear", "spring", "autumn", "winter", "snow", "mist", "night",
        ];
        if format == 1 {
            layers.push("snowfield");
        }
        let n = layers.len() + masks.len();
        let mut header = serde_json::json!({"format":format,"id":"test","name":"test","version":1,
            "exposure":1,"layers":layers,"lengths":vec![1;n]});
        if format == 2 {
            header["masks"] = serde_json::json!(masks);
        }
        let mut data = vec![0; 4];
        data.extend(header.to_string().bytes());
        data.push(b'\n');
        data.extend(0..n as u8);
        let crc = crc32fast::hash(&data[4..]);
        data[..4].copy_from_slice(&crc.to_le_bytes());
        data
    }
    assert_eq!(parse(&sample(1, &[])).unwrap().1[FIELD], &[7]);
    for masks in [
        &[][..],
        &["sky"],
        &["snowfield"],
        &["sky", "snowfield"],
        &["snowfield", "sky"],
    ] {
        let bytes = sample(2, masks);
        let (_, parts) = parse(&bytes).unwrap();
        for (key, slot) in [("sky", SKY), ("snowfield", FIELD)] {
            let expected = masks.iter().position(|&m| m == key).map(|i| 7 + i as u8);
            assert_eq!(parts[slot].first().copied(), expected);
        }
    }
    assert!(parse(&sample(2, &["sky", "sky"])).is_err());
    assert!(parse(&sample(2, &["unknown"])).is_err());
}

#[test]
fn rich_weather_scene_contract() {
    let base = [
        "clear", "spring", "autumn", "winter", "snow", "mist", "night",
    ];
    let mut layers: Vec<_> = base.into_iter().chain(RICH_LAYERS).collect();
    let masks = ["sky", "snow-sky", "snowfield"];
    let make = |layers: &[&str], masks: &[&str], version: u32| {
        let n = layers.len() + masks.len();
        let header = serde_json::json!({"format":3,"id":"lighthouse-test","name":"test","version":version,"exposure":1.0,"layers":layers,"masks":masks,"lengths":vec![1;n]});
        let mut bytes = vec![0u8; 4];
        bytes.extend(header.to_string().bytes());
        bytes.push(b'\n');
        bytes.extend(0..n as u8);
        let crc = crc32fast::hash(&bytes[4..]);
        bytes[..4].copy_from_slice(&crc.to_le_bytes());
        bytes
    };
    let valid = make(&layers, &masks, 2);
    let (m, p) = parse(&valid).unwrap();
    assert_eq!(m.format, 3);
    assert_eq!(p[0], &[0]);
    assert_eq!(p[6], &[6]);
    assert_eq!(p[RICH_START], &[7]);
    assert_eq!(p[18], &[15]);
    assert_eq!(p[SKY], &[18]);
    assert_eq!(p[SNOW_SKY], &[19]);
    assert_eq!(p[FIELD], &[20]);
    assert!(p[ATLAS].is_empty());
    assert!(parse(&make(&layers, &["sky", "sky", "snowfield"], 2)).is_err());
    assert!(parse(&make(&layers, &["sky", "snowfield"], 2)).is_err());
    assert!(parse(&make(&layers, &masks, 0)).is_err());
    layers[8] = "unknown";
    assert!(parse(&make(&layers, &masks, 2)).is_err());
    let mut corrupt = valid;
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(parse(&corrupt).is_err());
}

#[cfg(test)]
pub fn legacy_lighthouse_format4() -> Vec<u8> {
    let (m, _) = parse(LIGHTHOUSE).unwrap();
    let (clear, _) = depth_attachments(LIGHTHOUSE, &m)[0].unwrap();
    let split = LIGHTHOUSE[4..].iter().position(|&x| x == 10).unwrap() + 4;
    let mut header: serde_json::Value = serde_json::from_slice(&LIGHTHOUSE[4..split]).unwrap();
    header["format"] = serde_json::json!(4);
    header["version"] = serde_json::json!(3);
    header["depth"] =
        serde_json::json!({"encoding":"ATDP1","geometry":"clear-no-snow","length":clear.len()});
    let n = m.lengths.iter().sum::<usize>();
    let mut bytes = vec![0; 4];
    bytes.extend(header.to_string().as_bytes());
    bytes.push(b'\n');
    bytes.extend(&LIGHTHOUSE[split + 1..split + 1 + n]);
    bytes.extend(clear);
    let crc = crc32fast::hash(&bytes[4..]);
    bytes[..4].copy_from_slice(&crc.to_le_bytes());
    bytes
}
#[test]
fn optional_depth_attachment_contract() {
    let fixture = legacy_lighthouse_format4();
    let good = fixture.as_slice();
    let (m, _) = parse(good).unwrap();
    let (raw, crc) = depth_attachment(good, &m).unwrap();
    assert!(crate::depth::DepthMap::parse(raw, crc).is_ok());
    let split = good[4..].iter().position(|&b| b == 10).unwrap() + 4;
    let original: serde_json::Value = serde_json::from_slice(&good[4..split]).unwrap();
    let image_len: usize = m.lengths.iter().sum();
    let images = &good[split + 1..split + 1 + image_len];
    let make = |header: &serde_json::Value, image_data: &[u8], attachment: &[u8]| {
        let mut bytes = vec![0; 4];
        bytes.extend(header.to_string().bytes());
        bytes.push(b'\n');
        bytes.extend(image_data);
        bytes.extend(attachment);
        let checksum = crc32fast::hash(&bytes[4..]);
        bytes[..4].copy_from_slice(&checksum.to_le_bytes());
        bytes
    };
    let mut wrong = original.clone();
    wrong["depth"]["geometry"] = serde_json::json!("snow-thick");
    let bytes = make(&wrong, images, raw);
    let (m, _) = parse(&bytes).unwrap();
    assert!(depth_attachment(&bytes, &m).is_none());
    wrong = original.clone();
    wrong["depth"] = serde_json::json!(null);
    let bytes = make(&wrong, images, raw);
    let (m, _) = parse(&bytes).unwrap();
    assert!(depth_attachment(&bytes, &m).is_none());
    let bytes = make(&original, images, &raw[..raw.len() - 1]);
    let (m, _) = parse(&bytes).unwrap();
    assert!(depth_attachment(&bytes, &m).is_none());
    // Image geometry edited/re-CRC'ed by a writer must not silently reuse stale depth.
    let mut edited = images.to_vec();
    edited[100] ^= 1;
    let bytes = make(&original, &edited, raw);
    let (m, _) = parse(&bytes).unwrap();
    let (d, crc) = depth_attachment(&bytes, &m).unwrap();
    assert!(crate::depth::DepthMap::parse(d, crc).is_err());
    let mut bad_depth = raw.to_vec();
    bad_depth[100] ^= 1;
    let bytes = make(&original, images, &bad_depth);
    let (m, _) = parse(&bytes).unwrap();
    let (d, crc) = depth_attachment(&bytes, &m).unwrap();
    assert!(crate::depth::DepthMap::parse(d, crc).is_err());
    let mut corrupt = bytes;
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(parse(&corrupt).is_err());
    wrong = original;
    wrong["format"] = serde_json::json!(3);
    assert!(parse(&make(&wrong, images, &[])).is_err());
    wrong.as_object_mut().unwrap().remove("depth");
    assert!(parse(&make(&wrong, images, raw)).is_err());
    let bytes = make(&wrong, images, &[]);
    assert!(parse(&bytes).is_ok());
}

#[test]
fn depth_anchor_contract_and_weights() {
    assert_eq!(depth_anchor_mix(0., false), Some((0, 0, 0.)));
    assert_eq!(depth_anchor_mix(0.01, false), None);
    for (a, expected) in [
        (0., (0, 0, 0.)),
        (0.125, (0, 1, 0.5)),
        (0.25, (1, 1, 0.)),
        (0.375, (1, 2, 0.5)),
        (0.5, (2, 2, 0.)),
        (0.75, (2, 3, 0.5)),
        (1., (3, 3, 0.)),
    ] {
        assert_eq!(depth_anchor_mix(a, true), Some(expected));
    }
    assert_eq!(depth_anchor_mix(f32::NAN, true), None);
    let (m, _) = parse(LIGHTHOUSE).unwrap();
    let maps = depth_attachments(LIGHTHOUSE, &m);
    assert!(maps[0].is_some());
    assert!(maps[1..].iter().all(Option::is_some));
    let fixture = legacy_lighthouse_format4();
    let (m, _) = parse(&fixture).unwrap();
    let legacy = depth_attachments(&fixture, &m);
    assert!(legacy[0].is_some() && legacy[1..].iter().all(Option::is_none));
    let (m, _) = parse(BUILTIN).unwrap();
    assert!(depth_attachments(BUILTIN, &m).iter().all(Option::is_none));
    // Deliberately synthetic descriptor payload tests only; never claim these
    // tiny byte strings are real geometry. The ATDP parser remains separate.
    let layers: Vec<_> = [
        "clear", "spring", "autumn", "winter", "snow", "mist", "night",
    ]
    .into_iter()
    .chain(RICH_LAYERS)
    .collect();
    let blobs = [
        (0u8, vec![1u8; 96]),
        (50u8, vec![2u8; 96]),
        (100u8, vec![3u8; 96]),
    ];
    let mut descriptors = Vec::new();
    let mut attachment = Vec::new();
    for (snow, b) in &blobs {
        let mut h = crc32fast::Hasher::new();
        h.update(&[*snow]);
        h.update(b);
        descriptors.push(serde_json::json!({"snow":snow,"length":b.len(),"crc32":h.finalize()}));
        attachment.extend(b);
    }
    let mut header = serde_json::json!({"format":5,"id":"synthetic-test","name":"test","version":1,"exposure":1.0,
        "layers":layers,"masks":["snowfield","sky","snow-sky"],"lengths":vec![1;21],
        "depth":{"encoding":"ATDP1-Anchors","anchors":descriptors}});
    let pack = |header: &serde_json::Value, tail: &[u8]| {
        let mut bytes = vec![0; 4];
        bytes.extend(header.to_string().bytes());
        bytes.push(b'\n');
        bytes.extend(0..21u8);
        bytes.extend(tail);
        let checksum = crc32fast::hash(&bytes[4..]);
        bytes[..4].copy_from_slice(&checksum.to_le_bytes());
        bytes
    };
    let bytes = pack(&header, &attachment);
    let (m, _) = parse(&bytes).unwrap();
    let maps = depth_attachments(&bytes, &m);
    assert!(maps[0].is_some() && maps[1].is_none() && maps[2].is_some() && maps[3].is_some());
    assert_eq!(maps[2].unwrap().0, blobs[1].1);
    let mut corrupt = attachment.clone();
    corrupt[100] ^= 1;
    let bytes = pack(&header, &corrupt);
    let (m, _) = parse(&bytes).unwrap();
    let maps = depth_attachments(&bytes, &m);
    assert!(maps[0].is_some() && maps[2].is_none() && maps[3].is_some());
    header["depth"]["anchors"][1]["length"] = serde_json::json!(1);
    let bytes = pack(&header, &attachment);
    let (m, _) = parse(&bytes).unwrap();
    assert!(depth_attachments(&bytes, &m).iter().all(Option::is_none));
}

#[test]
#[ignore = "Explicit path to actual format5 candidate required; CPU only"]
fn real_snow_anchor_package() {
    let path = std::env::var_os("ATMOSPHERE_SNOW_DEPTH_PACK").expect("actual format5 pack path");
    let data = std::fs::read(path).unwrap();
    let (m, layers) = parse(&data).unwrap();
    assert_eq!(
        (m.format, m.version, m.id.as_str()),
        (5, 4, "lighthouse-coast")
    );
    let (_, old_layers) = parse(LIGHTHOUSE).unwrap();
    assert!(layers.iter().zip(old_layers).all(|(a, b)| *a == b));
    let maps = depth_attachments(&data, &m).map(|d| {
        let (b, crc) = d.unwrap();
        crate::depth::DepthMap::parse(b, crc).unwrap()
    });
    for i in 0..4 {
        assert!(maps[0].same_calibration(&maps[i]));
        let valid = maps[i].codes.iter().filter(|&&x| x < 65535).count();
        println!(
            "REAL_ANCHOR {i} valid={valid} identity={:?} particle_scale={:.5}",
            maps[i].identity(),
            maps[i].particle_scale()
        );
        if i > 0 {
            assert_ne!(maps[i].identity(), maps[0].identity());
        }
    }
    assert_eq!(
        depth_contact_pair(1, 2, 0.5, true, true),
        (Some(1), Some(2))
    );
    assert_eq!(
        depth_contact_pair(1, 2, 0.9999999, true, true),
        (Some(2), None)
    );
    assert_eq!(
        depth_contact_pair(1, 2, 0.9999999, true, false),
        (None, None)
    );
    // Real maps differ at genuine snow geometry; use compare-first blending.
    let [a, b] = [&maps[0], &maps[3]];
    let index = a
        .codes
        .iter()
        .zip(&b.codes)
        .position(|(&a, &b)| a < 65535 && b < 65535 && a.abs_diff(b) > 80)
        .expect("actual depth difference");
    let z = (a.codes[index] as f32 + b.codes[index] as f32) / 2. / 65535.;
    let visible = |map: &crate::depth::DepthMap| {
        if z <= map.codes[index] as f32 / 65535. + 0.0003 {
            1.
        } else {
            0.
        }
    };
    assert_ne!(visible(a), visible(b));
    assert_eq!((visible(a) + visible(b)) * 0.5, 0.5);
    println!(
        "REAL_COMPARE_FIRST pixel={index} codes={}/{} half visibility=0.5 (CPU scalar regression)",
        a.codes[index], b.codes[index]
    );
    for pair in 0..3 {
        let (a, b) = (&maps[pair], &maps[pair + 1]);
        let mut counts = [[0u32; 2]; 7];
        for y in (2..a.height as usize - 2).step_by(11) {
            for x in (2..a.width as usize - 2).step_by(11) {
                let i = y * a.width as usize + x;
                let class = a.semantic[i] as usize;
                if !matches!(class, 2 | 3 | 4 | 5) {
                    continue;
                }
                let Some(z) = a.decode(a.codes[i]) else {
                    continue;
                };
                let p = a.unproject(
                    [
                        (x as f32 + 0.5) / a.width as f32,
                        (y as f32 + 0.5) / a.height as f32,
                    ],
                    z,
                );
                let Some(c) = a.swept([p[0], p[1], p[2] + 0.06], [p[0], p[1], p[2] - 0.06]) else {
                    continue;
                };
                if c.class as usize != class {
                    continue;
                }
                counts[class][0] += 1;
                if b.confirm_support(&c, 0.12) {
                    counts[class][1] += 1;
                }
            }
        }
        assert!(counts.iter().map(|x| x[1]).sum::<u32>() > 0);
        println!(
            "REAL_COMMON_SUPPORT {pair}->{} tested/confirmed per class={counts:?}; targeted visible samples, not natural event rate",
            pair + 1
        );
    }
}

#[cfg(test)]
mod format6_tests {
    use super::*;
    use serde_json::{Value, json};

    fn manifest_and_payload(bytes: &[u8]) -> (Value, &[u8]) {
        let e = bytes[4..bytes.len().min(4096)]
            .iter()
            .position(|&b| b == b'\n')
            .unwrap()
            + 4;
        (
            serde_json::from_slice(&bytes[4..e]).unwrap(),
            &bytes[e + 1..],
        )
    }
    fn make(m: &Value, payload: &[u8]) -> Vec<u8> {
        let mut b = vec![0; 4];
        b.extend(serde_json::to_vec(m).unwrap());
        b.push(b'\n');
        b.extend(payload);
        let crc = crc32fast::hash(&b[4..]).to_le_bytes();
        b[..4].copy_from_slice(&crc);
        b
    }
    fn location() -> Value {
        json!({"name":"北京市 · 东城区（故宫）","latitude":39.9207918361198,
            "longitude":116.38632237911224,"timezone":"Asia/Shanghai"})
    }
    fn descriptor(nested: &[u8]) -> Value {
        json!({"length":nested.len(),"crc32":crc32fast::hash(nested),
            "policy":{"freeze_hours":120,"freeze_mean_c":-2.8,"thaw_hours":72,"thaw_mean_c":3.0}})
    }
    // The builtin lighthouse by itself is >36 MiB, so nesting it twice
    // must fail the unchanged 64 MiB cap. Build a compact synthetic fixture
    // from a real small 4K WebP while preserving all four real calibrations
    // and geometries; rebind image/anchor CRCs exactly.
    fn compact_liquid_fixture() -> Vec<u8> {
        let (mut m, original) = manifest_and_payload(LIGHTHOUSE);
        let lengths: Vec<usize> = m["lengths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_u64().unwrap() as usize)
            .collect();
        let mut offset = 0;
        let parts: Vec<&[u8]> = lengths
            .iter()
            .map(|&len| {
                let part = &original[offset..offset + len];
                offset += len;
                part
            })
            .collect();
        let smallest = parts[..18].iter().min_by_key(|b| b.len()).unwrap();
        let mut data = vec![];
        let mut size = vec![];
        for part in std::iter::repeat(*smallest)
            .take(18)
            .chain(parts[18..].iter().copied())
        {
            size.push(part.len());
            data.extend(part);
        }
        m["lengths"] = json!(size);
        let image_crc = crc32fast::hash(&data).to_le_bytes();
        for d in m["depth"]["anchors"].as_array_mut().unwrap() {
            let len = d["length"].as_u64().unwrap() as usize;
            let start = data.len();
            data.extend(&original[offset..offset + len]);
            let raw = &mut data[start..];
            raw[16..20].copy_from_slice(&image_crc);
            let mut h = crc32fast::Hasher::new();
            h.update(&[d["snow"].as_u64().unwrap() as u8]);
            h.update(raw);
            d["crc32"] = h.finalize().into();
            offset += len;
        }
        assert_eq!(offset, original.len());
        make(&m, &data)
    }
    // The public parser's synthetic structural tests deliberately use the
    // existing non-private test fixture. The actual S86 candidate is generated
    // independently from twelve authored frozen 4K frames and real depth.
    fn synthetic_frozen(change_calibration: bool) -> Vec<u8> {
        let fixture = compact_liquid_fixture();
        let (mut inner, primary) = manifest_and_payload(&fixture);
        let sum = inner["lengths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_u64().unwrap() as usize)
            .sum::<usize>();
        let mut data = primary.to_vec();
        let mut off = sum;
        for d in inner["depth"]["anchors"].as_array_mut().unwrap() {
            let len = d["length"].as_u64().unwrap() as usize;
            let raw = &mut data[off..off + len];
            let w = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
            let h = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
            for s in &mut raw[96 + w * h * 2..] {
                if *s == crate::depth::WATER {
                    *s = crate::depth::GROUND;
                }
            }
            if change_calibration {
                let f = f32::from_le_bytes(raw[60..64].try_into().unwrap()) + 0.125;
                raw[60..64].copy_from_slice(&f.to_le_bytes());
            }
            let crc = crc32fast::hash(&raw[24..]).to_le_bytes();
            raw[20..24].copy_from_slice(&crc);
            let mut h = crc32fast::Hasher::new();
            h.update(&[d["snow"].as_u64().unwrap() as u8]);
            h.update(raw);
            d["crc32"] = h.finalize().into();
            off += len;
        }
        assert_eq!(off, primary.len());
        make(&inner, &data)
    }
    fn outer(nested: &[u8]) -> Vec<u8> {
        let fixture = compact_liquid_fixture();
        let (mut m, data) = manifest_and_payload(&fixture);
        m["format"] = 6.into();
        m["location"] = location();
        m["frozen"] = descriptor(nested);
        let mut raw = data.to_vec();
        raw.extend(nested);
        make(&m, &raw)
    }

    #[test]
    fn location_only_and_legacy_metadata_contract() {
        let (mut m, data) = manifest_and_payload(BUILTIN);
        m["location"] = location();
        assert!(parse(&make(&m, data)).is_err());
        m["format"] = 6.into();
        let b = make(&m, data);
        let (got, _) = parse(&b).unwrap();
        assert!(!got.has_frozen() && got.freeze_policy().is_none());
        assert_eq!(got.location.unwrap().timezone, "Asia/Shanghai");
        m["location"]["latitude"] = 91.0.into();
        assert!(parse(&make(&m, data)).is_err());
        m["location"] = location();
        m["location"]["timezone"] = "Asia/../Shanghai".into();
        assert!(parse(&make(&m, data)).is_err());
        m["location"] = Value::Null;
        assert!(parse(&make(&m, data)).is_err());
        // Original format3 remains unchanged, and no unexpected legacy values
        // (even an explicit JSON null) are accepted as new metadata.
        assert_eq!(parse(BUILTIN).unwrap().0.format, 3);
        m["format"] = 3.into();
        assert!(parse(&make(&m, data)).is_err());
    }

    #[test]
    fn frozen_nested_state_crc_calibration_and_policy() {
        let frozen = synthetic_frozen(false);
        let b = outer(&frozen);
        let (m, _) = parse(&b).unwrap();
        let p = m.freeze_policy().unwrap();
        assert_eq!(p.freeze_hours, 120);
        assert_eq!(p.thaw_hours, 72);
        assert!(m.has_frozen());
        assert_eq!(frozen_package(&b, &m).unwrap(), frozen);
        assert!(depth_attachments(&b, &m).iter().all(Option::is_some));
        assert!(parse(&outer(&synthetic_frozen(true))).is_err());
        assert!(
            parse(&outer(&compact_liquid_fixture())).is_err(),
            "no true water to solid change"
        );
        // Explicitly prove the former doubled uncompressed-role fixture fails
        // for the real file cap, not due to lack of a freeze capability.
        let (mut big_m, big_data) = manifest_and_payload(LIGHTHOUSE);
        big_m["format"] = 6.into();
        big_m["location"] = location();
        big_m["frozen"] = descriptor(LIGHTHOUSE);
        let mut big = big_data.to_vec();
        big.extend(LIGHTHOUSE);
        let oversized = make(&big_m, &big);
        assert!(oversized.len() > 64 * 1024 * 1024);
        assert!(parse(&oversized).is_err());
        let (mut mm, data) = manifest_and_payload(&b);
        mm["frozen"]["crc32"] = 42.into();
        assert!(parse(&make(&mm, data)).is_err());
        mm["frozen"] = descriptor(&frozen);
        mm["frozen"]["policy"]["freeze_hours"] = 0.into();
        assert!(parse(&make(&mm, data)).is_err());
        mm["frozen"] = descriptor(&frozen);
        let (mut ni, content) = manifest_and_payload(&frozen);
        ni["id"] = "other".into();
        assert!(parse(&outer(&make(&ni, content))).is_err());
        ni["format"] = 6.into(); // cannot recursively nest a package
        assert!(parse(&outer(&make(&ni, content))).is_err());
    }
}

#[test]
fn v7_actual_jpeg_exif_and_transparent_png() {
    // Small deterministic synthetic images, not personal photographs. Exercise
    // actual JPEG EXIF/WIC decoding and real normalized WebP read-back.
    let pictures: [&[u8]; 8] = [
        include_bytes!("../tests/fixtures/format7/orientation-1.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-2.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-3.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-4.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-5.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-6.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-7.jpg"),
        include_bytes!("../tests/fixtures/format7/orientation-8.jpg"),
    ];
    let palette = [
        [245u8, 20, 20],
        [20, 245, 20],
        [20, 20, 245],
        [245, 245, 20],
    ];
    let quadrants = [
        [0, 1, 2, 3],
        [1, 0, 3, 2],
        [3, 2, 1, 0],
        [2, 3, 0, 1],
        [0, 2, 1, 3],
        [2, 0, 3, 1],
        [3, 1, 2, 0],
        [1, 3, 0, 2],
    ];
    for (i, raw) in pictures.into_iter().enumerate() {
        let (w, h, p) = decode_for_format(7, raw, false).unwrap();
        assert_eq!((w, h), if i >= 4 { (64, 80) } else { (80, 64) });
        for (j, (x, y)) in [
            (w / 4, h / 4),
            (3 * w / 4, h / 4),
            (w / 4, 3 * h / 4),
            (3 * w / 4, 3 * h / 4),
        ]
        .into_iter()
        .enumerate()
        {
            let at = (4 * (y * w + x)) as usize;
            for (v, t) in p[at..at + 3].iter().zip(palette[quadrants[i][j]]) {
                assert!(v.abs_diff(t) <= 8, "EXIF {} quadrant {} {v} {t}", i + 1, j);
            }
        }
        let (nw, nh, out) = normalize_custom_image(raw, false, None).unwrap();
        assert_eq!((nw, nh), (w, h));
        assert_eq!(decode_for_format(7, &out, false).unwrap().2, p);
    }
    let raw = include_bytes!("../tests/fixtures/format7/transparent.png");
    let (w, h, p) = decode_for_format(7, raw, false).unwrap();
    assert_eq!((w, h), (67, 83));
    let pix = |px: &[u8], x: usize, y: usize| -> [u8; 4] {
        px[4 * (y * 67 + x)..4 * (y * 67 + x) + 4]
            .try_into()
            .unwrap()
    };
    assert_eq!(pix(&p, 5, 5), [50, 100, 25, 255]);
    assert_eq!(pix(&p, 65, 5), [0, 0, 0, 255]);
    assert_eq!(pix(&p, 50, 50), [30, 100, 230, 255]);
    let (_, _, out) = normalize_custom_image(raw, false, None).unwrap();
    assert_eq!(decode_for_format(7, &out, false).unwrap().2, p);
    let (_, _, mask) = normalize_custom_image(raw, true, Some((67, 83))).unwrap();
    let (_, _, m) = decode_for_format(7, &mask, true).unwrap();
    assert_eq!(pix(&m, 5, 5), [77, 77, 77, 255]);
    assert_eq!(pix(&m, 65, 5), [0, 0, 0, 255]);
    assert!(normalize_custom_image(raw, true, Some((80, 64))).is_err());
}
