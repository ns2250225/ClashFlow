use crate::app::{ClashFlowApp, render_toggle_pill};
use crate::theme::{
    BERRY, BUTTER, CORAL_ERR, CREAM, CREAM_WARM, FONT_MONO, INK, INK_MUTED, LAVENDER,
    LAVENDER_SOFT, MINT, PAPER, PEACH, SKY, color, shadow_brutal, shadow_brutal_sm,
};
use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px, relative, svg};
use clashflow_common::{CustomRuleType, DnsEnhancedMode, ServiceInstallStatus, format_bytes};

impl ClashFlowApp {
    pub(crate) fn render_settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mem = self.memory_snapshot;
        let total_mem = mem.total_bytes().max(1);
        let app_pct = (mem.app_bytes as f64 / total_mem as f64) as f32;
        let core_pct = (mem.core_bytes as f64 / total_mem as f64) as f32;
        let svc_pct = (mem.service_bytes as f64 / total_mem as f64) as f32;

        let settings = self.store.settings().clone();
        let service_running = matches!(self.service_status, ServiceInstallStatus::Running { .. });

        let target_presets: Vec<String> = {
            let mut list = vec!["DIRECT".to_string(), "REJECT".to_string()];
            for g in self.groups.iter().filter(|g| g.name != "GLOBAL").take(4) {
                if !list.contains(&g.name) {
                    list.push(g.name.clone());
                }
            }
            list
        };

