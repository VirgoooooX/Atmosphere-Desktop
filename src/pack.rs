use serde::Deserialize;
use std::io::Cursor;
pub static BUILTIN: &[u8] = include_bytes!("../assets/scenes/mountain.atmos");
pub static LIGHTHOUSE: &[u8] = include_bytes!("../assets/scenes/lighthouse-coast.atmos");
pub static ALPINE_MEADOW: &[u8] = include_bytes!("../assets/scenes/alpine-meadow.atmos");

pub struct BuiltinScene {
    pub id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub bytes: &'static [u8],
}
// Static compressed source only: Renderer decodes the selected scene on demand, not this catalog.
pub static BUILTINS: [BuiltinScene; 3] = [
    BuiltinScene {
        id: "mountain",
        name: "山谷林海",
        version: 5,
        bytes: BUILTIN,
    },
    BuiltinScene {
        id: "lighthouse-coast",
        name: "灯塔海岸",
        version: 4,
        bytes: LIGHTHOUSE,
    },
    BuiltinScene {
        id: "alpine-meadow",
        name: "雪山草甸",
        version: 3,
        bytes: ALPINE_MEADOW,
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
    if !matches!(m.format, 1..=5)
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
        3 | 4 | 5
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
/// Format4 compatibility: one clear map. Format5: strict ordered descriptor table,
/// each ATDP1 blob independently CRC-bound to its snow anchor and shared ordered
/// image/mask payload. Malformed lengths invalidate all offsets; an individual
/// bad blob CRC invalidates only its own anchor. Missing anchors remain None.
pub fn depth_attachments<'a>(bytes: &'a [u8], m: &Manifest) -> [Option<(&'a [u8], u32)>; 4] {
    if m.format == 4 {
        return [depth_attachment(bytes, m), None, None, None];
    }
    fn parse_many<'a>(bytes: &'a [u8], m: &Manifest) -> Option<[Option<(&'a [u8], u32)>; 4]> {
        if m.format != 5 {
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
        let mut rest = bytes.get(end..)?;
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
        (3, "mountain", 5)
    );
    // Full layer decoding is covered by builtin_catalog_integrity.
    assert_eq!(
        layers[SKY],
        include_bytes!("../assets/scenes/mountain-sky.webp")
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
