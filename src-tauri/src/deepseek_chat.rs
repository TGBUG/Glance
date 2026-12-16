use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::{
    default_deepseek_auto_prompt, default_deepseek_prompt, DeepSeekConfig, TextTranslationResult,
};

/// This fork talks only to DeepSeek. The endpoint is intentionally not a
/// user setting, unlike the generic fork's `baseUrl` field.
const DEEPSEEK_CHAT_URL: &str = "https://api.deepseek.com/chat/completions";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_TOKENS: u32 = 16_384;
const BATCH_MAX_CHARS: usize = 6_000;

pub struct DeepSeekChatClient {
    http: Client,
    url: String,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    max_tokens: u32,
    thinking: ThinkingMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
}

#[derive(Serialize)]
struct ThinkingMode {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize, Deserialize, Clone)]
struct ChatMessage {
    role: String,
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
    finish_reason: Option<String>,
}

#[derive(Serialize)]
struct BatchInput<'a> {
    items: Vec<BatchItem<'a>>,
}

#[derive(Serialize)]
struct BatchItem<'a> {
    id: usize,
    text: &'a str,
}

impl DeepSeekChatClient {
    pub fn new(http: Client) -> Self {
        Self {
            http,
            url: DEEPSEEK_CHAT_URL.to_string(),
        }
    }

    /// Translate one piece of text, e.g. the main window text box.
    pub async fn translate(
        &self,
        text: &str,
        from: &str,
        to: &str,
        cfg: &DeepSeekConfig,
    ) -> AppResult<TextTranslationResult> {
        validate_deepseek_config(cfg)?;
        let content = self
            .complete(system_prompt(from, to, cfg), text.to_string(), None, cfg)
            .await?;
        let translated = content.trim().to_string();
        if translated.is_empty() {
            return Err(AppError::Api("DeepSeek 返回了空翻译".into()));
        }
        Ok(TextTranslationResult {
            translated_text: translated,
            from_lang_detected: from.to_string(),
            alternatives: Vec::new(),
        })
    }

    /// Translate all screenshot OCR blocks with as few chat requests as
    /// possible. The result vector is aligned with `texts`.
    pub async fn translate_many(
        &self,
        texts: &[String],
        from: &str,
        to: &str,
        cfg: &DeepSeekConfig,
    ) -> AppResult<Vec<String>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        validate_deepseek_config(cfg)?;
        let base_prompt = system_prompt(from, to, cfg);
        let mut translated = Vec::with_capacity(texts.len());
        for chunk in chunk_indices(texts, BATCH_MAX_CHARS) {
            let slice = &texts[chunk.clone()];
            match self.translate_batch_chunk(slice, &base_prompt, cfg).await {
                Ok(part) => translated.extend(part),
                Err(batch_error) => {
                    tracing::warn!(
                        "DeepSeek batch translation failed ({batch_error}); retrying {} items individually",
                        slice.len()
                    );
                    for text in slice {
                        translated.push(self.translate(text, from, to, cfg).await?.translated_text);
                    }
                }
            }
        }
        Ok(translated)
    }

    async fn translate_batch_chunk(
        &self,
        texts: &[String],
        base_prompt: &str,
        cfg: &DeepSeekConfig,
    ) -> AppResult<Vec<String>> {
        let prompt = batch_system_prompt(base_prompt);
        let items = texts
            .iter()
            .enumerate()
            .map(|(id, text)| BatchItem { id, text })
            .collect();
        let input = serde_json::to_string(&BatchInput { items })
            .map_err(|e| AppError::Api(format!("DeepSeek 请求构造失败: {e}")))?;
        let content = self
            .complete(
                prompt,
                input,
                Some(ResponseFormat {
                    kind: "json_object",
                }),
                cfg,
            )
            .await?;
        parse_batch_translations(&content, texts.len())
            .ok_or_else(|| AppError::Api("DeepSeek 返回的批量翻译格式不正确".into()))
    }

    async fn complete(
        &self,
        system_prompt: String,
        user_prompt: String,
        response_format: Option<ResponseFormat>,
        cfg: &DeepSeekConfig,
    ) -> AppResult<String> {
        let request = ChatRequest {
            model: cfg.model.trim().to_string(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system_prompt,
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: user_prompt,
                },
            ],
            temperature: 0.2,
            max_tokens: MAX_TOKENS,
            thinking: ThinkingMode { kind: "disabled" },
            response_format,
        };
        let body = self
            .http
            .post(&self.url)
            .bearer_auth(cfg.api_key.trim())
            .timeout(REQUEST_TIMEOUT)
            .json(&request)
            .send()
            .await
            .map_err(|e| AppError::Api(format!("DeepSeek 请求失败: {e}")))?;
        let status = body.status();
        let text = body
            .text()
            .await
            .map_err(|e| AppError::Api(format!("读取 DeepSeek 响应失败: {e}")))?;
        if !status.is_success() {
            return Err(api_error(status, &text));
        }
        let parsed: ChatResponse = serde_json::from_str(&text)
            .map_err(|e| AppError::Api(format!("DeepSeek 响应解析失败: {e}")))?;
        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| AppError::Api("DeepSeek 响应中没有 choices".into()))?;
        if choice.finish_reason.as_deref() == Some("length") {
            return Err(AppError::Api(
                "DeepSeek 输出被截断，请缩小内容后重试".into(),
            ));
        }
        Ok(choice.message.content)
    }
}

