use std::time::Duration;

use reqwest::multipart::{Form, Part};
use reqwest::{Client, StatusCode};
use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::models::DeepSeekConfig;

/// DeepSeek-only fork: OCR is always the official DeepSeek OCR tool endpoint.
/// The API key is the same one configured for DeepSeek chat.
const DEEPSEEK_OCR_URL: &str = "https://api.deepseek.com/v1/tools/ocr";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(200);

#[derive(Debug, Clone, Copy)]
pub enum DeepSeekOcrPurpose {
    /// Clean extracted text, used by the screenshot-copy shortcut.
    TextRecognition,
    /// Text plus layout boxes, used to place translated text back on a screenshot.
    RichLayoutRecognition,
}

impl DeepSeekOcrPurpose {
    fn as_str(self) -> &'static str {
        match self {
            Self::TextRecognition => "text_recognition",
            Self::RichLayoutRecognition => "rich_layout_recognition",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeepSeekOcrPage {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub finish_reason: String,
}

#[derive(Debug, Clone)]
pub struct DeepSeekOcrResponse {
    pub id: String,
    pub pages: Vec<DeepSeekOcrPage>,
}

#[derive(Debug, Deserialize)]
struct RawOcrResponse {
    #[serde(default)]
    id: String,
    #[serde(default)]
    pages: Vec<DeepSeekOcrPage>,
    #[serde(default)]
    error: Option<RawOcrError>,
}

#[derive(Debug, Deserialize)]
struct RawOcrError {
    #[serde(default)]
    message: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    code: String,
}

impl RawOcrError {
    fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.message.is_empty() {
            parts.push(self.message.clone());
        }
        if !self.code.is_empty() {
            parts.push(format!("code={}", self.code));
        }
        if !self.kind.is_empty() {
            parts.push(format!("type={}", self.kind));
        }
        if parts.is_empty() {
            "DeepSeek OCR 返回了未知错误".to_string()
        } else {
            parts.join("; ")
        }
    }
}

pub struct DeepSeekOcrClient {
    http: Client,
    url: String,
}

impl DeepSeekOcrClient {
    pub fn new(http: Client) -> Self {
        Self {
            http,
            url: DEEPSEEK_OCR_URL.to_string(),
        }
    }

    pub async fn recognize_image(
        &self,
        image: Vec<u8>,
        file_name: String,
        mime: String,
        purpose: DeepSeekOcrPurpose,
        cfg: &DeepSeekConfig,
    ) -> AppResult<DeepSeekOcrResponse> {
        if cfg.api_key.trim().is_empty() {
            return Err(AppError::Api("请先在设置中配置 DeepSeek API Key".into()));
        }
        let part = Part::bytes(image)
            .file_name(file_name)
            .mime_str(&mime)
            .map_err(AppError::Mime)?;
        // DeepSeek expects `purpose` before `file` in the multipart body.
        let form = Form::new()
            .text("purpose", purpose.as_str())
            .part("file", part);
        let response = self
            .http
            .post(&self.url)
            .bearer_auth(cfg.api_key.trim())
            .timeout(REQUEST_TIMEOUT)
            .multipart(form)
            .send()
            .await
            .map_err(|e| AppError::Api(format!("DeepSeek OCR 请求失败: {e}")))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| AppError::Api(format!("读取 DeepSeek OCR 响应失败: {e}")))?;
        if !status.is_success() {
            return Err(api_error(status, &body));
        }
        parse_ocr_response(&body)
    }
}

fn parse_ocr_response(body: &str) -> AppResult<DeepSeekOcrResponse> {
    let parsed: RawOcrResponse = serde_json::from_str(body.trim())
        .map_err(|e| AppError::Api(format!("DeepSeek OCR 响应解析失败: {e}")))?;
    if let Some(error) = parsed.error {
        return Err(AppError::Api(format!(
            "DeepSeek OCR 识别失败: {}",
            error.describe()
        )));
    }
    if parsed.pages.is_empty() {
        return Err(AppError::Api("DeepSeek OCR 响应中没有识别结果".into()));
    }
    Ok(DeepSeekOcrResponse {
        id: parsed.id,
        pages: parsed.pages,
    })
}

fn api_error(status: StatusCode, body: &str) -> AppError {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(|message| message.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| body.trim().chars().take(500).collect());
    AppError::Api(format!(
        "DeepSeek OCR 请求失败 (HTTP {}): {message}",
        status.as_u16()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_with_leading_newlines_parses() {
        let body = "\n\n{\"id\":\"ocr-1\",\"page_count\":1,\"pages\":[{\"index\":0,\"text\":\"hello\",\"finish_reason\":\"stop\"}]}";
        let parsed = parse_ocr_response(body).unwrap();
        assert_eq!(parsed.id, "ocr-1");
        assert_eq!(parsed.pages[0].text, "hello");
    }

    #[test]
    fn error_inside_http_200_is_reported() {
        let body = r#"{"error":{"message":"OCR did not finish in time","type":"gateway_timeout_error","code":"gateway_timeout_error"}}"#;
        let error = parse_ocr_response(body).unwrap_err().to_string();
        assert!(error.contains("OCR did not finish in time"), "{error}");
    }
}
