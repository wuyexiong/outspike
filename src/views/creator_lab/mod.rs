mod dna_contrast;
mod packaging_wall;

use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{GlobalStore, NavTarget, StoreEvent};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, point, px,
};
use outspike_core::{
    creator_lab::{ChannelDnaProfile, ChannelSelfComparison, compare_against_self_channel},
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
