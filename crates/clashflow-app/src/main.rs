#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod bundle;
mod components;
mod file_dialog;
mod pages;
mod theme;
mod tray;

use app::{AppPage, AppRuntimeHandles, ClashFlowApp};
use assets::EmbeddedAssets;
use components::register_text_input_keybindings;
use gpui::{
    App, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, actions, prelude::*, px,
    size,
};
use gpui_platform::application;
use clashflow_core::core_manager::CoreManager;
use clashflow_core::profiles::ProfileStore;
use clashflow_core::sysproxy::set_system_proxy;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use tokio::runtime::Builder;
use tray::TrayHandle;

actions!(clashflow, [QuitApp]);

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let start_minimized = args.iter().any(|a| a == "--minimized");
    let initial_page = args
        .iter()
        .find_map(|a| a.strip_prefix("--page="))
        .map(|p| match p {
            "logs" => AppPage::Logs,
            "stats" => AppPage::Stats,
            "settings" => AppPage::Settings,
            _ => AppPage::Home,
        })
        .unwrap_or(AppPage::Home);

    let rt = Arc::new(
        Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to create tokio runtime"),
    );

    let store = ProfileStore::load().expect("failed to initialize ClashFlow profile store");
    if let Err(err) = bundle::ensure_extracted_bundle(&store.paths.core_dir()) {
        tracing::error!("解压内置核心组件失败: {err:#}");
    }
    let core_manager = Arc::new(CoreManager::new(store.paths.clone()));

    let owned_sys_proxy = Arc::new(AtomicBool::new(false));
    let active_mixed_port = Arc::new(AtomicU16::new(store.settings().mixed_port));
    let close_to_tray_flag = Arc::new(AtomicBool::new(store.settings().close_to_tray));
    let force_quit_flag = Arc::new(AtomicBool::new(false));

    let (tray_handle, tray_rx) = TrayHandle::start();

    let cleanup_manager = Arc::clone(&core_manager);
    let cleanup_sys_proxy = Arc::clone(&owned_sys_proxy);
    let cleanup_port = Arc::clone(&active_mixed_port);
    let cleanup_tray = tray_handle.clone();
    let cleanup_force = Arc::clone(&force_quit_flag);

    let do_cleanup = move || {
        cleanup_tray.shutdown();
        if cleanup_sys_proxy.load(Ordering::SeqCst) {
            let _ = set_system_proxy(false, cleanup_port.load(Ordering::SeqCst));
        }
        cleanup_manager.stop();
    };

    application()
        .with_assets(EmbeddedAssets)
        .run(move |cx: &mut App| {
            register_text_input_keybindings(cx);
            cx.bind_keys([KeyBinding::new("ctrl-q", QuitApp, None)]);

            let quit_cleanup = do_cleanup.clone();
            let quit_force = Arc::clone(&cleanup_force);
            cx.on_action(move |_: &QuitApp, cx| {
                quit_force.store(true, Ordering::SeqCst);
                quit_cleanup();
                cx.quit();
            });

            let close_cleanup = do_cleanup.clone();
            cx.on_window_closed(move |cx, _window_id| {
                if cx.windows().is_empty() {
                    close_cleanup();
                    cx.quit();
                }
            })
            .detach();

            // Pick a clean, compact desktop default size and center strictly on the primary display
            let (display_id, win_size) = if let Some(display) = cx.primary_display() {
                let d_size = display.bounds().size;
                let max_w = d_size.width * 0.78;
                let max_h = d_size.height * 0.76;
                let target_w = px(1040.0).min(max_w).max(px(900.0));
                let target_h = px(620.0).min(max_h).max(px(540.0));
                (Some(display.id()), size(target_w, target_h))
            } else {
                (None, size(px(1040.0), px(620.0)))
            };
            let bounds = Bounds::centered(display_id, win_size, cx);

            let handles = AppRuntimeHandles {
                rt: Arc::clone(&rt),
                core_manager: Arc::clone(&core_manager),
                owned_sys_proxy: Arc::clone(&owned_sys_proxy),
                active_mixed_port: Arc::clone(&active_mixed_port),
                close_to_tray_flag: Arc::clone(&close_to_tray_flag),
                force_quit_flag: Arc::clone(&force_quit_flag),
                tray_handle: tray_handle.clone(),
            };

            let close_tray_handle = tray_handle.clone();
            let close_to_tray_check = Arc::clone(&close_to_tray_flag);
            let force_quit_check = Arc::clone(&force_quit_flag);
            let tray_rx_slot = std::sync::Mutex::new(Some(tray_rx));

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(880.0), px(560.0))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("ClashFlow".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    // Register native Win32 HWND with the system tray controller and apply app icon
                    if let Ok(wh) = HasWindowHandle::window_handle(window) {
                        if let RawWindowHandle::Win32(h) = wh.as_raw() {
                            let raw_hwnd = h.hwnd.get();
                            handles.tray_handle.set_main_hwnd(raw_hwnd);
                            tray::apply_window_icon(raw_hwnd);
                        }
                    }

                    // Intercept clicking the window X button: auto-minimize to system tray unless force-quitting
                    let tray_for_close = close_tray_handle.clone();
                    let close_pref = Arc::clone(&close_to_tray_check);
                    let force_flag = Arc::clone(&force_quit_check);
                    window.on_window_should_close(cx, move |_window, _cx| {
                        if force_flag.load(Ordering::SeqCst) || !close_pref.load(Ordering::SeqCst) {
                            true
                        } else {
                            tray_for_close.hide_main_window();
                            false
                        }
                    });

                    if start_minimized {
                        handles.tray_handle.hide_main_window();
                    }

                    let rx = tray_rx_slot.lock().ok().and_then(|mut g| g.take());
                    let store_clone = store.clone();
                    let handles_clone = handles.clone();
                    cx.new(|cx| {
                        ClashFlowApp::new(handles_clone, store_clone, rx, initial_page, cx)
                    })
                },
            )
            .detach_and_log_err(cx);

            if !start_minimized {
                cx.activate(true);
            }
        });
}
