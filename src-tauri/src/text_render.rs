use std::sync::OnceLock;

use fontdue::layout::{
    CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, VerticalAlign, WrapStyle,
};
use fontdue::{Font, FontSettings};
use image::RgbaImage;

use crate::error::{AppError, AppResult};
use crate::ocr_layout::{OcrBBox, OcrBlock};

/// Bundled pan-CJK font. It covers the app's Chinese/Japanese/Korean targets
/// and Latin scripts, so screenshots render the same on every OS without
/// depending on fonts installed on the user's machine.
const FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/NotoSansCJKsc-Regular.otf");
const BACKGROUND_ALPHA: u8 = 255;

pub fn render_translations(
    source_rgba: &[u8],
    width: u32,
    height: u32,
    blocks: &[OcrBlock],
    translations: &[String],
) -> AppResult<Vec<u8>> {
    if blocks.len() != translations.len() {
        return Err(AppError::Api("翻译结果数量与 OCR 文本块数量不一致".into()));
    }
    if source_rgba.len() != (width as usize * height as usize * 4) {
        return Err(AppError::Capture("截图像素数据尺寸不匹配".into()));
    }
    let original = RgbaImage::from_raw(width, height, source_rgba.to_vec())
        .ok_or_else(|| AppError::Capture("截图像素数据无法解析".into()))?;
    let mut image = original.clone();
    let fonts = bundled_fonts();
    for (block, translation) in blocks.iter().zip(translations) {
        let Some((x1, y1, x2, y2)) = pixel_rect(&block.bbox, width, height) else {
            continue;
        };
        if translation.trim().is_empty() {
            continue;
        }
        draw_block(
            &original,
            &mut image,
            width,
            height,
            (x1, y1, x2, y2),
            translation,
            fonts,
        );
    }
    Ok(image.into_raw())
}

fn bundled_fonts() -> &'static [Font] {
    static FONTS: OnceLock<Vec<Font>> = OnceLock::new();
    FONTS.get_or_init(|| {
        vec![Font::from_bytes(FONT_BYTES, FontSettings::default())
            .expect("bundled Noto Sans CJK SC font must be readable")]
    })
}

fn pixel_rect(bbox: &OcrBBox, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let scale_x = width as f64 / 1000.0;
    let scale_y = height as f64 / 1000.0;
    let raw_x1 = bbox.x1 * scale_x;
    let raw_y1 = bbox.y1 * scale_y;
    let raw_x2 = bbox.x2 * scale_x;
    let raw_y2 = bbox.y2 * scale_y;
    let box_width = (raw_x2 - raw_x1).max(0.0);
    // DeepSeek's layout boxes are tight and can clip the final glyph(s) of a
    // line (a trailing "sh" stayed visible in our real-API check). Extend the
    // background a little, mostly to the right, while keeping the extension
    // proportional for tiny boxes so it cannot swallow a neighbouring column.
    let expand_left = (width as f64 * 0.002).min(box_width * 0.05);
    let expand_right = (width as f64 * 0.015).min(box_width * 0.12);
    let x1 = (raw_x1 - expand_left).floor().clamp(0.0, width as f64) as u32;
    let y1 = raw_y1.floor().clamp(0.0, height as f64) as u32;
    let x2 = (raw_x2 + expand_right).ceil().clamp(0.0, width as f64) as u32;
    let y2 = raw_y2.ceil().clamp(0.0, height as f64) as u32;
    if x2 <= x1 + 1 || y2 <= y1 + 1 {
        None
    } else {
        Some((x1, y1, x2, y2))
    }
}