        let mut rule_rows = Vec::with_capacity(settings.custom_rules.len());
        for (idx, rule) in settings.custom_rules.iter().enumerate() {
            let toggle_id = rule.id.clone();
            let del_id = rule.id.clone();
            let target_bg = match rule.target.to_uppercase().as_str() {
                "DIRECT" => color(MINT),
                "REJECT" => color(CORAL_ERR),
                _ => color(BUTTER),
            };

            rule_rows.push(
                div()
                    .id(("custom-rule-row", idx))
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(16.))
                    .bg(if rule.enabled {
                        color(PAPER)
                    } else {
                        color(CREAM)
                    })
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal_sm())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .id(("rule-toggle", idx))
                                    .px(px(10.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(if rule.enabled {
                                        color(MINT)
                                    } else {
                                        color(CREAM_WARM)
                                    })
                                    .border_2()
                                    .border_color(color(INK))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .flex_shrink_0()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_custom_rule(toggle_id.clone(), cx);
                                    }))
                                    .child(if rule.enabled { "启用" } else { "停用" }),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(SKY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .flex_shrink_0()
                                    .child(rule.rule_type.as_mihomo_str()),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .truncate()
                                    .child(rule.payload.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK_MUTED))
                                    .child("→"),
                            )
                            .child(
                                div()
                                    .px(px(12.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(target_bg)
                                    .border_2()
                                    .border_color(color(INK))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child(rule.target.clone()),
                            )
                            .child(
                                div()
                                    .id(("rule-delete", idx))
                                    .size(px(28.))
                                    .rounded_full()
                                    .bg(color(PEACH))
                                    .border_2()
                                    .border_color(color(INK))
                                    .hover(|s| s.bg(color(CORAL_ERR)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_custom_rule(del_id.clone(), cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/trash.svg")
                                            .size(px(14.))
                                            .text_color(color(INK)),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        let rule_type_pills: Vec<_> = CustomRuleType::all()
            .iter()
            .enumerate()
            .map(|(i, &rt)| {
                let selected = self.new_rule_type == rt;
                div()
                    .id(("new-rule-type", i))
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .border_2()
                    .border_color(color(INK))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(color(SKY))
                            .shadow(shadow_brutal_sm())
                            .text_color(color(INK))
                    })
                    .when(!selected, |d| {
                        d.bg(color(PAPER)).text_color(color(INK_MUTED))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_rule_type = rt;
                        cx.notify();
                    }))
                    .child(format!("{} ({})", rt.label_zh(), rt.as_mihomo_str()))
                    .into_any_element()
            })
            .collect();

        let target_pills: Vec<_> = target_presets
            .into_iter()
            .enumerate()
            .map(|(i, target)| {
                let selected = self.new_rule_target == target;
                let t_clone = target.clone();
                div()
                    .id(("new-rule-target", i))
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .border_2()
                    .border_color(color(INK))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(color(BUTTER))
                            .shadow(shadow_brutal_sm())
                            .text_color(color(INK))
                    })
                    .when(!selected, |d| {
                        d.bg(color(PAPER)).text_color(color(INK_MUTED))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_rule_target = t_clone.clone();
                        cx.notify();
                    }))
                    .child(target)
                    .into_any_element()
            })
            .collect();

        let tun_stacks = ["lwip", "mixed", "system"];
        let effective_stack = clashflow_core::config::normalize_meow_tun_stack(&settings.tun_stack);
        let stack_pills: Vec<_> = tun_stacks
            .iter()
            .enumerate()
            .map(|(i, &st)| {
                let active = effective_stack.eq_ignore_ascii_case(st);
                let s_str = st.to_string();
                div()
                    .id(("tun-stack-pill", i))
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .border_2()
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(color(BUTTER))
                            .border_color(color(INK))
                            .shadow(shadow_brutal_sm())
                            .text_color(color(INK))
                    })
                    .when(!active, |d| {
                        d.border_color(gpui::transparent_black())
                            .text_color(color(INK_MUTED))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_tun_stack(s_str.clone(), cx);
                    }))
                    .child(st)
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(22.))
            // Row 1: Real-time Memory Usage Monitor
            .child(
                div()
                    .w_full()
                    .rounded(px(24.))
                    .bg(color(CREAM_WARM))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal())
                    .p(px(22.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .size(px(40.))
                                            .rounded(px(14.))
                                            .bg(color(LAVENDER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/memory.svg")
                                                    .size(px(22.))
                                                    .text_color(color(INK)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(18.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("实时软件内存占用"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK_MUTED))
                                                    .child("每 2 秒自动采集客户端、meow-rs 内核及 TUN 服务进程内存"),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(16.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(MINT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .font_family(FONT_MONO)
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child(format!("总计 {}", format_bytes(mem.total_bytes()))),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(3)
                            .gap(px(16.))
                            .child(memory_process_card(
                                "ClashFlow 客户端",
                                format!("PID {}", mem.app_pid),
                                format_bytes(mem.app_bytes),
                                app_pct,
                                BERRY,
                            ))
                            .child(memory_process_card(
                                "meow-rs 代理内核",
                                mem.core_pid
                                    .map(|p| format!("PID {p}"))
                                    .unwrap_or_else(|| "内核 API 统计".to_string()),
                                format_bytes(mem.core_bytes),
                                core_pct,
                                SKY,
                            ))
                            .child(memory_process_card(
                                "TUN 免提权服务",
                                mem.service_pid
                                    .map(|p| format!("PID {p}"))
                                    .unwrap_or_else(|| "未运行".to_string()),
                                if service_running && mem.service_bytes > 0 {
                                    format_bytes(mem.service_bytes)
                                } else if service_running {
                                    "系统服务运行中".to_string()
                                } else {
                                    "0 B".to_string()
                                },
                                svc_pct,
                                BUTTER,
                            )),
                    ),
            )
            // Row 2: Proxy Ports & System Startup
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(12)
                    .gap(px(20.))
                    // Left: Proxy Port & Network Settings
                    .child(
                        div()
                            .col_span(6)
                            .min_w_0()
                            .rounded(px(24.))
                            .bg(color(PAPER))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal())
                            .p(px(22.))
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("代理端口与网络设置"),
                            )
                            // Mixed Port Input
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("混合代理端口 (HTTP / SOCKS5 Mixed Port)"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .px(px(16.))
                                                    .py(px(8.))
                                                    .rounded_full()
                                                    .bg(color(CREAM))
                                                    .border_2()
                                                    .border_color(color(INK))
                                                    .child(self.port_input.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-save-port")
                                                    .px(px(18.))
                                                    .py(px(8.))
                                                    .rounded_full()
                                                    .bg(color(MINT))
                                                    .border_2()
                                                    .border_color(color(INK))
                                                    .shadow(shadow_brutal_sm())
                                                    .hover(|s| s.bg(color(BUTTER)))
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.save_mixed_port(cx);
                                                    }))
                                                    .child("保存并应用"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(px(11.5))
                                            .text_color(color(INK_MUTED))
                                            .child(format!(
                                                "当前监听: 127.0.0.1:{} · 控制端口: 127.0.0.1:{}",
                                                settings.mixed_port, self.active_controller_port
                                            )),
                                    ),
                            )
                            // Auto-latency 3s switch
                            .child(
                                div()
                                    .id("setting-auto-latency")
                                    .p(px(14.))
                                    .rounded(px(18.))
                                    .bg(color(CREAM))
                                    .border_2()
                                    .border_color(color(INK))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_auto_latency_test(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("每 3 秒自动测速"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK_MUTED))
                                                    .child("后台静默刷新当前线路与策略组延迟，不闪烁不打断操作"),
                                            ),
                                    )
                                    .child(render_toggle_pill(settings.auto_latency_test)),
                            )
                            // Allow LAN toggle
                            .child(
                                div()
                                    .id("setting-allow-lan")
                                    .p(px(14.))
                                    .rounded(px(18.))
                                    .bg(color(CREAM))
                                    .border_2()
                                    .border_color(color(INK))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_allow_lan(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("允许局域网设备连接 (Allow LAN)"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK_MUTED))
                                                    .child("开启后同一 Wi-Fi 下手机/主机可共享代理端口"),
                                            ),
                                    )
                                    .child(render_toggle_pill(settings.allow_lan)),
                            )
                            // TUN stack selector
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("TUN 协议栈"),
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
                                            .children(stack_pills),
                                    ),
                            ),
                    )
                    // Right: Autostart, Tray & App Lifecycle
                    .child(
                        div()
                            .col_span(6)
                            .min_w_0()
                            .rounded(px(24.))
                            .bg(color(PAPER))
                            .border_2()
                            .border_color(color(INK))
                            .shadow(shadow_brutal())
                            .p(px(22.))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .gap(px(16.))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("开机启动与托盘行为"),
                            )
                            // Auto-start switch
                            .child(
                                div()
                                    .id("setting-autostart")
                                    .p(px(14.))
                                    .rounded(px(18.))
                                    .bg(color(LAVENDER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_autostart(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(14.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("开机自动启动"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK))
                                                    .child(if settings.auto_start {
                                                        "已写入当前用户开机启动项（静默启动至托盘）"
                                                    } else {
                                                        "未开启 · 登录 Windows 时不自动启动"
                                                    }),
                                            ),
                                    )
                                    .child(render_toggle_pill(settings.auto_start)),
                            )
                            // Close to Tray switch
                            .child(
                                div()
                                    .id("setting-close-to-tray")
                                    .p(px(14.))
                                    .rounded(px(18.))
                                    .bg(color(BUTTER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_close_to_tray(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(14.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(INK))
                                                    .child("关闭窗口自动最小化到工具栏"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(color(INK))
                                                    .child("点击右上角关闭按钮后隐藏至右下角系统托盘，保持后台代理运行"),
                                            ),
                                    )
                                    .child(render_toggle_pill(settings.close_to_tray)),
                            )
                            // Quick actions row
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .id("btn-settings-tun-modal")
                                            .px(px(16.))
                                            .py(px(8.))
                                            .rounded_full()
                                            .bg(color(SKY))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_service_modal = true;
                                                cx.notify();
                                            }))
                                            .child("管理 TUN 免提权服务插件"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-settings-quit-app")
                                            .px(px(16.))
                                            .py(px(8.))
                                            .rounded_full()
                                            .bg(color(CORAL_ERR))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.request_full_quit(cx);
                                            }))
                                            .child("彻底退出客户端"),
                                    ),
                            ),
                    ),
            )
            // Row 3: Standalone DNS Override (Clash Verge Rev style, higher priority than subscription DNS)
            .child(self.render_dns_override_card(&settings.dns_override, cx))
            // Row 4: Custom Routing Rules
            .child(
                div()
                    .w_full()
                    .rounded(px(24.))
                    .bg(color(PAPER))
                    .border_2()
                    .border_color(color(INK))
                    .shadow(shadow_brutal())
                    .p(px(22.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        svg()
                                            .path("icons/rule.svg")
                                            .size(px(20.))
                                            .text_color(color(INK)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("自定义分流规则"),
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
                                            .child(settings.custom_rules.len().to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("btn-import-rules-file")
                                            .px(px(14.))
                                            .py(px(5.))
                                            .rounded_full()
                                            .bg(color(SKY))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .hover(|s| s.bg(color(BUTTER)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.import_custom_rules_from_dialog(cx);
                                            }))
                                            .child(
                                                svg()
                                                    .path("icons/import.svg")
                                                    .size(px(14.))
                                                    .text_color(color(INK)),
                                            )
                                            .child("导入规则"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-import-rules-clipboard")
                                            .px(px(14.))
                                            .py(px(5.))
                                            .rounded_full()
                                            .bg(color(CREAM_WARM))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .hover(|s| s.bg(color(MINT)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.import_custom_rules_from_clipboard(cx);
                                            }))
                                            .child(
                                                svg()
                                                    .path("icons/clipboard.svg")
                                                    .size(px(14.))
                                                    .text_color(color(INK)),
                                            )
                                            .child("剪贴板导入"),
                                    )
                                    .child(
                                        div()
                                            .id("btn-export-rules-file")
                                            .px(px(14.))
                                            .py(px(5.))
                                            .rounded_full()
                                            .bg(color(BUTTER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .hover(|s| s.bg(color(MINT)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.export_custom_rules_to_dialog(cx);
                                            }))
                                            .child(
                                                svg()
                                                    .path("icons/export.svg")
                                                    .size(px(14.))
                                                    .text_color(color(INK)),
                                            )
                                            .child("导出规则"),
                                    ),
                            ),
                    )
                    // Add rule form
                    .child(
                        div()
                            .w_full()
                            .p(px(16.))
                            .rounded(px(18.))
                            .bg(color(CREAM_WARM))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("规则类型:"),
                                    )
                                    .children(rule_type_pills),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("分流策略:"),
                                    )
                                    .children(target_pills),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .px(px(16.))
                                            .py(px(8.))
                                            .rounded_full()
                                            .bg(color(PAPER))
                                            .border_2()
                                            .border_color(color(INK))
                                            .child(self.rule_payload_input.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("btn-add-custom-rule")
                                            .px(px(18.))
                                            .py(px(8.))
                                            .rounded_full()
                                            .bg(color(BERRY))
                                            .border_2()
                                            .border_color(color(INK))
                                            .shadow(shadow_brutal_sm())
                                            .hover(|s| s.bg(color(MINT)))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.add_custom_rule(cx);
                                            }))
                                            .child(
                                                svg()
                                                    .path("icons/add.svg")
                                                    .size(px(16.))
                                                    .text_color(color(INK)),
                                            )
                                            .child("添加规则并生效"),
                                    ),
                            ),
                    )
                    // Rules List
                    .child(if rule_rows.is_empty() {
                        div()
                            .w_full()
                            .py(px(22.))
                            .rounded(px(16.))
                            .bg(color(CREAM))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(color(INK_MUTED))
                            .child("暂无自定义规则，例如输入 openai.com 选择「域名后缀」+ 策略组，即可强制走代理分流")
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .children(rule_rows)
                            .into_any_element()
                    }),
            )
    }

    fn render_dns_override_card(
        &self,
        dns: &clashflow_common::DnsOverrideConfig,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_fake_ip = dns.enhanced_mode == DnsEnhancedMode::FakeIp;

        let mini_toggle = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .px(px(12.))
                .py(px(5.))
                .rounded_full()
                .border_2()
                .border_color(color(INK))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(INK))
                .when(on, |d| d.bg(color(MINT)).shadow(shadow_brutal_sm()))
                .when(!on, |d| d.bg(color(PAPER)))
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .border_1()
                        .border_color(color(INK))
                        .bg(if on { color(INK) } else { color(CREAM) }),
                )
                .child(label)
        };

        let labeled_input = |label: &'static str,
                             hint: &'static str,
                             input: gpui::Entity<crate::components::TextInput>| {
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(label),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(color(INK_MUTED))
                                .child(hint),
                        ),
                )
                .child(
                    div()
                        .px(px(14.))
                        .py(px(7.))
                        .rounded_full()
                        .bg(color(PAPER))
                        .border_2()
                        .border_color(color(INK))
                        .child(input),
                )
        };

        div()
            .w_full()
            .rounded(px(24.))
            .bg(color(PAPER))
            .border_2()
            .border_color(color(INK))
            .shadow(shadow_brutal())
            .p(px(22.))
            .flex()
            .flex_col()
            .gap(px(16.))
            // Card Header + Master Switch + Save/Reset
            .child(
                div()
                    .flex()
                    .flex_wrap()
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
                                    .size(px(36.))
                                    .rounded(px(12.))
                                    .bg(color(SKY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/dns.svg")
                                            .size(px(19.))
                                            .text_color(color(INK)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("DNS 覆写设置"),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(if dns.enable {
                                        color(MINT)
                                    } else {
                                        color(CREAM_WARM)
                                    })
                                    .border_2()
                                    .border_color(color(INK))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child(if dns.enable {
                                        "已启用 · 高于订阅配置"
                                    } else {
                                        "未启用 · 使用订阅 DNS"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .flex_wrap()
                            .child(
                                div()
                                    .id("btn-dns-test")
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(SKY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.test_dns_override(cx);
                                    }))
                                    .child(if self.dns_test_busy {
                                        "测试中..."
                                    } else {
                                        "测试 DNS"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-dns-reset")
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(PEACH))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(CORAL_ERR)))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reset_dns_override(cx);
                                    }))
                                    .child("恢复默认"),
                            )
                            .child(
                                div()
                                    .id("btn-dns-save")
                                    .px(px(16.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(MINT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_and_apply_dns_override(cx);
                                    }))
                                    .child("保存并应用 DNS"),
                            )
                            .child(
                                div()
                                    .id("toggle-dns-override-master")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_dns_override(cx);
                                    }))
                                    .child(render_toggle_pill(dns.enable)),
                            ),
                    ),
            )
            // Info note + quick presets
            .child(
                div()
                    .w_full()
                    .p(px(14.))
                    .rounded(px(16.))
                    .bg(color(CREAM_WARM))
                    .border_2()
                    .border_color(color(INK))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(color(INK))
                            .child("类似 Clash Verge Rev 的 DNS 覆写：开启后将完全覆盖订阅自带的 dns 配置，更新或切换订阅均不会影响自定义 DNS。多项地址用逗号（,）或分号（;）分隔。"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("快捷预设:"),
                            )
                            .child(
                                div()
                                    .id("btn-dns-preset-0")
                                    .px(px(11.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(color(SKY))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.apply_dns_preset(0, cx);
                                    }))
                                    .child("国内 DoH + 境外 Cloudflare (推荐)"),
                            )
                            .child(
                                div()
                                    .id("btn-dns-preset-1")
                                    .px(px(11.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.apply_dns_preset(1, cx);
                                    }))
                                    .child("纯净阿里 + 腾讯 DoH"),
                            )
                            .child(
                                div()
                                    .id("btn-dns-preset-2")
                                    .px(px(11.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(color(LAVENDER_SOFT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(BUTTER)))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.apply_dns_preset(2, cx);
                                    }))
                                    .child("Cloudflare + Google 全局加密"),
                            ),
                    ),
            )
            // Live DNS test result banner
            .when_some(self.dns_test_result.clone(), |d, (ok, msg)| {
                d.child(
                    div()
                        .w_full()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(14.))
                        .bg(if ok { color(MINT) } else { color(PEACH) })
                        .border_2()
                        .border_color(color(INK))
                        .font_family(FONT_MONO)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color(INK))
                        .child(msg),
                )
            })
            // Stranded 127.0.0.1 system DNS warning + 1-click repair
            .when(!self.stranded_dns_ifaces.is_empty(), |d| {
                let ifaces_str = self.stranded_dns_ifaces.join("、");
                d.child(
                    div()
                        .w_full()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(16.))
                        .bg(color(BUTTER))
                        .border_2()
                        .border_color(color(INK))
                        .shadow(shadow_brutal_sm())
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(format!(
                                    "检测到以下网卡 DNS 停留在 127.0.0.1（当前未开启 TUN，可能导致直连软件断网）: {ifaces_str}"
                                )),
                        )
                        .child(
                            div()
                                .id("btn-repair-system-dns")
                                .px(px(14.))
                                .py(px(5.))
                                .rounded_full()
                                .bg(color(MINT))
                                .border_2()
                                .border_color(color(INK))
                                .shadow(shadow_brutal_sm())
                                .hover(|s| s.bg(color(PAPER)))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.repair_stranded_system_dns(cx);
                                }))
                                .child(if self.dns_repair_busy {
                                    "恢复中..."
                                } else {
                                    "一键恢复系统 DNS"
                                }),
                        ),
                )
            })
            // Mode & boolean options bar
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("增强模式:"),
                            )
                            .child(
                                div()
                                    .p(px(3.))
                                    .rounded_full()
                                    .bg(color(CREAM_WARM))
                                    .border_2()
                                    .border_color(color(INK))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .id("dns-mode-fakeip")
                                            .px(px(12.))
                                            .py(px(3.))
                                            .rounded_full()
                                            .border_2()
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .cursor_pointer()
                                            .when(is_fake_ip, |d| {
                                                d.bg(color(BUTTER))
                                                    .border_color(color(INK))
                                                    .shadow(shadow_brutal_sm())
                                                    .text_color(color(INK))
                                            })
                                            .when(!is_fake_ip, |d| {
                                                d.border_color(gpui::transparent_black())
                                                    .text_color(color(INK_MUTED))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_dns_enhanced_mode(
                                                    DnsEnhancedMode::FakeIp,
                                                    cx,
                                                );
                                            }))
                                            .child("fake-ip"),
                                    )
                                    .child(
                                        div()
                                            .id("dns-mode-redir")
                                            .px(px(12.))
                                            .py(px(3.))
                                            .rounded_full()
                                            .border_2()
                                            .font_family(FONT_MONO)
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .cursor_pointer()
                                            .when(!is_fake_ip, |d| {
                                                d.bg(color(BUTTER))
                                                    .border_color(color(INK))
                                                    .shadow(shadow_brutal_sm())
                                                    .text_color(color(INK))
                                            })
                                            .when(is_fake_ip, |d| {
                                                d.border_color(gpui::transparent_black())
                                                    .text_color(color(INK_MUTED))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_dns_enhanced_mode(
                                                    DnsEnhancedMode::RedirHost,
                                                    cx,
                                                );
                                            }))
                                            .child("redir-host"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                mini_toggle("dns-opt-ipv6", "IPv6 解析", dns.ipv6).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.toggle_dns_ipv6(cx);
                                    }),
                                ),
                            )
                            .child(
                                mini_toggle(
                                    "dns-opt-respect",
                                    "遵循分流规则",
                                    dns.respect_rules,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_dns_respect_rules(cx);
                                })),
                            )
                            .child(
                                mini_toggle(
                                    "dns-opt-hosts",
                                    "系统 Hosts",
                                    dns.use_system_hosts,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_dns_use_system_hosts(cx);
                                })),
                            )
                            .child(
                                mini_toggle(
                                    "dns-opt-geoip",
                                    "Fallback GeoIP",
                                    dns.fallback_filter_geoip,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_dns_fallback_geoip(cx);
                                })),
                            ),
                    ),
            )
            // DNS Server Inputs Grid
            .child(
                div()
                    .w_full()
                    .p(px(16.))
                    .rounded(px(18.))
                    .bg(color(CREAM))
                    .border_2()
                    .border_color(color(INK))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(2)
                            .gap(px(14.))
                            .child(labeled_input(
                                "默认引导 DNS",
                                "default-nameserver (纯 IP)",
                                self.dns_default_ns_input.clone(),
                            ))
                            .child(labeled_input(
                                "主 DNS 服务器",
                                "nameserver (DoH / DoT / UDP)",
                                self.dns_nameserver_input.clone(),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(2)
                            .gap(px(14.))
                            .child(labeled_input(
                                "备用防污染 DNS",
                                "fallback (境外解析)",
                                self.dns_fallback_input.clone(),
                            ))
                            .child(labeled_input(
                                "代理节点解析 DNS",
                                "proxy-server-nameserver",
                                self.dns_proxy_ns_input.clone(),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(2)
                            .gap(px(14.))
                            .child(labeled_input(
                                "Fake-IP 网段",
                                "fake-ip-range",
                                self.dns_fake_ip_range_input.clone(),
                            ))
                            .child(labeled_input(
                                "DNS 本地监听地址 (可选)",
                                "listen (留空不额外监听)",
                                self.dns_listen_input.clone(),
                            )),
                    )
                    .child(labeled_input(
                        "Fake-IP 过滤域名",
                        "fake-ip-filter (跳过 Fake-IP 返回真实 IP)",
                        self.dns_fake_ip_filter_input.clone(),
                    )),
            )
    }
}

fn memory_process_card(
    title: &'static str,
    subtitle: String,
    value: String,
    ratio: f32,
    bar_hex: u32,
) -> impl IntoElement {
    div()
        .p(px(16.))
        .rounded(px(18.))
        .bg(color(PAPER))
        .border_2()
        .border_color(color(INK))
        .shadow(shadow_brutal_sm())
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color(INK))
                        .child(title),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(11.))
                        .text_color(color(INK_MUTED))
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(INK))
                .child(value),
        )
        .child(
            div()
                .w_full()
                .h(px(8.))
                .rounded_full()
                .bg(color(CREAM))
                .border_2()
                .border_color(color(INK))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .bg(color(bar_hex))
                        .w(relative(ratio.clamp(0.04, 1.0))),
                ),
        )
}
