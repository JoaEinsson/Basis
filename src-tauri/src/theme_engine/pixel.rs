use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::BTreeMap;

// Shared pixel-frame v1 geometry. The waterfall is a strip of twelve frames.
const SLOTS: &[(&str, u32, u32)] = &[
    ("sky", 560, 288),
    ("sky-dusk", 560, 288),
    ("moon", 75, 75),
    ("falls", 720, 110),
    ("falls-dusk", 720, 110),
    ("branch", 720, 24),
    ("moss", 720, 24),
    ("wood", 108, 108),
    ("fitting", 52, 52),
    ("leaf", 24, 15),
    ("jade", 30, 30),
    ("iris", 30, 30),
    ("amber", 30, 30),
    ("gem", 24, 24),
    ("timber", 312, 56),
    ("sprig", 46, 34),
    ("fern", 48, 39),
    ("lamp", 24, 36),
    ("word", 61, 23),
    ("picker", 12, 12),
];

pub(super) fn validate(art: &BTreeMap<String, String>) -> Result<(), String> {
    if art.len() > 160 || SLOTS.iter().any(|(key, _, _)| !art.contains_key(*key)) {
        return Err("Incomplete or oversized pixel artwork".into());
    }
    for (key, encoded) in art {
        let icon = key.strip_prefix("icon-").is_some_and(|id| {
            (1..=48).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
        let size = SLOTS.iter().find(|(id, _, _)| key == id);
        if (!icon && size.is_none()) || encoded.len() > if icon { 4096 } else { 160 * 1024 } {
            return Err("Unknown or oversized pixel artwork".into());
        }
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "Invalid pixel artwork encoding")?;
        let (w, h) = dimensions(&bytes).ok_or("Expected a static RGBA PNG")?;
        let matches = match size {
            Some(&(_, width, height)) => (w, h) == (width, height),
            None => w == h && matches!(w, 10 | 12),
        };
        if !matches {
            return Err(format!("Incorrect pixel artwork size for {key}"));
        }
    }
    Ok(())
}

// Check the dimensions and container before decode. Disallow metadata, APNG,
// extra headers, trailing payloads and any format other than 8-bit RGBA.
fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..16)? != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" || bytes.get(24..29)? != [8, 6, 0, 0, 0]
    {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    let mut tail = bytes.get(33..)?;
    let mut data = false;
    while tail.get(4..8)? == b"IDAT" {
        let length = u32::from_be_bytes(tail[..4].try_into().ok()?) as usize;
        data |= length != 0;
        tail = tail.get(length.checked_add(12)?..)?;
    }
    (data && tail == b"\0\0\0\0IEND\xaeB\x60\x82").then_some((width, height))
}

// Decode once at import, not on every catalog refresh.
pub(super) fn check_pixels(art: &BTreeMap<String, String>) -> Result<(), String> {
    for (key, encoded) in art {
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "Invalid pixel artwork encoding")?;
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|_| format!("Corrupt pixel artwork for {key}"))?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use image::{codecs::png::PngEncoder, ColorType, ImageEncoder};
    fn png(w: u32, h: u32) -> String {
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&vec![0; (w * h * 4) as usize], w, h, ColorType::Rgba8)
            .unwrap();
        STANDARD.encode(bytes)
    }
    pub(crate) fn sample() -> BTreeMap<String, String> {
        SLOTS
            .iter()
            .map(|&(id, w, h)| (id.to_owned(), png(w, h)))
            .collect()
    }
    #[test]
    fn rejects_untrusted_pixels() {
        let mut art = sample();
        art.insert("icon-play".into(), png(10, 10));
        validate(&art).unwrap();
        check_pixels(&art).unwrap();
        art.insert("../play".into(), png(10, 10));
        assert!(validate(&art).is_err());
        art.remove("../play");
        art.insert("icon-play".into(), STANDARD.encode(b"<svg/>"));
        assert!(validate(&art).is_err());
        art.insert("icon-play".into(), png(11, 11));
        assert!(validate(&art).is_err());
        art.remove("icon-play");
        let mut bad = STANDARD.decode(&art["sky"]).unwrap();
        bad.push(0);
        art.insert("sky".into(), STANDARD.encode(bad));
        assert!(validate(&art).is_err());
        art.remove("sky");
        assert!(validate(&art).is_err());
    }
}
