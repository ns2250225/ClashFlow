use crate::app::{LogsSubTab, ClashFlowApp};
use crate::theme::{
    BUTTER, CORAL_ERR, CREAM, CREAM_WARM, FONT_MONO, INK, INK_MUTED, LAVENDER, LAVENDER_SOFT,
    MINT, PAPER, PEACH, SKY, color, shadow_brutal, shadow_brutal_sm,
};
use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px, svg};
use clashflow_common::format_bytes;

impl ClashFlowApp {
    pub(crate) fn render_logs_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.log_search_query.trim().to_lowercase();
        let active_conns_count = self.connections.iter().filter(|c| c.active).count();
        let total_conns_count = self.connections.len();
        let total_logs_count = self.core_logs.len();

        let sub_tab_btn = |id: &'static str, label: String, tab: LogsSubTab| {
            let active = self.logs_sub_tab == tab;
            div()
                .id(id)
                .min_w(px(108.))
                .px(px(12.))
                .py(px(6.))
                .rounded_full()
                .border_2()
                .flex()
                .justify_center()
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .when(active, |d| {
                    d.bg(color(SKY))
                        .border_color(color(INK))
                        .shadow(shadow_brutal_sm())
                        .text_color(color(INK))
                })
                .when(!active, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(color(INK_MUTED))
                        .hover(|s| s.text_color(color(INK)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.logs_sub_tab = tab;
                    cx.notify();
                }))
                .child(label)
        };

        let show_conns = matches!(self.logs_sub_tab, LogsSubTab::All | LogsSubTab::Connections);
        let show_logs = matches!(self.logs_sub_tab, LogsSubTab::All | LogsSubTab::CoreLogs);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(20.))
            // Top Controls Bar
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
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
                            .child(sub_tab_btn("logs-tab-all", "全部视图".to_string(), LogsSubTab::All))
                            .child(sub_tab_btn(
                                "logs-tab-conns",
                                format!("经过连接 ({active_conns_count})"),
                                LogsSubTab::Connections,
                            ))
                            .child(sub_tab_btn(
                                "logs-tab-core",
                                format!("内核日志 ({total_logs_count})"),
                                LogsSubTab::CoreLogs,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .flex_wrap()
                            .child(
                                div()
                                    .w(px(240.))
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
                                            .size(px(16.))
                                            .text_color(color(INK))
                                            .flex_shrink_0(),
                                    )
                                    .child(div().flex_1().child(self.log_search_input.clone())),
                            )
                            .child(
                                div()
                                    .id("btn-logs-pause")
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(if self.logs_paused {
                                        color(BUTTER)
                                    } else {
                                        color(PAPER)
                                    })
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.logs_paused = !this.logs_paused;
                                        cx.notify();
                                    }))
                                    .child(if self.logs_paused {
                                        "继续刷新"
                                    } else {
                                        "暂停刷新"
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-close-all-conns")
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
                                        this.close_all_connections(cx);
                                    }))
                                    .child("断开全部连接"),
                            )
                            .child(
                                div()
                                    .id("btn-clear-logs")
                                    .px(px(14.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(color(PAPER))
                                    .border_2()
                                    .border_color(color(INK))
                                    .shadow(shadow_brutal_sm())
                                    .hover(|s| s.bg(color(CREAM_WARM)))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core_logs.clear();
                                        this.connections.retain(|c| c.active);
                                        cx.notify();
                                    }))
                                    .child("清空记录"),
                            ),
                    ),
            )
            // Panel 1: Connections passing through the proxy
            .when(show_conns, |d| {
                d.child(self.render_connections_panel(
                    &query,
                    active_conns_count,
                    total_conns_count,
                    cx,
                ))
            })
            // Panel 2: meow-rs Core Logs
            .when(show_logs, |d| {
                d.child(self.render_core_logs_panel(&query, cx))
            })
    }

    fn render_connections_panel(
        &self,
        query: &str,
        active_count: usize,
        total_count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filtered: Vec<_> = self
            .connections
            .iter()
            .filter(|c| {
                if query.is_empty() {
                    true
                } else {
                    c.host.to_lowercase().contains(query)
                        || c.process.to_lowercase().contains(query)
                        || c.rule.to_lowercase().contains(query)
                        || c.rule_payload.to_lowercase().contains(query)
                        || c.chain.to_lowercase().contains(query)
                }
            })
            .take(80)
            .cloned()
            .collect();

        let mut rows = Vec::with_capacity(filtered.len());
        for (idx, conn) in filtered.into_iter().enumerate() {
            let conn_id = conn.id.clone();
            let host_disp = if conn.dst_port.is_empty() {
                conn.host.clone()
            } else {
                format!("{}:{}", conn.host, conn.dst_port)
            };
            let rule_disp = if conn.rule_payload.is_empty() {
                conn.rule.clone()
            } else {
                format!("{}({})", conn.rule, conn.rule_payload)
            };
            let proc_disp = if conn.process.is_empty() {
                conn.conn_type.clone()
            } else {
                conn.process.clone()
            };

            rows.push(
                div()
                    .id(("conn-row", idx))
                    .w_full()
                    .px(px(16.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(color(INK).opacity(0.15))
                    .bg(if idx % 2 == 0 {
                        color(PAPER)
                    } else {
                        color(CREAM)
                    })
                    .grid()
                    .grid_cols(12)
                    .gap(px(10.))
                    .items_center()
                    // Host + protocol
                    .child(
                        div()
                            .col_span(4)
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .bg(if conn.active {
                                        color(MINT)
                                    } else {
                                        color(CREAM_WARM)
                                    })
                                    .border_1()
                                    .border_color(color(INK))
                                    .font_family(FONT_MONO)
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .flex_shrink_0()
                                    .child(if conn.network.is_empty() {
                                        "TCP".to_string()
                                    } else {
                                        conn.network.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color(INK))
                                    .truncate()
                                    .child(host_disp),
                            ),
                    )
                    // Process
                    .child(
                        div()
                            .col_span(2)
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(color(INK_MUTED))
                            .truncate()
                            .child(if proc_disp.is_empty() {
                                "-".to_string()
                            } else {
                                proc_disp
                            }),
                    )
                    // Rule
                    .child(
                        div()
                            .col_span(2)
                            .min_w_0()
                            .font_family(FONT_MONO)
                            .text_size(px(11.5))
                            .text_color(color(INK))
                            .truncate()
                            .child(if rule_disp.is_empty() {
                                "MATCH".to_string()
                            } else {
                                rule_disp
                            }),
                    )
                    // Chain
                    .child(
                        div()
                            .col_span(2)
                            .min_w_0()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(LAVENDER_SOFT))
                                    .border_1()
                                    .border_color(color(INK))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .truncate()
                                    .child(if conn.chain.is_empty() {
                                        "DIRECT".to_string()
                                    } else {
                                        conn.chain.clone()
                                    }),
                            ),
                    )
                    // Traffic + Close
                    .child(
                        div()
                            .col_span(2)
                            .min_w_0()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.))
                                    .text_color(color(INK_MUTED))
                                    .truncate()
                                    .child(format!(
                                        "↑{} ↓{}",
                                        format_bytes(conn.upload),
                                        format_bytes(conn.download)
                                    )),
                            )
                            .when(conn.active, |d| {
                                d.child(
                                    div()
                                        .id(("conn-close", idx))
                                        .size(px(22.))
                                        .rounded_full()
                                        .bg(color(PEACH))
                                        .border_1()
                                        .border_color(color(INK))
                                        .hover(|s| s.bg(color(CORAL_ERR)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.close_single_connection(conn_id.clone(), cx);
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/close.svg")
                                                .size(px(11.))
                                                .text_color(color(INK)),
                                        ),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }

        div()
            .w_full()
            .rounded(px(24.))
            .bg(color(PAPER))
            .border_2()
            .border_color(color(INK))
            .shadow(shadow_brutal())
            .overflow_hidden()
            .flex()
            .flex_col()
            // Panel Header
            .child(
                div()
                    .w_full()
                    .px(px(20.))
                    .py(px(12.))
                    .bg(color(LAVENDER_SOFT))
                    .border_b_2()
                    .border_color(color(INK))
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
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("经过代理的实时与历史连接"),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(MINT))
                                    .border_2()
                                    .border_color(color(INK))
                                    .font_family(FONT_MONO)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("活跃 {active_count} · 记录 {total_count}")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(color(INK_MUTED))
                            .child("数据来自 meow-rs /connections 实时流"),
                    ),
            )
            // Table Header
            .child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .bg(color(CREAM_WARM))
                    .border_b_2()
                    .border_color(color(INK))
                    .grid()
                    .grid_cols(12)
                    .gap(px(10.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(INK))
                    .child(div().col_span(4).child("目标主机 / 端口"))
                    .child(div().col_span(2).child("来源进程"))
                    .child(div().col_span(2).child("命中规则"))
                    .child(div().col_span(2).child("代理链路"))
                    .child(div().col_span(2).child("流量 / 操作")),
            )
            // Rows
            .child(if rows.is_empty() {
                div()
                    .w_full()
                    .py(px(28.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(color(INK_MUTED))
                    .child("暂无经过代理的连接记录（开启系统代理或 TUN 后，流量连接将实时显示在此）")
                    .into_any_element()
            } else {
                div()
                    .id("conns-scroll-box")
                    .w_full()
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element()
            })
    }

    fn render_core_logs_panel(&self, query: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let level_filter = self.log_level_filter.clone();
        let levels = ["ALL", "INFO", "WARNING", "ERROR", "DEBUG"];

        let filtered: Vec<_> = self
            .core_logs
            .iter()
            .rev()
            .filter(|entry| {
                let level_ok = level_filter == "ALL"
                    || entry.level.eq_ignore_ascii_case(&level_filter)
                    || (level_filter == "WARNING" && entry.level.eq_ignore_ascii_case("WARN"));
                let text_ok = query.is_empty()
                    || entry.message.to_lowercase().contains(query)
                    || entry.level.to_lowercase().contains(query);
                level_ok && text_ok
            })
            .take(160)
            .cloned()
            .collect();

        let level_pills: Vec<_> = levels
            .iter()
            .enumerate()
            .map(|(i, &lvl)| {
                let selected = level_filter == lvl;
                let lvl_str = lvl.to_string();
                let label = match lvl {
                    "ALL" => "全部",
                    "WARNING" => "WARN",
                    other => other,
                };
                div()
                    .id(("log-lvl", i))
                    .px(px(10.))
                    .py(px(2.))
                    .rounded_full()
                    .border_2()
                    .border_color(color(INK))
                    .font_family(FONT_MONO)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .when(selected, |d| d.bg(color(BUTTER)).text_color(color(INK)))
                    .when(!selected, |d| d.bg(color(PAPER)).text_color(color(INK_MUTED)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.log_level_filter = lvl_str.clone();
                        cx.notify();
                    }))
                    .child(label)
                    .into_any_element()
            })
            .collect();

        let log_rows: Vec<_> = filtered
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| {
                let lvl_upper = entry.level.to_uppercase();
                let badge_bg = match lvl_upper.as_str() {
                    "ERROR" | "FATAL" => color(CORAL_ERR),
                    "WARNING" | "WARN" => color(BUTTER),
                    "DEBUG" => color(LAVENDER),
                    _ => color(SKY),
                };
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(7.))
                    .border_b_1()
                    .border_color(color(INK).opacity(0.1))
                    .bg(if idx % 2 == 0 {
                        color(PAPER)
                    } else {
                        color(CREAM)
                    })
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(11.5))
                            .text_color(color(INK_MUTED))
                            .flex_shrink_0()
                            .child(entry.timestamp),
                    )
                    .child(
                        div()
                            .px(px(7.))
                            .py(px(1.))
                            .rounded_full()
                            .bg(badge_bg)
                            .border_1()
                            .border_color(color(INK))
                            .font_family(FONT_MONO)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(INK))
                            .flex_shrink_0()
                            .child(lvl_upper),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(FONT_MONO)
                            .text_size(px(12.))
                            .text_color(color(INK))
                            .child(entry.message),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .rounded(px(24.))
            .bg(color(PAPER))
            .border_2()
            .border_color(color(INK))
            .shadow(shadow_brutal())
            .overflow_hidden()
            .flex()
            .flex_col()
            // Header
            .child(
                div()
                    .w_full()
                    .px(px(20.))
                    .py(px(12.))
                    .bg(color(CREAM_WARM))
                    .border_b_2()
                    .border_color(color(INK))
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
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .child("meow-rs 内核运行日志"),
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
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("{} 条", self.core_logs.len())),
                            ),
                    )
                    .child(div().flex().items_center().gap(px(6.)).children(level_pills)),
            )
            // Body
            .child(if log_rows.is_empty() {
                div()
                    .w_full()
                    .py(px(28.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(color(INK_MUTED))
                    .child("暂无匹配的内核日志")
                    .into_any_element()
            } else {
                div()
                    .id("core-logs-scroll-box")
                    .w_full()
                    .max_h(px(340.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(log_rows)
                    .into_any_element()
            })
    }
}
