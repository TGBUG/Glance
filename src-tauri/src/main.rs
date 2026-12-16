#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod capture;
mod capture_hotkey;
mod capture_window;
mod commands;
mod config;
mod deepseek_capture;
mod deepseek_chat;
mod deepseek_ocr;
mod error;
mod hotkey_enable;
mod models;
mod network;
mod ocr_layout;
mod popup_shortcut;
mod self_test;
mod startup;
mod text_render;

use std::path::PathBuf;

use app_state::SharedState;
use commands::{
    begin_capture, begin_copy_capture, cancel_capture, capture_debug_log, check_update,
    clear_history, close_overlay, deepseek_translate_text, hide_window, list_history,
    load_capture_payload, load_overlay_payload, load_settings, open_release_page,
    resize_main_window, save_settings, set_pin_on_top, show_overlay, start_capture_translate,
    submit_capture_selection,
};
use config::ConfigStore;
use models::TranslatorSettings;
use tauri::{
    image::Image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    Manager,
};
use tauri_plugin_autostart::MacosLauncher;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();

    if self_test::should_run_capture_self_test() {
        match self_test::run_capture_self_test() {
            Ok(result) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result)
                        .expect("capture self test result should serialize")
                );
                return;
            }
            Err(err) => {
                eprintln!("capture self test failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if self_test::should_run_capture_smoke_test() {
        match self_test::run_capture_smoke_test() {
            Ok(result) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result)
                        .expect("capture smoke test result should serialize")
                );
                return;
            }
            Err(err) => {
                eprintln!("capture smoke test failed: {err}");
                std::process::exit(1);
            }
        }
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !startup::is_silent_launch(args) {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            // Launch silently on boot: the autostart entry runs the app with this
            // flag so the main window stays hidden (tray only) on OS startup.
            Some(vec![startup::SILENT_START_ARG]),
        ))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let base_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from(".").join(".glance"));

            let app_handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let config_store = ConfigStore::new(base_dir);
                config_store.ensure().await?;
                let settings = config_store
                    .load_settings()
                    .await
                    .unwrap_or_else(|_| TranslatorSettings::default());

                commands::apply_autostart(&app_handle, settings.autostart);
                // Each binding goes through the same decision the settings save
                // uses, so a parked shortcut stays parked across restarts.
                commands::apply_hotkey(
                    &app_handle,
                    &settings.hotkey,
                    settings.hotkey_enabled,
                );
                commands::apply_popup_shortcut(
                    &app_handle,
                    settings.popup_shortcut.as_deref().unwrap_or(""),
                    settings.popup_shortcut_enabled,
                );
                commands::apply_copy_hotkey(
                    &app_handle,
                    &settings.copy_hotkey,
                    settings.copy_hotkey_enabled,
                );
                commands::apply_pin_on_top(&app_handle, settings.pin_on_top);

                // DeepSeek-only fork: no long-lived provider clients. Each
                // command builds its HTTP client from the current settings, so
                // the proxy setting and API key are always the current ones.
                app_handle.manage(SharedState::new(config_store, settings));
                Ok::<(), error::AppError>(())
            })?;

            // ── System tray ──────────────────────────────────────────────
            let icon = Image::from_bytes(include_bytes!("../icons/icon.png"))?;

            let show = MenuItemBuilder::with_id("show", "显示窗口").build(app)?;
            let capture_translate = MenuItemBuilder::with_id("capture_translate", "截图翻译").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "退出").build(app)?;
            let menu = MenuBuilder::new(app).items(&[&show, &capture_translate, &quit]).build()?;

            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Glance")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        show_main_window(app);
                    }
                    "capture_translate" => {
                        start_capture_translate(app);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click { button, .. } = event {
                        if button == tauri::tray::MouseButton::Left {
                            show_main_window(&tray.app_handle());
                        }
                    }
                })
                .build(app)?;

            // ── Intercept window close → hide to tray ────────────────────
            let main_window = app.get_webview_window("main").unwrap();

            // Silent startup: when launched via OS autostart the app is run with
            // `--minimized`, so keep the main window hidden (tray only). The window
            // is created hidden (see tauri.conf.json), so a normal launch must
            // explicitly show it here.
            if startup::is_silent_launch(std::env::args_os()) {
                hide_main_window_to_background(app.handle());
            } else {
                show_main_window(app.handle());
            }

            let mw = main_window.clone();
            main_window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    hide_main_window_to_background(&mw.app_handle());
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_settings,
            save_settings,
            list_history,
            clear_history,
            begin_capture,
            begin_copy_capture,
            cancel_capture,
            load_capture_payload,
            submit_capture_selection,
            show_overlay,
            load_overlay_payload,
            close_overlay,
            deepseek_translate_text,
            resize_main_window,
            set_pin_on_top,
            hide_window,
            capture_debug_log,
            check_update,
            open_release_page
        ])
        .build(tauri::generate_context!())
        .expect("failed to build tauri app");

    app.run(|_app_handle, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event {
            show_main_window(_app_handle);
        }
    });
}

fn show_main_window(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(true);

    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    commands::note_main_window_shown(app, true);
}

#[cfg(target_os = "macos")]
fn hide_main_window_to_background(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    let _ = app.set_dock_visibility(false);
    commands::note_main_window_shown(app, false);
}

#[cfg(not(target_os = "macos"))]
fn hide_main_window_to_background(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    commands::note_main_window_shown(app, false);
}
