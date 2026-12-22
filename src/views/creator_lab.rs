use crate::components::MetricPill;
use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription,
    TestSupportExt as _, Window, div, img, point, px, relative,
};
use outspike_core::{
    creator_lab::{
        BreakoutInflection, ChannelDnaProfile, ChannelSelfComparison, CohortMetrics,
        MIN_CONTRAST_SAMPLE_COUNT, MIN_MATURED_AGE_DAYS, SeriesCluster,
        compare_against_self_channel,
    },
    i18n::Locale,
    models::{VideoOutlier, WatchedChannel},
    scoring::{format_compact_views, format_duration},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackagingWallSort {
    #[default]
    Multiplier,
    Newest,
    Views,
}

/// Center-pane Creator Lab workbench (Step 2.1):
/// - Deep 50-upload channel DNA analysis & transparent cleaning report
/// - `Top 20% vs Bottom 20%` controlled contrast matrix (`>= 10` matured long-form uploads)
/// - Repeatable series / title formula clusters
/// - Contemporary breakout inflection video highlight (`<= 50K` emerging channels)
/// - `My Channel` binding onboarding & automatic side-by-side creator comparison
/// - 20-cover Channel Packaging Wall backed by scoped `BoundedImageCache`
pub struct CreatorLabView {
    scroll_handle: ScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    my_channel_input: Entity<InputState>,
    wall_sort: PackagingWallSort,
    wall_show_all: bool,
    _subscriptions: Vec<Subscription>,
}

impl CreatorLabView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let (initial_locale, initial_my_handle) = {
            let store = store_entity.read(cx);
            (store.locale, store.settings.my_channel_handle.clone())
        };
        let thumb_cache = BoundedImageCache::new(BoundedImageCacheConfig::grid_thumbnails(), cx);

        let my_channel_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial_my_handle)
                .placeholder(Self::my_channel_placeholder(initial_locale))
                .clean_on_escape()
        });

        let mut subscriptions = Vec::with_capacity(2);
        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.my_channel_input.update(cx, |state, cx| {
                        state.set_placeholder(Self::my_channel_placeholder(*locale), window, cx);
                    });
                    cx.notify();
                }
                StoreEvent::CachesCleared => {
                    this.thumb_cache
                        .update(cx, |cache, cx| cache.clear(window, cx));
                    cx.notify();
                }
                StoreEvent::NavChanged(NavTarget::CreatorLab(_)) => {
                    this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    this.wall_show_all = false;
                    cx.notify();
                }
                StoreEvent::CreatorLabUpdated
                | StoreEvent::VideoSelected(_)
                | StoreEvent::OutliersUpdated
                | StoreEvent::ThemeChanged(_)
                | StoreEvent::SettingsUpdated => {
                    cx.notify();
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &my_channel_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_my_channel_bind(cx);
                }
            },
        ));

        Self {
            scroll_handle: ScrollHandle::new(),
            thumb_cache,
            my_channel_input,
            wall_sort: PackagingWallSort::Multiplier,
            wall_show_all: false,
            _subscriptions: subscriptions,
        }
    }

    pub const fn thumb_cache(&self) -> &Entity<BoundedImageCache> {
        &self.thumb_cache
    }

    pub const fn wall_sort(&self) -> PackagingWallSort {
        self.wall_sort
    }

    pub const fn my_channel_input_state(&self) -> &Entity<InputState> {
        &self.my_channel_input
    }

    const fn my_channel_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "Paste your @handle, youtube.com/@handle, or UC... channel ID",
            "粘贴你的 @handle、频道主页链接或 UC... 频道 ID",
        )
    }

    fn submit_my_channel_bind(&self, cx: &mut Context<Self>) {
        let raw = self.my_channel_input.read(cx).value().to_string();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.bind_and_open_my_channel(&raw, cx);
        });
    }

    fn select_video_for_inspector(video: VideoOutlier, cx: &mut App) {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_video(Some(Arc::new(video)), cx);
            if !store.settings.window.right_inspector_open {
                store.settings.window.right_inspector_open = true;
            }
            cx.emit(StoreEvent::OpenInspectorRequested);
        });
    }

    fn render_loading_state(
        status: SharedString,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        v_flex()
            .id("creator-lab-loading")
            .size_full()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                v_flex()
                    .max_w(px(460.0))
                    .items_center()
                    .gap_3()
                    .p_6()
                    .rounded(r_card)
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(pal.border)
                    .child(Spinner::new())
                    .child(
                        div()
                            .text_size(scaled_f32(14.0, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(locale.pick(
                                "Building Creator Lab DNA Profile...",
                                "正在构建作者深度档案 (Creator Lab)...",
                            )),
                    )
                    .child(
                        div()
                            .text_size(scaled_f32(12.0, cx))
                            .text_color(pal.text_sec)
                            .text_center()
                            .child(if status.is_empty() {
                                locale
                                    .pick(
                                        "Fetching up to 50 recent uploads and running organic long-form cleaning...",
                                        "正在拉取近 50 期上传并执行短视频 / 冷启动 / 投流样本清洗...",
                                    )
                                    .into()
                            } else {
                                status
                            }),
                    ),
            )
    }

    fn render_unbound_my_channel_state(
        &self,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let ctrl_h = scaled_px(FORM_CONTROL_HEIGHT, cx);

        v_flex()
            .id("creator-lab-my-channel-onboarding")
            .test_support()
            .size_full()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(520.0))
                    .gap_3()
                    .p_6()
                    .rounded(r_card)
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .size(px(38.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::UserCheck)
                                            .size(px(18.0))
                                            .text_color(pal.accent),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .child(
                                        div()
                                            .text_size(scaled_f32(15.0, cx))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .child(locale.pick(
                                                "Bind My Channel for Creator Benchmarking",
                                                "绑定「我的频道」开启同行对标模式",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(scaled_f32(11.8, cx))
                                            .text_color(pal.text_sec)
                                            .child(locale.pick(
                                                "3 API quota units · 24h local SQLite cache · 100% private",
                                                "仅需 3 点配额 · 24h 本地缓存 · 100% 本地隐私存储",
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(scaled_f32(12.2, cx))
                            .text_color(pal.text_sec)
                            .child(locale.pick(
                                "Audit your own last 50 uploads to find your true long-form median, which topics beat your baseline, and automatically compare duration, cadence, and breakout rate against any benchmark creator.",
                                "自动拉取并清洗你自己的近 50 期长视频，核算真实中位数、哪些选题跑赢了自己的基线，并在查看任意标杆同行时自动生成时长、更新节奏与爆款率横向对照。",
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().h(ctrl_h).child(fixed_height_input(
                                    Input::new(&self.my_channel_input)
                                        .id("creator-lab-my-channel-input")
                                        .cleanable(true)
                                        .prefix(Icon::new(IconName::Search).size(px(14.0))),
                                    ctrl_h,
                                )),
                            )
                            .child(
                                Button::new("btn-bind-my-channel")
                                    .primary()
                                    .h(ctrl_h)
                                    .px(px(14.0))
                                    .icon(IconName::UserCheck)
                                    .label(locale.pick("Bind & Analyze", "绑定并建档"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.submit_my_channel_bind(cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_header(
        profile: &ChannelDnaProfile,
        is_watched: bool,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let s = locale.strings();
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_pill = pill_radius(5.0, cx);
        let cid_refresh = profile.channel_id.clone();
        let cid_self = profile.channel_id.clone();
        let is_self = profile.is_self_channel;
        let open_url = profile.channel_url.clone();
        let watch_entry = WatchedChannel {
            channel_id: profile.channel_id.clone(),
            channel_title: profile.channel_title.clone(),
            channel_handle: profile.channel_handle.clone(),
            subs: profile.subs,
            median_views: profile.median_views,
            group_name: String::new(),
            added_at_unix: chrono::Utc::now().timestamp(),
        };

        v_flex()
            .id("creator-lab-header")
            .w_full()
            .gap_2()
            .px_4()
            .py_3()
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                Button::new("btn-creator-lab-back")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::ArrowLeft)
                                    .label(locale.pick("Back", "返回"))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.select_discover_nav(
                                                NavTarget::ChannelWatchlist,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(15.5, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .truncate()
                                    .child(profile.channel_title.clone()),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(r_pill)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_sec)
                                    .child(profile.channel_handle.clone()),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(r_pill)
                                    .bg(if is_self { pal.accent } else { pal.accent_soft })
                                    .text_size(scaled_f32(10.5, cx))
                                    .font_bold()
                                    .text_color(if is_self { pal.accent_fg } else { pal.accent })
                                    .child(if is_self {
                                        locale.pick("MY CHANNEL", "我的频道")
                                    } else {
                                        locale.pick("CREATOR LAB", "作者实验室")
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-creator-lab-refresh")
                                    .outline()
                                    .h(ctrl_h)
                                    .icon(IconName::RefreshCw)
                                    .label(locale.pick("Sync 50", "同步近50期"))
                                    .on_click(move |_, _, cx| {
                                        let cid = cid_refresh.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.open_creator_lab_for_channel_id(&cid, true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-creator-lab-watch")
                                    .outline()
                                    .h(ctrl_h)
                                    .icon(if is_watched {
                                        IconName::UserCheck
                                    } else {
                                        IconName::UserPlus
                                    })
                                    .label(if is_watched {
                                        s.action_watching_channel
                                    } else {
                                        s.action_watch_channel
                                    })
                                    .on_click(move |_, _, cx| {
                                        let entry = watch_entry.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.toggle_watch_channel_entry(entry, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-creator-lab-set-self")
                                    .outline()
                                    .h(ctrl_h)
                                    .icon(IconName::Target)
                                    .label(if is_self {
                                        locale.pick("Unbind Self", "解绑我的频道")
                                    } else {
                                        locale.pick("Set as My Channel", "设为我的频道")
                                    })
                                    .on_click(move |_, _, cx| {
                                        let cid = cid_self.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            if is_self {
                                                store.unbind_my_channel(cx);
                                            } else {
                                                store.set_channel_as_my_channel(&cid, cx);
                                            }
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-creator-lab-yt")
                                    .ghost()
                                    .h(ctrl_h)
                                    .icon(IconName::ExternalLink)
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&open_url);
                                    }),
                            ),
                    ),
            )
            .child(
                // 5 core objective KPI chips
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::kpi_chip(
                        locale.pick("Subscribers", "订阅数"),
                        format_compact_views(profile.subs),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Matured Median", "成熟长片中位数"),
                        format_compact_views(profile.median_views),
                        pal.accent,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Breakout Rate (>2x)", "爆款率 (>2x 中位数)"),
                        format!("{:.1}%", profile.contrast.breakout_rate_2x_pct),
                        pal.cyan,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Avg Duration", "平均长片时长"),
                        format_duration(profile.contrast.avg_duration_sec),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Upload Cadence", "中位更新间隔"),
                        if profile.contrast.median_cadence_days > 0.0 {
                            match locale {
                                Locale::En => {
                                    format!("{:.1}d", profile.contrast.median_cadence_days)
                                }
                                Locale::ZhCn => {
                                    format!("{:.1} 天/期", profile.contrast.median_cadence_days)
                                }
                            }
                        } else {
                            "-".to_owned()
                        },
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    )),
            )
    }

    fn kpi_chip(
        label: &'static str,
        value: String,
        value_color: gpui_kit::Hsla,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_w(px(110.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(control_radius(cx))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .gap(px(2.0))
            .child(
                div()
                    .text_size(scaled_f32(10.2, cx))
                    .text_color(pal.text_muted)
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .font_family(mono_font.clone())
                    .text_size(scaled_f32(14.0, cx))
                    .font_bold()
                    .text_color(value_color)
                    .truncate()
                    .child(value),
            )
    }

    fn render_cleaning_strip(
        profile: &ChannelDnaProfile,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let c = &profile.contrast.cleaning;
        let summary = match locale {
            Locale::En => format!(
                "Sample Hygiene: fetched {} uploads -> {} matured long-form (excluded {} Shorts <180s · {} cold-start <7d · {} paid-ad <0.15% like/view · {} on wall)",
                c.total_fetched,
                c.matured_sample_count,
                c.dropped_shorts,
                c.dropped_cold_start,
                c.dropped_paid_ad,
                c.organic_longform_count
            ),
            Locale::ZhCn => format!(
                "样本清洗透明度：拉取 {} 期 -> 保留 {} 期成熟长片用于对照（剔除 {} 条 Shorts <180s · {} 条 <7天冷启动 · {} 条疑似投流 <0.15% 赞播比 · 视觉墙展示 {} 期）",
                c.total_fetched,
                c.matured_sample_count,
                c.dropped_shorts,
                c.dropped_cold_start,
                c.dropped_paid_ad,
                c.organic_longform_count
            ),
        };

        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(7.0))
            .rounded(control_radius(cx))
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .font_family(mono_font.clone())
            .text_size(scaled_f32(10.8, cx))
            .text_color(pal.text_sec)
            .child(
                Icon::new(IconName::ShieldCheck)
                    .size(px(13.0))
                    .text_color(pal.cyan),
            )
            .child(div().flex_1().child(summary))
    }

    fn render_self_comparison_card(
        profile: &ChannelDnaProfile,
        cmp: &ChannelSelfComparison,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let dur_sign = if cmp.duration_delta_sec >= 0 {
            "+"
        } else {
            "-"
        };
        let dur_abs = u32::try_from(cmp.duration_delta_sec.unsigned_abs()).unwrap_or(0);
        let dur_delta_str = format!("{dur_sign}{}", format_duration(dur_abs));
        let cadence_sign = if cmp.cadence_delta_days >= 0.0 {
            "+"
        } else {
            ""
        };
        let br_sign = if cmp.breakout_rate_delta_pct >= 0.0 {
            "+"
        } else {
            ""
        };

        v_flex()
            .id("creator-lab-self-comparison")
            .test_support()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(card_radius(cx))
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.accent)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(12.2, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::UserCheck)
                                    .size(px(14.0))
                                    .text_color(pal.accent),
                            )
                            .child(match locale {
                                Locale::En => {
                                    format!("Benchmark vs My Channel ({})", cmp.self_channel_handle)
                                }
                                Locale::ZhCn => {
                                    format!("与「我的频道」横向对标 ({})", cmp.self_channel_handle)
                                }
                            }),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(10.8, cx))
                            .text_color(pal.text_muted)
                            .child(format!(
                                "{} {} · {} {}",
                                format_compact_views(cmp.self_subs),
                                locale.strings().metric_subs,
                                locale.strings().metric_channel_median,
                                format_compact_views(cmp.self_median_views)
                            )),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::kpi_chip(
                        locale.pick("Peer / My Subs", "同行 / 我的订阅比"),
                        format!(
                            "{:.2}x ({} vs {})",
                            cmp.subs_ratio,
                            format_compact_views(profile.subs),
                            format_compact_views(cmp.self_subs)
                        ),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Peer / My Median", "同行 / 我的中位播放比"),
                        format!(
                            "{:.2}x ({} vs {})",
                            cmp.median_views_ratio,
                            format_compact_views(profile.median_views),
                            format_compact_views(cmp.self_median_views)
                        ),
                        pal.accent,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Duration Gap", "平均时长差"),
                        format!(
                            "{dur_delta_str} ({} vs {})",
                            format_duration(profile.contrast.avg_duration_sec),
                            format_duration(cmp.self_avg_duration_sec)
                        ),
                        pal.cyan,
                        pal,
                        mono_font,
                        cx,
                    ))
                    .child(Self::kpi_chip(
                        locale.pick("Cadence & >2x Rate", "更新节奏与爆款率差"),
                        format!(
                            "{cadence_sign}{:.1}d · {br_sign}{:.1}%",
                            cmp.cadence_delta_days, cmp.breakout_rate_delta_pct
                        ),
                        pal.text,
                        pal,
                        mono_font,
                        cx,
                    )),
            )
    }

    fn render_inflection_card(
        inf: &BreakoutInflection,
        video_match: Option<&VideoOutlier>,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let clickable = video_match.is_some();
        let click_video = video_match.cloned();
        h_flex()
            .id("creator-lab-inflection-card")
            .test_support()
            .w_full()
            .items_center()
            .justify_between()
            .gap_3()
            .p_3()
            .rounded(card_radius(cx))
            .bg(pal.accent_soft)
            .border_1()
            .border_color(pal.accent)
            .when(clickable, |el| {
                el.cursor_pointer().on_click(move |_, _, cx| {
                    if let Some(v) = click_video.clone() {
                        Self::select_video_for_inspector(v, cx);
                    }
                })
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.5))
                                    .py(px(1.5))
                                    .rounded(pill_radius(4.0, cx))
                                    .bg(pal.streak_bg)
                                    .text_size(scaled_f32(10.0, cx))
                                    .font_bold()
                                    .text_color(pal.streak_fg)
                                    .child(locale.pick(
                                        "CONTEMPORARY BREAKOUT INFLECTION",
                                        "当代新锐破圈拐点作",
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.8, cx))
                                    .text_color(pal.text_sec)
                                    .child(inf.published_at.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(scaled_f32(13.0, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .truncate()
                            .child(inf.title.clone()),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(11.0, cx))
                            .text_color(pal.text_sec)
                            .child(match locale {
                                Locale::En => format!(
                                    "Prior median {} -> Breakout {} ({:.1}x) -> Post baseline {} ({:.2}x lift)",
                                    format_compact_views(inf.prior_median_views),
                                    format_compact_views(inf.views),
                                    inf.spike_vs_prior,
                                    format_compact_views(inf.post_median_views),
                                    inf.baseline_lift_ratio
                                ),
                                Locale::ZhCn => format!(
                                    "前期中位数 {} -> 拐点爆发 {} ({:.1}x) -> 后续常态基线抬升至 {} ({:.2}x)",
                                    format_compact_views(inf.prior_median_views),
                                    format_compact_views(inf.views),
                                    inf.spike_vs_prior,
                                    format_compact_views(inf.post_median_views),
                                    inf.baseline_lift_ratio
                                ),
                            }),
                    ),
            )
            .when(clickable, |el| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(control_radius(cx))
                        .bg(pal.bg_panel)
                        .border_1()
                        .border_color(pal.border)
                        .text_size(scaled_f32(11.0, cx))
                        .font_semibold()
                        .text_color(pal.text)
                        .child(locale.pick("Inspect ->", "右侧拆解 ->")),
                )
            })
    }

    fn render_contrast_row(
        metric: &'static str,
        top_val: String,
        bottom_val: String,
        delta: String,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .py(px(5.0))
            .px_2()
            .border_t_1()
            .border_color(pal.border)
            .text_size(scaled_f32(11.5, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .text_color(pal.text_sec)
                    .child(metric),
            )
            .child(
                div()
                    .w(px(110.0))
                    .font_family(mono_font.clone())
                    .font_bold()
                    .text_color(pal.accent)
                    .child(top_val),
            )
            .child(
                div()
                    .w(px(110.0))
                    .font_family(mono_font.clone())
                    .text_color(pal.text_muted)
                    .child(bottom_val),
            )
            .child(
                div()
                    .w(px(100.0))
                    .font_family(mono_font.clone())
                    .font_semibold()
                    .text_color(pal.cyan)
                    .child(delta),
            )
    }

    fn render_contrast_matrix(
        profile: &ChannelDnaProfile,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        let (Some(top), Some(bot)) = (&profile.contrast.top_20, &profile.contrast.bottom_20) else {
            return v_flex()
                .id("creator-lab-contrast-card")
                .test_support()
                .w_full()
                .gap_1p5()
                .p_3()
                .rounded(r_card)
                .bg(pal.bg_panel)
                .border_1()
                .border_color(pal.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .text_size(scaled_f32(12.5, cx))
                        .font_bold()
                        .text_color(pal.text)
                        .child(Icon::new(IconName::ChartColumn).size(px(14.0)))
                        .child(locale.pick(
                            "Top 20% vs Bottom 20% Controlled Contrast",
                            "Top 20% 爆款 vs Bottom 20% 扑街控制变量对照",
                        )),
                )
                .child(
                    div()
                        .text_size(scaled_f32(11.8, cx))
                        .text_color(pal.text_sec)
                        .child(match locale {
                            Locale::En => format!(
                                "Requires at least {MIN_CONTRAST_SAMPLE_COUNT} matured long-form uploads (>= 180s, >= 7d old) for reliable cohort contrast (currently {}).",
                                profile.sample_count
                            ),
                            Locale::ZhCn => format!(
                                "需至少 {MIN_CONTRAST_SAMPLE_COUNT} 期成熟长片（>= 180 秒且发布 >= 7 天）才计算高低分位对照，当前有效样本仅 {} 期（诚实呈现，拒绝小样本硬凑）。",
                                profile.sample_count
                            ),
                        }),
                );
        };

        let fmt_pct_delta = |a: f64, b: f64| -> String {
            let diff = a - b;
            if diff >= 0.0 {
                format!("+{diff:.1}%")
            } else {
                format!("{diff:.1}%")
            }
        };
        let dur_diff = i64::from(top.avg_duration_sec) - i64::from(bot.avg_duration_sec);
        let dur_delta = format!(
            "{}{}",
            if dur_diff >= 0 { "+" } else { "-" },
            format_duration(u32::try_from(dur_diff.unsigned_abs()).unwrap_or(0))
        );
        let views_ratio = if bot.median_views > 0 {
            format!("{:.1}x", top.median_views as f64 / bot.median_views as f64)
        } else {
            "-".to_owned()
        };
        let char_diff = top.title_style.avg_title_chars - bot.title_style.avg_title_chars;
        let char_delta = format!(
            "{}{:.1}",
            if char_diff >= 0.0 { "+" } else { "" },
            char_diff
        );
        let gap_delta = if top.avg_upload_gap_days > 0.0 && bot.avg_upload_gap_days > 0.0 {
            let d = top.avg_upload_gap_days - bot.avg_upload_gap_days;
            format!("{}{d:.1}d", if d >= 0.0 { "+" } else { "" })
        } else {
            "-".to_owned()
        };

        let render_cohort_header = |t: &CohortMetrics, b: &CohortMetrics| {
            h_flex()
                .w_full()
                .items_center()
                .py(px(4.0))
                .px_2()
                .text_size(scaled_f32(10.5, cx))
                .font_bold()
                .text_color(pal.text_muted)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(140.0))
                        .child(locale.pick("SIGNAL DIMENSION", "对照维度")),
                )
                .child(div().w(px(110.0)).text_color(pal.accent).child(format!(
                    "{} ({})",
                    locale.pick("TOP 20%", "前 20% 赢家"),
                    t.video_count
                )))
                .child(div().w(px(110.0)).child(format!(
                    "{} ({})",
                    locale.pick("BOTTOM 20%", "后 20% 扑街"),
                    b.video_count
                )))
                .child(
                    div()
                        .w(px(100.0))
                        .child(locale.pick("DELTA", "差值 / 倍数")),
                )
        };

        v_flex()
            .id("creator-lab-contrast-card")
            .test_support()
            .w_full()
            .gap_1()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .pb_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(12.5, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::ChartColumn)
                                    .size(px(14.0))
                                    .text_color(pal.accent),
                            )
                            .child(locale.pick(
                                "Top 20% vs Bottom 20% Controlled Contrast",
                                "Top 20% 爆款 vs Bottom 20% 扑街控制变量对照",
                            )),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(scaled_f32(10.5, cx))
                            .text_color(pal.text_muted)
                            .child(format!("n = {}", profile.sample_count)),
                    ),
            )
            .child(render_cohort_header(top, bot))
            .child(Self::render_contrast_row(
                locale.pick("Median Views", "中位播放量"),
                format_compact_views(top.median_views),
                format_compact_views(bot.median_views),
                views_ratio,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Duration (Sweet Spot)", "平均时长甜点"),
                format_duration(top.avg_duration_sec),
                format_duration(bot.avg_duration_sec),
                dur_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Upload Gap", "发片间隔天数"),
                if top.avg_upload_gap_days > 0.0 {
                    format!("{:.1}d", top.avg_upload_gap_days)
                } else {
                    "-".to_owned()
                },
                if bot.avg_upload_gap_days > 0.0 {
                    format!("{:.1}d", bot.avg_upload_gap_days)
                } else {
                    "-".to_owned()
                },
                gap_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Avg Title Length (chars)", "标题平均字数"),
                format!("{:.1}", top.title_style.avg_title_chars),
                format!("{:.1}", bot.title_style.avg_title_chars),
                char_delta,
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Contains Number / $", "标题含数字 / 金额"),
                format!("{:.0}%", top.title_style.has_number_pct),
                format!("{:.0}%", bot.title_style.has_number_pct),
                fmt_pct_delta(
                    top.title_style.has_number_pct,
                    bot.title_style.has_number_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Contains Question (?)", "标题含反问 / 问号"),
                format!("{:.0}%", top.title_style.has_question_pct),
                format!("{:.0}%", bot.title_style.has_question_pct),
                fmt_pct_delta(
                    top.title_style.has_question_pct,
                    bot.title_style.has_question_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Negative / Warning Cue", "标题含否定 / 警示词"),
                format!("{:.0}%", top.title_style.has_negative_warning_pct),
                format!("{:.0}%", bot.title_style.has_negative_warning_pct),
                fmt_pct_delta(
                    top.title_style.has_negative_warning_pct,
                    bot.title_style.has_negative_warning_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
            .child(Self::render_contrast_row(
                locale.pick("Title Brackets () / []", "标题含括号补充说明"),
                format!("{:.0}%", top.title_style.has_brackets_pct),
                format!("{:.0}%", bot.title_style.has_brackets_pct),
                fmt_pct_delta(
                    top.title_style.has_brackets_pct,
                    bot.title_style.has_brackets_pct,
                ),
                pal,
                mono_font,
                cx,
            ))
    }

    fn render_series_clusters(
        clusters: &[SeriesCluster],
        uploads: &[VideoOutlier],
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &App,
    ) -> impl IntoElement {
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);

        v_flex()
            .id("creator-lab-series-card")
            .w_full()
            .gap_2()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(scaled_f32(12.5, cx))
                    .font_bold()
                    .text_color(pal.text)
                    .child(Icon::new(IconName::Layers).size(px(14.0)).text_color(pal.cyan))
                    .child(format!(
                        "{} ({})",
                        locale.pick("Repeatable Series & Title Formulas", "可复用栏目与标题母版聚类"),
                        clusters.len()
                    )),
            )
            .child(if clusters.is_empty() {
                div()
                    .text_size(scaled_f32(11.8, cx))
                    .text_color(pal.text_muted)
                    .child(locale.pick(
                        "No repeated series pattern detected across this creator's matured long-form titles.",
                        "该作者近期成熟长片中尚未检测到重复复用的固定栏目或标题前缀模板。",
                    ))
                    .into_any_element()
            } else {
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .children(clusters.iter().enumerate().map(|(ix, cl)| {
                        let first_sample_video = cl
                            .sample_video_ids
                            .first()
                            .and_then(|vid| uploads.iter().find(|u| u.video_id == *vid))
                            .cloned();
                        v_flex()
                            .id(ElementId::Name(format!("series-cluster-{ix}").into()))
                            .flex_1()
                            .min_w(px(230.0))
                            .gap_1p5()
                            .p_2p5()
                            .rounded(r_ctrl)
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .when_some(first_sample_video, |el, sample| {
                                el.cursor_pointer()
                                    .hover(|s| s.border_color(pal.accent))
                                    .on_click(move |_, _, cx| {
                                        Self::select_video_for_inspector(sample.clone(), cx);
                                    })
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(11.8, cx))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .truncate()
                                            .child(cl.pattern_label.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(pill_radius(4.0, cx))
                                            .bg(pal.accent_soft)
                                            .font_family(mono_font.clone())
                                            .text_size(scaled_f32(10.5, cx))
                                            .font_bold()
                                            .text_color(pal.accent)
                                            .child(format!("{:.1}x", cl.avg_multiplier)),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(scaled_f32(10.5, cx))
                                    .text_color(pal.text_muted)
                                    .child(match locale {
                                        Locale::En => format!(
                                            "{} videos · Median {}",
                                            cl.video_count,
                                            format_compact_views(cl.median_views)
                                        ),
                                        Locale::ZhCn => format!(
                                            "{} 期 · 中位播放 {}",
                                            cl.video_count,
                                            format_compact_views(cl.median_views)
                                        ),
                                    }),
                            )
                            .children(cl.sample_titles.iter().take(2).map(|title| {
                                div()
                                    .text_size(scaled_f32(11.0, cx))
                                    .text_color(pal.text_sec)
                                    .truncate()
                                    .child(format!("- {title}"))
                            }))
                    }))
                    .into_any_element()
            })
    }

    fn render_packaging_wall(
        &self,
        profile: &ChannelDnaProfile,
        selected_id: Option<&str>,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut sorted: Vec<VideoOutlier> = profile.recent_uploads.clone();
        match self.wall_sort {
            PackagingWallSort::Multiplier => sorted.sort_by(|a, b| {
                b.outlier_multiplier
                    .total_cmp(&a.outlier_multiplier)
                    .then_with(|| b.views.cmp(&a.views))
            }),
            PackagingWallSort::Newest => sorted.sort_by(|a, b| {
                a.age_days
                    .total_cmp(&b.age_days)
                    .then_with(|| b.views.cmp(&a.views))
            }),
            PackagingWallSort::Views => sorted.sort_by_key(|a| std::cmp::Reverse(a.views)),
        }

        let total_available = sorted.len();
        let display_cap = if self.wall_show_all {
            total_available
        } else {
            total_available.min(20)
        };
        sorted.truncate(display_cap);

        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let cols = 4usize;
        let row_count = sorted.len().div_ceil(cols);
        let wall_cache = self.thumb_cache.clone();

        v_flex()
            .id("creator-lab-packaging-wall")
            .test_support()
            .w_full()
            .gap_2p5()
            .p_3()
            .rounded(r_card)
            .bg(pal.bg_panel)
            .border_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(12.5, cx))
                            .font_bold()
                            .text_color(pal.text)
                            .child(Icon::new(IconName::Sparkles).size(px(14.0)).text_color(pal.accent))
                            .child(match locale {
                                Locale::En => format!(
                                    "Channel Packaging Wall ({display_cap} of {total_available} Long-Form Covers)"
                                ),
                                Locale::ZhCn => format!(
                                    "同作者封面视觉墙（展示 {display_cap} / {total_available} 期长片封面）"
                                ),
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("wall-sort-mult")
                                    .xsmall()
                                    .when(self.wall_sort == PackagingWallSort::Multiplier, Button::primary)
                                    .when(self.wall_sort != PackagingWallSort::Multiplier, Button::outline)
                                    .label(locale.pick("By Mult", "按倍数"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Multiplier;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("wall-sort-newest")
                                    .xsmall()
                                    .when(self.wall_sort == PackagingWallSort::Newest, Button::primary)
                                    .when(self.wall_sort != PackagingWallSort::Newest, Button::outline)
                                    .label(locale.pick("Newest", "按时间"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Newest;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("wall-sort-views")
                                    .xsmall()
                                    .when(self.wall_sort == PackagingWallSort::Views, Button::primary)
                                    .when(self.wall_sort != PackagingWallSort::Views, Button::outline)
                                    .label(locale.pick("Most Views", "按播放"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.wall_sort = PackagingWallSort::Views;
                                        cx.notify();
                                    })),
                            )
                            .when(total_available > 20, |el| {
                                let show_all = self.wall_show_all;
                                el.child(
                                    Button::new("wall-toggle-show-all")
                                        .ghost()
                                        .xsmall()
                                        .label(if show_all {
                                            locale.pick("Top 20", "收起至 20 期").to_owned()
                                        } else {
                                            match locale {
                                                Locale::En => format!("Show All {total_available}"),
                                                Locale::ZhCn => format!("展开全部 {total_available} 期"),
                                            }
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.wall_show_all = !this.wall_show_all;
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
            .child(if sorted.is_empty() {
                div()
                    .py_6()
                    .text_center()
                    .text_size(scaled_f32(12.0, cx))
                    .text_color(pal.text_muted)
                    .child(locale.pick(
                        "No organic long-form uploads (>= 180s) found in the latest 50 uploads.",
                        "最近 50 期上传中未找到符合条件的长视频（>= 180 秒）。",
                    ))
                    .into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .children((0..row_count).map(|row_ix| {
                        let start = row_ix * cols;
                        h_flex().w_full().gap_2p5().children((0..cols).map(|col_ix| {
                            let Some(video) = sorted.get(start + col_ix) else {
                                return div().flex_1().min_w_0().into_any_element();
                            };
                            let is_sel = selected_id == Some(video.video_id.as_str());
                            let is_cold_start = video.age_days < MIN_MATURED_AGE_DAYS;
                            let is_inflection = profile.inflection_video_id.as_deref()
                                == Some(video.video_id.as_str());
                            let click_video = video.clone();
                            let tile_id =
                                ElementId::Name(format!("wall-tile-{}", video.video_id).into());
                            let top_r: Pixels = if r_ctrl.as_f32() <= 0.01 {
                                px(0.0)
                            } else {
                                (r_ctrl - px(1.0)).max(px(1.0))
                            };
                            let placeholder_bg = pal.bg_elevated;
                            let placeholder_ink = pal.text_muted;
                            let cache_for_img = wall_cache.clone();

                            let cover = match video.local_thumb_path.clone() {
                                Some(local_path) => img(local_path)
                                    .image_cache(&cache_for_img)
                                    .w_full()
                                    .h(px(108.0))
                                    .rounded_t(top_r)
                                    .object_fit(ObjectFit::Cover)
                                    .with_fallback(move || {
                                        v_flex()
                                            .w_full()
                                            .h(px(108.0))
                                            .rounded_t(top_r)
                                            .bg(placeholder_bg)
                                            .items_center()
                                            .justify_center()
                                            .text_color(placeholder_ink)
                                            .child(Icon::new(IconName::Video).size(px(18.0)))
                                            .into_any_element()
                                    })
                                    .into_any_element(),
                                None => v_flex()
                                    .w_full()
                                    .h(px(108.0))
                                    .rounded_t(top_r)
                                    .bg(placeholder_bg)
                                    .items_center()
                                    .justify_center()
                                    .text_color(placeholder_ink)
                                    .child(Icon::new(IconName::Video).size(px(18.0)))
                                    .into_any_element(),
                            };

                            v_flex()
                                .id(tile_id)
                                .test_support()
                                .flex_1()
                                .min_w_0()
                                .rounded(r_ctrl)
                                .overflow_hidden()
                                .bg(pal.bg_card)
                                .border_1()
                                .border_color(if is_sel { pal.accent } else { pal.border })
                                .cursor_pointer()
                                .hover(|s| s.border_color(pal.accent))
                                .on_click(move |_, _, cx| {
                                    Self::select_video_for_inspector(click_video.clone(), cx);
                                })
                                .child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(108.0))
                                        .overflow_hidden()
                                        .bg(pal.bg_elevated)
                                        .child(cover)
                                        .child(
                                            h_flex()
                                                .absolute()
                                                .top(px(5.0))
                                                .left(px(5.0))
                                                .right(px(5.0))
                                                .items_center()
                                                .justify_between()
                                                .gap_1()
                                                .child(
                                                    MetricPill::outlier_primary(
                                                        video.outlier_multiplier,
                                                        false,
                                                        locale,
                                                    )
                                                    .scale(0.84),
                                                )
                                                .when(is_inflection, |el| {
                                                    el.child(
                                                        div()
                                                            .px(px(5.0))
                                                            .py(px(1.5))
                                                            .rounded(pill_radius(4.0, cx))
                                                            .bg(pal.streak_bg)
                                                            .text_size(px(9.0))
                                                            .font_bold()
                                                            .text_color(pal.streak_fg)
                                                            .child(locale.pick("INFLECTION", "拐点")),
                                                    )
                                                })
                                                .when(!is_inflection && is_cold_start, |el| {
                                                    el.child(
                                                        div()
                                                            .px(px(5.0))
                                                            .py(px(1.5))
                                                            .rounded(pill_radius(4.0, cx))
                                                            .bg(pal.cyan)
                                                            .text_size(px(9.0))
                                                            .font_bold()
                                                            .text_color(pal.spike_badge_fg)
                                                            .child("<7d"),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div().absolute().bottom(px(5.0)).right(px(5.0)).child(
                                                MetricPill::duration(video.duration_fmt.clone())
                                                    .scale(0.82),
                                            ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .w_full()
                                        .p_2()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(scaled_f32(11.2, cx))
                                                .font_semibold()
                                                .line_height(relative(1.3))
                                                .text_color(pal.text)
                                                .line_clamp(2)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .child(video.title.clone()),
                                        )
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .font_family(mono_font.clone())
                                                .text_size(scaled_f32(10.0, cx))
                                                .text_color(pal.text_muted)
                                                .child(format_compact_views(video.views))
                                                .child(video.published_at.clone()),
                                        ),
                                )
                                .into_any_element()
                        }))
                    }))
                    .into_any_element()
            })
    }
}

impl Render for CreatorLabView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();

        let (locale, loading, status, active_profile, self_profile, is_watched, selected_id) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let prof = store.active_creator_profile();
            let watched = prof
                .as_ref()
                .is_some_and(|p| store.is_channel_watched(&p.channel_id));
            (
                store.locale,
                store.creator_lab_loading,
                store.creator_lab_status.clone(),
                prof,
                store.self_channel_profile(),
                watched,
                store.selected_video.as_ref().map(|v| v.video_id.clone()),
            )
        };

        if loading {
            return v_flex()
                .id("center-creator-lab-pane")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .size_full()
                .bg(pal.bg_app)
                .child(Self::render_loading_state(status, locale, &pal, cx))
                .into_any_element();
        }

        let Some(profile) = active_profile else {
            return v_flex()
                .id("center-creator-lab-pane")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .size_full()
                .bg(pal.bg_app)
                .child(self.render_unbound_my_channel_state(locale, &pal, cx))
                .into_any_element();
        };

        let self_cmp: Option<ChannelSelfComparison> = self_profile
            .as_ref()
            .filter(|self_p| self_p.channel_id != profile.channel_id)
            .map(|self_p| compare_against_self_channel(&profile, self_p));

        let inflection_video = profile.inflection.as_ref().and_then(|inf| {
            profile
                .recent_uploads
                .iter()
                .find(|u| u.video_id == inf.video_id)
                .cloned()
        });

        v_flex()
            .id("center-creator-lab-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .child(Self::render_header(
                &profile, is_watched, locale, &pal, &mono_font, cx,
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("creator-lab-scroll")
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(
                                v_flex()
                                    .w_full()
                                    .p_4()
                                    .gap_3()
                                    .child(Self::render_cleaning_strip(
                                        &profile, locale, &pal, &mono_font, cx,
                                    ))
                                    .when_some(self_cmp, |el, cmp| {
                                        el.child(Self::render_self_comparison_card(
                                            &profile, &cmp, locale, &pal, &mono_font, cx,
                                        ))
                                    })
                                    .when_some(profile.inflection.as_ref(), |el, inf| {
                                        el.child(Self::render_inflection_card(
                                            inf,
                                            inflection_video.as_ref(),
                                            locale,
                                            &pal,
                                            &mono_font,
                                            cx,
                                        ))
                                    })
                                    .child(Self::render_contrast_matrix(
                                        &profile, locale, &pal, &mono_font, cx,
                                    ))
                                    .child(Self::render_series_clusters(
                                        &profile.series_clusters,
                                        &profile.recent_uploads,
                                        locale,
                                        &pal,
                                        &mono_font,
                                        cx,
                                    ))
                                    .child(self.render_packaging_wall(
                                        &profile,
                                        selected_id.as_deref(),
                                        locale,
                                        &pal,
                                        &mono_font,
                                        cx,
                                    )),
                            ),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
            )
            .into_any_element()
    }
}
