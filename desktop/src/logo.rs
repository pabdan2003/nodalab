//! Title blocks store a PNG in base64, shared with the original .csin reader.
use base64::{Engine, engine::general_purpose::STANDARD};
use iced::widget::image::Handle;
use std::{cell::RefCell, io::Cursor, path::Path};

const LIMIT: usize = 16 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg"];

fn decode(png: &[u8], gray: bool) -> Option<Handle> {
    let mut reader = image::io::Reader::with_format(Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut rgba = reader.decode().ok()?.into_rgba8();
    if gray {
        for pixel in rgba.pixels_mut() {
            let [r, g, b, _] = pixel.0;
            let v =
                (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64).round_ties_even() as u8;
            pixel.0[..3].fill(v);
        }
    }
    Some(Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

pub fn load(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut data = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > LIMIT {
        return None;
    }
    let data = if data.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_to_png(&data)?
    } else {
        data
    };
    decode(&data, false)?;
    Some(STANDARD.encode(data))
}

pub(crate) fn jpeg_to_png(jpeg: &[u8]) -> Option<Vec<u8>> {
    use image::{ImageEncoder, codecs::png::PngEncoder};
    use std::io::{Error, ErrorKind, Write};
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

    struct BoundedPng(Vec<u8>);
    impl Write for BoundedPng {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > LIMIT - self.0.len() {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "PNG logo exceeds 16 MiB",
                ));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    if jpeg.len() > LIMIT {
        return None;
    }
    let options = DecoderOptions::new_safe()
        .set_max_width(MAX_DIMENSION as usize)
        .set_max_height(MAX_DIMENSION as usize)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    if width == 0
        || height == 0
        || width > MAX_DIMENSION as usize
        || height > MAX_DIMENSION as usize
    {
        return None;
    }
    let (color, channels) = match decoder.output_colorspace()? {
        ColorSpace::RGB => (image::ColorType::Rgb8, 3),
        ColorSpace::Luma => (image::ColorType::L8, 1),
        _ => return None,
    };
    let size = width.checked_mul(height)?.checked_mul(channels)?;
    if decoder.output_buffer_size()? != size {
        return None;
    }
    let mut pixels = vec![0_u8; size];
    decoder.decode_into(&mut pixels).ok()?;
    // Store original pixel orientation, as in Qt. Don't copy EXIF or profile metadata.
    let mut png = BoundedPng(Vec::new());
    PngEncoder::new(&mut png)
        .write_image(&pixels, width as u32, height as u32, color)
        .ok()?;
    Some(png.0)
}

#[derive(Default)]
pub struct Cache(RefCell<(String, bool, Option<Handle>)>);
impl Cache {
    pub fn get(&self, data: &str, gray: bool) -> Option<Handle> {
        if data.is_empty() || data.len() > LIMIT.div_ceil(3) * 4 {
            return None;
        }
        let mut cache = self.0.borrow_mut();
        if cache.0 != data || cache.1 != gray {
            let handle = STANDARD
                .decode(data)
                .ok()
                .and_then(|bytes| decode(&bytes, gray));
            *cache = (data.to_owned(), gray, handle);
        }
        cache.2.clone()
    }
}

#[test]
fn logo_read_and_monochrome() {
    let path = Path::new("../nodalab/assets/nodalab.png");
    let data = load(path).unwrap();
    assert_eq!(
        STANDARD.decode(&data).unwrap(),
        std::fs::read(path).unwrap()
    );
    let cache = Cache::default();
    assert!(cache.get(&data, false).is_some());
    assert!(cache.get(&data, true).is_some());
    assert!(cache.get("not a PNG", true).is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // Synthetic 16×8 two-color progressive JPEG, generated for this test.
    const JPEG: &str = concat!(
        "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJ",
        "BwYGCAsICQoKCgoKBggLDAsKDAkKCgr/2wBDAQICAgICAgUDAwUKBwYHCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoK",
        "CgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgr/wgARCAAIABADAREAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAA",
        "Bgf/xAAWAQEBAQAAAAAAAAAAAAAAAAAIBgn/2gAMAwEAAhADEAAAAZnHsgW4M9//xAAUEAEAAAAAAAAAAAAAAAAA",
        "AAAQ/9oACAEBAAEFAj//xAAUEQEAAAAAAAAAAAAAAAAAAAAQ/9oACAEDAQE/AT//xAAUEQEAAAAAAAAAAAAAAAAA",
        "AAAQ/9oACAECAQE/AT//xAAUEAEAAAAAAAAAAAAAAAAAAAAQ/9oACAEBAAY/Aj//xAAUEAEAAAAAAAAAAAAAAAAA",
        "AAAQ/9oACAEBAAE/IT//2gAMAwEAAgADAAAAEAP/xAAUEQEAAAAAAAAAAAAAAAAAAAAQ/9oACAEDAQE/ED//xAAU",
        "EQEAAAAAAAAAAAAAAAAAAAAQ/9oACAECAQE/ED//xAAUEAEAAAAAAAAAAAAAAAAAAAAQ/9oACAEBAAE/ED//2Q==",
    );

    #[test]
    fn jpeg_logo_survives_csin_roundtrip_in_color_and_monochrome() {
        let jpeg = STANDARD.decode(JPEG).unwrap();
        let cache = Cache::default();
        for ext in [".jpg", ".jpeg"] {
            let mut file = tempfile::Builder::new().suffix(ext).tempfile().unwrap();
            file.write_all(&jpeg).unwrap();
            let data = load(file.path()).unwrap();
            assert!(
                STANDARD
                    .decode(&data)
                    .unwrap()
                    .starts_with(b"\x89PNG\r\n\x1a\n")
            );
            let document = serde_json::json!({"version":"2.1","format":"nodalab-schematic","sheets":[
                {"name":"Main","components":[],"wires":[],"title_block":{
                    "logo_data":data,"logo_mode":"monochrome"}}
            ]});
            let saved = tempfile::Builder::new().suffix(".csin").tempfile().unwrap();
            crate::document::atomic_write(saved.path(), &serde_json::to_vec(&document).unwrap())
                .unwrap();
            let restored = crate::document::parse(&std::fs::read(saved.path()).unwrap()).unwrap();
            let stored = &restored["sheets"][0]["title_block"];
            assert_eq!(stored["logo_mode"], "monochrome");
            let pixel = |gray: bool, x: usize| {
                let Handle::Rgba {
                    width,
                    height,
                    pixels,
                    ..
                } = cache
                    .get(stored["logo_data"].as_str().unwrap(), gray)
                    .unwrap()
                else {
                    panic!("expected decoded pixels")
                };
                assert_eq!((width, height), (16, 8));
                let i = 4 * (3 * width as usize + x);
                <[u8; 4]>::try_from(&pixels[i..i + 4]).unwrap()
            };
            let [r, g, b, a] = pixel(false, 3);
            assert!(r > 210 && g < 50 && b < 65 && a == 255);
            let [r, g, b, a] = pixel(false, 13);
            assert!(r < 40 && g < 80 && b > 200 && a == 255);
            let [r, g, b, a] = pixel(true, 3);
            assert!(r > 0 && r == g && g == b && a == 255);
            assert_eq!(pixel(true, 13)[..3], [pixel(true, 13)[0]; 3]);
        }
    }

    // Synthetic grayscale (EXIF rotation) and CMYK JPEGs.
    const GRAY: &str = concat!(
        "/9j/4AAQSkZJRgABAQAAAQABAAD/4QAiRXhpZgAATU0AKgAAAAgAAQESAAMAAAABAAYAAAAAAAD/2wBDAAIBAQEB",
        "AQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAI",
        "ABABAREA/8QAFQABAQAAAAAAAAAAAAAAAAAACQr/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/9oACAEBAAA/ACzU0P/Z",
    );
    const CMYK: &str = concat!(
        "/9j/7gAOQWRvYmUAZAAAAAAA/9sAQwACAQEBAQECAQEBAgICAgIEAwICAgIFBAQDBAYFBgYGBQYGBgcJCAYHCQcG",
        "BggLCAkKCgoKCgYICwwLCgwJCgoK/8AAFAgACAAQBEMRAE0RAFkRAEsRAP/EABYAAQEBAAAAAAAAAAAAAAAAAAoA",
        "Cf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAOBEMATQBZAEsAAD8A38H/AB/2/gAaP8T/2Q==",
    );
    const CMYK_PROGRESSIVE: &str = concat!(
        "/9j/7gAOQWRvYmUAZAAAAAAA/9sAQwACAQEBAQECAQEBAgICAgIEAwICAgIFBAQDBAYFBgYGBQYGBgcJCAYHCQcG",
        "BggLCAkKCgoKCgYICwwLCgwJCgoK/8IAFAgACAAQBEMRAE0RAFkRAEsRAP/EABYAAQEBAAAAAAAAAAAAAAAAAAkA",
        "CP/aAA4EQwBNAFkASwAAAAHfx/n/AL+AGf6//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBQwABBQI//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBTQABBQI//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBWQABBQI//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBSwABBQI//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBQwAGPwI//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBTQAGPwI//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBWQAGPwI//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBSwAGPwI//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBQwABPyE//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBTQABPyE//8QAFBABAAAAAAAAAAAAAAAAAAAAEP/aAAgBWQABPyE//8QAFBAB",
        "AAAAAAAAAAAAAAAAAAAAEP/aAAgBSwABPyE//9oADgRDAE0AWQBLAAAAEAD/xAAUEAEAAAAAAAAAAAAAAAAAAAAQ",
        "/9oACAFDAAE/ED//xAAUEAEAAAAAAAAAAAAAAAAAAAAQ/9oACAFNAAE/ED//xAAUEAEAAAAAAAAAAAAAAAAAAAAQ",
        "/9oACAFZAAE/ED//xAAUEAEAAAAAAAAAAAAAAAAAAAAQ/9oACAFLAAE/ED//2Q==",
    );

    #[test]
    fn grayscale_and_cmyk_jpeg_decode_without_losing_dimensions() {
        for (fixture, expected) in [
            (GRAY, [[45, 45, 45], [199, 199, 199]]),
            (CMYK, [[255, 0, 0], [0, 0, 255]]),
            (CMYK_PROGRESSIVE, [[255, 0, 0], [0, 0, 255]]),
        ] {
            let png = jpeg_to_png(&STANDARD.decode(fixture).unwrap()).unwrap();
            let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                .unwrap()
                .into_rgb8();
            // The grayscale fixture includes EXIF orientation 6; Qt reads file pixels as stored.
            assert_eq!(image.dimensions(), (16, 8));
            for (x, rgb) in [3, 13].into_iter().zip(expected) {
                assert!(
                    image
                        .get_pixel(x, 3)
                        .0
                        .into_iter()
                        .zip(rgb)
                        .all(|(actual, expected)| actual.abs_diff(expected) <= 5)
                );
            }
        }
    }

    #[test]
    fn truncated_or_oversized_jpeg_is_rejected() {
        let mut jpeg = STANDARD.decode(JPEG).unwrap();
        assert!(jpeg_to_png(&jpeg[..24]).is_none());
        let frame = jpeg.windows(2).position(|b| b == [0xff, 0xc2]).unwrap();
        jpeg[frame + 7..frame + 9].copy_from_slice(&4097_u16.to_be_bytes());
        assert!(jpeg_to_png(&jpeg).is_none());
    }
}
