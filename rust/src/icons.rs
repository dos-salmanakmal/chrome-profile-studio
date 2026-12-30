// Reading, cropping and writing pictures.
use crate::util::*;
use image::{imageops, ImageFormat, ImageReader, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::Path;

// The middle square of a picture, at the size asked for.
// A project's colour goes by its place in the list.
pub const PROJECT_COLOURS: [&str; 6] = ["#7C8CF8", "#F08A24", "#2FAE84", "#E5537A", "#33A9C4", "#A56EE0"];

pub fn load_square(path: &Path, pixels: u32) -> Res<RgbaImage> {
    let open = ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(text)?;
    let art = open.decode().map_err(|e| format!("That picture could not be read: {e}"))?.to_rgba8();
    let side = art.width().min(art.height());
    let middle = imageops::crop_imm(&art, (art.width() - side) / 2, (art.height() - side) / 2, side, side).to_image();
    Ok(resize(&middle, pixels))
}

// Colours are weighted by how solid they are, so see-through edges do not
// pick up a dark rim.
pub fn resize(art: &RgbaImage, pixels: u32) -> RgbaImage {
    if art.width() == pixels && art.height() == pixels {
        return art.clone();
    }
    let mut weighted = image::Rgba32FImage::new(art.width(), art.height());
    for (to, from) in weighted.pixels_mut().zip(art.pixels()) {
        let [r, g, b, a] = from.0.map(|v| v as f32 / 255.0);
        *to = Rgba([r * a, g * a, b * a, a]);
    }
    let small = imageops::resize(&weighted, pixels, pixels, imageops::FilterType::CatmullRom);
    let mut made = RgbaImage::new(pixels, pixels);
    for (to, from) in made.pixels_mut().zip(small.pixels()) {
        let [r, g, b, a] = from.0;
        let a = a.clamp(0.0, 1.0);
        let plain = |v: f32| if a > 0.0 { ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 };
        *to = Rgba([plain(r), plain(g), plain(b), (a * 255.0).round() as u8]);
    }
    made
}

pub fn png(art: &RgbaImage) -> Res<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    art.write_to(&mut bytes, ImageFormat::Png).map_err(text)?;
    Ok(bytes.into_inner())
}

pub fn save_ico(art: &RgbaImage, path: &Path) -> Res<()> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let frames = SIZES.iter().map(|size| png(&resize(art, *size))).collect::<Res<Vec<_>>>()?;
    let mut file: Vec<u8> = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (size, frame) in SIZES.iter().zip(&frames) {
        let side = (size % 256) as u8; // 0 stands for 256
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend((frame.len() as u32).to_le_bytes());
        file.extend(offset.to_le_bytes());
        offset += frame.len() as u32;
    }
    file.extend(frames.concat());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(text)?;
    }
    write_whole(path, &file)
}

// "#6C5CE7" as its three parts.
pub fn colour(hex: &str) -> Option<[u8; 3]> {
    let number = u32::from_str_radix(hex.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some([(number >> 16) as u8, (number >> 8) as u8, number as u8])
}

// A project's coloured letter, as the list shows it.
pub fn letter_tile(letter: &str, fill: [u8; 3]) -> RgbaImage {
    const SIDE: u32 = 256;
    let white = crate::wins::letter_mask(letter, SIDE as i32, 132, 3).unwrap_or_default();
    RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        // How far this pixel lies outside a square from 8 to 248 with corners
        // of 28.
        let past = |v: u32| ((v as f32 + 0.5 - 128.0).abs() - 92.0).max(0.0);
        let cover = (28.5 - past(x).hypot(past(y))).clamp(0.0, 1.0);
        let ink = white.get((y * SIDE + x) as usize).copied().unwrap_or(0) as f32 / 255.0;
        let mix = |c: u8| (c as f32 + (255.0 - c as f32) * ink).round() as u8;
        Rgba([mix(fill[0]), mix(fill[1]), mix(fill[2]), (cover * 255.0).round() as u8])
    })
}
