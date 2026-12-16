use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
/// How outbound DeepSeek requests (and the GitHub update check) should be proxied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    /// No proxy — connect directly.
    None,
    /// Use the OS system proxy (Windows Internet Settings / proxy app).
    System,
    /// Use a user-supplied proxy URL (see `custom_proxy`).
    Custom,
}

impl Default for ProxyMode {
    fn default() -> Self {
        Self::System
    }
}

/// DeepSeek-only fork: every remote AI call uses these credentials and model.
/// The old `LlmConfig` (with a user-supplied OpenAI-compatible base URL) is
/// deliberately gone; the chat and OCR endpoints are fixed to DeepSeek.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepSeekConfig {
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_deepseek_model")]
    pub model: String,
    #[serde(default = "default_deepseek_prompt")]
    pub prompt: String,
    #[serde(default = "default_deepseek_auto_prompt")]
    pub auto_prompt: String,
}

pub fn default_deepseek_model() -> String {
    "deepseek-flash".to_string()
}

impl DeepSeekConfig {
    /// The generic fork shipped with `gpt-4o-mini` as the default LLM model.
    /// An upgrading user who only filled in the API key would otherwise be
    /// left with a model DeepSeek does not serve; map that known default to
    /// DeepSeek's default while preserving every other configured value.
    pub fn migrate_legacy_model(&mut self) {
        let model = self.model.trim();
        if model.is_empty() || model.eq_ignore_ascii_case("gpt-4o-mini") {
            self.model = default_deepseek_model();
        }
    }
}

/// Default system prompt for the DeepSeek translation when the source language
/// is explicitly chosen. Supports the placeholders `{from}` and `{to}`, which
/// are replaced with the source and target language labels at request time.
pub fn default_deepseek_prompt() -> String {
    "You are a professional translator. Translate the following text from {from} to {to}. \
     Only output the translation, nothing else. Do not add explanations or notes."
        .to_string()
}

/// Default system prompt used when the source language is set to auto-detect.
/// Only supports the `{to}` placeholder (the source language is left to the
/// model to detect).
pub fn default_deepseek_auto_prompt() -> String {
    "You are a professional translator. Detect the source language and translate the following text to {to}. \
     Only output the translation, nothing else. Do not add explanations or notes."
        .to_string()
}

impl Default for DeepSeekConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            model: default_deepseek_model(),
            prompt: default_deepseek_prompt(),
            auto_prompt: default_deepseek_auto_prompt(),
        }
    }
}

/// Every missing field falls back to `Default`, so older settings files
/// (including ones that still carry Youdao fields) keep working. `llmConfig`
/// is accepted as an alias for the renamed `deepseek` block, preserving the
/// user's API key and model across the specialized fork upgrade.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TranslatorSettings {
    pub from_lang: String,
    pub to_lang: String,
    pub overlay_opacity: f32,
    pub overlay_font_scale: f32,
    pub close_on_outside_click: bool,
    pub autostart: bool,
    pub hotkey: String,
    /// Whether the combo above is registered as a global shortcut. The switch is
    /// deliberately separate from the combo so a shortcut can be parked without
    /// losing its binding; nothing that flips it may rewrite the combo.
    pub hotkey_enabled: bool,
    pub copy_hotkey: String,
    pub copy_hotkey_enabled: bool,
    #[serde(alias = "llmConfig")]
    pub deepseek: DeepSeekConfig,
    pub popup_shortcut: Option<String>,
    pub popup_shortcut_enabled: bool,
    pub proxy_mode: ProxyMode,
    pub custom_proxy: String,
    /// 主窗口置顶（横栏上的图钉按钮）。
    pub pin_on_top: bool,
}

