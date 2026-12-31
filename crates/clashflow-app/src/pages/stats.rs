use crate::app::ClashFlowApp;
use crate::theme::{
    BERRY, BUTTER, CORAL_ERR, CREAM, CREAM_WARM, FONT_MONO, INK, INK_MUTED, LAVENDER, MINT, PAPER,
    PEACH, SKY, color, shadow_brutal, shadow_brutal_sm,
};
use gpui::{Context, FontWeight, IntoElement, div, prelude::*, px, relative};
use clashflow_common::{format_bytes, format_speed};

impl ClashFlowApp {
    pub(crate) fn render_stats_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let today = self.traffic_store.today_usage();
        let month = self.traffic_store.current_month_usage();
        let days_30 = self.traffic_store.last_30_days();
        let total_30 = self.traffic_store.last_30_days_total();
        let avg_30 = total_30.total() / 30;
        let max_day_bytes_raw = days_30.iter().map(|d| d.total()).max().unwrap_or(0);
        let max_day_bytes = max_day_bytes_raw.max(1);

        let selected_idx = self
            .selected_stat_day
            .filter(|&i| i < days_30.len())
            .unwrap_or_else(|| days_30.len().saturating_sub(1));
        let selected_point = days_30.get(selected_idx).cloned();

        let kpi_card = |bg_hex: u32,
                        badge: &'static str,
                        big_val: String,
                        sub1: String,
                        sub2: String| {
            div()
                .rounded(px(24.))
                .bg(color(bg_hex))
                .border_2()
                .border_color(color(INK))
                .shadow(shadow_brutal())
                .p(px(20.))
                .flex()
                .flex_col()
                .justify_between()
                .gap(px(14.))
                .child(
                    div()
                        .px(px(11.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(color(PAPER))
                        .border_2()
                        .border_color(color(INK))
                        .self_start()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color(INK))
                        .child(badge),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color(INK))
                        .child(big_val),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .px(px(9.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(color(PAPER))
                                .border_2()
                                .border_color(color(INK))
                                .font_family(FONT_MONO)
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(sub1),
                        )
                        .child(
                            div()
                                .px(px(9.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(color(PAPER))
                                .border_2()
                                .border_color(color(INK))
                                .font_family(FONT_MONO)
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(INK))
                                .child(sub2),
                        ),
                )
        };

        // Build 30-day vertical stacked bars
        let mut bars = Vec::with_capacity(days_30.len());
        for (idx, pt) in days_30.iter().enumerate() {
            let is_selected = idx == selected_idx;
            let total = pt.total();
            let chart_h = 152.0f32;
            let bar_total_h = if total == 0 {
                4.0
            } else {
                ((total as f64 / max_day_bytes as f64) as f32 * chart_h).clamp(8.0, chart_h)
            };
            let up_ratio = if total > 0 {
                (pt.up_bytes as f64 / total as f64) as f32
            } else {
                0.0
            };
            let up_h = (bar_total_h * up_ratio).round();
            let down_h = (bar_total_h - up_h).max(0.0);

            let tick_label = if idx == days_30.len() - 1 {
                "今天".to_string()
            } else if idx % 5 == 0 {
                pt.short_label.clone()
            } else {
                String::new()
            };

            bars.push(
                div()
                    .id(("stat-bar", idx))
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_end()
                    .gap(px(6.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_stat_day = Some(idx);
                        cx.notify();
                    }))
                    // Stacked Neo-Brutalist bar
                    .child(
                        div()
                            .w(px(18.))
                            .h(px(bar_total_h))
                            .rounded_t(px(6.))
                            .border_2()
                            .border_color(color(INK))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .justify_end()
                            .when(is_selected, |d| d.shadow(shadow_brutal_sm()))
                            .when(total == 0, |d| d.bg(color(CREAM_WARM)))
                            .when(total > 0, |d| {
                                d.child(div().w_full().h(px(up_h)).bg(color(SKY)))
                                    .child(div().w_full().h(px(down_h)).bg(if is_selected {
                                        color(BUTTER)
                                    } else {
                                        color(BERRY)
                                    }))
                            }),
                    )
                    // X-axis tick label
                    .child(
                        div()
                            .h(px(16.))
                            .font_family(FONT_MONO)
                            .text_size(px(10.))
                            .font_weight(if is_selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_selected {
                                color(INK)
                            } else {
                                color(INK_MUTED)
                            })
                            .child(tick_label),
                    )
                    .into_any_element(),
            );
        }

        // Build per-subscription traffic cards
        let subs = self.store.subscriptions().to_vec();
        let active_sub_id = self.store.settings().active_profile_id.clone();

        // Compute max cumulative across all subscriptions for relative bar
        let mut max_sub_total: u64 = 1;
        for s in &subs {
            let (_, _, tot) = self.traffic_store.subscription_usage(&s.id);
            max_sub_total = max_sub_total.max(tot.total());
        }
        for rec in self.traffic_store.all_subscription_records() {
            max_sub_total = max_sub_total.max(rec.total.total());
        }

        let mut sub_stat_cards = Vec::new();
        for (idx, sub) in subs.iter().enumerate() {
            let is_active = active_sub_id.as_deref() == Some(sub.id.as_str());
            let (s_today, s_month, s_total) = self.traffic_store.subscription_usage(&sub.id);
            let share_ratio = (s_total.total() as f64 / max_sub_total as f64).clamp(0.0, 1.0) as f32;

            sub_stat_cards.push(
                div()
                    .id(("sub-stat-card", idx))
                    .p(px(20.))
                    .rounded(px(24.))
                    .border_2()
                    .border_color(color(INK))
                    .bg(if is_active {
                        color(CREAM_WARM)
                    } else {
                        color(PAPER)
                    })
                    .shadow(if is_active {
                        shadow_brutal()
                    } else {
                        shadow_brutal_sm()
                    })
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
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
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(if is_active { color(MINT) } else { color(CREAM) })
                                    .border_2()
                                    .border_color(color(INK))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .flex_shrink_0()
                                    .child(if is_active { "使用中" } else { "备用" }),
                            ),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(3)
                            .gap(px(8.))
                            .child(mini_stat_pill("今日", format_bytes(s_today.total()), PEACH))
                            .child(mini_stat_pill("本月", format_bytes(s_month.total()), SKY))
                            .child(mini_stat_pill("累计", format_bytes(s_total.total()), BUTTER)),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(10.))
                            .rounded_full()
                            .bg(color(PAPER))
                            .border_2()
                            .border_color(color(INK))
                            .overflow_hidden()
                            .child(div().h_full().bg(color(BERRY)).w(relative(share_ratio))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .font_family(FONT_MONO)
                            .text_size(px(11.5))
                            .text_color(color(INK_MUTED))
                            .child(format!(
                                "↑ {} · ↓ {}",
                                format_bytes(s_total.up_bytes),
                                format_bytes(s_total.down_bytes)
                            ))
                            .child(if sub.total_bytes > 0 {
                                format!("套餐: {}", sub.quota_text())
                            } else {
                                "本地统计".to_string()
                            }),
                    )
                    .into_any_element(),
            );
        }

        // Also include historical subscriptions that have recorded traffic but were deleted
        for (h_idx, rec) in self
            .traffic_store
            .all_subscription_records()
            .into_iter()
            .enumerate()
        {
            if subs.iter().any(|s| s.id == rec.id) {
                continue;
            }
            let (s_today, s_month, s_total) = self.traffic_store.subscription_usage(&rec.id);
            let share_ratio = (s_total.total() as f64 / max_sub_total as f64).clamp(0.0, 1.0) as f32;
            sub_stat_cards.push(
                div()
                    .id(("hist-sub-stat", h_idx))
                    .p(px(20.))
                    .rounded(px(24.))
                    .border_2()
                    .border_color(color(INK))
                    .bg(color(PAPER))
                    .shadow(shadow_brutal_sm())
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(INK))
                                    .truncate()
                                    .child(rec.name.clone()),
                            )
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(color(CREAM))
                                    .border_2()
                                    .border_color(color(INK))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("历史订阅"),
                            ),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(3)
                            .gap(px(8.))
                            .child(mini_stat_pill("今日", format_bytes(s_today.total()), PEACH))
                            .child(mini_stat_pill("本月", format_bytes(s_month.total()), SKY))
                            .child(mini_stat_pill("累计", format_bytes(s_total.total()), BUTTER)),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(10.))
                            .rounded_full()
                            .bg(color(PAPER))
                            .border_2()
                            .border_color(color(INK))
                            .overflow_hidden()
                            .child(div().h_full().bg(color(LAVENDER)).w(relative(share_ratio))),
                    )
                    .into_any_element(),
            );
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(22.))
            // Row 1: 4 KPI Cards
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(4)
                    .gap(px(18.))
                    .child(kpi_card(
                        BERRY,
                        "今日流量",
                        format_bytes(today.total()),
                        format!("↑ {}", format_bytes(today.up_bytes)),
                        format!("↓ {}", format_bytes(today.down_bytes)),
                    ))
                    .child(kpi_card(
                        LAVENDER,
                        "本月流量",
                        format_bytes(month.total()),
                        format!("↑ {}", format_bytes(month.up_bytes)),
                        format!("↓ {}", format_bytes(month.down_bytes)),
                    ))
                    .child(kpi_card(
                        BUTTER,
                        "最近 30 天",
                        format_bytes(total_30.total()),
                        format!("日均 {}", format_bytes(avg_30)),
                        format!("峰值 {}", format_bytes(max_day_bytes_raw)),
                    ))
                    .child(kpi_card(
                        MINT,
                        "本次会话流量",
                        format_bytes(self.session_up_bytes.saturating_add(self.session_down_bytes)),
                        format!("↑ {}", format_speed(self.traffic.up_bytes_per_sec)),
                        format!("↓ {}", format_speed(self.traffic.down_bytes_per_sec)),
                    )),
            )
            // Row 2: Last 30 Days Bar Chart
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
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("最近 30 天每日流量趋势"),
                                    )
                                    .child(legend_pill("下载", BERRY))
                                    .child(legend_pill("上传", SKY)),
                            )
                            .when_some(selected_point, |d, pt| {
                                d.child(
                                    div()
                                        .px(px(14.))
                                        .py(px(5.))
                                        .rounded_full()
                                        .bg(color(CREAM_WARM))
                                        .border_2()
                                        .border_color(color(INK))
                                        .font_family(FONT_MONO)
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color(INK))
                                        .child(format!(
                                            "{} · 共 {} (↑ {} / ↓ {})",
                                            pt.date,
                                            format_bytes(pt.total()),
                                            format_bytes(pt.up_bytes),
                                            format_bytes(pt.down_bytes)
                                        )),
                                )
                            }),
                    )
                    // Chart canvas
                    .child(
                        div()
                            .w_full()
                            .h(px(200.))
                            .px(px(14.))
                            .pt(px(16.))
                            .pb(px(10.))
                            .rounded(px(18.))
                            .bg(color(CREAM))
                            .border_2()
                            .border_color(color(INK))
                            .flex()
                            .items_end()
                            .gap(px(4.))
                            .children(bars),
                    ),
            )
            // Row 3: Per-Subscription Usage Breakdown
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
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
                                            .text_size(px(19.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(INK))
                                            .child("每个订阅流量使用统计"),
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
                                            .child(sub_stat_cards.len().to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-reset-traffic-stats")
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
                                        this.reset_traffic_stats(cx);
                                    }))
                                    .child("重置本地统计"),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(3)
                            .gap(px(18.))
                            .children(sub_stat_cards),
                    ),
            )
    }
}

fn legend_pill(label: &'static str, dot_hex: u32) -> impl IntoElement {
    div()
        .px(px(10.))
        .py(px(2.))
        .rounded_full()
        .bg(color(CREAM))
        .border_2()
        .border_color(color(INK))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(color(INK))
        .child(
            div()
                .size(px(10.))
                .rounded_full()
                .bg(color(dot_hex))
                .border_1()
                .border_color(color(INK)),
        )
        .child(label)
}

fn mini_stat_pill(label: &'static str, value: String, bg_hex: u32) -> impl IntoElement {
    div()
        .p(px(8.))
        .rounded(px(14.))
        .bg(color(bg_hex))
        .border_2()
        .border_color(color(INK))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(color(INK))
                .child(label),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(INK))
                .truncate()
                .child(value),
        )
}
