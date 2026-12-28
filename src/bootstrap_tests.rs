use super::*;
use crate::theme::{
    DESKTOP_BASE_FONT_SIZE, format_bytes_human, format_proxy_chip_label, format_reset_countdown,
    format_with_commas,
};
use gpui_kit::TestAppContext;
use gpui_kit::base::Root;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::TestWindowExt as _;
use outspike_storage::settings::AppSettings;
use std::sync::Mutex;

struct UnitLocaleLock(Mutex<()>);

struct UnitLocaleGuard<'a>(
    #[expect(
        dead_code,
        reason = "Held strictly for RAII lifetime scoping until Drop restores Locale::En"
    )]
    std::sync::MutexGuard<'a, ()>,
);

impl Drop for UnitLocaleGuard<'_> {
    fn drop(&mut self) {
        outspike_core::i18n::set_active_ui_locale(Locale::En);
        gpui_kit::component::set_locale(Locale::En.gpui_code());
    }
}

impl UnitLocaleLock {
    const fn new() -> Self {
        Self(Mutex::new(()))
    }

    fn lock(&self) -> std::sync::LockResult<UnitLocaleGuard<'_>> {
        self.0
            .lock()
            .map(UnitLocaleGuard)
            .map_err(|e| std::sync::PoisonError::new(UnitLocaleGuard(e.into_inner())))
    }
}

static UNIT_LOCALE_LOCK: UnitLocaleLock = UnitLocaleLock::new();

#[test]
fn bootstrap_helpers_format_tabular_metrics_cleanly() -> anyhow::Result<()> {
    let dir = tempfile::TempDir::new()?;
    let paths = AppPaths::from_isolated_root(dir.path());
    assert!(paths.is_isolated);
    assert_eq!(app_identifier().as_ref(), "com.outspike.app");

    assert_eq!(format_with_commas(0), "0");
    assert_eq!(format_with_commas(1_995), "1,995");
    assert_eq!(format_with_commas(10_000), "10,000");
    assert_eq!(format_bytes_human(0), "0 B");
    assert_eq!(format_bytes_human(1_572_864), "1.5 MB");
    assert_eq!(format_reset_countdown(22_440), "6h 14m");

    let (active, label) = format_proxy_chip_label("http://127.0.0.1:7897", Locale::En);
    assert!(active);
    assert_eq!(label, "Proxy :7897");

    let (direct_active, direct_label) = format_proxy_chip_label("none", Locale::ZhCn);
    assert!(!direct_active);
    assert_eq!(direct_label, "直连");
    Ok(())
}

#[gpui_kit::test]
fn headless_workspace_mounts_and_preserves_14px_theme_and_bilingual_switch(
    cx: &mut TestAppContext,
) {
    let _guard = UNIT_LOCALE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::register_builtin_themes(&isolated_paths, cx);
        actions::register_keybindings(cx);
        sync_runtime_ui_locale(Locale::En, cx);
        let store =
            cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
        cx.set_global(GlobalStore::new(store));
    });

    let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
        let ws = cx.new(|cx| WorkspaceView::new(window, cx));
        Root::new(ws, window, cx)
    });

    let update_res = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);

        // Verify BC-10: toggling Dark -> Light -> Dark preserves 14px base font size
        GlobalStore::get(cx).update(cx, AppStore::toggle_theme);
        assert_eq!(Theme::global(cx).mode, ThemeMode::Light);
        assert_eq!(Theme::global(cx).font_size, DESKTOP_BASE_FONT_SIZE);

        // Verify Contract 6: hot-switching EN -> ZhCn updates GlobalStore and gpui-kit locale
        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::ZhCn);
        assert_eq!(&*gpui_kit::component::locale(), "zh-CN");
        window.render_frame(cx);
    });
    assert!(update_res.is_ok());
}