pub(crate) fn validate_deepseek_config(cfg: &DeepSeekConfig) -> AppResult<()> {
    if cfg.api_key.trim().is_empty() {
        return Err(AppError::Api("请先在设置中配置 DeepSeek API Key".into()));
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err(AppError::Api(
            "请先在设置中填写 DeepSeek 模型（如 deepseek-flash）".into(),
        ));
    }
    if !model.starts_with("deepseek") {
        return Err(AppError::Api(format!(
            "此版本仅支持 DeepSeek 官方模型，当前模型为「{model}」；请改为 deepseek-flash 或 deepseek-v4-pro"
        )));
    }
    Ok(())
}

fn system_prompt(from: &str, to: &str, cfg: &DeepSeekConfig) -> String {
    let template = if from == "auto" {
        if cfg.auto_prompt.trim().is_empty() {
            default_deepseek_auto_prompt()
        } else {
            cfg.auto_prompt.clone()
        }
    } else if cfg.prompt.trim().is_empty() {
        default_deepseek_prompt()
    } else {
        cfg.prompt.clone()
    };
    template
        .replace("{from}", lang_label(from))
        .replace("{to}", lang_label(to))
}

fn batch_system_prompt(base: &str) -> String {
    let mut prompt = String::with_capacity(base.len() + 420);
    prompt.push_str(base);
    prompt.push_str(
        "\n\nThe user will send a JSON object with an \"items\" array. Each item has a numeric \"id\" and a \"text\". Translate every item's text. Return one JSON object in the form {\"translations\":[{\"id\":0,\"text\":\"...\"}]}. Include every id exactly once, in the same order; do not merge, omit, or reorder items. Preserve line breaks inside a translation. Return only valid JSON.",
    );
    prompt
}

fn parse_batch_translations(content: &str, expected: usize) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(content.trim()).ok()?;
    let array = value.get("translations")?.as_array()?;
    if array.len() != expected {
        return None;
    }
    let mut out = vec![String::new(); expected];
    let mut seen = vec![false; expected];
    for (position, item) in array.iter().enumerate() {
        let (id, text) = match item {
            serde_json::Value::Object(map) => {
                let id = map.get("id")?.as_u64()? as usize;
                let text = map.get("text")?.as_str()?.to_string();
                (id, text)
            }
            serde_json::Value::String(text) => (position, text.clone()),
            _ => return None,
        };
        if id >= expected || seen[id] {
            return None;
        }
        out[id] = text;
        seen[id] = true;
    }
    if seen.into_iter().all(|value| value) && out.iter().all(|text| !text.trim().is_empty()) {
        Some(out)
    } else {
        None
    }
}

fn chunk_indices(texts: &[String], max_chars: usize) -> Vec<std::ops::Range<usize>> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut chars = 0;
    for (index, text) in texts.iter().enumerate() {
        let length = text.chars().count();
        if index > start && chars + length > max_chars {
            chunks.push(start..index);
            start = index;
            chars = length;
        } else {
            chars += length;
        }
    }
    if start < texts.len() {
        chunks.push(start..texts.len());
    }
    chunks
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
        "DeepSeek 请求失败 (HTTP {}): {message}",
        status.as_u16()
    ))
}

fn lang_label(code: &str) -> &str {
    match code {
        "auto" => "auto-detect",
        "zh-CHS" => "Simplified Chinese",
        "zh-CHT" => "Traditional Chinese",
        "en" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        "fr" => "French",
        "de" => "German",
        "ru" => "Russian",
        "es" => "Spanish",
        _ => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_reply_is_mapped_back_by_id() {
        let reply = r#"{"translations":[{"id":1,"text":"b"},{"id":0,"text":"a"}]}"#;
        assert_eq!(
            parse_batch_translations(reply, 2),
            Some(vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn batch_reply_must_cover_every_item() {
        let reply = r#"{"translations":[{"id":0,"text":"a"}]}"#;
        assert_eq!(parse_batch_translations(reply, 2), None);
    }

    #[test]
    fn chunks_split_on_character_budget() {
        let texts = vec!["a".repeat(4), "b".repeat(4), "c".repeat(9)];
        assert_eq!(chunk_indices(&texts, 8), vec![0..2, 2..3]);
    }

    #[test]
    fn a_non_deepseek_model_is_rejected() {
        let mut cfg = DeepSeekConfig::default();
        cfg.api_key = "sk-test".to_string();
        cfg.model = "gpt-4o-mini".to_string();
        assert!(validate_deepseek_config(&cfg).is_err());
        cfg.model = "deepseek-flash".to_string();
        assert!(validate_deepseek_config(&cfg).is_ok());
    }
}
