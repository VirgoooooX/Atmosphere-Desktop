use serde::Deserialize;
use std::{io::Cursor, path::PathBuf, sync::Arc, time::SystemTime};
pub static BUILTIN: &[u8] = include_bytes!("../assets/scenes/mountain.atmos");
#[cfg(test)]
pub static LIGHTHOUSE: &[u8] = include_bytes!("../assets/scenes/lighthouse-coast.atmos");
#[cfg(test)]
pub static ALPINE_MEADOW: &[u8] = include_bytes!("../assets/scenes/alpine-meadow.atmos");

pub struct BuiltinScene {
    pub id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub bytes: &'static [u8],
}
// Static compressed source only: Renderer decodes the selected scene on demand, not this catalog.
pub static BUILTINS: [BuiltinScene; 1] = [BuiltinScene {
    id: "mountain",
    name: "山谷林海",
    version: 5,
    bytes: BUILTIN,
}];
pub fn builtin(id: &str) -> Option<&'static BuiltinScene> {
    let id = if id.is_empty() { "mountain" } else { id };
    BUILTINS.iter().find(|b| b.id.eq_ignore_ascii_case(id))
}
pub fn selection_id(id: &str) -> &str {
    builtin(id).map_or(id, |b| if b.id == "mountain" { "" } else { b.id })
}
pub fn same_scene(a: &str, b: &str) -> bool {
    selection_id(a).eq_ignore_ascii_case(selection_id(b))
}
#[test]
fn builtin_catalog_integrity() {
    assert_eq!(builtin("").unwrap().id, "mountain");
    assert_eq!(selection_id("Mountain"), "");
    assert!(same_scene("MOUNTAIN", ""));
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
                if i == ATLAS {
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
        let idx = if target_idx < self.lengths.len() {
            target_idx
        } else {
            0
        };
        let offset = self.lengths.iter().take(idx).sum();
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
pub fn is_color_layer(i: usize) -> bool {
    !matches!(i, FIELD | SKY | SNOW_SKY | ATLAS)
}
pub const PARTS: usize = 22;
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
    if !matches!(m.format, 1..=6)
        || (!allow_extended && m.format != 5)
        || (m.format < 6 && (m.location.is_some() || m.frozen.is_some()))
        || (m.format == 6 && m.location.is_none() && m.frozen.is_none())
        || m.location.as_ref().is_some_and(|c| !valid_location(c))
        || m.frozen.as_ref().is_some_and(|f| {
            !f.policy.valid() || f.policy.freeze_hours < 24 || f.policy.thaw_hours < 24
        })
        || (m.format < 4 && m.depth.is_some())
        || m.version == 0
        || m.id.is_empty()
        || m.id.len() > 48
        || !m.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == 45)
        || m.name.trim().is_empty()
        || m.name.len() > 100
        || m.name.contains(char::is_control)
        || !(0.5..=1.5).contains(&m.exposure)
        || !m.layers.iter().take(7).eq([
            "clear", "spring", "autumn", "winter", "snow", "mist", "night",
        ])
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
        _ => return Err(bad.into()),
    }
    let mut rest = &bytes[end + 1..];
    let mut parts = [&[][..]; PARTS];
    for (i, &len) in m.lengths.iter().enumerate() {
        let slot = if i < m.layers.len() {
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
    if m.format == 6 {
        // Unlike optional legacy depth, an advertised state may not be partly
        // valid. No recursive packages, no trailing unbound bytes, no silently
        // dropping a broken frozen attachment or its geometry.
        validate_extended(bytes, &m, &parts, rest).ok_or(bad)?;
    }
    Ok((m, parts))
}

fn primary_end(bytes: &[u8], m: &Manifest) -> Option<usize> {
    if m.format == 6 {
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
    if m.format != 6 {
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
        if !matches!(m.format, 5 | 6) {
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

    pub fn read_slice(&self, slice: ByteSlice) -> Result<Vec<u8>, String> {
        match &self.data {
            BackingData::Static(bytes) => {
                let start = slice.offset as usize;
                let end = start.checked_add(slice.len).ok_or("场景索引偏移溢出")?;
                bytes
                    .get(start..end)
                    .map(|s| s.to_vec())
                    .ok_or_else(|| "场景索引越界".into())
            }
            BackingData::Owned(bytes) => {
                let start = slice.offset as usize;
                let end = start.checked_add(slice.len).ok_or("场景索引偏移溢出")?;
                bytes
                    .get(start..end)
                    .map(|s| s.to_vec())
                    .ok_or_else(|| "场景索引越界".into())
            }
            BackingData::File {
                path,
                len,
                modified,
            } => {
                use std::io::{Read, Seek, SeekFrom};
                let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
                let meta = file.metadata().map_err(|e| e.to_string())?;
                if meta.len() != *len || meta.modified().ok() != *modified {
                    return Err("场景文件已变化，需要重新加载".into());
                }
                file.seek(SeekFrom::Start(slice.offset))
                    .map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; slice.len];
                file.read_exact(&mut buf).map_err(|e| e.to_string())?;
                Ok(buf)
            }
        }
    }

    pub fn decode_layer(&self, index: usize) -> Result<Option<(u32, u32, Vec<u8>)>, String> {
        let Some(slice) = self.parts.get(index).copied().flatten() else {
            return Ok(None);
        };
        let raw = self.read_slice(slice)?;
        let (w, h, mut pixels) = decode(&raw, index == FIELD)?;
        crate::gpu::prepare_pixels(index, self.format, w, h, &mut pixels);
        Ok(Some((w, h, pixels)))
    }

    pub fn decode_depth(&self, anchor: usize) -> Result<Option<crate::depth::DepthMap>, String> {
        let Some((slice, crc)) = self.depths.get(anchor).copied().flatten() else {
            return Ok(None);
        };
        let raw = self.read_slice(slice)?;
        crate::depth::DepthMap::parse(&raw, crc).map(Some)
    }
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
