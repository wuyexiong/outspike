use super::RadarGridView;
use crate::assets::parse_pack_icon;
use crate::dialogs::{open_clone_pack_editor_dialog, open_pack_editor_dialog};
use crate::states::{DiscoveryModeContext, GlobalStore, PackScope};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, control_radius, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    spinner::Spinner,
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, div, px,
};
use outspike_core::{
    i18n::{
        Locale,
        tr::{radar, sidebar},
    },
    models::{NichePack, RadarMode},
};

pub(super) struct ScopeBarProps<'a> {
    pub packs: &'a [NichePack],
    pub active_scope: &'a PackScope,
    pub radar_mode: RadarMode,
    pub mode_pool_count: usize,
    pub discovery_context: Option<&'a DiscoveryModeContext>,
    pub scanning: bool,
    pub progress_label: &'a SharedString,
    pub viewport_w: Pixels,
    pub locale: Locale,
}

impl RadarGridView {
    #[expect(
        clippy::too_many_lines,
        reason = "Top Niche Scope Pill Bar keeps pinned pills, More-packs pin menu, dual-seed entry, and right-aligned quota+scan CTA cohesive in one scannable layout."
    )]
    pub(super) fn render_scope_bar(
        props: &ScopeBarProps<'_>,
        pal: &OutspikePalette,
        cx: &App,
    ) -> impl IntoElement {
        let locale = props.locale;
        let radar_mode = props.radar_mode;
        let is_fresh = radar_mode == RadarMode::FreshBreakout;
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_pill = pill_radius(6.0, cx);
        let r_badge = pill_radius(9.0, cx);
        let r_ctrl = control_radius(cx);
        let fs_pill = scaled_f32(11.2, cx);
        let fs_badge = scaled_f32(10.0, cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let compact_ctx = props.viewport_w < px(640.0);

        let active_accent_bg = if is_fresh {
            pal.mega_bg.opacity(0.18)
        } else {
            pal.accent_soft
        };
        let active_accent_border = if is_fresh { pal.hot } else { pal.accent };
        let active_accent_ink = if is_fresh { pal.hot } else { pal.accent };

        let is_all_active = matches!(props.active_scope, PackScope::AllScanned);
        let active_pack_id_opt: Option<&str> = match props.active_scope {
            PackScope::Pack(pid) => Some(pid.as_ref()),
            PackScope::AllScanned => None,
        };
        let focused_pack: Option<NichePack> = active_pack_id_opt
            .and_then(|pid| props.packs.iter().find(|p| p.id == pid))
            .cloned();

        // Build visible pills so user-created custom packs and any temporary active unpinned pack
        // appear immediately after `[All]` (never clipped off the tail of the horizontal rail),
        // followed by pinned built-in packs.
        let mut pill_packs: Vec<(NichePack, bool)> = Vec::with_capacity(props.packs.len());
        if let Some(ref cur) = focused_pack
            && !cur.is_pinned
        {
            pill_packs.push((cur.clone(), true));
        }
        for p in props.packs.iter().filter(|p| p.is_pinned && !p.is_builtin) {
            pill_packs.push((p.clone(), false));
        }
        for p in props.packs.iter().filter(|p| p.is_pinned && p.is_builtin) {
            pill_packs.push((p.clone(), false));
        }
        let unpinned_count = props.packs.iter().filter(|p| !p.is_pinned).count();

        let pack_pills: Vec<AnyElement> = pill_packs
            .into_iter()
            .map(|(pack, is_temporary_unpinned)| {
                let pack_id_str = pack.id.clone();
                let is_active = active_pack_id_opt == Some(pack_id_str.as_str());
                let hit_cnt = cx
                    .global::<GlobalStore>()
                    .read(cx)
                    .pack_hit_count_for_mode(radar_mode, &pack_id_str);
                let icon = parse_pack_icon(&pack.icon);
                let title = pack.display_name(locale).to_owned();
                let pill_id = ElementId::Name(format!("scope-pill-{pack_id_str}").into());
                let click_pid: SharedString = pack_id_str.clone().into();
                let is_custom = !pack.is_builtin;
                let edit_pack = pack.clone();
                let pin_pid = pack_id_str.clone();
                let ctx_pack = pack;
                let mono_for_pill = mono_font.clone();

                h_flex()
                    .id(pill_id)
                    .test_support()
                    .flex_shrink_0()
                    .h(ctrl_h)
                    .items_center()
                    .gap(px(4.0))
                    .px(px(7.0))
                    .rounded(r_pill)
                    .cursor_pointer()
                    .text_size(fs_pill)
                    .bg(if is_active {
                        active_accent_bg
                    } else {
                        pal.bg_elevated
                    })
                    .border_1()
                    .border_color(if is_active {
                        active_accent_border
                    } else {
                        pal.border
                    })
                    .text_color(if is_active { pal.text } else { pal.text_sec })
                    .when(is_active, StyledExt::font_bold)
                    .hover(|st| st.border_color(active_accent_border).text_color(pal.text))
                    .on_click(move |_, _, cx| {
                        let pid = click_pid.clone();
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.select_pack_scope(PackScope::Pack(pid), cx);
                        });
                    })
                    .context_menu(move |menu, _window, _cx| {
                        let p = ctx_pack.clone();
                        let scout_pid: SharedString = p.id.clone().into();
                        let pin_toggle_id = p.id.clone();
                        let seeds_pack = p.clone();
                        let clone_pack = p.clone();
                        let is_pinned = p.is_pinned;
                        let is_builtin = p.is_builtin;
                        let del_id = p.id.clone();

                        let menu = menu
                            .item(
                                PopupMenuItem::new(sidebar::ctx_scout_pack(locale))
                                    .icon(IconName::Radar)
                                    .on_click(move |_, _, cx| {
                                        let pid = scout_pid.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.select_pack_scope(PackScope::Pack(pid), cx);
                                            store.scout_active_pack(false, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(sidebar::action_customize_pack(locale))
                                    .icon(IconName::SlidersHorizontal)
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_pack_editor_dialog(
                                                Some(seeds_pack.clone()),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(if is_pinned {
                                    radar::scope_unpin(locale)
                                } else {
                                    radar::scope_pin_to_bar(locale)
                                })
                                .icon(if is_pinned {
                                    IconName::PinOff
                                } else {
                                    IconName::Pin
                                })
                                .on_click(move |_, _, cx| {
                                    let pid = pin_toggle_id.clone();
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        let _ = store.toggle_pack_pinned(&pid, cx);
                                    });
                                }),
                            )
                            .item(
                                PopupMenuItem::new(sidebar::ctx_clone_as_custom(locale))
                                    .icon(IconName::Copy)
                                    .on_click(move |_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_clone_pack_editor_dialog(
                                                clone_pack.clone(),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                            )
                            .separator();

                        if is_builtin {
                            menu.item(
                                PopupMenuItem::new(sidebar::ctx_reset_builtin_packs(locale))
                                    .icon(IconName::RotateCw)
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.reset_builtin_packs(cx);
                                        });
                                    }),
                            )
                        } else {
                            menu.item(
                                PopupMenuItem::new(sidebar::action_delete_pack(locale))
                                    .icon(IconName::Trash)
                                    .on_click(move |_, _, cx| {
                                        let id = del_id.clone();
                                        let _ = GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.delete_custom_niche_pack(&id, cx)
                                        });
                                    }),
                            )
                        }
                    })
                    .child(Icon::new(icon).size(px(12.5)).text_color(if is_active {
                        active_accent_ink
                    } else {
                        pal.text_sec
                    }))
                    .child(div().max_w(px(104.0)).truncate().child(title))
                    .child(
                        div()
                            .px(px(5.5))
                            .py(px(0.5))
                            .rounded(r_badge)
                            .bg(if is_active { pal.bg_app } else { pal.bg_panel })
                            .font_family(mono_for_pill)
                            .text_size(fs_badge)
                            .text_color(if is_active {
                                active_accent_ink
                            } else if hit_cnt > 0 {
                                pal.text_sec
                            } else {
                                pal.text_muted
                            })
                            .child(hit_cnt.to_string()),
                    )
                    .when(is_temporary_unpinned, |el| {
                        let pin_btn_id = SharedString::from(format!("btn-pin-pack-{pin_pid}"));
                        el.child(
                            Button::new(pin_btn_id)
                                .ghost()
                                .xsmall()
                                .icon(IconName::Pin)
                                .tooltip(radar::scope_pin_to_bar(locale))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let pid = pin_pid.clone();
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        let _ = store.toggle_pack_pinned(&pid, cx);
                                    });
                                }),
                        )
                    })
                    .when(is_custom, |el| {
                        let edit_btn_id =
                            SharedString::from(format!("btn-edit-pack-{}", edit_pack.id));
                        el.child(
                            Button::new(edit_btn_id)
                                .ghost()
                                .xsmall()
                                .icon(IconName::Pencil)
                                .tooltip(sidebar::action_edit_pack(locale))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if !window.has_active_dialog(cx) {
                                        open_pack_editor_dialog(
                                            Some(edit_pack.clone()),
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let more_tooltip: SharedString = if unpinned_count > 0 {
            radar::scope_more_packs(locale, unpinned_count).into()
        } else {
            radar::scope_more_packs_plain(locale).into()
        };
        let more_compact_label: SharedString = if unpinned_count > 0 {
            format!("+{unpinned_count}").into()
        } else {
            radar::scope_more_packs_plain(locale).into()
        };
        let all_packs_for_menu: Vec<(NichePack, usize)> = props
            .packs
            .iter()
            .map(|p| {
                let cnt = cx
                    .global::<GlobalStore>()
                    .read(cx)
                    .pack_hit_count_for_mode(radar_mode, &p.id);
                (p.clone(), cnt)
            })
            .collect();

        let focused_for_seeds_menu = focused_pack.clone();

        // Right-hand Quota Estimate Pill + Primary Scan CTA
        let right_actions = Self::render_scope_right_actions(
            props.discovery_context,
            props.active_scope,
            radar_mode,
            props.scanning,
            props.progress_label,
            compact_ctx,
            locale,
            pal,
            &mono_font,
            ctrl_h,
            r_ctrl,
            r_pill,
            cx,
        );

        h_flex()
            .id("radar-scope-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_3()
            .py(px(6.0))
            .bg(pal.bg_sidebar)
            .border_b_1()
            .border_color(pal.border)
            // 1 + 2. Horizontally scrollable single-row pill rail (`[All (N)]` + pinned/active Niche Pack pills)
            .child(
                h_flex()
                    .id("radar-scope-pill-rail")
                    .flex_1()
                    .min_w_0()
                    .h(ctrl_h)
                    .overflow_x_scroll()
                    .items_center()
                    .gap_1()
                    .child(
                        h_flex()
                            .id("scope-pill-all")
                            .test_support()
                            .flex_shrink_0()
                            .h(ctrl_h)
                            .items_center()
                            .gap(px(4.0))
                            .px(px(7.5))
                            .rounded(r_pill)
                            .cursor_pointer()
                            .text_size(fs_pill)
                            .bg(if is_all_active {
                                active_accent_bg
                            } else {
                                pal.bg_elevated
                            })
                            .border_1()
                            .border_color(if is_all_active {
                                active_accent_border
                            } else {
                                pal.border
                            })
                            .text_color(if is_all_active {
                                pal.text
                            } else {
                                pal.text_sec
                            })
                            .when(is_all_active, StyledExt::font_bold)
                            .hover(|st| st.border_color(active_accent_border).text_color(pal.text))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.select_pack_scope(PackScope::AllScanned, cx);
                                });
                            })
                            .child(radar::scope_all(locale))
                            .child(
                                div()
                                    .px(px(5.5))
                                    .py(px(0.5))
                                    .rounded(r_badge)
                                    .bg(if is_all_active {
                                        pal.bg_app
                                    } else {
                                        pal.bg_panel
                                    })
                                    .font_family(mono_font.clone())
                                    .text_size(fs_badge)
                                    .text_color(if is_all_active {
                                        active_accent_ink
                                    } else {
                                        pal.text_sec
                                    })
                                    .child(props.mode_pool_count.to_string()),
                            ),
                    )
                    .children(pack_pills),
            )
            // 3. `更多赛道 (+K) v` compact dropdown with pack switching + quick Pin/Unpin toggles
            .child(
                div().flex_shrink_0().child(
                    Button::new("btn-more-packs-menu")
                        .outline()
                        .h(ctrl_h)
                        .px(px(6.5))
                        .icon(IconName::Layers)
                        .label(more_compact_label)
                        .tooltip(more_tooltip)
                        .dropdown_menu(move |mut menu, _window, _cx| {
                            for (pack, cnt) in &all_packs_for_menu {
                                let pid_select: SharedString = pack.id.clone().into();
                                let pin_badge = if pack.is_pinned {
                                    format!(" [{}]", radar::scope_pinned(locale))
                                } else {
                                    String::new()
                                };
                                let row_label =
                                    format!("{} ({cnt}){pin_badge}", pack.display_name(locale));
                                menu = menu.item(
                                    PopupMenuItem::new(row_label)
                                        .icon(parse_pack_icon(&pack.icon))
                                        .on_click(move |_, _, cx| {
                                            let pid = pid_select.clone();
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.select_pack_scope(PackScope::Pack(pid), cx);
                                            });
                                        }),
                                );
                            }
                            menu = menu.separator();
                            for (pack, _) in &all_packs_for_menu {
                                let pid_pin = pack.id.clone();
                                let action_txt = if pack.is_pinned {
                                    format!(
                                        "{}: {}",
                                        radar::scope_unpin(locale),
                                        pack.display_name(locale)
                                    )
                                } else {
                                    format!(
                                        "{}: {}",
                                        radar::scope_pin(locale),
                                        pack.display_name(locale)
                                    )
                                };
                                menu = menu.item(
                                    PopupMenuItem::new(action_txt)
                                        .icon(if pack.is_pinned {
                                            IconName::PinOff
                                        } else {
                                            IconName::Pin
                                        })
                                        .on_click(move |_, _, cx| {
                                            let pid = pid_pin.clone();
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                let _ = store.toggle_pack_pinned(&pid, cx);
                                            });
                                        }),
                                );
                            }
                            menu.separator().item(
                                PopupMenuItem::new(sidebar::ctx_reset_builtin_packs(locale))
                                    .icon(IconName::RotateCw)
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.reset_builtin_packs(cx);
                                        });
                                    }),
                            )
                        }),
                ),
            )
            // 4. Direct 1-click Dual-Track Seeds button (when a concrete pack is selected) + `+ New` custom pack button
            .when_some(focused_for_seeds_menu, |el, active_pack| {
                el.child(
                    div().flex_shrink_0().child(
                        Button::new("btn-open-pack-seeds")
                            .ghost()
                            .w(ctrl_h)
                            .h(ctrl_h)
                            .icon(IconName::SlidersHorizontal)
                            .tooltip(radar::scope_btn_edit_seeds(locale))
                            .on_click(move |_, window, cx| {
                                if !window.has_active_dialog(cx) {
                                    open_pack_editor_dialog(Some(active_pack.clone()), window, cx);
                                }
                            }),
                    ),
                )
            })
            .child(
                div().flex_shrink_0().child(
                    Button::new("btn-new-custom-pack")
                        .ghost()
                        .w(ctrl_h)
                        .h(ctrl_h)
                        .icon(IconName::Plus)
                        .tooltip(sidebar::btn_new_short(locale))
                        .on_click(|_, window, cx| {
                            if !window.has_active_dialog(cx) {
                                open_pack_editor_dialog(None, window, cx);
                            }
                        }),
                ),
            )
            // 5. Right-aligned Quota Pill + Primary Scan CTA
            .child(right_actions)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Private scope-bar right cluster helper receives pre-read mode, quota, and layout tokens without re-borrowing GlobalStore."
    )]
    fn render_scope_right_actions(
        discovery_context: Option<&DiscoveryModeContext>,
        active_scope: &PackScope,
        radar_mode: RadarMode,
        scanning: bool,
        progress_label: &SharedString,
        compact_ctx: bool,
        locale: Locale,
        pal: &OutspikePalette,
        mono_font: &SharedString,
        ctrl_h: Pixels,
        r_ctrl: Pixels,
        r_pill: Pixels,
        cx: &App,
    ) -> AnyElement {
        let fs_badge = scaled_f32(10.4, cx);
        let is_fresh = radar_mode == RadarMode::FreshBreakout;

        if scanning {
            let live_text: SharedString = if progress_label.is_empty() {
                radar::status_scanning(locale).into()
            } else {
                progress_label.clone()
            };
            return h_flex()
                .flex_shrink_0()
                .h(ctrl_h)
                .items_center()
                .gap_2()
                .px_3()
                .rounded(r_ctrl)
                .bg(if is_fresh {
                    pal.mega_bg.opacity(0.18)
                } else {
                    pal.accent_soft
                })
                .border_1()
                .border_color(if is_fresh { pal.hot } else { pal.accent })
                .text_size(scaled_f32(11.4, cx))
                .font_bold()
                .text_color(pal.text)
                .child(Spinner::new().small())
                .child(div().max_w(px(260.0)).truncate().child(live_text))
                .into_any_element();
        }

        let Some(ctx_info) = discovery_context else {
            return div().flex_shrink_0().into_any_element();
        };

        let est = &ctx_info.quota_estimate;
        let quota_pill_text: SharedString = est.format_compact_cost(locale).into();
        let now_unix = chrono::Utc::now().timestamp();
        let freshness_note = ctx_info.freshness_summary(now_unix, locale);
        let quota_tip: SharedString = format!(
            "{freshness_note} · {} · {}",
            est.format_with_remaining(locale),
            est.format_tooltip_breakdown(locale)
        )
        .into();

        let quota_fg = if est.exceeds_remaining_quota {
            pal.hot
        } else if est.cache_hit {
            pal.cyan
        } else {
            pal.text_sec
        };
        let quota_border = if est.exceeds_remaining_quota {
            pal.hot
        } else if est.cache_hit {
            pal.cyan
        } else {
            pal.border
        };

        let pack_title = ctx_info.target_pack.display_name(locale);
        let win_tag = DiscoveryModeContext::format_window_tag(ctx_info.scan_params.days);
        let is_all_scope = matches!(active_scope, PackScope::AllScanned);
        let force_on_click = !is_all_scope && ctx_info.is_exact_mode_loaded();
        let cta_disabled = est.enabled_seed_count == 0;

        let cta_label: SharedString = if force_on_click {
            radar::scope_cta_rescan(locale, pack_title).into()
        } else if !is_all_scope && ctx_info.exact_cache_fetched_at.is_some() {
            radar::scope_cta_load_cache(locale, pack_title).into()
        } else if is_fresh {
            radar::scope_cta_scan_fresh(locale, pack_title, &win_tag).into()
        } else {
            radar::scope_cta_scan_outlier(locale, pack_title).into()
        };

        let cta_tip = quota_tip.clone();

        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .when(!compact_ctx && !is_all_scope, |el| {
                let badge_text: SharedString = ctx_info.source_badge_label(locale).into();
                el.child(
                    div()
                        .id("radar-context-pool-badge")
                        .test_support()
                        .max_w(px(84.0))
                        .truncate()
                        .px(px(6.5))
                        .py(px(2.0))
                        .rounded(r_pill)
                        .bg(pal.bg_panel)
                        .border_1()
                        .border_color(pal.border)
                        .text_size(fs_badge)
                        .text_color(pal.text_sec)
                        .child(badge_text),
                )
            })
            .child(
                h_flex()
                    .id("radar-context-quota-pill")
                    .test_support()
                    .flex_shrink_0()
                    .h(ctrl_h)
                    .items_center()
                    .gap_1()
                    .px(px(8.0))
                    .rounded(r_pill)
                    .bg(pal.bg_panel)
                    .border_1()
                    .border_color(quota_border)
                    .font_family(mono_font.clone())
                    .text_size(fs_badge)
                    .font_semibold()
                    .text_color(quota_fg)
                    .tooltip(move |window, cx| Tooltip::new(quota_tip.clone()).build(window, cx))
                    .child(Icon::new(IconName::Zap).size(px(10.5)).text_color(quota_fg))
                    .child(quota_pill_text),
            )
            .child(
                Button::new("btn-scout-active-pack")
                    .h(ctrl_h)
                    .px(px(10.0))
                    .when(!force_on_click, Button::primary)
                    .when(force_on_click, Button::outline)
                    .disabled(cta_disabled)
                    .icon(if force_on_click {
                        IconName::RefreshCw
                    } else if is_fresh {
                        IconName::Flame
                    } else {
                        IconName::Radar
                    })
                    .label(cta_label)
                    .tooltip(cta_tip)
                    .on_click(move |_, _, cx| {
                        GlobalStore::get(cx).update(cx, |store, cx| {
                            store.scout_active_pack(force_on_click, cx);
                        });
                    }),
            )
            .into_any_element()
    }
}
