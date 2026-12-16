use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::config::ConfigStore;
use crate::models::{CaptureMode, OverlayPayload, TranslatorSettings};

#[derive(Clone)]
pub struct ActiveCaptureSession {
    pub rgba: Vec<u8>,
    pub img_w: u32,
    pub img_h: u32,
    pub scale_factor: f64,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub preview_image_base64: Option<String>,
    pub preview_image_mime: String,
    #[cfg(target_os = "macos")]
    pub display_id: u32,
    pub restore_main_window: bool,
}

#[derive(Clone)]
pub struct SharedState {
    pub config_store: Arc<ConfigStore>,
    pub settings: Arc<RwLock<TranslatorSettings>>,
    pub capture_in_progress: Arc<RwLock<bool>>,
    pub capture_session: Arc<RwLock<Option<ActiveCaptureSession>>>,
    pub capture_mode: Arc<RwLock<CaptureMode>>,
    pub overlay_payload: Arc<RwLock<Option<OverlayPayload>>>,
    /// Logical main-window visibility. Windows `is_visible()` is unreliable
    /// around global shortcuts (focus is stolen before the handler runs).
    pub main_window_shown: Arc<AtomicBool>,
}

impl SharedState {
    pub fn new(config_store: ConfigStore, settings: TranslatorSettings) -> Self {
        Self {
            config_store: Arc::new(config_store),
            settings: Arc::new(RwLock::new(settings)),
            capture_in_progress: Arc::new(RwLock::new(false)),
            capture_session: Arc::new(RwLock::new(None)),
            capture_mode: Arc::new(RwLock::new(CaptureMode::default())),
            overlay_payload: Arc::new(RwLock::new(None)),
            main_window_shown: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_main_window_shown(&self, shown: bool) {
        self.main_window_shown.store(shown, Ordering::SeqCst);
    }

    pub fn main_window_shown(&self) -> bool {
        self.main_window_shown.load(Ordering::SeqCst)
    }
}
