use serde::Deserialize;
use std::io::Cursor;
pub static BUILTIN: &[u8] = include_bytes!("../mountain.atmos");
pub static LIGHTHOUSE: &[u8] = include_bytes!("../lighthouse-coast.atmos");

pub struct BuiltinScene {
    pub id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub bytes: &'static [u8],
}
// Static compressed source only: Renderer decodes the selected scene on demand, not this catalog.
pub static BUILTINS: [BuiltinScene; 2] = [
    BuiltinScene {
        id: "mountain",
        name: "山林",
        version: 3,
        bytes: BUILTIN,
    },
    BuiltinScene {
        id: "lighthouse-coast",
        name: "灯塔海岸",
        version: 3,
        bytes: LIGHTHOUSE,
    },
];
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
            ("mountain", 2) | ("lighthouse-coast", 4)
        ));
        if entry.id == "lighthouse-coast" {
            let (raw, crc) = depth_attachment(entry.bytes, &m).unwrap();
            let map = crate::depth::DepthMap::parse(raw, crc).unwrap();
            assert_eq!((map.width, map.height), (960, 540));
            assert_eq!(map.codes.iter().filter(|&&q| q < 65535).count(), 262933);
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
    if !matches!(m.format, 1..=4)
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
        3 | 4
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
    if (m.format < 4 && !rest.is_empty()) || rest.len() > MAX_DEPTH_BLOB {
        return Err(bad.into());
    }
    Ok((m, parts))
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
pub fn decode(data: &[u8], mask: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    if dec.is_animated()
        || (!mask && (w, h) != (3840, 2160))
        || (mask && (w, h) != (640, 360) && (w, h) != (3840, 2160))
    {
        return Err(format!("无效图层 {w}×{h}"));
    }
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
        (2, "mountain", 3)
    );
    assert!(layers[FIELD].is_empty());
    assert!(!layers[SKY].is_empty());
    for (i, b) in layers.into_iter().enumerate() {
        if !b.is_empty() {
            decode(b, i == FIELD).unwrap();
        }
    }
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

#[test]
fn optional_depth_attachment_contract() {
    let good = LIGHTHOUSE;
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
