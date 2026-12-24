use serde::Deserialize;
use std::io::Cursor;
pub static BUILTIN: &[u8] = include_bytes!("../mountain.atmos");
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    format: u32,
    pub id: String,
    pub name: String,
    pub version: u32,
    pub exposure: f32,
    layers: [String; 8],
    lengths: [usize; 8],
}
pub fn parse(bytes: &[u8]) -> Result<(Manifest, [&[u8]; 8]), String> {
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
    if m.format != 1
        || m.version == 0
        || m.id.is_empty()
        || m.id.len() > 48
        || !m.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == 45)
        || m.name.trim().is_empty()
        || m.name.len() > 100
        || m.name.contains(char::is_control)
        || !(0.5..=1.5).contains(&m.exposure)
        || m.layers
            != [
                "clear",
                "spring",
                "autumn",
                "winter",
                "snow",
                "mist",
                "night",
                "snowfield",
            ]
    {
        return Err(bad.into());
    }
    let mut rest = &bytes[end + 1..];
    let mut parts = [&[][..]; 8];
    for (part, len) in parts.iter_mut().zip(m.lengths) {
        (*part, rest) = rest.split_at_checked(len).ok_or(bad)?;
    }
    if !rest.is_empty() {
        return Err(bad.into());
    }
    Ok((m, parts))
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
    for (i, b) in parse(BUILTIN).unwrap().1.into_iter().enumerate() {
        decode(b, i == 7).unwrap();
    }
}
