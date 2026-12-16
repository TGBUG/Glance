use std::time::Duration;

use reqwest::{Client, Proxy};

use crate::error::AppResult;
use crate::models::{ProxyMode, TranslatorSettings};

/// Return the OS proxy for the "system" mode. Windows has the registry API we
/// can query synchronously; elsewhere the caller leaves reqwest's default
/// environment proxy handling in place.
#[cfg(target_os = "windows")]
pub fn system_proxy_url() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let enable: u32 = key.get_value("ProxyEnable").ok()?;
    if enable == 0 {
        return None;
    }
    let server: String = key.get_value("ProxyServer").ok()?;
    if server.is_empty() {
        return None;
    }

    // "ProxyServer" is either "host:port" or
    // "http=host:port;https=host:port;socks=host:port".
    if server.contains('=') {
        let mut http_fallback = None;
        for part in server.split(';') {
            let mut kv = part.splitn(2, '=');
            let scheme = kv.next().unwrap_or("").trim();
            let addr = kv.next().unwrap_or("").trim();
            if addr.is_empty() {
                continue;
            }
            if scheme.eq_ignore_ascii_case("https") {
                return Some(format!("http://{addr}"));
            }
            if scheme.eq_ignore_ascii_case("http") {
                http_fallback = Some(format!("http://{addr}"));
            }
        }
        http_fallback
    } else {
        Some(format!("http://{server}"))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn system_proxy_url() -> Option<String> {
    None
}

/// Normalize a user-supplied custom proxy string into a URL reqwest accepts.
/// Bare `host:port` is assumed to be an HTTP proxy.
pub fn normalize_proxy(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("http://{trimmed}"))
    }
}

/// How an outbound request should pick its proxy for the current settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyRoute {
    /// The user explicitly disabled proxying.
    Direct,
    /// No synchronous OS lookup produced a URL; leave reqwest's default
    /// environment/system proxy handling in place.
    SystemDefault,
    /// Use this exact proxy URL.
    Explicit(String),
}

pub fn proxy_route(settings: &TranslatorSettings) -> ProxyRoute {
    match settings.proxy_mode {
        ProxyMode::None => ProxyRoute::Direct,
        ProxyMode::System => match system_proxy_url() {
            Some(url) => ProxyRoute::Explicit(url),
            None => ProxyRoute::SystemDefault,
        },
        ProxyMode::Custom => match normalize_proxy(&settings.custom_proxy) {
            Some(url) => ProxyRoute::Explicit(url),
            None => ProxyRoute::Direct,
        },
    }
}

/// The one HTTP route used by every DeepSeek OCR/chat request. Building it
/// here (rather than keeping a global client) means a changed proxy setting
/// takes effect on the next request.
pub fn build_deepseek_http_client(settings: &TranslatorSettings) -> AppResult<Client> {
    let builder = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent("Glance-DeepSeek");
    let builder = match proxy_route(settings) {
        ProxyRoute::Direct => builder.no_proxy(),
        // Keep HTTPS_PROXY / ALL_PROXY working on macOS/Linux, where there is
        // no synchronous OS proxy lookup: reqwest's default client did that
        // for the old text-translation path.
        ProxyRoute::SystemDefault => builder,
        ProxyRoute::Explicit(url) => builder.proxy(Proxy::all(&url)?),
    };
    Ok(builder.build()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_route_maps_explicit_modes() {
        let mut settings = TranslatorSettings::default();
        settings.proxy_mode = ProxyMode::None;
        assert_eq!(proxy_route(&settings), ProxyRoute::Direct);

        settings.proxy_mode = ProxyMode::Custom;
        settings.custom_proxy = String::new();
        assert_eq!(proxy_route(&settings), ProxyRoute::Direct);

        settings.custom_proxy = "127.0.0.1:7890".to_string();
        assert_eq!(
            proxy_route(&settings),
            ProxyRoute::Explicit("http://127.0.0.1:7890".to_string())
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn system_mode_falls_back_to_reqwest_defaults_without_an_os_reader() {
        let mut settings = TranslatorSettings::default();
        settings.proxy_mode = ProxyMode::System;
        assert_eq!(proxy_route(&settings), ProxyRoute::SystemDefault);
    }

    #[test]
    fn deepseek_client_builds_for_every_proxy_mode() {
        let mut settings = TranslatorSettings::default();
        for mode in [ProxyMode::None, ProxyMode::System] {
            settings.proxy_mode = mode;
            assert!(build_deepseek_http_client(&settings).is_ok());
        }
        settings.proxy_mode = ProxyMode::Custom;
        settings.custom_proxy = "127.0.0.1:7890".to_string();
        assert!(build_deepseek_http_client(&settings).is_ok());
    }
}