fn draw_block(
    original: &RgbaImage,
    image: &mut RgbaImage,
    width: u32,
    height: u32,
    (x1, y1, x2, y2): (u32, u32, u32, u32),
    translation: &str,
    fonts: &[Font],
) {
    let font = &fonts[0];
    let background = background_color(original, x1, y1, x2, y2);
    let dark_background = luminance(background) < 140.0;
    let text_color = if dark_background {
        [248u8, 248, 248]
    } else {
        [22u8, 22, 22]
    };

    let pixels = image.as_mut();
    for y in y1..y2 {
        for x in x1..x2 {
            blend_pixel(
                pixels,
                width,
                height,
                x as i32,
                y as i32,
                background,
                BACKGROUND_ALPHA,
            );
        }
    }

    let padding = if x2 - x1 > 14 && y2 - y1 > 14 {
        3.0
    } else {
        1.0
    };
    let available_width = (x2 - x1) as f32 - padding * 2.0;
    let available_height = (y2 - y1) as f32 - padding * 2.0;
    if available_width <= 1.0 || available_height <= 2.0 {
        return;
    }

    let Some(text) = sanitize_text(translation, font) else {
        return;
    };
    let max_size = available_height.min(40.0).max(6.0);
    let min_size = 6.0f32;
    let Some((layout, _size)) = fit_layout(
        fonts,
        &text,
        available_width,
        available_height,
        max_size,
        min_size,
    ) else {
        return;
    };

    let origin_x = x1 as i32 + padding as i32;
    let origin_y = y1 as i32 + padding as i32;
    for glyph in layout.glyphs() {
        if glyph.parent.is_control() {
            continue;
        }
        let (metrics, bitmap) = font.rasterize_config(glyph.key);
        let glyph_x = origin_x + glyph.x.round() as i32;
        let glyph_y = origin_y + glyph.y.round() as i32;
        for by in 0..metrics.height {
            let py = glyph_y + by as i32;
            if py < y1 as i32 || py >= y2 as i32 {
                continue;
            }
            for bx in 0..metrics.width {
                let coverage = bitmap[by * metrics.width + bx];
                if coverage == 0 {
                    continue;
                }
                let px = glyph_x + bx as i32;
                if px < x1 as i32 || px >= x2 as i32 {
                    continue;
                }
                blend_pixel(pixels, width, height, px, py, text_color, coverage);
            }
        }
    }
}

fn fit_layout(
    fonts: &[Font],
    text: &str,
    max_width: f32,
    max_height: f32,
    max_size: f32,
    min_size: f32,
) -> Option<(Layout, f32)> {
    let mut size = max_size.max(min_size);
    let mut fallback = None;
    while size >= min_size - 0.001 {
        let layout = layout_text(fonts, text, size, max_width);
        let (used_width, used_height) = layout_extent(&layout);
        if used_width <= max_width + 0.5 && used_height <= max_height + 0.5 {
            return Some((layout, size));
        }
        fallback = Some((layout, size));
        size -= 1.0;
    }
    fallback
}

fn layout_text(fonts: &[Font], text: &str, size: f32, max_width: f32) -> Layout {
    let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
    layout.reset(&LayoutSettings {
        max_width: Some(max_width),
        max_height: None,
        horizontal_align: HorizontalAlign::Left,
        vertical_align: VerticalAlign::Top,
        line_height: 1.16,
        wrap_style: WrapStyle::Word,
        wrap_hard_breaks: true,
        ..LayoutSettings::default()
    });
    layout.append(fonts, &TextStyle::new(text, size, 0));
    layout
}

fn layout_extent(layout: &Layout) -> (f32, f32) {
    let mut width = 0.0f32;
    let mut height = 0.0f32;
    for glyph in layout.glyphs() {
        if glyph.parent.is_control() {
            continue;
        }
        width = width.max(glyph.x + glyph.width as f32);
        height = height.max(glyph.y + glyph.height as f32);
    }
    (width, height)
}

fn sanitize_text(text: &str, font: &Font) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    for character in text.trim().chars() {
        if character == '\n' {
            output.push('\n');
        } else if character.is_control() {
            continue;
        } else if font.has_glyph(character) {
            output.push(character);
        }
    }
    let output = output.trim().to_string();
    if output.is_empty() {
        None
    } else {
        Some(output)
    }
}

