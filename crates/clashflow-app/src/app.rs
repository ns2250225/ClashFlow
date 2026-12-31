use crate::components::{TextInput, TextInputEvent};
use crate::file_dialog::{pick_open_rules_file, pick_save_rules_file};
use crate::theme::{
    BERRY, BERRY_DEEP, BUTTER, CORAL_ERR, CREAM, CREAM_WARM, FONT_MONO, FONT_UI, INK, INK_MUTED,
    LAVENDER, LAVENDER_SOFT, MINT, PAPER, PEACH, SKY, badge_palette, color, shadow_brutal,
    shadow_brutal_lg, shadow_brutal_sm,
};
use crate::tray::{TrayCommand, TrayHandle};
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, MouseButton,
    Render, SharedString, Subscription as GpuiSubscription, Window, div, prelude::*, px, relative,
    rgba, svg,
};
use clashflow_common::{
    ConnectionRecord, CoreLogEntry, CoreRunMode, CustomRule, CustomRuleType, DelayStatus,
    DnsEnhancedMode, DnsOverrideConfig, MemorySnapshot, PIPE_NAME, ProxyGroupInfo, ProxyMode,
    ProxyNodeInfo, ServiceInstallStatus, Subscription, SubscriptionType, TrafficStats,
    detect_stranded_loopback_dns, format_speed,
};
use clashflow_core::api::CoreApi;
use clashflow_core::autostart::{is_autostart_enabled, set_autostart};
use clashflow_core::core_manager::CoreManager;
use clashflow_core::memory::collect_memory_snapshot;
use clashflow_core::profiles::{ProfileStore, fetch_remote_subscription};
use clashflow_core::rules_io::{
    export_rules_to_file, import_rules_from_file, merge_custom_rules, parse_custom_rules,
};
use clashflow_core::service_client::{
    install_service_elevated, is_current_process_elevated, query_service_status,
    restore_system_dns_elevated, service_restore_system_dns, start_service_elevated,
    uninstall_service_elevated,
};
use clashflow_core::sysproxy::{is_system_proxy_enabled_for_port, set_system_proxy};
use clashflow_core::traffic_stats::TrafficStatsStore;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Home,
    Logs,
    Stats,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogsSubTab {
    All,
    Connections,
    CoreLogs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportKind {
    RemoteUrl,
    LocalFile,
}

#[derive(Debug, Clone)]
struct ToastNotice {
    message: String,
    is_error: bool,
}

#[derive(Clone)]
pub struct AppRuntimeHandles {
    pub rt: Arc<Runtime>,
    pub core_manager: Arc<CoreManager>,
    pub owned_sys_proxy: Arc<AtomicBool>,
    pub active_mixed_port: Arc<AtomicU16>,
    pub close_to_tray_flag: Arc<AtomicBool>,
    pub force_quit_flag: Arc<AtomicBool>,
    pub tray_handle: TrayHandle,
}

pub struct ClashFlowApp {
    focus_handle: FocusHandle,
    pub(crate) rt: Arc<Runtime>,
    pub(crate) core_manager: Arc<CoreManager>,
    pub(crate) owned_sys_proxy: Arc<AtomicBool>,
    pub(crate) active_mixed_port: Arc<AtomicU16>,
    pub(crate) close_to_tray_flag: Arc<AtomicBool>,
    pub(crate) force_quit_flag: Arc<AtomicBool>,
    pub(crate) tray_handle: TrayHandle,

    pub(crate) store: ProfileStore,
    pub(crate) traffic_store: TrafficStatsStore,

    // Active Page
    pub(crate) current_page: AppPage,

    // Live runtime state
    core_starting: bool,
    core_mode: CoreRunMode,
    core_version: String,
    pub(crate) active_controller_port: u16,
    core_error: Option<String>,
    pub(crate) service_status: ServiceInstallStatus,
    pub(crate) traffic: TrafficStats,
    pub(crate) session_up_bytes: u64,
    pub(crate) session_down_bytes: u64,
    traffic_flush_ticks: u64,
    ws_stop_tx: Option<watch::Sender<bool>>,

    // Logs & Connections state
    pub(crate) logs_sub_tab: LogsSubTab,
    pub(crate) logs_paused: bool,
    pub(crate) log_search_query: String,
    pub(crate) log_level_filter: String,
    pub(crate) connections: Vec<ConnectionRecord>,
    pub(crate) core_logs: Vec<CoreLogEntry>,

    // Stats state
    pub(crate) selected_stat_day: Option<usize>,

    // Settings & Memory state
    pub(crate) memory_snapshot: MemorySnapshot,
    core_api_memory_bytes: u64,
    pub(crate) new_rule_type: CustomRuleType,
    pub(crate) new_rule_target: String,

    // Proxies & UI filters
    pub(crate) groups: Vec<ProxyGroupInfo>,
    nodes: HashMap<String, ProxyNodeInfo>,
    active_group_name: String,
    search_query: String,
    sort_by_latency: bool,
    testing_latency: bool,
    auto_testing_inflight: bool,
    copied_port_flash: bool,
    refreshing_subs: bool,
    pending_delete_sub: Option<String>,
    pending_delete_seq: u64,

    // Modals & notifications
    show_import_modal: bool,
    import_kind: ImportKind,
    import_busy: bool,
    import_error: Option<String>,

    pub(crate) show_service_modal: bool,
    service_action_busy: bool,
    service_modal_msg: Option<String>,

    // DNS live test & stranded system DNS guard
    pub(crate) dns_test_busy: bool,
    pub(crate) dns_test_result: Option<(bool, String)>,
    pub(crate) stranded_dns_ifaces: Vec<String>,
    pub(crate) dns_repair_busy: bool,

    toast: Option<ToastNotice>,
    toast_seq: u64,

    // Interactive inputs
    search_input: Entity<TextInput>,
    sub_name_input: Entity<TextInput>,
    sub_source_input: Entity<TextInput>,
    pub(crate) log_search_input: Entity<TextInput>,
    pub(crate) port_input: Entity<TextInput>,
    pub(crate) rule_payload_input: Entity<TextInput>,
    pub(crate) dns_listen_input: Entity<TextInput>,
    pub(crate) dns_fake_ip_range_input: Entity<TextInput>,
    pub(crate) dns_default_ns_input: Entity<TextInput>,
    pub(crate) dns_nameserver_input: Entity<TextInput>,
    pub(crate) dns_fallback_input: Entity<TextInput>,
    pub(crate) dns_proxy_ns_input: Entity<TextInput>,
    pub(crate) dns_fake_ip_filter_input: Entity<TextInput>,
    _subscriptions: Vec<GpuiSubscription>,
}

impl ClashFlowApp {
    pub fn new(
        handles: AppRuntimeHandles,
        mut store: ProfileStore,
        tray_rx: Option<mpsc::UnboundedReceiver<TrayCommand>>,
        initial_page: AppPage,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| TextInput::new("搜索节点或协议...", false, cx));
        let sub_name_input = cx.new(|cx| TextInput::new("例如：FlowerCloud 专线", false, cx));
        let sub_source_input = cx.new(|cx| {
            TextInput::new(
                "https://sub.example.com/api/v1/client/subscribe?token=...",
                true,
                cx,
            )
        });
        let log_search_input = cx.new(|cx| TextInput::new("过滤域名、进程或日志...", false, cx));
        let initial_port_str = store.settings().mixed_port.to_string();
        let port_input = cx.new(|cx| {
            let mut input = TextInput::new("例如: 7890", true, cx);
            input.set_text(initial_port_str, cx);
            input
        });
        let rule_payload_input =
            cx.new(|cx| TextInput::new("例如: openai.com 或 192.168.1.0/24 或 chrome.exe", true, cx));

        let dns_cfg = store.settings().dns_override.clone();
        let dns_listen_input = cx.new(|cx| {
            let mut i = TextInput::new("可选，例如: 127.0.0.1:1053", true, cx);
            i.set_text(dns_cfg.listen.clone(), cx);
            i
        });
        let dns_fake_ip_range_input = cx.new(|cx| {
            let mut i = TextInput::new("例如: 198.18.0.1/16", true, cx);
            i.set_text(dns_cfg.fake_ip_range.clone(), cx);
            i
        });
        let dns_default_ns_input = cx.new(|cx| {
            let mut i = TextInput::new("例如: 223.5.5.5, 119.29.29.29", true, cx);
            i.set_text(dns_cfg.default_nameserver.join(", "), cx);
            i
        });
        let dns_nameserver_input = cx.new(|cx| {
            let mut i =
                TextInput::new("例如: https://doh.pub/dns-query, https://dns.alidns.com/dns-query", true, cx);
            i.set_text(dns_cfg.nameserver.join(", "), cx);
            i
        });
        let dns_fallback_input = cx.new(|cx| {
            let mut i = TextInput::new(
                "可选，例如: https://dns.cloudflare.com/dns-query, https://dns.google/dns-query",
                true,
                cx,
            );
            i.set_text(dns_cfg.fallback.join(", "), cx);
            i
        });
        let dns_proxy_ns_input = cx.new(|cx| {
            let mut i = TextInput::new("例如: https://doh.pub/dns-query, 223.5.5.5", true, cx);
            i.set_text(dns_cfg.proxy_server_nameserver.join(", "), cx);
            i
        });
        let dns_fake_ip_filter_input = cx.new(|cx| {
            let mut i = TextInput::new("例如: *.lan, *.local, +.msftconnecttest.com", true, cx);
            i.set_text(dns_cfg.fake_ip_filter.join(", "), cx);
            i
        });

        let sub1 = cx.subscribe(&search_input, |this, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Changed(text) = ev {
                this.search_query = text.clone();
                cx.notify();
            }
        });
        let sub2 = cx.subscribe(&sub_source_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submitted) {
                this.submit_import_subscription(cx);
            }
        });
        let sub3 = cx.subscribe(&log_search_input, |this, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Changed(text) = ev {
                this.log_search_query = text.clone();
                cx.notify();
            }
        });
        let sub4 = cx.subscribe(&port_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submitted) {
                this.save_mixed_port(cx);
            }
        });
        let sub5 = cx.subscribe(&rule_payload_input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submitted) {
                this.add_custom_rule(cx);
            }
        });

        // Sync real OS states (system proxy, autostart, TUN service)
        let port = store.settings().mixed_port;
        let os_sys_proxy = is_system_proxy_enabled_for_port(port);
        store.settings_mut().sys_proxy = os_sys_proxy;
        handles.owned_sys_proxy.store(os_sys_proxy, Ordering::SeqCst);
        handles.active_mixed_port.store(port, Ordering::SeqCst);

        let os_autostart = is_autostart_enabled();
        store.settings_mut().auto_start = os_autostart;
        handles
            .close_to_tray_flag
            .store(store.settings().close_to_tray, Ordering::SeqCst);

        let service_status = query_service_status();
        if store.settings().tun_mode
            && !service_status.is_running()
            && !is_current_process_elevated()
        {
            store.settings_mut().tun_mode = false;
            let _ = store.save();
        }

        let initial_ctrl_port = store.settings().controller_port;
        let traffic_store = TrafficStatsStore::load(store.paths.traffic_stats_file());
        let initial_mem = collect_memory_snapshot(None, 0, None);

        let mut app = Self {
            focus_handle: cx.focus_handle(),
            rt: handles.rt,
            core_manager: handles.core_manager,
            owned_sys_proxy: handles.owned_sys_proxy,
            active_mixed_port: handles.active_mixed_port,
            close_to_tray_flag: handles.close_to_tray_flag,
            force_quit_flag: handles.force_quit_flag,
            tray_handle: handles.tray_handle,
            store,
            traffic_store,
            current_page: initial_page,
            core_starting: true,
            core_mode: CoreRunMode::Stopped,
            core_version: "meow v0.34".to_string(),
            active_controller_port: initial_ctrl_port,
            core_error: None,
            service_status,
            traffic: TrafficStats::default(),
            session_up_bytes: 0,
            session_down_bytes: 0,
            traffic_flush_ticks: 0,
            ws_stop_tx: None,
            logs_sub_tab: LogsSubTab::All,
            logs_paused: false,
            log_search_query: String::new(),
            log_level_filter: "ALL".to_string(),
            connections: Vec::new(),
            core_logs: Vec::new(),
            selected_stat_day: None,
            memory_snapshot: initial_mem,
            core_api_memory_bytes: 0,
            new_rule_type: CustomRuleType::DomainSuffix,
            new_rule_target: "DIRECT".to_string(),
            groups: Vec::new(),
            nodes: HashMap::new(),
            active_group_name: String::new(),
            search_query: String::new(),
            sort_by_latency: false,
            testing_latency: false,
            auto_testing_inflight: false,
            copied_port_flash: false,
            refreshing_subs: false,
            pending_delete_sub: None,
            pending_delete_seq: 0,
            show_import_modal: false,
            import_kind: ImportKind::RemoteUrl,
            import_busy: false,
            import_error: None,
            show_service_modal: false,
            service_action_busy: false,
            service_modal_msg: None,
            dns_test_busy: false,
            dns_test_result: None,
            stranded_dns_ifaces: Vec::new(),
            dns_repair_busy: false,
            toast: None,
            toast_seq: 0,
            search_input,
            sub_name_input,
            sub_source_input,
            log_search_input,
            port_input,
            rule_payload_input,
            dns_listen_input,
            dns_fake_ip_range_input,
            dns_default_ns_input,
            dns_nameserver_input,
            dns_fallback_input,
            dns_proxy_ns_input,
            dns_fake_ip_filter_input,
            _subscriptions: vec![sub1, sub2, sub3, sub4, sub5],
        };

        if let Some(rx) = tray_rx {
            app.start_tray_listener(rx, cx);
        }
        app.start_memory_monitor(cx);
        app.start_auto_latency_tester(cx);
        app.boot_core(cx);
        app
    }

    fn start_tray_listener(
        &self,
        mut tray_rx: mpsc::UnboundedReceiver<TrayCommand>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(cmd) = tray_rx.recv().await {
                if this
                    .update(cx, |this, cx| match cmd {
                        TrayCommand::ShowWindow => {
                            this.tray_handle.show_main_window();
                            cx.activate(true);
                        }
                        TrayCommand::OpenLogs => {
                            this.current_page = AppPage::Logs;
                            this.tray_handle.show_main_window();
                            cx.activate(true);
                            cx.notify();
                        }
                        TrayCommand::OpenStats => {
                            this.current_page = AppPage::Stats;
                            this.tray_handle.show_main_window();
                            cx.activate(true);
                            cx.notify();
                        }
                        TrayCommand::OpenSettings => {
                            this.current_page = AppPage::Settings;
                            this.tray_handle.show_main_window();
                            cx.activate(true);
                            cx.notify();
                        }
                        TrayCommand::ToggleSysProxy => {
                            this.toggle_sys_proxy(cx);
                        }
                        TrayCommand::QuitApp => {
                            this.request_full_quit(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_memory_monitor(&self, cx: &mut Context<Self>) {
        let (tick_tx, mut tick_rx) = mpsc::unbounded_channel::<()>();
        self.rt.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            loop {
                interval.tick().await;
                if tick_tx.send(()).is_err() {
                    break;
                }
            }
        });

        cx.spawn(async move |this, cx| {
            while tick_rx.recv().await.is_some() {
                if this
                    .update(cx, |this, cx| {
                        let (service_pid, service_core_pid) = match &this.service_status {
                            ServiceInstallStatus::Running {
                                service_pid,
                                core_pid,
                                ..
                            } => (Some(*service_pid), *core_pid),
                            _ => (None, None),
                        };
                        let core_pid = this.core_manager.sidecar_pid().or(service_core_pid);
                        this.memory_snapshot = collect_memory_snapshot(
                            core_pid,
                            this.core_api_memory_bytes,
                            service_pid,
                        );
                        if this.current_page == AppPage::Settings {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Background 3-second periodic latency tester (silent updates without badge flicker).
    fn start_auto_latency_tester(&self, cx: &mut Context<Self>) {
        let (tick_tx, mut tick_rx) = mpsc::unbounded_channel::<()>();
        self.rt.spawn(async move {
            // Brief initial grace period for meow-rs core & proxies to initialize
            tokio::time::sleep(Duration::from_secs(3)).await;
            let mut interval = tokio::time::interval(Duration::from_secs(3));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if tick_tx.send(()).is_err() {
                    break;
                }
            }
        });

        cx.spawn(async move |this, cx| {
            while tick_rx.recv().await.is_some() {
                let Ok(()) = this.update(cx, |this, cx| {
                    this.run_silent_auto_latency_probe(cx);
                }) else {
                    break;
                };
            }
        })
        .detach();
    }

    fn run_silent_auto_latency_probe(&mut self, cx: &mut Context<Self>) {
        if !self.store.settings().auto_latency_test
            || self.core_mode == CoreRunMode::Stopped
            || self.core_starting
            || self.testing_latency
            || self.auto_testing_inflight
        {
            return;
        }
        let Some(group) = self.current_group().cloned() else {
            return;
        };
        let Ok(api) = self.make_api() else {
            return;
        };

        // Resolve the real outbound node behind nested selector groups
        let active_outbound = self.resolved_active_outbound_name();
        let active_is_external = active_outbound
            .as_deref()
            .map(|n| {
                !n.eq_ignore_ascii_case("DIRECT")
                    && !n.eq_ignore_ascii_case("REJECT")
                    && !n.eq_ignore_ascii_case("REJECT-DROP")
            })
            .unwrap_or(false);

        // Identify real proxy nodes inside the active group (exclude DIRECT/REJECT/nested groups)
        let external_members: Vec<String> = group
            .all
            .iter()
            .filter(|name| {
                !name.eq_ignore_ascii_case("DIRECT")
                    && !name.eq_ignore_ascii_case("REJECT")
                    && !name.eq_ignore_ascii_case("REJECT-DROP")
                    && !self.groups.iter().any(|g| &g.name == *name)
            })
            .cloned()
            .collect();

        if external_members.is_empty() && !active_is_external {
            return;
        }

        self.auto_testing_inflight = true;
        let group_name = group.name.clone();
        let test_full_group = !external_members.is_empty() && external_members.len() <= 30;
        let active_target = if active_is_external {
            active_outbound
        } else {
            None
        };

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let mut updated: HashMap<String, Option<u32>> = HashMap::new();

            if test_full_group {
                let batch = api
                    .test_group_delays(&group_name, 2500)
                    .await
                    .unwrap_or_default();
                if !batch.is_empty() {
                    for member in &external_members {
                        let ms = batch.get(member).copied().filter(|&v| v > 0);
                        updated.insert(member.clone(), ms);
                    }
                }
            }

            // Always make sure the active Hero outbound node has a fresh measurement
            if let Some(target) = active_target {
                if !updated.contains_key(&target) {
                    let ms = api.test_proxy_delay(&target, 2500).await.ok().flatten();
                    updated.insert(target, ms);
                }
            }

            let _ = tx.send(updated);
        });

        cx.spawn(async move |this, cx| {
            let Ok(results) = rx.await else {
                let _ = this.update(cx, |this, _cx| {
                    this.auto_testing_inflight = false;
                });
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.auto_testing_inflight = false;
                if !results.is_empty() {
                    for (name, maybe_ms) in results {
                        if let Some(node) = this.nodes.get_mut(&name) {
                            node.delay = match maybe_ms {
                                Some(ms) if ms > 0 => DelayStatus::Ok(ms),
                                _ => DelayStatus::Timeout,
                            };
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn request_full_quit(&mut self, cx: &mut Context<Self>) {
        let _ = self.traffic_store.save_if_dirty();
        self.force_quit_flag.store(true, Ordering::SeqCst);
        self.tray_handle.shutdown();
        if self.owned_sys_proxy.load(Ordering::SeqCst) {
            let _ = set_system_proxy(false, self.store.settings().mixed_port);
        }
        self.core_manager.stop();
        cx.quit();
    }

    pub(crate) fn show_toast(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.toast = Some(ToastNotice {
            message: message.into(),
            is_error,
        });
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            let _ = tx.send(());
        });

        cx.spawn(async move |this, cx| {
            let _ = rx.await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_seq == seq {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn make_api(&self) -> anyhow::Result<CoreApi> {
        let s = self.store.settings();
        CoreApi::new(self.active_controller_port, s.controller_secret.clone())
    }

    fn stop_telemetry_streams(&mut self) {
        if let Some(tx) = self.ws_stop_tx.take() {
            let _ = tx.send(true);
        }
    }

    fn seed_logs_from_file(&mut self) {
        let log_path = self.store.paths.core_log_file();
        let Ok(content) = std::fs::read_to_string(&log_path) else {
            return;
        };
        let mut seeded = Vec::new();
        for line in content.lines().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (ts, level, msg) = if trimmed.contains("msg=") {
                // Legacy Mihomo logfmt line
                let level = if trimmed.contains("level=error") {
                    "ERROR"
                } else if trimmed.contains("level=warning") || trimmed.contains("level=warn") {
                    "WARNING"
                } else if trimmed.contains("level=debug") {
                    "DEBUG"
                } else {
                    "INFO"
                };
                let msg = trimmed
                    .split("msg=")
                    .nth(1)
                    .map(|s| s.trim_matches('"').to_string())
                    .unwrap_or_else(|| trimmed.to_string());
                let ts = trimmed
                    .split("time=\"")
                    .nth(1)
                    .and_then(|s| s.split('T').nth(1))
                    .map(|s| s.chars().take(8).collect::<String>())
                    .unwrap_or_else(|| chrono::Local::now().format("%H:%M:%S").to_string());
                (ts, level, msg)
            } else {
                // meow-rs tracing format: `2026-12-31T04:55:30.068796Z  INFO meow_api: ...`
                let mut parts = trimmed.split_whitespace();
                let first = parts.next().unwrap_or("");
                let second = parts.next().unwrap_or("");
                let ts = first
                    .split('T')
                    .nth(1)
                    .map(|s| s.chars().take(8).collect::<String>())
                    .unwrap_or_else(|| chrono::Local::now().format("%H:%M:%S").to_string());
                let (level, rest_start) = match second {
                    "ERROR" => ("ERROR", true),
                    "WARN" | "WARNING" => ("WARNING", true),
                    "DEBUG" | "TRACE" => ("DEBUG", true),
                    "INFO" => ("INFO", true),
                    _ => ("INFO", false),
                };
                let msg = if rest_start {
                    parts.collect::<Vec<_>>().join(" ")
                } else {
                    trimmed.to_string()
                };
                (ts, level, msg)
            };
            seeded.push(CoreLogEntry {
                timestamp: ts,
                level: level.to_string(),
                message: msg,
            });
        }
        if !seeded.is_empty() {
            self.core_logs = seeded;
        }
    }

    fn start_telemetry_streams(&mut self, cx: &mut Context<Self>) {
        self.stop_telemetry_streams();
        let Ok(api) = self.make_api() else {
            return;
        };

        let (stop_tx, stop_rx) = watch::channel(false);
        self.ws_stop_tx = Some(stop_tx);

        let (traffic_tx, mut traffic_rx) = mpsc::unbounded_channel::<(u64, u64)>();
        let (conn_tx, mut conn_rx) = mpsc::unbounded_channel::<Vec<ConnectionRecord>>();
        let (log_tx, mut log_rx) = mpsc::unbounded_channel::<CoreLogEntry>();
        let (mem_tx, mut mem_rx) = mpsc::unbounded_channel::<u64>();

        let api_t = api.clone();
        let stop_t = stop_rx.clone();
        self.rt.spawn(async move {
            api_t.stream_traffic(traffic_tx, stop_t).await;
        });

        let api_c = api.clone();
        let stop_c = stop_rx.clone();
        self.rt.spawn(async move {
            api_c.stream_connections(conn_tx, stop_c).await;
        });

        let api_l = api.clone();
        let stop_l = stop_rx.clone();
        self.rt.spawn(async move {
            api_l.stream_logs("info", log_tx, stop_l).await;
        });

        let api_m = api;
        self.rt.spawn(async move {
            api_m.stream_memory(mem_tx, stop_rx).await;
        });

        // 1. Live Traffic + Persistent 30-day & Per-Subscription Accounting
        cx.spawn(async move |this, cx| {
            while let Some((up, down)) = traffic_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.traffic.up_bytes_per_sec = up;
                        this.traffic.down_bytes_per_sec = down;
                        this.session_up_bytes = this.session_up_bytes.saturating_add(up);
                        this.session_down_bytes = this.session_down_bytes.saturating_add(down);

                        if let Some(sub) = this.store.active_subscription() {
                            let id = sub.id.clone();
                            let name = sub.name.clone();
                            this.traffic_store.record_tick(&id, &name, up, down);
                        } else {
                            this.traffic_store.record_tick("default", "默认配置", up, down);
                        }

                        if up > 0 || down > 0 {
                            this.traffic_flush_ticks += 1;
                            if this.traffic_flush_ticks == 1 || this.traffic_flush_ticks % 5 == 0 {
                                let _ = this.traffic_store.save_if_dirty();
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        // 2. Live & Recent Connections Stream
        cx.spawn(async move |this, cx| {
            while let Some(live_list) = conn_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.traffic.active_connections = live_list.len();
                        if !this.logs_paused {
                            let live_ids: HashSet<String> =
                                live_list.iter().map(|c| c.id.clone()).collect();
                            let mut merged = live_list;
                            for mut prev in std::mem::take(&mut this.connections) {
                                if !live_ids.contains(&prev.id) {
                                    prev.active = false;
                                    merged.push(prev);
                                }
                                if merged.len() >= 200 {
                                    break;
                                }
                            }
                            this.connections = merged;
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        // 3. Live Core Logs Stream
        cx.spawn(async move |this, cx| {
            while let Some(entry) = log_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if !this.logs_paused {
                            this.core_logs.push(entry);
                            if this.core_logs.len() > 500 {
                                let overflow = this.core_logs.len() - 500;
                                this.core_logs.drain(0..overflow);
                            }
                            if this.current_page == AppPage::Logs {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        // 4. meow-rs Core API Memory Stream
        cx.spawn(async move |this, cx| {
            while let Some(inuse) = mem_rx.recv().await {
                if this
                    .update(cx, |this, _cx| {
                        this.core_api_memory_bytes = inuse;
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn boot_core(&mut self, cx: &mut Context<Self>) {
        self.core_starting = true;
        self.core_error = None;
        self.stop_telemetry_streams();
        cx.notify();

        let profile_yaml = match self.store.read_active_profile_yaml() {
            Ok(y) => y,
            Err(err) => {
                self.core_starting = false;
                self.core_error = Some(err.to_string());
                self.show_toast(err.to_string(), true, cx);
                return;
            }
        };
        let settings = self.store.settings().clone();
        let manager = Arc::clone(&self.core_manager);

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let svc = query_service_status();
            let res = manager.start_or_restart(&profile_yaml, &settings).await;
            let _ = tx.send((svc, res));
        });

        cx.spawn(async move |this, cx| {
            let Ok((svc, res)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.core_starting = false;
                this.service_status = svc;
                this.seed_logs_from_file();
                match res {
                    Ok((mode, version, ctrl_port)) => {
                        this.core_mode = mode;
                        this.active_controller_port = ctrl_port;
                        this.core_version = format!("meow {version}");
                        this.core_error = None;
                        this.start_telemetry_streams(cx);
                        this.refresh_proxies(cx);
                        this.check_stranded_system_dns(true, cx);
                    }
                    Err(err) => {
                        this.core_mode = CoreRunMode::Stopped;
                        this.core_error = Some(err.to_string());
                        this.show_toast(format!("内核启动失败: {err}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_proxies(&mut self, cx: &mut Context<Self>) {
        let Ok(api) = self.make_api() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.get_proxies().await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Ok((groups, nodes)) = res {
                    let keep_existing = !this.active_group_name.is_empty()
                        && groups.iter().any(|g| g.name == this.active_group_name);
                    if !keep_existing {
                        this.active_group_name = groups
                            .iter()
                            .find(|g| g.name != "GLOBAL")
                            .or_else(|| groups.first())
                            .map(|g| g.name.clone())
                            .unwrap_or_default();
                    }
                    this.groups = groups;
                    this.nodes = nodes;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        let Ok(api) = self.make_api() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.close_all_connections().await;
            let _ = tx.send(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| match res {
                    Ok(()) => this.show_toast("已断开所有活跃连接", false, cx),
                    Err(e) => this.show_toast(format!("断开连接失败: {e}"), true, cx),
                });
            }
        })
        .detach();
    }

    pub(crate) fn close_single_connection(&mut self, id: String, cx: &mut Context<Self>) {
        let Ok(api) = self.make_api() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.close_connection(&id).await;
            let _ = tx.send(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.show_toast(format!("断开连接失败: {e}"), true, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn reset_traffic_stats(&mut self, cx: &mut Context<Self>) {
        match self.traffic_store.reset() {
            Ok(()) => {
                self.session_up_bytes = 0;
                self.session_down_bytes = 0;
                self.show_toast("本地流量统计已重置", false, cx);
            }
            Err(err) => {
                self.show_toast(format!("重置流量统计失败: {err}"), true, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn save_mixed_port(&mut self, cx: &mut Context<Self>) {
        let raw = self.port_input.read(cx).text().trim().to_string();
        let Ok(port) = raw.parse::<u16>() else {
            self.show_toast("请输入有效的端口号 (1024 - 65535)", true, cx);
            return;
        };
        if port < 1024 {
            self.show_toast("代理端口建议使用 1024 及以上端口", true, cx);
            return;
        }
        self.store.settings_mut().mixed_port = port;
        self.active_mixed_port.store(port, Ordering::SeqCst);
        let _ = self.store.save();

        if self.store.settings().sys_proxy {
            let _ = set_system_proxy(true, port);
        }
        self.reload_active_profile(cx, "代理端口已更新并立即生效");
        cx.notify();
    }

    pub(crate) fn toggle_allow_lan(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().allow_lan;
        self.store.settings_mut().allow_lan = next;
        let _ = self.store.save();
        self.reload_active_profile(
            cx,
            if next {
                "已开启允许局域网连接"
            } else {
                "已关闭允许局域网连接"
            },
        );
        cx.notify();
    }

    pub(crate) fn set_tun_stack(&mut self, stack: String, cx: &mut Context<Self>) {
        if self.store.settings().tun_stack.eq_ignore_ascii_case(&stack) {
            return;
        }
        self.store.settings_mut().tun_stack = stack;
        let _ = self.store.save();
        if self.store.settings().tun_mode {
            self.reload_active_profile(cx, "TUN 协议栈已切换并生效");
        } else {
            self.show_toast("TUN 协议栈设置已保存", false, cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().auto_start;
        match set_autostart(next) {
            Ok(()) => {
                self.store.settings_mut().auto_start = next;
                let _ = self.store.save();
                self.show_toast(
                    if next {
                        "已开启 Windows 开机自动启动"
                    } else {
                        "已关闭开机自动启动"
                    },
                    false,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(format!("修改开机启动项失败: {err}"), true, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_close_to_tray(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().close_to_tray;
        self.store.settings_mut().close_to_tray = next;
        self.close_to_tray_flag.store(next, Ordering::SeqCst);
        let _ = self.store.save();
        self.show_toast(
            if next {
                "关闭窗口时将自动最小化到系统托盘"
            } else {
                "关闭窗口时将直接退出程序"
            },
            false,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn toggle_auto_latency_test(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().auto_latency_test;
        self.store.settings_mut().auto_latency_test = next;
        let _ = self.store.save();
        self.show_toast(
            if next {
                "已开启每 3 秒自动延迟测速"
            } else {
                "已关闭自动延迟测速"
            },
            false,
            cx,
        );
        if next {
            self.run_silent_auto_latency_probe(cx);
        }
        cx.notify();
    }

    pub(crate) fn add_custom_rule(&mut self, cx: &mut Context<Self>) {
        let payload = self.rule_payload_input.read(cx).text().trim().to_string();
        if payload.is_empty() {
            self.show_toast("请输入自定义规则的匹配内容（域名 / IP 段 / 进程名）", true, cx);
            return;
        }
        let target = if self.new_rule_target.trim().is_empty() {
            "DIRECT".to_string()
        } else {
            self.new_rule_target.trim().to_string()
        };

        let rule = CustomRule {
            id: uuid::Uuid::new_v4().simple().to_string(),
            enabled: true,
            rule_type: self.new_rule_type,
            payload,
            target,
        };
        self.store.settings_mut().custom_rules.insert(0, rule);
        let _ = self.store.save();
        self.rule_payload_input
            .update(cx, |input, cx| input.clear(cx));
        self.reload_active_profile(cx, "自定义规则已添加并重载到内核");
        cx.notify();
    }

    pub(crate) fn toggle_custom_rule(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(r) = self
            .store
            .settings_mut()
            .custom_rules
            .iter_mut()
            .find(|r| r.id == id)
        {
            r.enabled = !r.enabled;
        }
        let _ = self.store.save();
        self.reload_active_profile(cx, "自定义规则状态已更新");
        cx.notify();
    }

    pub(crate) fn delete_custom_rule(&mut self, id: String, cx: &mut Context<Self>) {
        self.store
            .settings_mut()
            .custom_rules
            .retain(|r| r.id != id);
        let _ = self.store.save();
        self.reload_active_profile(cx, "自定义规则已删除并重载");
        cx.notify();
    }

    pub(crate) fn sync_dns_inputs(&mut self, cx: &mut Context<Self>) {
        let cfg = self.store.settings().dns_override.clone();
        self.dns_listen_input
            .update(cx, |i, cx| i.set_text(cfg.listen, cx));
        self.dns_fake_ip_range_input
            .update(cx, |i, cx| i.set_text(cfg.fake_ip_range, cx));
        self.dns_default_ns_input
            .update(cx, |i, cx| i.set_text(cfg.default_nameserver.join(", "), cx));
        self.dns_nameserver_input
            .update(cx, |i, cx| i.set_text(cfg.nameserver.join(", "), cx));
        self.dns_fallback_input
            .update(cx, |i, cx| i.set_text(cfg.fallback.join(", "), cx));
        self.dns_proxy_ns_input
            .update(cx, |i, cx| i.set_text(cfg.proxy_server_nameserver.join(", "), cx));
        self.dns_fake_ip_filter_input
            .update(cx, |i, cx| i.set_text(cfg.fake_ip_filter.join(", "), cx));
    }

    fn read_dns_inputs_into_settings(&mut self, cx: &Context<Self>) {
        let listen = self.dns_listen_input.read(cx).text().trim().to_string();
        let fake_ip_range = self
            .dns_fake_ip_range_input
            .read(cx)
            .text()
            .trim()
            .to_string();
        let default_ns = split_dns_list(self.dns_default_ns_input.read(cx).text());
        let nameserver = split_dns_list(self.dns_nameserver_input.read(cx).text());
        let fallback = split_dns_list(self.dns_fallback_input.read(cx).text());
        let proxy_ns = split_dns_list(self.dns_proxy_ns_input.read(cx).text());
        let fake_ip_filter = split_dns_list(self.dns_fake_ip_filter_input.read(cx).text());

        let dns = &mut self.store.settings_mut().dns_override;
        dns.listen = listen;
        dns.fake_ip_range = if fake_ip_range.is_empty() {
            "198.18.0.1/16".to_string()
        } else {
            fake_ip_range
        };
        dns.default_nameserver = default_ns;
        dns.nameserver = nameserver;
        dns.fallback = fallback;
        dns.proxy_server_nameserver = proxy_ns;
        dns.fake_ip_filter = fake_ip_filter;
    }

    pub(crate) fn toggle_dns_override(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        let next = !self.store.settings().dns_override.enable;
        self.store.settings_mut().dns_override.enable = next;
        let _ = self.store.save();
        self.reload_active_profile(
            cx,
            if next {
                "已开启自定义 DNS 覆写（高于订阅配置）"
            } else {
                "已关闭 DNS 覆写，已恢复使用订阅自带 DNS"
            },
        );
        cx.notify();
    }

    pub(crate) fn save_and_apply_dns_override(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        if self.store.settings().dns_override.nameserver.is_empty() {
            self.show_toast("请至少填写一个主 DNS (nameserver) 地址", true, cx);
            return;
        }
        self.store.settings_mut().dns_override.enable = true;
        let _ = self.store.save();
        self.reload_active_profile(cx, "自定义 DNS 覆写已保存并生效（更新订阅不受影响）");
        cx.notify();
    }

    pub(crate) fn set_dns_enhanced_mode(&mut self, mode: DnsEnhancedMode, cx: &mut Context<Self>) {
        if self.store.settings().dns_override.enhanced_mode == mode {
            return;
        }
        self.read_dns_inputs_into_settings(cx);
        self.store.settings_mut().dns_override.enhanced_mode = mode;
        let _ = self.store.save();
        if self.store.settings().dns_override.enable {
            self.reload_active_profile(cx, "DNS 增强模式已切换并生效");
        }
        cx.notify();
    }

    pub(crate) fn toggle_dns_ipv6(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        let next = !self.store.settings().dns_override.ipv6;
        self.store.settings_mut().dns_override.ipv6 = next;
        let _ = self.store.save();
        if self.store.settings().dns_override.enable {
            self.reload_active_profile(cx, "DNS IPv6 设置已更新");
        }
        cx.notify();
    }

    pub(crate) fn toggle_dns_respect_rules(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        let next = !self.store.settings().dns_override.respect_rules;
        self.store.settings_mut().dns_override.respect_rules = next;
        let _ = self.store.save();
        if self.store.settings().dns_override.enable {
            self.reload_active_profile(cx, "DNS respect-rules 设置已更新");
        }
        cx.notify();
    }

    pub(crate) fn toggle_dns_use_system_hosts(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        let next = !self.store.settings().dns_override.use_system_hosts;
        self.store.settings_mut().dns_override.use_system_hosts = next;
        self.store.settings_mut().dns_override.use_hosts = next;
        let _ = self.store.save();
        if self.store.settings().dns_override.enable {
            self.reload_active_profile(cx, "DNS Hosts 设置已更新");
        }
        cx.notify();
    }

    pub(crate) fn toggle_dns_fallback_geoip(&mut self, cx: &mut Context<Self>) {
        self.read_dns_inputs_into_settings(cx);
        let next = !self.store.settings().dns_override.fallback_filter_geoip;
        self.store.settings_mut().dns_override.fallback_filter_geoip = next;
        let _ = self.store.save();
        if self.store.settings().dns_override.enable {
            self.reload_active_profile(cx, "Fallback GeoIP 过滤设置已更新");
        }
        cx.notify();
    }

    pub(crate) fn apply_dns_preset(&mut self, preset: u8, cx: &mut Context<Self>) {
        let mut cfg = DnsOverrideConfig::default();
        cfg.enable = true;
        match preset {
            0 => {
                // 国内 DoH + 境外 1.1.1.1 / 8.8.8.8 (自动走规则分流，推荐)
            }
            1 => {
                // 纯净阿里 + 腾讯 DoH (无 fallback)
                cfg.default_nameserver = vec!["223.5.5.5".into(), "119.29.29.29".into()];
                cfg.nameserver = vec![
                    "https://dns.alidns.com/dns-query".into(),
                    "https://doh.pub/dns-query".into(),
                ];
                cfg.fallback = Vec::new();
                cfg.proxy_server_nameserver = vec!["223.5.5.5".into(), "119.29.29.29".into()];
                cfg.respect_rules = false;
            }
            _ => {
                // Cloudflare + Google 全局加密 DoH (走代理防污染)
                cfg.default_nameserver = vec!["223.5.5.5".into(), "119.29.29.29".into()];
                cfg.nameserver = vec![
                    "https://1.1.1.1/dns-query".into(),
                    "https://8.8.8.8/dns-query".into(),
                ];
                cfg.fallback = Vec::new();
                cfg.proxy_server_nameserver = vec!["223.5.5.5".into(), "119.29.29.29".into()];
                cfg.respect_rules = true;
            }
        }
        self.store.settings_mut().dns_override = cfg;
        let _ = self.store.save();
        self.sync_dns_inputs(cx);
        self.reload_active_profile(cx, "已应用 DNS 覆写预设方案并生效");
        cx.notify();
    }

    pub(crate) fn reset_dns_override(&mut self, cx: &mut Context<Self>) {
        let was_enabled = self.store.settings().dns_override.enable;
        let mut def = DnsOverrideConfig::default();
        def.enable = was_enabled;
        self.store.settings_mut().dns_override = def;
        let _ = self.store.save();
        self.sync_dns_inputs(cx);
        if was_enabled {
            self.reload_active_profile(cx, "DNS 覆写参数已重置为默认值并生效");
        } else {
            self.show_toast("DNS 覆写参数已重置为默认值", false, cx);
        }
        cx.notify();
    }

    pub(crate) fn test_dns_override(&mut self, cx: &mut Context<Self>) {
        if self.dns_test_busy {
            return;
        }
        let Ok(api) = self.make_api() else {
            self.show_toast("内核尚未就绪，无法测试 DNS", true, cx);
            return;
        };
        let respect_rules_on = self.store.settings().dns_override.respect_rules;
        self.dns_test_busy = true;
        self.dns_test_result = Some((true, "正在并发测试国内 (www.baidu.com) 与海外 (api.github.com) DNS 解析...".to_string()));
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let (cn_res, intl_res) = tokio::join!(
                api.query_dns("www.baidu.com"),
                api.query_dns("api.github.com")
            );
            let results = api.get_dns_results().await.unwrap_or_default();
            let _ = tx.send((cn_res, intl_res, results));
        });

        cx.spawn(async move |this, cx| {
            let Ok((cn_res, intl_res, results)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.dns_test_busy = false;
                let find_src = |domain: &str| -> String {
                    results
                        .iter()
                        .find(|r| r.name.eq_ignore_ascii_case(domain))
                        .map(|r| {
                            let s = r
                                .from_server
                                .split(" via ")
                                .next()
                                .unwrap_or(&r.from_server)
                                .trim_start_matches("https://")
                                .trim_end_matches("/dns-query");
                            format!(" ({s})")
                        })
                        .unwrap_or_default()
                };

                let cn_text = match &cn_res {
                    Ok(ips) => format!(
                        "国内 www.baidu.com → {}{}",
                        ips.first().cloned().unwrap_or_default(),
                        find_src("www.baidu.com")
                    ),
                    Err(e) => format!("国内解析失败: {e}"),
                };
                let intl_text = match &intl_res {
                    Ok(ips) => format!(
                        "海外 api.github.com → {}{}",
                        ips.first().cloned().unwrap_or_default(),
                        find_src("api.github.com")
                    ),
                    Err(_) => {
                        if !respect_rules_on {
                            "海外解析失败（建议开启「遵循分流规则 (respect-rules)」让 Fallback DNS 走代理）".to_string()
                        } else {
                            "海外 api.github.com 解析超时，请检查代理节点或 Fallback DNS".to_string()
                        }
                    }
                };
                let all_ok = cn_res.is_ok() && intl_res.is_ok();
                let summary = format!("{cn_text}  ·  {intl_text}");
                this.dns_test_result = Some((all_ok, summary));
                this.show_toast(
                    if all_ok {
                        "DNS 覆写测试通过：国内与海外域名均解析正常"
                    } else {
                        "DNS 测试存在失败项，请查看设置卡片详情"
                    },
                    !all_ok,
                    cx,
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn check_stranded_system_dns(&mut self, auto_repair_if_service: bool, cx: &mut Context<Self>) {
        let s = self.store.settings();
        let listen_port_53 = s.dns_override.enable && s.dns_override.listen.trim().ends_with(":53");
        if s.tun_mode || listen_port_53 {
            self.stranded_dns_ifaces.clear();
            return;
        }
        let stranded = detect_stranded_loopback_dns();
        if stranded.is_empty() {
            self.stranded_dns_ifaces.clear();
            return;
        }

        if auto_repair_if_service && self.service_status.is_running() {
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.rt.spawn_blocking(move || {
                let res = service_restore_system_dns();
                let remaining = detect_stranded_loopback_dns();
                let _ = tx.send((res, remaining));
            });
            cx.spawn(async move |this, cx| {
                let Ok((res, remaining)) = rx.await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    this.stranded_dns_ifaces = remaining;
                    if let Ok(restored) = res {
                        if !restored.is_empty() {
                            this.show_toast(
                                format!(
                                    "检测到残留 127.0.0.1 系统 DNS，已自动恢复: {}",
                                    restored.join("、")
                                ),
                                false,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.stranded_dns_ifaces = stranded;
            cx.notify();
        }
    }

    pub(crate) fn repair_stranded_system_dns(&mut self, cx: &mut Context<Self>) {
        if self.dns_repair_busy {
            return;
        }
        self.dns_repair_busy = true;
        let use_service = self.service_status.is_running();
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let res = if use_service {
                service_restore_system_dns().map(|_| ())
            } else {
                restore_system_dns_elevated()
            };
            let remaining = detect_stranded_loopback_dns();
            let _ = tx.send((res, remaining));
        });

        cx.spawn(async move |this, cx| {
            let Ok((res, remaining)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.dns_repair_busy = false;
                this.stranded_dns_ifaces = remaining.clone();
                match res {
                    Ok(()) => {
                        if remaining.is_empty() {
                            this.show_toast("已将残留 127.0.0.1 网卡 DNS 恢复为自动获取 (DHCP)", false, cx);
                        } else {
                            this.show_toast(
                                format!("部分网卡仍停留在 127.0.0.1: {}", remaining.join("、")),
                                true,
                                cx,
                            );
                        }
                    }
                    Err(err) => {
                        this.show_toast(format!("恢复系统 DNS 失败: {err}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn import_custom_rules_from_dialog(&mut self, cx: &mut Context<Self>) {
        let default_target = if self.new_rule_target.trim().is_empty() {
            "DIRECT".to_string()
        } else {
            self.new_rule_target.trim().to_string()
        };

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let picked = pick_open_rules_file();
            let result = picked.map(|path| {
                let res = import_rules_from_file(&path, &default_target);
                (path, res)
            });
            let _ = tx.send(result);
        });

        cx.spawn(async move |this, cx| {
            let Ok(Some((_path, res))) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match res {
                Ok(incoming) => {
                    let (added, skipped) =
                        merge_custom_rules(&mut this.store.settings_mut().custom_rules, incoming);
                    let _ = this.store.save();
                    if added > 0 {
                        let msg = if skipped > 0 {
                            format!("成功导入 {added} 条规则（跳过 {skipped} 条重复）并已生效")
                        } else {
                            format!("成功导入 {added} 条自定义规则并已生效")
                        };
                        this.reload_active_profile(cx, "自定义规则已导入并重载生效");
                        this.show_toast(msg, false, cx);
                    } else {
                        this.show_toast(
                            format!("所选规则均已存在（跳过 {skipped} 条重复）"),
                            false,
                            cx,
                        );
                    }
                    cx.notify();
                }
                Err(err) => {
                    this.show_toast(format!("导入规则失败: {err}"), true, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn import_custom_rules_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.show_toast("剪贴板为空，请先复制 Clash/YAML/JSON 规则内容", true, cx);
            return;
        };
        let default_target = if self.new_rule_target.trim().is_empty() {
            "DIRECT".to_string()
        } else {
            self.new_rule_target.trim().to_string()
        };

        match parse_custom_rules(&text, &default_target) {
            Ok(incoming) => {
                let (added, skipped) =
                    merge_custom_rules(&mut self.store.settings_mut().custom_rules, incoming);
                let _ = self.store.save();
                if added > 0 {
                    let msg = if skipped > 0 {
                        format!("从剪贴板导入 {added} 条规则（跳过 {skipped} 条重复）")
                    } else {
                        format!("从剪贴板成功导入 {added} 条自定义规则")
                    };
                    self.reload_active_profile(cx, "自定义规则已重载生效");
                    self.show_toast(msg, false, cx);
                } else {
                    self.show_toast(
                        format!("剪贴板中的规则均已存在（跳过 {skipped} 条重复）"),
                        false,
                        cx,
                    );
                }
                cx.notify();
            }
            Err(err) => {
                self.show_toast(format!("剪贴板规则解析失败: {err}"), true, cx);
            }
        }
    }

    pub(crate) fn export_custom_rules_to_dialog(&mut self, cx: &mut Context<Self>) {
        let rules = self.store.settings().custom_rules.clone();
        if rules.is_empty() {
            self.show_toast("当前暂无可导出的自定义规则", true, cx);
            return;
        }
        let count = rules.len();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let picked = pick_save_rules_file();
            let result = picked.map(|path| {
                let res = export_rules_to_file(&path, &rules);
                (path, res)
            });
            let _ = tx.send(result);
        });

        cx.spawn(async move |this, cx| {
            let Ok(Some((path, res))) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match res {
                Ok(()) => {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("规则文件");
                    this.show_toast(format!("已导出 {count} 条规则至 {fname}"), false, cx);
                }
                Err(err) => {
                    this.show_toast(format!("导出规则失败: {err}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn set_proxy_mode(&mut self, mode: ProxyMode, cx: &mut Context<Self>) {
        if self.store.settings().proxy_mode == mode {
            return;
        }
        self.store.settings_mut().proxy_mode = mode;
        let _ = self.store.save();
        if mode == ProxyMode::Global && self.groups.iter().any(|g| g.name == "GLOBAL") {
            self.active_group_name = "GLOBAL".to_string();
        }
        cx.notify();

        let Ok(api) = self.make_api() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.patch_mode(mode).await;
            let _ = tx.send(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(err)) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.show_toast(format!("切换代理模式失败: {err}"), true, cx);
                });
            }
        })
        .detach();
    }

    fn toggle_sys_proxy(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().sys_proxy;
        let port = self.store.settings().mixed_port;
        match set_system_proxy(next, port) {
            Ok(()) => {
                self.store.settings_mut().sys_proxy = next;
                self.owned_sys_proxy.store(next, Ordering::SeqCst);
                let _ = self.store.save();
                self.show_toast(
                    if next {
                        format!("系统代理已开启 (127.0.0.1:{port})")
                    } else {
                        "系统代理已关闭".to_string()
                    },
                    false,
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(format!("切换系统代理失败: {err}"), true, cx);
            }
        }
        cx.notify();
    }

    fn toggle_tun_mode(&mut self, cx: &mut Context<Self>) {
        let next = !self.store.settings().tun_mode;
        self.service_status = query_service_status();

        if next && !self.service_status.is_running() && !is_current_process_elevated() {
            self.show_service_modal = true;
            self.service_modal_msg = Some(
                if matches!(self.service_status, ServiceInstallStatus::Outdated { .. }) {
                    "检测到旧版 TUN 增强服务（非 meow-rs 内核），请点击下方「一键升级为 meow-rs 服务」完成更新！"
                } else {
                    "尚未启用 TUN 增强服务插件。安装一次后，开启/关闭 TUN 虚拟网卡将永久免管理员权限！"
                }
                .to_string(),
            );
            cx.notify();
            return;
        }

        self.apply_tun_state(next, cx);
    }

    fn apply_tun_state(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.store.settings_mut().tun_mode = enabled;
        let _ = self.store.save();
        cx.notify();

        let profile_yaml = match self.store.read_active_profile_yaml() {
            Ok(y) => y,
            Err(err) => {
                self.store.settings_mut().tun_mode = !enabled;
                let _ = self.store.save();
                self.show_toast(err.to_string(), true, cx);
                return;
            }
        };

        let mut settings = self.store.settings().clone();
        settings.controller_port = self.active_controller_port;
        let manager = Arc::clone(&self.core_manager);
        let need_restart_to_service =
            enabled && self.core_mode != CoreRunMode::Service && self.service_status.is_running();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = if need_restart_to_service || manager.run_mode() == CoreRunMode::Stopped {
                manager
                    .start_or_restart(&profile_yaml, &settings)
                    .await
                    .map(|(m, v, p)| Some((m, v, p)))
            } else {
                manager
                    .reload_runtime_config(&profile_yaml, &settings)
                    .await
                    .map(|_| None)
            };
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match res {
                Ok(restarted) => {
                    if let Some((mode, version, ctrl_port)) = restarted {
                        this.core_mode = mode;
                        this.active_controller_port = ctrl_port;
                        this.core_version = format!("meow {version}");
                        this.start_telemetry_streams(cx);
                        this.refresh_proxies(cx);
                        this.check_stranded_system_dns(true, cx);
                    }
                    if !enabled {
                        this.check_stranded_system_dns(true, cx);
                    }
                    this.show_toast(
                        if enabled {
                            "TUN 虚拟网卡已开启（免提权服务托管）"
                        } else {
                            "TUN 虚拟网卡已关闭"
                        },
                        false,
                        cx,
                    );
                }
                Err(err) => {
                    this.store.settings_mut().tun_mode = !enabled;
                    let _ = this.store.save();
                    this.show_toast(format!("切换 TUN 失败: {err}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn install_tun_service_and_enable(&mut self, enable_tun_after: bool, cx: &mut Context<Self>) {
        if self.service_action_busy {
            return;
        }
        self.service_action_busy = true;
        self.service_modal_msg =
            Some("正在请求一次管理员授权以安装 ClashFlowService...".to_string());
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let res = install_service_elevated();
            let status = query_service_status();
            let _ = tx.send((res, status));
        });

        cx.spawn(async move |this, cx| {
            let Ok((res, status)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.service_action_busy = false;
                this.service_status = status;
                match res {
                    Ok(()) => {
                        this.show_service_modal = false;
                        this.service_modal_msg = None;
                        if enable_tun_after {
                            this.store.settings_mut().tun_mode = true;
                            let _ = this.store.save();
                        }
                        this.show_toast(
                            "TUN 增强服务安装成功！已切换为免提权服务模式",
                            false,
                            cx,
                        );
                        this.boot_core(cx);
                    }
                    Err(err) => {
                        this.service_modal_msg = Some(format!("安装失败: {err}"));
                        this.show_toast(format!("安装 TUN 增强服务失败: {err}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_tun_service(&mut self, cx: &mut Context<Self>) {
        if self.service_action_busy {
            return;
        }
        self.service_action_busy = true;
        self.service_modal_msg = Some("正在启动 ClashFlowService...".to_string());
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let res = start_service_elevated();
            let status = query_service_status();
            let _ = tx.send((res, status));
        });

        cx.spawn(async move |this, cx| {
            let Ok((res, status)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.service_action_busy = false;
                this.service_status = status;
                match res {
                    Ok(()) => {
                        this.service_modal_msg = Some("服务已启动并就绪！".to_string());
                        this.show_toast("TUN 增强服务已启动", false, cx);
                        this.boot_core(cx);
                    }
                    Err(err) => {
                        this.service_modal_msg = Some(format!("启动失败: {err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn uninstall_tun_service(&mut self, cx: &mut Context<Self>) {
        if self.service_action_busy {
            return;
        }
        self.service_action_busy = true;
        self.service_modal_msg = Some("正在卸载 ClashFlowService...".to_string());
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn_blocking(move || {
            let res = uninstall_service_elevated();
            let status = query_service_status();
            let _ = tx.send((res, status));
        });

        cx.spawn(async move |this, cx| {
            let Ok((res, status)) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.service_action_busy = false;
                this.service_status = status;
                match res {
                    Ok(()) => {
                        this.store.settings_mut().tun_mode = false;
                        let _ = this.store.save();
                        this.service_modal_msg =
                            Some("TUN 增强服务已卸载，已回退到用户模式。".to_string());
                        this.show_toast("TUN 增强服务已卸载", false, cx);
                        this.boot_core(cx);
                    }
                    Err(err) => {
                        this.service_modal_msg = Some(format!("卸载失败: {err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_service_status(&mut self, cx: &mut Context<Self>) {
        self.service_status = query_service_status();
        self.service_modal_msg = Some("服务状态已刷新".to_string());
        cx.notify();
    }

    fn select_subscription(&mut self, id: String, cx: &mut Context<Self>) {
        if self.store.settings().active_profile_id.as_deref() == Some(id.as_str()) {
            return;
        }
        if let Err(err) = self.store.select_subscription(&id) {
            self.show_toast(err.to_string(), true, cx);
            return;
        }
        self.reload_active_profile(cx, "已切换订阅配置");
    }

    fn handle_delete_subscription_click(&mut self, id: String, cx: &mut Context<Self>) {
        // Two-step inline confirmation on the card to prevent accidental deletion
        if self.pending_delete_sub.as_deref() != Some(id.as_str()) {
            self.pending_delete_sub = Some(id.clone());
            self.pending_delete_seq = self.pending_delete_seq.wrapping_add(1);
            let seq = self.pending_delete_seq;
            cx.notify();

            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_secs(4)).await;
                let _ = tx.send(());
            });
            cx.spawn(async move |this, cx| {
                let _ = rx.await;
                let _ = this.update(cx, |this, cx| {
                    if this.pending_delete_seq == seq {
                        this.pending_delete_sub = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }

        self.pending_delete_sub = None;
        let was_active = self.store.settings().active_profile_id.as_deref() == Some(id.as_str());
        match self.store.delete_subscription(&id) {
            Ok(removed_name) => {
                if was_active {
                    let msg = if self.store.subscriptions().is_empty() {
                        "已删除订阅，已切换为内置直连基础配置"
                    } else {
                        "已删除订阅并切换到其他配置"
                    };
                    self.reload_active_profile(cx, msg);
                } else {
                    self.show_toast(format!("已删除订阅「{removed_name}」"), false, cx);
                }
            }
            Err(err) => {
                self.show_toast(err.to_string(), true, cx);
            }
        }
        cx.notify();
    }

    fn reload_active_profile(&mut self, cx: &mut Context<Self>, ok_msg: &'static str) {
        let profile_yaml = match self.store.read_active_profile_yaml() {
            Ok(y) => y,
            Err(err) => {
                self.show_toast(err.to_string(), true, cx);
                return;
            }
        };
        let mut settings = self.store.settings().clone();
        settings.controller_port = self.active_controller_port;
        let manager = Arc::clone(&self.core_manager);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = if manager.run_mode() == CoreRunMode::Stopped {
                manager
                    .start_or_restart(&profile_yaml, &settings)
                    .await
                    .map(|(_, _, p)| Some(p))
            } else {
                manager
                    .reload_runtime_config(&profile_yaml, &settings)
                    .await
                    .map(|_| None)
            };
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| match res {
                    Ok(maybe_port) => {
                        if let Some(p) = maybe_port {
                            this.active_controller_port = p;
                        }
                        this.active_group_name.clear();
                        this.refresh_proxies(cx);
                        this.show_toast(ok_msg, false, cx);
                    }
                    Err(err) => {
                        this.show_toast(format!("加载配置失败: {err}"), true, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn refresh_single_subscription(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(sub) = self.store.subscriptions().iter().find(|s| s.id == id).cloned() else {
            return;
        };

        if sub.sub_type == SubscriptionType::Local {
            if self.store.settings().active_profile_id.as_deref() == Some(id.as_str()) {
                self.reload_active_profile(cx, "本地 YAML 已重新加载");
            } else {
                self.show_toast("本地配置已就绪", false, cx);
            }
            return;
        }

        let Some(url) = sub.url.clone() else {
            return;
        };

        self.refreshing_subs = true;
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = fetch_remote_subscription(&url).await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.refreshing_subs = false;
                match res {
                    Ok(fetched) => {
                        if let Err(err) =
                            this.store.update_remote_subscription_content(&id, fetched)
                        {
                            this.show_toast(format!("保存订阅失败: {err}"), true, cx);
                        } else if this.store.settings().active_profile_id.as_deref()
                            == Some(id.as_str())
                        {
                            this.reload_active_profile(cx, "订阅已更新并生效");
                        } else {
                            this.show_toast("订阅已更新", false, cx);
                        }
                    }
                    Err(err) => {
                        this.show_toast(format!("更新订阅失败: {err}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_all_subscriptions(&mut self, cx: &mut Context<Self>) {
        let remotes: Vec<(String, String)> = self
            .store
            .subscriptions()
            .iter()
            .filter_map(|s| {
                if s.sub_type == SubscriptionType::Remote {
                    s.url.clone().map(|u| (s.id.clone(), u))
                } else {
                    None
                }
            })
            .collect();

        if remotes.is_empty() {
            self.reload_active_profile(cx, "已重新加载本地配置");
            return;
        }

        self.refreshing_subs = true;
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let mut results = Vec::new();
            for (id, url) in remotes {
                let res = fetch_remote_subscription(&url).await;
                results.push((id, res));
            }
            let _ = tx.send(results);
        });

        cx.spawn(async move |this, cx| {
            let Ok(results) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.refreshing_subs = false;
                let mut ok_count = 0usize;
                let mut active_updated = false;
                let active_id = this.store.settings().active_profile_id.clone();

                for (id, res) in results {
                    if let Ok(fetched) = res {
                        if this
                            .store
                            .update_remote_subscription_content(&id, fetched)
                            .is_ok()
                        {
                            ok_count += 1;
                            if active_id.as_deref() == Some(id.as_str()) {
                                active_updated = true;
                            }
                        }
                    }
                }

                if active_updated {
                    this.reload_active_profile(cx, "全部订阅更新完成并已生效");
                } else if ok_count > 0 {
                    this.show_toast(format!("成功更新 {ok_count} 个订阅"), false, cx);
                } else {
                    this.show_toast("订阅更新失败，请检查网络连接", true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_import_modal = true;
        self.import_error = None;
        self.import_busy = false;
        self.sub_name_input.update(cx, |input, cx| input.clear(cx));
        self.sub_source_input
            .update(cx, |input, cx| input.clear(cx));
        let focus = self.sub_name_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_import_modal(&mut self, cx: &mut Context<Self>) {
        self.show_import_modal = false;
        self.import_error = None;
        cx.notify();
    }

    fn submit_import_subscription(&mut self, cx: &mut Context<Self>) {
        if self.import_busy {
            return;
        }
        let name = self.sub_name_input.read(cx).text().trim().to_string();
        let source = self.sub_source_input.read(cx).text().trim().to_string();

        if source.is_empty() {
            self.import_error = Some(match self.import_kind {
                ImportKind::RemoteUrl => "请输入有效的订阅链接 (URL)".to_string(),
                ImportKind::LocalFile => "请输入本地 YAML 文件路径".to_string(),
            });
            cx.notify();
            return;
        }

        let final_name = if name.is_empty() {
            match self.import_kind {
                ImportKind::RemoteUrl => "新建远程订阅".to_string(),
                ImportKind::LocalFile => "新建本地配置".to_string(),
            }
        } else {
            name
        };

        if self.import_kind == ImportKind::LocalFile {
            let clean_path = source.trim_matches('"');
            match self
                .store
                .import_local_file(final_name, &PathBuf::from(clean_path))
            {
                Ok(_) => {
                    self.show_import_modal = false;
                    self.import_error = None;
                    self.reload_active_profile(cx, "本地 YAML 配置已导入并启用");
                }
                Err(err) => {
                    self.import_error = Some(err.to_string());
                }
            }
            cx.notify();
            return;
        }

        self.import_busy = true;
        self.import_error = None;
        cx.notify();

        let url_clone = source.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = fetch_remote_subscription(&url_clone).await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.import_busy = false;
                match res {
                    Ok(fetched) => {
                        match this
                            .store
                            .add_fetched_remote_subscription(final_name, source, fetched)
                        {
                            Ok(_) => {
                                this.show_import_modal = false;
                                this.import_error = None;
                                this.reload_active_profile(cx, "订阅导入成功并已启用");
                            }
                            Err(err) => {
                                this.import_error = Some(err.to_string());
                            }
                        }
                    }
                    Err(err) => {
                        this.import_error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_node(&mut self, node_name: String, cx: &mut Context<Self>) {
        let Some(group) = self.current_group().cloned() else {
            return;
        };
        if !group.selectable {
            self.show_toast(
                format!(
                    "「{}」策略组类型 ({}) 不支持手动固定节点",
                    group.name, group.group_type
                ),
                false,
                cx,
            );
            return;
        }

        let group_name = group.name.clone();
        let is_auto_group = !group.group_type.eq_ignore_ascii_case("Selector");
        if let Some(g) = self.groups.iter_mut().find(|g| g.name == group_name) {
            g.now = node_name.clone();
            if is_auto_group {
                g.fixed = Some(node_name.clone());
            }
        }
        cx.notify();

        let Ok(api) = self.make_api() else {
            return;
        };
        let group_for_req = group_name.clone();
        let node_for_req = node_name.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.select_proxy(&group_for_req, &node_for_req).await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| match res {
                    Ok(()) => {
                        this.refresh_proxies(cx);
                        let msg = if is_auto_group {
                            format!("已将「{group_name}」手动固定为 {node_name}")
                        } else {
                            format!("已将「{group_name}」切换为 {node_name}")
                        };
                        this.show_toast(msg, false, cx);
                    }
                    Err(err) => {
                        this.show_toast(format!("切换节点失败: {err}"), true, cx);
                        this.refresh_proxies(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn unfix_current_group(&mut self, cx: &mut Context<Self>) {
        let Some(group) = self.current_group().cloned() else {
            return;
        };
        let Ok(api) = self.make_api() else {
            return;
        };
        let group_name = group.name.clone();
        let req_group = group_name.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.unfix_proxy(&req_group).await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| match res {
                    Ok(()) => {
                        if let Some(g) = this.groups.iter_mut().find(|g| g.name == group_name) {
                            g.fixed = None;
                        }
                        this.refresh_proxies(cx);
                        this.show_toast(format!("「{group_name}」已恢复自动择优选择"), false, cx);
                    }
                    Err(err) => {
                        this.show_toast(format!("恢复自动选择失败: {err}"), true, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn run_group_latency_test(&mut self, cx: &mut Context<Self>) {
        if self.testing_latency {
            return;
        }
        let Some(group) = self.current_group().cloned() else {
            return;
        };
        let Ok(api) = self.make_api() else {
            return;
        };

        self.testing_latency = true;
        for name in &group.all {
            if let Some(node) = self.nodes.get_mut(name) {
                node.delay = DelayStatus::Testing;
            }
        }
        cx.notify();

        let group_name = group.name.clone();
        let member_names = group.all.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let batch = api
                .test_group_delays(&group_name, 5000)
                .await
                .unwrap_or_default();
            if !batch.is_empty() {
                let _ = tx.send(batch);
                return;
            }

            let mut results = HashMap::new();
            let mut handles = Vec::new();
            for name in member_names {
                let api_c = api.clone();
                handles.push(tokio::spawn(async move {
                    let delay = api_c.test_proxy_delay(&name, 5000).await.ok().flatten();
                    (name, delay)
                }));
            }
            for h in handles {
                if let Ok((name, Some(ms))) = h.await {
                    results.insert(name, ms);
                }
            }
            let _ = tx.send(results);
        });

        cx.spawn(async move |this, cx| {
            let Ok(delays) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.testing_latency = false;
                for name in &group.all {
                    if let Some(node) = this.nodes.get_mut(name) {
                        if let Some(&ms) = delays.get(name) {
                            node.delay = if ms > 0 {
                                DelayStatus::Ok(ms)
                            } else {
                                DelayStatus::Timeout
                            };
                        } else {
                            node.delay = DelayStatus::Timeout;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn test_single_node_delay(&mut self, node_name: String, cx: &mut Context<Self>) {
        let Ok(api) = self.make_api() else {
            return;
        };
        if let Some(node) = self.nodes.get_mut(&node_name) {
            node.delay = DelayStatus::Testing;
            cx.notify();
        }

        let target = node_name.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let res = api.test_proxy_delay(&target, 5000).await;
            let _ = tx.send(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(node) = this.nodes.get_mut(&node_name) {
                        node.delay = match res {
                            Ok(Some(ms)) => DelayStatus::Ok(ms),
                            _ => DelayStatus::Timeout,
                        };
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn copy_proxy_command(&mut self, cx: &mut Context<Self>) {
        let port = self.store.settings().mixed_port;
        let cmd = format!(
            "$env:HTTP_PROXY=\"http://127.0.0.1:{port}\"; $env:HTTPS_PROXY=\"http://127.0.0.1:{port}\""
        );
        cx.write_to_clipboard(ClipboardItem::new_string(cmd));
        self.copied_port_flash = true;
        self.show_toast(format!("已复制终端代理命令 (端口 :{port})"), false, cx);
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let _ = tx.send(());
        });

        cx.spawn(async move |this, cx| {
            let _ = rx.await;
            let _ = this.update(cx, |this, cx| {
                this.copied_port_flash = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn current_group(&self) -> Option<&ProxyGroupInfo> {
        self.groups
            .iter()
            .find(|g| g.name == self.active_group_name)
            .or_else(|| self.groups.first())
    }

    fn resolved_active_outbound_name(&self) -> Option<String> {
        let group = self.current_group()?;
        let mut cursor = group.now.clone();
        for _ in 0..4 {
            if let Some(sub_group) = self.groups.iter().find(|g| g.name == cursor) {
                if !sub_group.now.is_empty() && sub_group.now != cursor {
                    cursor = sub_group.now.clone();
                    continue;
                }
            }
            break;
        }
        if cursor.is_empty() {
            None
        } else {
            Some(cursor)
        }
    }

    fn active_node_info(&self) -> (String, String, DelayStatus) {
        let Some(cursor) = self.resolved_active_outbound_name() else {
            return (
                "DIRECT 直连出站".to_string(),
                "DIRECT".to_string(),
                DelayStatus::Untested,
            );
        };
        if let Some(node) = self.nodes.get(&cursor) {
            let upper = node.name.to_uppercase();
            let title = if upper == "DIRECT" {
                "DIRECT 直连出站".to_string()
            } else if upper == "REJECT" {
                "REJECT 拦截流量".to_string()
            } else if upper.starts_with(&node.region_code) {
                node.name.clone()
            } else {
                format!("{} {}", node.region_code, node.name)
            };
            (title, node.protocol.clone(), node.delay)
        } else if !cursor.is_empty() {
            (cursor, "DIRECT".to_string(), DelayStatus::Untested)
        } else {
            (
                "DIRECT 直连出站".to_string(),
                "DIRECT".to_string(),
                DelayStatus::Untested,
            )
        }
    }

    fn filtered_nodes(&self) -> Vec<ProxyNodeInfo> {
        let Some(group) = self.current_group() else {
            return Vec::new();
        };
        let query = self.search_query.trim().to_lowercase();
        let mut list: Vec<ProxyNodeInfo> = group
            .all
            .iter()
            .filter_map(|name| self.nodes.get(name).cloned())
            .filter(|node| {
                if query.is_empty() {
                    true
                } else {
                    node.name.to_lowercase().contains(&query)
                        || node.protocol.to_lowercase().contains(&query)
                        || node.region_code.to_lowercase().contains(&query)
                }
            })
            .collect();

        if self.sort_by_latency {
            list.sort_by_key(|n| match n.delay {
                DelayStatus::Ok(ms) => (0u8, ms),
                DelayStatus::Testing => (1u8, u32::MAX),
                DelayStatus::Untested => (2u8, u32::MAX),
                DelayStatus::Timeout => (3u8, u32::MAX),
            });
        }
        list
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current_mode = self.store.settings().proxy_mode;
        let port = self.store.settings().mixed_port;

        let (status_bg, status_label) = if self.core_starting {
            (color(BUTTER), "启动中...".to_string())
        } else if self.core_mode == CoreRunMode::Stopped {
            (color(CORAL_ERR), "未启动".to_string())
        } else {
            (color(MINT), self.core_version.clone())
        };

        let nav_tab = |id: &'static str, icon: &'static str, label: &'static str, page: AppPage| {
            let active = self.current_page == page;
            div()
                .id(id)
                .px(px(8.))
                .py(px(4.))
                .rounded_full()
                .border_2()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .font_weight(FontWeight::BOLD)
                .when(active, |d| {
                    d.bg(color(SKY))
                        .border_color(color(INK))
                        .text_color(color(INK))
                        .shadow(shadow_brutal_sm())
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(color(INK_MUTED))
                        .hover(|s| s.text_color(color(INK)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.current_page = page;
                    if page == AppPage::Settings {
                        let current_p = this.store.settings().mixed_port.to_string();
                        this.port_input.update(cx, |i, cx| i.set_text(current_p, cx));
                        this.sync_dns_inputs(cx);
                    }
                    cx.notify();
                }))
                .child(svg().path(icon).size(px(12.5)).text_color(color(INK)))
                .child(label)
        };

        let mode_tab = |id: &'static str, label: &'static str, mode: ProxyMode| {
            let active = current_mode == mode;
            div()
                .id(id)
                .px(px(8.))
                .py(px(4.))
                .rounded_full()
                .border_2()
                .cursor_pointer()
                .text_size(px(11.5))
                .font_weight(FontWeight::BOLD)
                .when(active, |d| {
                    d.bg(color(BUTTER))
                        .border_color(color(INK))
                        .text_color(color(INK))
                        .shadow(shadow_brutal_sm())
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(color(INK_MUTED))
                        .hover(|s| s.text_color(color(INK)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_proxy_mode(mode, cx);
                }))
                .child(label)
        };

        div()
            .w_full()
            .px(px(12.))
            .py(px(8.))
            .rounded_full()
            .bg(color(PAPER))
            .border_2()
            .border_color(color(INK))
            .shadow(shadow_brutal())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(6.))
            // Brand + Status Pill
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        div()
                            .id("brand-home-btn")
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.current_page = AppPage::Home;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(32.))
                                    .rounded_full()
                                    .bg(color(BERRY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/hub.svg")
                                            .size(px(16.))
                                            .text_color(color(INK)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("ClashFlow"),
                            ),
                    )
                    .child(
                        div()
                            .id("core-status-pill")
                            .min_w(px(96.))
                            .px(px(8.))
                            .py(px(2.5))
                            .rounded_full()
                            .bg(status_bg)
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .flex_shrink_0()
                            .cursor_pointer()
                            .font_family(FONT_MONO)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.boot_core(cx);
                            }))
                            .child(div().size(px(5.5)).rounded_full().bg(color(INK)))
                            .child(status_label),
                    ),
            )
            // Top Page Navigation Pill: 代理 / 日志 / 统计 / 设置
            .child(
                div()
                    .p(px(2.5))
                    .rounded_full()
                    .bg(color(CREAM_WARM))
                    .border_2()
                    .border_color(color(INK))
                    .flex()
                    .items_center()
                    .gap(px(1.))
                    .child(nav_tab("nav-home", "icons/apps.svg", "代理", AppPage::Home))
                    .child(nav_tab("nav-logs", "icons/logs.svg", "日志", AppPage::Logs))
                    .child(nav_tab("nav-stats", "icons/chart.svg", "统计", AppPage::Stats))
                    .child(nav_tab(
                        "nav-settings",
                        "icons/settings.svg",
                        "设置",
                        AppPage::Settings,
                    )),
            )
            // Segmented Routing Mode Pill
            .child(
                div()
                    .p(px(2.5))
                    .rounded_full()
                    .bg(color(CREAM_WARM))
                    .border_2()
                    .border_color(color(INK))
                    .flex()
                    .items_center()
                    .gap(px(1.))
                    .child(mode_tab("mode-rule", "规则分流", ProxyMode::Rule))
                    .child(mode_tab("mode-global", "全局代理", ProxyMode::Global))
                    .child(mode_tab("mode-direct", "直接连接", ProxyMode::Direct)),
            )
            // Live Speed & Port Capsule (fixed widths so changing digits never shift header buttons)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(4.))
                            .rounded_full()
                            .bg(color(LAVENDER_SOFT))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .flex_shrink_0()
                            .font_family(FONT_MONO)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .flex_shrink_0()
                                    .child(
                                        svg()
                                            .path("icons/arrow_up.svg")
                                            .size(px(11.5))
                                            .text_color(color(INK))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .w(px(54.))
                                            .flex()
                                            .justify_end()
                                            .overflow_hidden()
                                            .child(format_speed(self.traffic.up_bytes_per_sec)),
                                    ),
                            )
                            .child(div().w(px(1.5)).h(px(11.)).bg(color(INK)).flex_shrink_0())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .flex_shrink_0()
                                    .child(
                                        svg()
                                            .path("icons/arrow_down.svg")
                                            .size(px(11.5))
                                            .text_color(color(INK))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .w(px(54.))
                                            .flex()
                                            .justify_end()
                                            .overflow_hidden()
                                            .child(format_speed(self.traffic.down_bytes_per_sec)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("copy-port-btn")
                            .w(px(68.))
                            .py(px(4.))
                            .rounded_full()
                            .bg(color(SKY))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal_sm())
                            .hover(|s| s.bg(color(BUTTER)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(3.))
                            .flex_shrink_0()
                            .font_family(FONT_MONO)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_proxy_command(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/terminal.svg")
                                    .size(px(12.5))
                                    .text_color(color(INK))
                                    .flex_shrink_0(),
                            )
                            .child(if self.copied_port_flash {
                                "已复制".to_string()
                            } else {
                                format!(":{port}")
                            }),
                    ),
            )
    }

    fn render_hero_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (active_name, active_proto, active_delay) = self.active_node_info();
        let (delay_bg, delay_text) = delay_badge_style(active_delay);
        let mode_label = format!(
            "{} · {} 个活跃连接",
            self.store.settings().proxy_mode.display_zh(),
            self.traffic.active_connections
        );

        let sys_proxy_on = self.store.settings().sys_proxy;
        let tun_on = self.store.settings().tun_mode;

        let (service_badge_bg, service_badge_text) = match &self.service_status {
            ServiceInstallStatus::Running { .. } => (color(MINT), "免提权服务 ✓"),
            ServiceInstallStatus::Outdated { .. } => (color(PEACH), "需升级插件"),
            ServiceInstallStatus::Stopped => (color(PEACH), "服务已停止"),
            ServiceInstallStatus::NotInstalled => (color(PAPER), "安装插件"),
            ServiceInstallStatus::Error(_) => (color(CORAL_ERR), "服务异常"),
        };

        let tun_desc = if tun_on {
            if self.core_mode == CoreRunMode::Service {
                "虚拟网卡已开启 · 免提权服务托管"
            } else {
                "虚拟网卡已开启 · 全局接管"
            }
        } else if self.service_status.is_running() {
            "免提权服务就绪 · 点击接管全局流量"
        } else if matches!(self.service_status, ServiceInstallStatus::Outdated { .. }) {
            "旧版服务需升级 · 点击更新至 meow-rs"
        } else {
            "插件未安装 · 点击安装免提权服务"
        };

        div()
            .w_full()
            .grid()
            .grid_cols(12)
            .gap(px(20.))
            // Left: Strawberry Pink Hero Capsule (7/12)
            .child(
                div()
                    .col_span(7)
                    .min_w_0()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(24.))
                    .bg(color(BERRY))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_lg())
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(24.))
                    .child(
                        div()
                            .absolute()
                            .right(px(16.))
                            .bottom(px(8.))
                            .w(px(192.))
                            .h(px(144.))
                            .child(
                                svg()
                                    .path("icons/hero_sparkle.svg")
                                    .w(px(192.))
                                    .h(px(144.))
                                    .text_color(color(INK).opacity(0.18)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(16.))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .px(px(12.))
                                            .py(px(3.))
                                            .rounded_full()
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .w_auto()
                                            .self_start()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child(
                                                svg()
                                                    .path("icons/bolt.svg")
                                                    .size(px(14.))
                                                    .text_color(color(INK)),
                                            )
                                            .child("当前出站线路"),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_size(px(26.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .mt(px(4.))
                                            .truncate()
                                            .child(active_name),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w(px(78.))
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(delay_bg)
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_family(FONT_MONO)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .flex_shrink_0()
                                    .child(delay_text),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .px(px(12.))
                                            .py(px(5.))
                                            .rounded_full()
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child(active_proto),
                                    )
                                    .child(
                                        div()
                                            .id("hero-active-conns-pill")
                                            .px(px(12.))
                                            .py(px(5.))
                                            .rounded_full()
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .hover(|s| s.bg(color(CREAM_WARM)))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.current_page = AppPage::Logs;
                                                cx.notify();
                                            }))
                                            .child(mode_label),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-latency-test")
                                    .px(px(20.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(BUTTER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(CREAM_WARM)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_group_latency_test(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/speed.svg")
                                            .size(px(18.))
                                            .text_color(color(INK)),
                                    )
                                    .child(if self.testing_latency {
                                        "测速中..."
                                    } else {
                                        "一键测速"
                                    }),
                            ),
                    ),
            )
            // Right: Two Cute Neo-Brutalist Switch Cards (5/12)
            .child(
                div()
                    .col_span(5)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .justify_between()
                    .child(
                        div()
                            .id("card-sys-proxy")
                            .flex_1()
                            .rounded(px(24.))
                            .bg(color(LAVENDER))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal())
                            .px(px(24.))
                            .py(px(20.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sys_proxy(cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(16.))
                                    .child(
                                        div()
                                            .size(px(48.))
                                            .rounded(px(16.))
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .child(
                                                svg()
                                                    .path("icons/language.svg")
                                                    .size(px(24.))
                                                    .text_color(color(INK)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.))
                                            .child(
                                                div()
                                                    .text_size(px(18.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("系统代理"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK))
                                                    .child(if sys_proxy_on {
                                                        "已接管系统 HTTP / SOCKS5"
                                                    } else {
                                                        "未开启 · 仅本地端口监听"
                                                    }),
                                            ),
                                    ),
                            )
                            .child(render_toggle_pill(sys_proxy_on)),
                    )
                    .child(
                        div()
                            .id("card-tun-mode")
                            .flex_1()
                            .rounded(px(24.))
                            .bg(color(BUTTER))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal())
                            .px(px(24.))
                            .py(px(20.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_tun_mode(cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(14.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .size(px(46.))
                                            .rounded(px(16.))
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .child(
                                                svg()
                                                    .path("icons/lan.svg")
                                                    .size(px(24.))
                                                    .text_color(color(INK)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.))
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.))
                                                    .flex_wrap()
                                                    .child(
                                                        div()
                                                            .text_size(px(17.))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(color(INK))
                                                            .child("TUN 虚拟网卡"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("tun-service-badge")
                                                            .px(px(8.))
                                                            .py(px(1.))
                                                            .rounded_full()
                                                            .bg(service_badge_bg)
                                                            .border_2()
                                                            .border_color(color(INK))
                                                            .text_size(px(11.))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(color(INK))
                                                            .cursor_pointer()
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| cx.stop_propagation(),
                                                            )
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.service_status =
                                                                        query_service_status();
                                                                    this.service_modal_msg = None;
                                                                    this.show_service_modal = true;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(service_badge_text),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK))
                                                    .truncate()
                                                    .child(tun_desc),
                                            ),
                                    ),
                            )
                            .child(render_toggle_pill(tun_on)),
                    ),
            )
    }

    fn render_subscriptions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let subs = self.store.subscriptions().to_vec();
        let sub_count = subs.len();
        let active_id = self.store.settings().active_profile_id.clone();

        let mut sub_cards = Vec::with_capacity(subs.len());
        for (idx, sub) in subs.into_iter().enumerate() {
            sub_cards.push(
                self.render_sub_card(idx, sub, active_id.as_deref(), cx)
                    .into_any_element(),
            );
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("订阅配置"),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(PEACH))
                                    .border_2()
                                    .border_color(color(INK))
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child(sub_count.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("btn-refresh-all-subs")
                                    .px(px(16.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_all_subscriptions(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/sync.svg")
                                            .size(px(15.))
                                            .text_color(color(INK)),
                                    )
                                    .child(if self.refreshing_subs {
                                        "更新中..."
                                    } else {
                                        "全部更新"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-open-import")
                                    .px(px(16.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(BERRY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BERRY_DEEP)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_import_modal(window, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/add.svg")
                                            .size(px(15.))
                                            .text_color(color(INK)),
                                    )
                                    .child("导入订阅"),
                            ),
                    ),
            )
            .child(if sub_cards.is_empty() {
                div()
                    .w_full()
                    .py(px(28.))
                    .px(px(24.))
                    .rounded(px(24.))
                    .bg(color(PAPER))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_sm())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("暂无订阅配置"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(color(INK_MUTED))
                                    .child("当前使用内置直连基础配置运行，点击右侧「导入订阅」添加远程订阅链接或本地 YAML"),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-empty-import-sub")
                            .px(px(18.))
                            .py(px(8.))
                            .rounded_full()
                            .bg(color(BERRY))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal_sm())
                            .hover(|s| s.bg(color(BERRY_DEEP)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_import_modal(window, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/add.svg")
                                    .size(px(15.))
                                    .text_color(color(INK)),
                            )
                            .child("导入订阅"),
                    )
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .grid()
                    .grid_cols(3)
                    .gap(px(20.))
                    .children(sub_cards)
                    .into_any_element()
            })
    }

    fn render_sub_card(
        &self,
        idx: usize,
        sub: Subscription,
        active_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = active_id == Some(sub.id.as_str());
        let is_confirming_del = self.pending_delete_sub.as_deref() == Some(sub.id.as_str());
        let sub_id = sub.id.clone();
        let refresh_id = sub.id.clone();
        let del_id = sub.id.clone();
        let pct = sub.usage_percent();
        let quota_text = sub.quota_text();
        let footer_text = sub.footer_text();
        let action_label = if sub.sub_type == SubscriptionType::Local {
            "重载"
        } else {
            "更新"
        };

        div()
            .id(("sub-card", idx))
            .p(px(20.))
            .rounded(px(24.))
            .border_2()
            .border_color(color(INK))
            .cursor_pointer()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.))
            .when(is_active, |d| {
                d.bg(color(CREAM_WARM)).shadow(shadow_brutal())
            })
            .when(!is_active, |d| {
                d.bg(color(PAPER))
                    .shadow(shadow_brutal_sm())
                    .hover(|s| s.bg(color(CREAM)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_subscription(sub_id.clone(), cx);
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .truncate()
                                    .child(sub.name.clone()),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color(INK_MUTED))
                                    .child(quota_text),
                            ),
                    )
                    .child(
                        div()
                            .px(px(10.))
                            .py(px(2.))
                            .rounded_full()
                            .border_2()
                            .border_color(color(INK))
                            .flex_shrink_0()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .when(is_active, |d| {
                                d.bg(color(MINT)).text_color(color(INK)).child("使用中")
                            })
                            .when(!is_active, |d| {
                                d.bg(color(CREAM))
                                    .text_color(color(INK_MUTED))
                                    .child("备用")
                            }),
                    ),
            )
            .when(sub.total_bytes > 0, |d| {
                d.child(
                    div()
                        .w_full()
                        .h(px(10.))
                        .rounded_full()
                        .bg(color(PAPER))
                        .border_2()
                        .border_color(color(INK))
                        .overflow_hidden()
                        .child(div().h_full().bg(color(BERRY)).w(relative(pct / 100.0))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .pt(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(color(INK_MUTED))
                            .child(footer_text),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(("sub-refresh", idx))
                                    .px(px(12.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_single_subscription(refresh_id.clone(), cx);
                                    }))
                                    .child(action_label),
                            )
                            .child(
                                div()
                                    .id(("sub-delete", idx))
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(if is_confirming_del {
                                        color(CORAL_ERR)
                                    } else {
                                        color(PEACH)
                                    })
                                    .border_2()
                                    .border_color(color(INK))
                                    .hover(|s| s.bg(color(CORAL_ERR)))
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.handle_delete_subscription_click(del_id.clone(), cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/trash.svg")
                                            .size(px(12.))
                                            .text_color(color(INK)),
                                    )
                                    .child(if is_confirming_del { "确认删除" } else { "删除" }),
                            ),
                    ),
            )
    }

    fn resolved_node_delay(&self, name: &str) -> DelayStatus {
        let mut cursor = name.to_string();
        for _ in 0..4 {
            if let Some(sub_group) = self.groups.iter().find(|g| g.name == cursor) {
                if !sub_group.now.is_empty() && sub_group.now != cursor {
                    cursor = sub_group.now.clone();
                    continue;
                }
            }
            break;
        }
        self.nodes
            .get(&cursor)
            .map(|n| n.delay)
            .unwrap_or(DelayStatus::Untested)
    }

    fn render_nodes_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_group = self.current_group().cloned();
        let active_group_name = self.active_group_name.clone();
        let active_now = active_group
            .as_ref()
            .map(|g| g.now.clone())
            .unwrap_or_default();
        let current_is_fixed_auto = active_group
            .as_ref()
            .map(|g| !g.group_type.eq_ignore_ascii_case("Selector") && g.fixed.is_some())
            .unwrap_or(false);
        let nodes = self.filtered_nodes();

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .flex_wrap()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .flex_wrap()
                            .children(self.groups.iter().enumerate().map(|(idx, g)| {
                                let is_active = g.name == active_group_name;
                                let g_name = g.name.clone();
                                let icon_path = if idx == 0 {
                                    "icons/apps.svg"
                                } else {
                                    "icons/public.svg"
                                };
                                div()
                                    .id(("group-tab", idx))
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .when(is_active, |d| {
                                        d.bg(color(SKY)).text_color(color(INK))
                                    })
                                    .when(!is_active, |d| {
                                        d.bg(color(PAPER))
                                            .text_color(color(INK_MUTED))
                                            .hover(|s| s.text_color(color(INK)))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.active_group_name = g_name.clone();
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(icon_path)
                                            .size(px(15.))
                                            .text_color(color(INK)),
                                    )
                                    .child(g.name.clone())
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .child(g.all.len().to_string()),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .when(current_is_fixed_auto, |d| {
                                d.child(
                                    div()
                                        .id("btn-unfix-auto-group")
                                        .px(px(14.))
                                        .py(px(6.))
                                        .rounded_full()
                                        .bg(color(MINT))
                                        .border_2()
                                        .border_color(color(INK))
                                        .shadow(shadow_brutal_sm())
                                        .hover(|s| s.bg(color(BUTTER)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.))
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color(INK))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.unfix_current_group(cx);
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/sync.svg")
                                                .size(px(15.))
                                                .text_color(color(INK)),
                                        )
                                        .child("恢复自动"),
                                )
                            })
                            .child(
                                div()
                                    .w(px(230.))
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        svg()
                                            .path("icons/search.svg")
                                            .size(px(17.))
                                            .text_color(color(INK))
                                            .flex_shrink_0(),
                                    )
                                    .child(div().flex_1().child(self.search_input.clone())),
                            )
                            .child(
                                div()
                                    .id("btn-sort-latency")
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .when(self.sort_by_latency, |d| d.bg(color(BUTTER)))
                                    .when(!self.sort_by_latency, |d| {
                                        d.bg(color(PAPER)).hover(|s| s.bg(color(CREAM_WARM)))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sort_by_latency = !this.sort_by_latency;
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/sort.svg")
                                            .size(px(17.))
                                            .text_color(color(INK)),
                                    )
                                    .child("按延迟"),
                            ),
                    ),
            )
            .child(if nodes.is_empty() {
                div()
                    .w_full()
                    .py(px(40.))
                    .rounded(px(24.))
                    .bg(color(PAPER))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_sm())
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .child(if self.search_query.trim().is_empty() {
                                "当前策略组暂无外部代理节点，点击右上角「导入订阅」添加你的节点配置"
                            } else {
                                "未找到匹配的代理节点"
                            }),
                    )
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .grid()
                    .grid_cols(3)
                    .gap(px(18.))
                    .children(nodes.into_iter().enumerate().map(|(idx, node)| {
                        let is_selected = node.name == active_now;
                        let node_click_name = node.name.clone();
                        let node_delay_name = node.name.clone();
                        let sub_group_now = self
                            .groups
                            .iter()
                            .find(|g| g.name == node.name)
                            .map(|g| g.now.clone())
                            .filter(|s| !s.is_empty());
                        let subtitle = match &sub_group_now {
                            Some(now) => format!("{} · {}", node.protocol, now),
                            None => node.protocol.clone(),
                        };
                        let effective_delay = match node.delay {
                            DelayStatus::Untested if sub_group_now.is_some() => {
                                self.resolved_node_delay(&node.name)
                            }
                            other => other,
                        };
                        let (delay_bg, delay_text) = delay_badge_style(effective_delay);

                        div()
                            .id(("node-card", idx))
                            .p(px(16.))
                            .rounded(px(24.))
                            .border_2()
                            .border_color(color(INK))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .when(is_selected, |d| {
                                d.bg(color(CREAM_WARM)).shadow(shadow_brutal())
                            })
                            .when(!is_selected, |d| {
                                d.bg(color(PAPER))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(CREAM)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_node(node_click_name.clone(), cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .size(px(40.))
                                            .rounded_full()
                                            .bg(badge_palette(node.badge_color_idx))
                                            .border_2()
                                            .border_color(color(INK))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child(node.region_code.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .truncate()
                                                    .child(node.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .font_family(FONT_MONO)
                                                    .text_size(px(11.5))
                                                    .text_color(color(INK_MUTED))
                                                    .truncate()
                                                    .child(subtitle),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("node-delay", idx))
                                    .px(px(10.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(delay_bg)
                                    .border_2()
                                    .border_color(color(INK))
                                    .flex_shrink_0()
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.test_single_node_delay(node_delay_name.clone(), cx);
                                    }))
                                    .child(delay_text),
                            )
                    }))
                    .into_any_element()
            })
    }

    fn render_import_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_remote = self.import_kind == ImportKind::RemoteUrl;

        div()
            .id("import-modal-overlay")
            .absolute()
            .inset_0()
            .bg(rgba(0x1A1A1A66))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_import_modal(cx);
            }))
            .child(
                div()
                    .id("import-modal-card")
                    .w(px(470.))
                    .rounded(px(24.))
                    .bg(color(CREAM))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_lg())
                    .p(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("导入订阅配置"),
                            )
                            .child(
                                div()
                                    .id("btn-close-import")
                                    .size(px(32.))
                                    .rounded_full()
                                    .bg(color(PEACH))
                                    .border_2()
                                    .border_color(color(INK))
                                    .hover(|s| s.bg(color(BERRY)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_import_modal(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/close.svg")
                                            .size(px(16.))
                                            .text_color(color(INK)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .p(px(4.))
                            .rounded_full()
                            .bg(color(CREAM_WARM))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("tab-import-remote")
                                    .flex_1()
                                    .py(px(5.))
                                    .rounded_full()
                                    .border_2()
                                    .flex()
                                    .justify_center()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .when(is_remote, |d| {
                                        d.bg(color(BUTTER))
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .text_color(color(INK))
                                    })
                                    .when(!is_remote, |d| {
                                        d.border_color(gpui::transparent_black())
                                            .text_color(color(INK_MUTED))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.import_kind = ImportKind::RemoteUrl;
                                        this.import_error = None;
                                        cx.notify();
                                    }))
                                    .child("远程订阅 URL"),
                            )
                            .child(
                                div()
                                    .id("tab-import-local")
                                    .flex_1()
                                    .py(px(5.))
                                    .rounded_full()
                                    .border_2()
                                    .flex()
                                    .justify_center()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .when(!is_remote, |d| {
                                        d.bg(color(BUTTER))
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .text_color(color(INK))
                                    })
                                    .when(is_remote, |d| {
                                        d.border_color(gpui::transparent_black())
                                            .text_color(color(INK_MUTED))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.import_kind = ImportKind::LocalFile;
                                        this.import_error = None;
                                        cx.notify();
                                    }))
                                    .child("本地 YAML 文件"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("配置名称"),
                            )
                            .child(
                                div()
                                    .px(px(16.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .child(self.sub_name_input.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child(if is_remote {
                                        "订阅链接 (URL)"
                                    } else {
                                        "本地 YAML 文件完整路径"
                                    }),
                            )
                            .child(
                                div()
                                    .px(px(16.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .child(self.sub_source_input.clone()),
                            ),
                    )
                    .when_some(self.import_error.clone(), |d, err| {
                        d.child(
                            div()
                                .px(px(14.))
                                .py(px(8.))
                                .rounded(px(14.))
                                .bg(color(CORAL_ERR))
                                .border_2()
                                .border_color(color(INK))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(err),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(12.))
                            .pt(px(6.))
                            .child(
                                div()
                                    .id("btn-cancel-import")
                                    .px(px(20.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_import_modal(cx);
                                    }))
                                    .child("取消"),
                            )
                            .child(
                                div()
                                    .id("btn-confirm-import")
                                    .px(px(20.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(MINT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.submit_import_subscription(cx);
                                    }))
                                    .child(if self.import_busy {
                                        "导入中..."
                                    } else {
                                        "确认导入"
                                    }),
                            ),
                    ),
            )
    }

    fn render_service_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (status_text, status_bg) = match &self.service_status {
            ServiceInstallStatus::Running {
                version, core_pid, ..
            } => (
                format!(
                    "运行中 (v{version}{})",
                    core_pid
                        .map(|p| format!(" · 内核 PID {p}"))
                        .unwrap_or_default()
                ),
                color(MINT),
            ),
            ServiceInstallStatus::Outdated { version } => (
                format!("旧版服务 (v{version}) · 需升级为 meow-rs 内核服务"),
                color(PEACH),
            ),
            ServiceInstallStatus::Stopped => ("已安装但未运行".to_string(), color(BUTTER)),
            ServiceInstallStatus::NotInstalled => ("未安装".to_string(), color(PEACH)),
            ServiceInstallStatus::Error(e) => (format!("异常: {e}"), color(CORAL_ERR)),
        };

        let mode_text = match self.core_mode {
            CoreRunMode::Service => "TUN 免提权服务托管 (LocalSystem)",
            CoreRunMode::Sidecar => "普通用户模式 (Sidecar)",
            CoreRunMode::Stopped => "核心未启动",
        };

        let is_installed = self.service_status.is_installed();
        let is_running = self.service_status.is_running();
        let is_outdated = matches!(self.service_status, ServiceInstallStatus::Outdated { .. });
        let is_stopped = matches!(self.service_status, ServiceInstallStatus::Stopped);

        div()
            .id("service-modal-overlay")
            .absolute()
            .inset_0()
            .bg(rgba(0x1A1A1A66))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_service_modal = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("service-modal-card")
                    .w(px(520.))
                    .rounded(px(24.))
                    .bg(color(CREAM))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_lg())
                    .p(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .size(px(36.))
                                            .rounded_full()
                                            .bg(color(BUTTER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/shield.svg")
                                                    .size(px(18.))
                                                    .text_color(color(INK)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(20.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("TUN 增强服务插件"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-close-service-modal")
                                    .size(px(32.))
                                    .rounded_full()
                                    .bg(color(PEACH))
                                    .border_2()
                                    .border_color(color(INK))
                                    .hover(|s| s.bg(color(BERRY)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_service_modal = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/close.svg")
                                            .size(px(16.))
                                            .text_color(color(INK)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(color(INK_MUTED))
                            .child("安装 Windows 系统服务插件 (ClashFlowService) 后，meow-rs 内核与 Wintun 驱动将由高权限系统服务在后台安全托管。仅安装时需一次 UAC 授权，此后每次启停 TUN 虚拟网卡都不再需要管理员权限。"),
                    )
                    .child(
                        div()
                            .p(px(16.))
                            .rounded(px(18.))
                            .bg(color(CREAM_WARM))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("服务插件状态"),
                                    )
                                    .child(
                                        div()
                                            .px(px(10.))
                                            .py(px(2.))
                                            .rounded_full()
                                            .bg(status_bg)
                                            .border_2()
                                            .border_color(color(INK))
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child(status_text),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("当前运行模式"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(color(INK_MUTED))
                                            .child(mode_text),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("IPC 命名管道"),
                                    )
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(px(11.5))
                                            .text_color(color(INK_MUTED))
                                            .child(PIPE_NAME),
                                    ),
                            ),
                    )
                    .when_some(self.service_modal_msg.clone(), |d, msg| {
                        d.child(
                            div()
                                .px(px(14.))
                                .py(px(8.))
                                .rounded(px(14.))
                                .bg(color(PAPER))
                                .border_2()
                                .border_color(color(INK))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.))
                            .flex_wrap()
                            .pt(px(4.))
                            .child(
                                div()
                                    .id("btn-svc-refresh")
                                    .px(px(16.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_service_status(cx);
                                    }))
                                    .child("刷新状态"),
                            )
                            .when(is_stopped, |d| {
                                d.child(
                                    div()
                                        .id("btn-svc-start")
                                        .px(px(16.))
                                        .py(px(8.))
                                        .rounded_full()
                                        .bg(color(BUTTER))
                                        .border_2()
                                        .border_color(color(INK))
                                        .shadow(shadow_brutal_sm())
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color(INK))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.start_tun_service(cx);
                                        }))
                                        .child("启动服务"),
                                )
                            })
                            .when(is_installed, |d| {
                                d.child(
                                    div()
                                        .id("btn-svc-uninstall")
                                        .px(px(16.))
                                        .py(px(8.))
                                        .rounded_full()
                                        .bg(color(CORAL_ERR))
                                        .border_2()
                                        .border_color(color(INK))
                                        .shadow(shadow_brutal_sm())
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color(INK))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.uninstall_tun_service(cx);
                                        }))
                                        .child("卸载插件"),
                                )
                            })
                            .child(
                                div()
                                    .id("btn-svc-install")
                                    .px(px(18.))
                                    .py(px(8.))
                                    .rounded_full()
                                    .bg(color(MINT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.install_tun_service_and_enable(!is_running, cx);
                                    }))
                                    .child(if self.service_action_busy {
                                        "处理中..."
                                    } else if is_outdated {
                                        "一键升级为 meow-rs 服务"
                                    } else if is_running {
                                        "重新安装 / 更新核心"
                                    } else {
                                        "一键安装并开启 TUN"
                                    }),
                            ),
                    ),
            )
    }

    fn render_home_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(self.render_hero_row(cx))
            .child(self.render_subscriptions(cx))
            .child(self.render_nodes_section(cx))
    }
}

pub(crate) fn render_toggle_pill(checked: bool) -> impl IntoElement {
    div()
        .w(px(56.))
        .h(px(32.))
        .rounded_full()
        .border_2()
        .border_color(color(INK))
        .px(px(4.))
        .flex()
        .items_center()
        .flex_shrink_0()
        .when(checked, |d| d.bg(color(MINT)).justify_end())
        .when(!checked, |d| d.bg(color(PAPER)).justify_start())
        .child(div().size(px(20.)).rounded_full().bg(color(INK)))
}

fn delay_badge_style(delay: DelayStatus) -> (Hsla, SharedString) {
    match delay {
        DelayStatus::Ok(ms) if ms <= 80 => (color(MINT), format!("{ms} ms").into()),
        DelayStatus::Ok(ms) => (color(BUTTER), format!("{ms} ms").into()),
        DelayStatus::Testing => (color(SKY), "...".into()),
        DelayStatus::Timeout => (color(CORAL_ERR), "超时".into()),
        DelayStatus::Untested => (color(CREAM), "-- ms".into()),
    }
}

fn split_dns_list(raw: &str) -> Vec<String> {
    raw.split(|c| matches!(c, ',' | '，' | ';' | '；' | '\n' | '\r'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

impl Focusable for ClashFlowApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ClashFlowApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.current_page {
            AppPage::Home => self.render_home_page(cx).into_any_element(),
            AppPage::Logs => self.render_logs_page(cx).into_any_element(),
            AppPage::Stats => self.render_stats_page(cx).into_any_element(),
            AppPage::Settings => self.render_settings_page(cx).into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .bg(color(CREAM))
            .font_family(FONT_UI)
            .text_color(color(INK))
            .track_focus(&self.focus_handle(cx))
            .child(
                div()
                    .id("main-viewport")
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1200.))
                            .mx_auto()
                            .px(px(20.))
                            .py(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(self.render_header(cx))
                            .child(body),
                    ),
            )
            .when(self.show_import_modal, |d| {
                d.child(self.render_import_modal(cx))
            })
            .when(self.show_service_modal, |d| {
                d.child(self.render_service_modal(cx))
            })
            .when_some(self.toast.clone(), |d, toast| {
                d.child(
                    div()
                        .absolute()
                        .right(px(28.))
                        .bottom(px(24.))
                        .px(px(18.))
                        .py(px(10.))
                        .rounded_full()
                        .bg(if toast.is_error {
                            color(CORAL_ERR)
                        } else {
                            color(MINT)
                        })
                        .border_2()
                        .border_color(color(INK))
                        .shadow(shadow_brutal())
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color(INK))
                        .child(toast.message),
                )
            })
    }
}
