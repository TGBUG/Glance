use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use reqwest::Client;

use crate::deepseek_chat::{validate_deepseek_config, DeepSeekChatClient};
use crate::deepseek_ocr::{DeepSeekOcrClient, DeepSeekOcrPurpose};
use crate::error::{AppError, AppResult};
use crate::models::{DeepSeekConfig, OcrTextResult, TranslationPair};
use crate::{ocr_layout, text_render};

pub struct DeepSeekCaptureTranslation {
    pub request_id: String,
    pub rendered_image_base64: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pairs: Vec<TranslationPair>,
}

/// Screenshot translation pipeline: DeepSeek OCR for text + layout boxes,
/// DeepSeek chat for the translation, then local glyph rendering over the
/// original crop. No other translation provider is involved.
pub async fn translate_capture(
    http: Client,
    cfg: &DeepSeekConfig,
    png_bytes: Vec<u8>,
    rgba: &[u8],
    width: u32,
    height: u32,
    from_lang: &str,
    to_lang: &str,
) -> AppResult<DeepSeekCaptureTranslation> {
    // Validate before uploading the screenshot so a bad/empty model cannot
    // burn a paid OCR page before the chat request rejects it.
    validate_deepseek_config(cfg)?;
    let ocr_client = DeepSeekOcrClient::new(http.clone());
    let ocr = ocr_client
        .recognize_image(
            png_bytes,
            "capture.png".to_string(),
            "image/png".to_string(),
            DeepSeekOcrPurpose::RichLayoutRecognition,
            cfg,
        )
        .await?;
    let page = ocr
        .pages
        .first()
        .ok_or_else(|| AppError::Api("DeepSeek OCR 没有返回页面".into()))?;
    if page.finish_reason == "length" {
        return Err(AppError::Api(
            "DeepSeek OCR 输出被截断，请缩小截图选区后重试".into(),
        ));
    }
    let blocks = ocr_layout::parse_blocks(&page.text);
    if blocks.is_empty() {
        return Err(AppError::Api("DeepSeek OCR 未识别到文字".into()));
    }
    let texts = blocks
        .iter()
        .map(|block| block.text.clone())
        .collect::<Vec<_>>();
    let chat_client = DeepSeekChatClient::new(http);
    let translations = chat_client
        .translate_many(&texts, from_lang, to_lang, cfg)
        .await?;
    let rendered = text_render::render_translations(rgba, width, height, &blocks, &translations)?;
    let rendered_image = RgbaImage::from_raw(width, height, rendered.clone())
        .ok_or_else(|| AppError::Capture("生成译文图像失败".into()))?;
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&DynamicImage::ImageRgba8(rendered_image))
        .map_err(AppError::from)?;
    let pairs = blocks
        .iter()
        .zip(translations.into_iter())
        .map(|(block, translated)| TranslationPair {
            source: block.text.clone(),
            target: translated,
        })
        .collect();
    Ok(DeepSeekCaptureTranslation {
        request_id: ocr.id,
        rendered_image_base64: BASE64_STANDARD.encode(&jpeg),
        rgba: rendered,
        width,
        height,
        pairs,
    })
}

/// Screenshot-copy mode: DeepSeek OCR only, no translation request.
pub async fn recognize_capture_text(
    http: Client,
    cfg: &DeepSeekConfig,
    png_bytes: Vec<u8>,
    from_lang: &str,
) -> AppResult<OcrTextResult> {
    let ocr_client = DeepSeekOcrClient::new(http);
    let ocr = ocr_client
        .recognize_image(
            png_bytes,
            "capture.png".to_string(),
            "image/png".to_string(),
            DeepSeekOcrPurpose::TextRecognition,
            cfg,
        )
        .await?;
    let page = ocr
        .pages
        .first()
        .ok_or_else(|| AppError::Api("DeepSeek OCR 没有返回页面".into()))?;
    if page.finish_reason == "length" {
        return Err(AppError::Api(
            "DeepSeek OCR 输出被截断，请缩小截图选区后重试".into(),
        ));
    }
    let text = ocr_layout::plain_text(&page.text).trim().to_string();
    if text.is_empty() {
        return Err(AppError::Api("DeepSeek OCR 未识别到文字".into()));
    }
    Ok(OcrTextResult {
        text,
        request_id: ocr.id,
        lan_from: from_lang.to_string(),
    })
}