impl Default for TranslatorSettings {
    fn default() -> Self {
        Self {
            from_lang: "auto".to_string(),
            to_lang: "zh-CHS".to_string(),
            overlay_opacity: 0.92,
            overlay_font_scale: 1.0,
            close_on_outside_click: true,
            autostart: false,
            hotkey: default_hotkey(),
            hotkey_enabled: true,
            copy_hotkey: default_copy_hotkey(),
            copy_hotkey_enabled: true,
            deepseek: DeepSeekConfig::default(),
            popup_shortcut: None,
            popup_shortcut_enabled: true,
            proxy_mode: ProxyMode::default(),
            custom_proxy: String::new(),
            pin_on_top: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery {
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionPayload {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub monitor_id: String,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    #[serde(default = "default_monitor_scale_factor")]
    pub monitor_scale_factor: f64,
}

fn default_monitor_scale_factor() -> f64 {
    1.0
}

fn default_hotkey() -> String {
    "CommandOrControl+Shift+X".to_string()
}

fn default_copy_hotkey() -> String {
    "CommandOrControl+Shift+C".to_string()
}

#[cfg(test)]
mod tests {
    use super::TranslatorSettings;
    use serde_json::json;

    /// The switch is state next to the binding, not a holder for it: saving with
    /// `hotkeyEnabled: false` has to leave the combo readable, or switching back
    /// on would have nothing to register.
    #[test]
    fn disabling_a_hotkey_leaves_the_stored_combo_intact() {
        let mut settings = TranslatorSettings::default();
        settings.hotkey_enabled = false;
        settings.copy_hotkey_enabled = false;
        let stored = serde_json::to_value(&settings).unwrap();
        assert_eq!(stored["hotkey"].as_str(), Some(settings.hotkey.as_str()));
        assert_eq!(
            stored["copyHotkey"].as_str(),
            Some(settings.copy_hotkey.as_str())
        );

        let reread: TranslatorSettings = serde_json::from_value(json!({
            "fromLang": "en",
            "toLang": "ja",
            "overlayOpacity": 0.92,
            "overlayFontScale": 1.0,
            "closeOnOutsideClick": true,
            "hotkey": "CommandOrControl+Alt+K",
            "hotkeyEnabled": false,
            "copyHotkey": "CommandOrControl+Alt+J",
            "copyHotkeyEnabled": false,
            "popupShortcut": "CommandOrControl+Alt+P",
            "popupShortcutEnabled": false
        }))
        .unwrap();
        assert_eq!(reread.hotkey, "CommandOrControl+Alt+K");
        assert_eq!(reread.copy_hotkey, "CommandOrControl+Alt+J");
        assert_eq!(
            reread.popup_shortcut.as_deref(),
            Some("CommandOrControl+Alt+P")
        );
        assert!(!reread.hotkey_enabled);
        assert!(!reread.copy_hotkey_enabled);
        assert!(!reread.popup_shortcut_enabled);
    }

    /// Upgrading from the generic fork must preserve the DeepSeek API key and
    /// prompt through the old `llmConfig` key instead of resetting to defaults.
    #[test]
    fn legacy_llm_config_is_migrated_to_deepseek() {
        let settings: TranslatorSettings = serde_json::from_value(json!({
            "textTranslateEngine": "llm",
            "llmConfig": {
                "baseUrl": "https://api.deepseek.com/chat/completions",
                "apiKey": "sk-deepseek-test",
                "model": "deepseek-flash",
                "prompt": "custom prompt",
                "autoPrompt": "custom auto prompt"
            }
        }))
        .unwrap();
        assert_eq!(settings.deepseek.api_key, "sk-deepseek-test");
        assert_eq!(settings.deepseek.model, "deepseek-flash");
        assert_eq!(settings.deepseek.prompt, "custom prompt");
        assert_eq!(settings.deepseek.auto_prompt, "custom auto prompt");
        // Youdao-era fields and the engine selector must not survive.
        let stored = serde_json::to_value(&settings).unwrap();
        assert!(stored.get("llmConfig").is_none());
        assert!(stored.get("textTranslateEngine").is_none());
        assert_eq!(stored["deepseek"]["apiKey"], "sk-deepseek-test");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPayload {
    pub request_id: String,
    pub lan_from: String,
    pub lan_to: String,
    pub selection: SelectionPayload,
    pub overlay_opacity: f32,
    pub overlay_font_scale: f32,
    pub close_on_outside_click: bool,
    pub rendered_image_base64: String,
    pub regions: Vec<OverlayRegion>,
    pub pairs: Vec<TranslationPair>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayRegion {
    pub rect: BoundingBox,
    pub local_rect: BoundingBox,
    pub source: String,
    pub translated: String,
    pub color: String,
    pub lines: Vec<RegionLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionLine {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundingBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationPair {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationHistoryItem {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub from_lang: String,
    pub to_lang: String,
    pub selection: SelectionPayload,
    pub pairs: Vec<TranslationPair>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextTranslationResult {
    pub translated_text: String,
    pub from_lang_detected: String,
    #[serde(default)]
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureViewPayload {
    pub image_base64: String,
    pub image_mime: String,
    pub image_width: u32,
    pub image_height: u32,
    pub copy_text_mode: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureMode {
    #[default]
    Translate,
    CopyText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrTextResult {
    pub text: String,
    pub request_id: String,
    pub lan_from: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureTranslatePayload {
    pub image_base64: String,
    pub selection: CaptureRect,
}

impl TranslationHistoryItem {
    pub fn new(
        selection: SelectionPayload,
        request_id: String,
        from_lang: String,
        to_lang: String,
        pairs: Vec<TranslationPair>,
    ) -> Self {
        Self {
            id: request_id,
            created_at: Utc::now(),
            from_lang,
            to_lang,
            selection,
            pairs,
        }
    }
}

/// 一次更新检查的结果。latest 已过白名单（去 v 前缀，只留 0-9a-z.-+），谁更新交给
/// 前端判（ui/version.mjs 里有单测），Rust 这边不做版本比较。
/// 这里刻意没有 url 字段：要打开的地址是 commands.rs 里的常量，不让一个从前端
/// 绕回来的字符串再去决定浏览器打开哪儿。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub latest: String,
    pub current: String,
    pub notes: String,
    pub published_at: String,
}