fn sample_outlier(
    video_id: &str,
    title: &str,
    channel_id: &str,
    pack_id: &str,
    subs: u64,
    mult: f64,
    streak: bool,
) -> std::sync::Arc<outspike_core::models::VideoOutlier> {
    use outspike_core::models::{ContentStyle, SourceMode, VideoOutlier};
    std::sync::Arc::new(VideoOutlier {
        video_id: video_id.to_owned(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: title.to_owned(),
        description: "Forensic case study".to_owned(),
        channel_id: channel_id.to_owned(),
        channel_title: format!("Channel {channel_id}"),
        channel_handle: format!("@{channel_id}"),
        channel_url: format!("https://www.youtube.com/@{channel_id}"),
        published_at: "2026-12-01".to_owned(),
        age_days: 16.0,
        age_hours: 384.0,
        duration_sec: 969,
        duration_fmt: "16:09".to_owned(),
        views: 420_000,
        likes: 19_000,
        comments: 840,
        views_per_day: 26_250,
        views_per_hour: 1_094,
        thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        local_thumb_path: None,
        pack_id: pack_id.to_owned(),
        lane_label: "Indie SaaS".to_owned(),
        matched_query: "boring app makes month".to_owned(),
        source_mode: if streak {
            SourceMode::Mined
        } else {
            SourceMode::Search
        },
        content_style: ContentStyle::Teardown,
        subs,
        channel_video_count: 24,
        median_views: 4_200,
        recent_longform_count: 12,
        outlier_multiplier: mult,
        velocity_multiplier: mult,
        views_to_subs: 42.0,
        is_consistent_winner: streak,
        effective_outlier_score: mult,
        teardown_priority_score: mult * 1.15,
        recent_uploads: Vec::new(),
        is_bookmarked: false,
    })
}

#[gpui_kit::test]
fn headless_radar_grid_filters_bookmarks_watchlist_and_settings_dialog_idempotency(
    cx: &mut TestAppContext,
) {
    use crate::states::NavTarget;
    use outspike_core::models::FilterSpec;
    use outspike_core::niche_presets::{PACK_BIZ_FINANCE, PACK_INDIE_SAAS};

    let _guard = UNIT_LOCALE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::register_builtin_themes(&isolated_paths, cx);
        actions::register_keybindings(cx);
        sync_runtime_ui_locale(Locale::En, cx);
        let store =
            cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
        cx.set_global(GlobalStore::new(store));
    });

    let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
        let ws = cx.new(|cx| WorkspaceView::new(window, cx));
        Root::new(ws, window, cx)
    });

    let v1 = sample_outlier(
        "vid_adobe_1",
        "Adobe Charged Him to Cancel. So He Rebuilt Adobe.",
        "ch_pete",
        PACK_BIZ_FINANCE,
        10_500,
        246.7,
        false,
    );
    let v2 = sample_outlier(
        "vid_tolan_2",
        "How This Simple AI App Makes $900K/Mo",
        "ch_builder",
        PACK_INDIE_SAAS,
        4_200,
        6.8,
        true,
    );

    let check = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&[v1.clone(), v2.clone()], cx);
        });
        window.render_frame(cx);

        assert_eq!(cx.global::<GlobalStore>().read(cx).packs.len(), 9);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );

        let tight_spec = FilterSpec {
            max_subs: 5_000,
            ..FilterSpec::default()
        };
        GlobalStore::get(cx).update(cx, |store, cx| store.update_filters(tight_spec, cx));
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.update_filters(FilterSpec::default(), cx);
        });
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            2
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.toggle_bookmark(&v1, cx);
            store.toggle_watch_channel_from_video(&v2, cx);
            store.select_discover_nav(NavTarget::SavedBookmarks, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_discover_nav(NavTarget::ChannelWatchlist, cx);
        });
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).watchlist_count(), 1);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).visible_outliers.len(),
            1
        );

        open_settings_dialog(window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.click("settings-proxy-uri", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(check.is_ok());
}

#[gpui_kit::test]
fn headless_teardown_inspector_4_tabs_180px_mode_prompt_assembly_and_cmd_i_toggle(
    cx: &mut TestAppContext,
) {
    use crate::states::TranscriptLoadState;
    use crate::views::InspectorTab;
    use outspike_core::models::{
        ChannelRecentUpload, HotComment, PromptTemplateKind, TranscriptSegment,
    };
    use outspike_core::niche_presets::PACK_BIZ_FINANCE;

    let _guard = UNIT_LOCALE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let temp_dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
    let isolated_paths = AppPaths::from_isolated_root(temp_dir.path());
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::register_builtin_themes(&isolated_paths, cx);
        actions::register_keybindings(cx);
        sync_runtime_ui_locale(Locale::En, cx);
        let store =
            cx.new(|cx| AppStore::new_with_paths(AppSettings::default(), isolated_paths, cx));
        cx.set_global(GlobalStore::new(store));
    });

    let mut ws_entity_slot: Option<gpui_kit::Entity<WorkspaceView>> = None;
    let window = cx.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        let _ = theme::apply_from_settings(&AppSettings::default(), true, Some(window), cx);
        let ws = cx.new(|cx| WorkspaceView::new(window, cx));
        bind_workspace_global_actions(window.window_handle(), ws.downgrade(), cx);
        ws_entity_slot = Some(ws.clone());
        Root::new(ws, window, cx)
    });
    let Some(ws_entity) = ws_entity_slot else {
        panic!("WorkspaceView entity must be initialized");
    };

    let mut outlier_record = (*sample_outlier(
        "vid_adobe_1",
        "Adobe Charged Him to Cancel. So He Rebuilt Adobe.",
        "ch_pete",
        PACK_BIZ_FINANCE,
        10_500,
        246.7,
        false,
    ))
    .clone();
    outlier_record.description =
        "Breakdown of Adobe cancellation traps.\n0:00 The $294 Trap\n01:00 FTC Complaint Page 41\n04:20 Why Indie Tools Win"
            .to_owned();
    outlier_record.recent_uploads = (1..=14)
        .map(|i| ChannelRecentUpload {
            video_id: format!("sib_{i}"),
            title: format!("Sibling Video {i}"),
            views: 7_200 + (i as u64 * 80),
            duration_sec: 720,
            published_at: format!("2026-11-{i:02}"),
        })
        .collect();
    let seeded_outlier = std::sync::Arc::new(outlier_record);

    let check = cx.update_window(window.into(), |_, window, cx| {
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(std::slice::from_ref(&seeded_outlier), cx);
            store.seed_test_materials(
                "vid_adobe_1",
                Some(vec![
                    HotComment {
                        comment_id: "c1".to_owned(),
                        author: "@design_refugee".to_owned(),
                        text: "Showing the FTC filing at 02:14 hooked me instantly.".to_owned(),
                        like_count: 14_200,
                        reply_count: 31,
                        published_at: "2026-12-03".to_owned(),
                    },
                    HotComment {
                        comment_id: "c2".to_owned(),
                        author: "@indie_builder".to_owned(),
                        text: "Can you make a video comparing Affinity vs Adobe pricing next?"
                            .to_owned(),
                        like_count: 980,
                        reply_count: 14,
                        published_at: "2026-12-04".to_owned(),
                    },
                ]),
                Some(vec![
                    TranscriptSegment::new(
                        0.0,
                        7.0,
                        "When Mark clicked Cancel Plan on his $54 Creative Cloud account.",
                    ),
                    TranscriptSegment::new(
                        8.0,
                        9.0,
                        "Instead this red box demanded $294.80 just to stop paying them.",
                    ),
                    TranscriptSegment::new(
                        72.0,
                        10.0,
                        "Open page 41 of the FTC complaint to see the cancellation funnel.",
                    ),
                ]),
                cx,
            );
        });
        window.render_frame(cx);

        assert!(!ws_entity.read(cx).is_inspector_open());
        GlobalStore::get(cx).update(cx, |store, cx| {
            let chosen = store
                .selected_video
                .clone()
                .unwrap_or_else(|| panic!("expected selected video"));
            store.open_video_detail(chosen, cx);
        });
        window.render_frame(cx);

        let inspector = ws_entity.read(cx).inspector_view().clone();
        assert!(ws_entity.read(cx).is_inspector_open());
        assert_eq!(inspector.read(cx).active_tab(), InspectorTab::Math);
        assert!(!inspector.read(cx).is_feed_180px_mode());

        inspector.update(cx, |insp, cx| insp.set_thumb_180px_mode(true, cx));
        window.render_frame(cx);
        assert!(inspector.read(cx).is_feed_180px_mode());
        inspector.update(cx, |insp, cx| insp.set_thumb_180px_mode(false, cx));
        window.render_frame(cx);
        assert!(!inspector.read(cx).is_feed_180px_mode());

        inspector.update(cx, |insp, cx| {
            insp.switch_tab(InspectorTab::HotComments, window, cx);
        });
        window.render_frame(cx);
        assert_eq!(inspector.read(cx).active_tab(), InspectorTab::HotComments);

        inspector.update(cx, |insp, cx| {
            insp.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);
        assert_eq!(inspector.read(cx).active_tab(), InspectorTab::Script);

        inspector.update(cx, |insp, cx| {
            insp.switch_tab(InspectorTab::Prompt, window, cx);
            insp.set_target_niche("Indie Rust Desktop Tools", window, cx);
        });
        window.render_frame(cx);

        let en_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
        assert!(en_prompt.contains("Adobe Charged Him to Cancel"));
        assert!(en_prompt.contains("246.7x"));
        assert!(en_prompt.contains("Showing the FTC filing at 02:14"));
        assert!(en_prompt.contains("[00:00] When Mark clicked Cancel Plan"));
        assert!(en_prompt.contains("Official Video Chapters"));
        assert!(en_prompt.contains("#### [01:00] FTC Complaint Page 41"));
        assert!(en_prompt.contains("Audience Timestamp Hotspots"));
        assert!(en_prompt.contains("Follow-Up Request"));
        assert!(en_prompt.contains("Indie Rust Desktop Tools"));

        assert_eq!(
            inspector.read(cx).transcript_budget(),
            outspike_core::prompt_builder::TranscriptBudget::Full
        );
        inspector.update(cx, |insp, cx| {
            insp.set_transcript_budget(
                outspike_core::prompt_builder::TranscriptBudget::Compact12k,
                window,
                cx,
            );
        });
        window.render_frame(cx);
        assert_eq!(
            inspector.read(cx).transcript_budget(),
            outspike_core::prompt_builder::TranscriptBudget::Compact12k
        );
        inspector.update(cx, |insp, cx| {
            insp.set_transcript_budget(
                outspike_core::prompt_builder::TranscriptBudget::Full,
                window,
                cx,
            );
        });
        window.render_frame(cx);

        for kind in PromptTemplateKind::ALL {
            inspector.update(cx, |insp, cx| {
                insp.set_prompt_template(kind, window, cx);
            });
            window.render_frame(cx);
            assert_eq!(inspector.read(cx).prompt_kind(), kind);
        }

        GlobalStore::get(cx).update(cx, AppStore::toggle_locale);
        window.render_frame(cx);
        let zh_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
        assert!(zh_prompt.contains("跨赛道"));
        assert!(zh_prompt.contains("Indie Rust Desktop Tools"));
        assert!(zh_prompt.contains("黄金开场留存钩子区"));

        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_materials(
                "vid_adobe_1",
                Some(vec![
                    HotComment {
                        comment_id: "c1".to_owned(),
                        author: "@design_refugee".to_owned(),
                        text: "Showing the FTC filing at 02:14 hooked me instantly.".to_owned(),
                        like_count: 14_200,
                        reply_count: 31,
                        published_at: "2026-12-03".to_owned(),
                    },
                    HotComment {
                        comment_id: "c2".to_owned(),
                        author: "@indie_builder".to_owned(),
                        text: "Can you make a video comparing Affinity vs Adobe pricing next?"
                            .to_owned(),
                        like_count: 980,
                        reply_count: 14,
                        published_at: "2026-12-04".to_owned(),
                    },
                ]),
                Some(Vec::new()),
                cx,
            );
        });
        assert!(matches!(
            cx.global::<GlobalStore>().read(cx).transcript_state,
            TranscriptLoadState::Unavailable { .. }
        ));
        inspector.update(cx, |insp, cx| {
            insp.switch_tab(InspectorTab::Script, window, cx);
        });
        window.render_frame(cx);
        let fallback_prompt = inspector.read(cx).build_current_forensic_prompt(cx);
        assert!(fallback_prompt.contains("Adobe Charged Him to Cancel"));
        assert!(fallback_prompt.contains("Showing the FTC filing at 02:14"));

        window.dispatch_action(Box::new(actions::ToggleInspector), cx);
    });
    assert!(check.is_ok());

    let after_collapse = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!ws_entity.read(cx).is_inspector_open());
        window.dispatch_action(Box::new(actions::ToggleInspector), cx);
    });
    assert!(after_collapse.is_ok());

    let after_reopen = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(ws_entity.read(cx).is_inspector_open());
    });
    assert!(after_reopen.is_ok());
}