/// Estimate the box background rather than its mean: a text line can pull a
/// plain average noticeably toward the glyph colour, turning a white card into
/// a grey rectangle. The median luminance is usually the background, so only
/// pixels close to it contribute to the sampled colour.
fn background_color(image: &RgbaImage, x1: u32, y1: u32, x2: u32, y2: u32) -> [u8; 3] {
    let mut histogram = [0u64; 256];
    let mut total = 0u64;
    for y in y1..y2 {
        for x in x1..x2 {
            let pixel = image.get_pixel(x, y);
            let index = luminance([pixel[0], pixel[1], pixel[2]])
                .round()
                .clamp(0.0, 255.0) as usize;
            histogram[index] += 1;
            total += 1;
        }
    }
    if total == 0 {
        return [255, 255, 255];
    }

    let mut cumulative = 0u64;
    let mut median = 0usize;
    for (index, count) in histogram.iter().enumerate() {
        cumulative += count;
        if cumulative * 2 >= total {
            median = index;
            break;
        }
    }

    let mut sums = [0u64; 3];
    let mut count = 0u64;
    for y in y1..y2 {
        for x in x1..x2 {
            let pixel = image.get_pixel(x, y);
            let value = luminance([pixel[0], pixel[1], pixel[2]]);
            if (value - median as f32).abs() <= 28.0 {
                sums[0] += pixel[0] as u64;
                sums[1] += pixel[1] as u64;
                sums[2] += pixel[2] as u64;
                count += 1;
            }
        }
    }

    if count == 0 {
        // Extremely noisy region: fall back to every pixel.
        for y in y1..y2 {
            for x in x1..x2 {
                let pixel = image.get_pixel(x, y);
                sums[0] += pixel[0] as u64;
                sums[1] += pixel[1] as u64;
                sums[2] += pixel[2] as u64;
                count += 1;
            }
        }
    }
    [
        (sums[0] / count) as u8,
        (sums[1] / count) as u8,
        (sums[2] / count) as u8,
    ]
}

fn luminance(rgb: [u8; 3]) -> f32 {
    0.2126 * rgb[0] as f32 + 0.7152 * rgb[1] as f32 + 0.0722 * rgb[2] as f32
}

fn blend_pixel(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    color: [u8; 3],
    alpha: u8,
) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let index = ((y as u32 * width + x as u32) * 4) as usize;
    let alpha = alpha as u32;
    let inverse = 255 - alpha;
    for channel in 0..3 {
        pixels[index + channel] = ((color[channel] as u32 * alpha
            + pixels[index + channel] as u32 * inverse)
            / 255) as u8;
    }
    pixels[index + 3] = 255;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_translation_into_its_box() {
        let width = 320;
        let height = 120;
        let mut source = vec![255u8; (width * height * 4) as usize];
        for chunk in source.chunks_exact_mut(4) {
            chunk[3] = 255;
        }
        let blocks = vec![OcrBlock {
            kind: "text".to_string(),
            text: "Hello world".to_string(),
            bbox: OcrBBox {
                x1: 50.0,
                y1: 100.0,
                x2: 900.0,
                y2: 500.0,
            },
        }];
        let translations = vec!["你好，世界\nHello world".to_string()];
        let rendered = render_translations(&source, width, height, &blocks, &translations).unwrap();
        assert_eq!(rendered.len(), source.len());
        assert_ne!(rendered, source);
        let changed = rendered
            .chunks_exact(4)
            .zip(source.chunks_exact(4))
            .filter(|(left, right)| left != right)
            .count();
        assert!(changed > 100, "expected rendered glyphs to change pixels");
    }

    #[test]
    fn background_estimate_ignores_dark_text_pixels() {
        let mut image = RgbaImage::from_pixel(100, 100, image::Rgba([250, 250, 250, 255]));
        for x in 10..90 {
            for y in 45..55 {
                image.put_pixel(x, y, image::Rgba([10, 10, 10, 255]));
            }
        }
        let background = background_color(&image, 0, 0, 100, 100);
        assert!(background[0] > 220, "background was {background:?}");
        assert!(background[1] > 220, "background was {background:?}");
        assert!(background[2] > 220, "background was {background:?}");
    }
}
