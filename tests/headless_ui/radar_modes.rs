use crate::{
    GLOBAL_LOCALE_LOCK, make_fixture_outlier, mount_isolated_workspace,
    mount_isolated_workspace_with_size, scroll_into_view,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ImageSource, TestAppContext, px, size};
use outspike::core::i18n::Locale;
use outspike::core::models::{RadarMode, SortBy, UNLIMITED_MAX_SUBS, VideoOutlier};
use outspike::core::niche_presets::PACK_TECH_AI;
use outspike::dialogs::open_pack_editor_dialog_with_handle;
use outspike::states::{AppStore, GlobalStore};
use outspike::storage::db::{list_niche_packs, open_db};
use outspike::theme::FILTER_CONTROL_HEIGHT;
use std::sync::Arc;

#[gpui_kit::test]
fn dual_mode_radar_switcher_preserves_independent_presets_and_renders_vph_highlights(
    cx: &mut TestAppContext,
) {
    let _locale_guard = GLOBAL_LOCALE_LOCK
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    let mut v_fresh_big = (*make_fixture_outlier(
        "vid_fresh_big_ai",
        "New Coding Agent Benchmark Beats Everything (6h Breakout)",
        "ch_big_ai",
        PACK_TECH_AI,
        240_000,
        60_000,
        2.2,
    ))
    .clone();
    v_fresh_big.age_days = 0.25;
    v_fresh_big.age_hours = 6.0;
    v_fresh_big.views_per_hour = 10_000;
    v_fresh_big.views_per_day = 240_000;
    v_fresh_big.views_to_subs = 0.25;

    let mut v_fresh_small = (*make_fixture_outlier(
        "vid_fresh_small_ai",
        "Solo Dev Built Local MCP Tool in 48 Hours",
        "ch_small_ai",
        PACK_TECH_AI,
        8_000,
        36_000,
        7.2,
    ))
    .clone();
    v_fresh_small.age_days = 0.5;
    v_fresh_small.age_hours = 12.0;
    v_fresh_small.views_per_hour = 3_000;
    v_fresh_small.views_per_day = 72_000;
    v_fresh_small.views_to_subs = 4.5;

    let mut v_evergreen = (*make_fixture_outlier(
        "vid_evergreen_outlier",
        "How This Boring Utility App Quietly Makes $80K/Mo",
        "ch_evergreen",
        PACK_TECH_AI,
        12_000,
        540_000,
        60.0,
    ))
    .clone();
    v_evergreen.age_days = 45.0;
    v_evergreen.age_hours = 1_080.0;
    v_evergreen.views_per_hour = 500;
    v_evergreen.views_per_day = 12_000;
    v_evergreen.views_to_subs = 45.0;

    let step_dual_mode = cx.update_window(window.into(), |_, window, cx| {
        let fixtures = [
            Arc::new(v_fresh_big),
            Arc::new(v_fresh_small),
            Arc::new(v_evergreen),
        ];
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers_for_mode(RadarMode::Outlier, &fixtures, cx);
            store.seed_test_outliers_for_mode(RadarMode::FreshBreakout, &fixtures, cx);
        });
        window.render_frame(cx);

        // 1. Default mode is Outlier: preserves strict <=50K / >=3.5x purity (excludes 240K / 2.2x big video)
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.filters.max_subs, 50_000);
            assert!((store.filters.min_multiplier - 3.5).abs() < 0.01);
            assert_eq!(store.filters.max_age_days, 180);
            assert_eq!(store.filters.sort_by, SortBy::TeardownPriority);
            assert_eq!(store.visible_outliers.len(), 2);
            assert!(
                store
                    .visible_outliers
                    .iter()
                    .all(|v| v.video_id != "vid_fresh_big_ai"),
                "Outlier mode must exclude high-sub/low-mult fresh videos by default"
            );
        }

        // Verify V1 Top Scope Pill Bar & Outlier Filter Bar geometry
        assert!(window.find("radar-scope-bar").visible());
        assert!(window.try_find("radar-mode-switcher").is_none());
        let scope_all_b = window.find("scope-pill-all").bounds();
        assert_eq!(scope_all_b.size.height, FILTER_CONTROL_HEIGHT);
        let subs_b = window.find("filter-select-max-subs").bounds();
        let mult_b = window.find("filter-select-min-mult").bounds();
        assert_eq!(subs_b.origin.y, mult_b.origin.y);
        assert!(mult_b.origin.x > subs_b.right());

        // Customize Outlier mode's max_subs to 15K to verify independent persistence across mode toggles
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut custom_outlier = store.filters.clone();
            custom_outlier.max_subs = 15_000;
            store.update_filters(custom_outlier, cx);
        });
        window.render_frame(cx);

        // 2. One-click switch to Fresh Breakouts via left primary sidebar
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);

        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(store.filters.max_subs, UNLIMITED_MAX_SUBS);
            assert!(store.filters.min_multiplier.abs() < 0.01);
            assert_eq!(store.filters.max_age_days, 7);
            assert_eq!(store.filters.sort_by, SortBy::ViewsPerHour);
            // 45d evergreen video is excluded by 7d window; remaining 2 fresh hits sort by VPH descending
            assert_eq!(store.visible_outliers.len(), 2);
            assert_eq!(store.visible_outliers[0].video_id, "vid_fresh_big_ai");
            assert_eq!(store.visible_outliers[1].video_id, "vid_fresh_small_ai");
        }

        // Switch Fresh Breakouts to Cover Wall Grid to inspect <48h VPH card pills
        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        assert!(window.find("outlier-vph-pill-vid_fresh_big_ai").visible());
        assert!(window.find("outlier-velocity-vid_fresh_big_ai").visible());
        assert!(window.find("outlier-vph-pill-vid_fresh_small_ai").visible());

        // Customize Fresh Breakout to 24h + TotalViews and ensure clicking a sidebar pack does NOT clobber unlimited subs
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut fresh_custom = store.filters.clone();
            fresh_custom.max_age_days = 1;
            fresh_custom.sort_by = SortBy::TotalViews;
            store.update_filters(fresh_custom, cx);
            let tech_id: gpui_kit::SharedString = PACK_TECH_AI.into();
            store.select_niche_pack(&tech_id, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(
                store.filters.max_subs, UNLIMITED_MAX_SUBS,
                "selecting a Niche Pack in Fresh Breakout mode must not reset unlimited subs to 50K"
            );
            assert_eq!(store.filters.max_age_days, 1);
            assert_eq!(store.filters.sort_by, SortBy::TotalViews);
        }

        // 3. Click back to Outlier mode via left sidebar: Outlier's own customized 15K / 180d / TeardownPriority is intact
        window.click("sidebar-nav-outlier", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.filters.max_subs, 15_000);
            assert_eq!(store.filters.max_age_days, 180);
            assert_eq!(store.filters.sort_by, SortBy::TeardownPriority);
        }

        // 4. Switch back to Fresh Breakouts: Fresh's own customized 24h / TotalViews is intact,
        // and Reset restores Fresh Breakout's own preset (7d / unlimited / VPH) without touching Outlier!
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.filters.max_age_days, 1);
            assert_eq!(store.filters.sort_by, SortBy::TotalViews);
        }
        GlobalStore::get(cx).update(cx, AppStore::reset_all_filters);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert_eq!(store.filters.max_age_days, 7);
            assert_eq!(store.filters.max_subs, UNLIMITED_MAX_SUBS);
            assert_eq!(store.filters.sort_by, SortBy::ViewsPerHour);
            assert_eq!(
                store.filters_for_mode(RadarMode::Outlier).max_subs,
                15_000,
                "resetting Fresh Breakout filters must not alter saved Outlier filters"
            );
        }

        // 5. Pack Editor exposes 1-click AI/CS/App/Startup/Business starter templates with registered Lucide icons
        let form = open_pack_editor_dialog_with_handle(None, window, cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.click("pack-tpl-tpl_ai_agents_radar", cx);
        window.render_frame(cx);
        let draft = form.read(cx).build_draft(None, cx);
        assert_eq!(draft.name_en, "AI Agents & Coding Tools");
        assert_eq!(draft.icon, "Sparkles");
        assert!(
            !draft.queries.is_empty(),
            "starter template must populate seed queries"
        );
        window.close_dialog(cx);
        window.render_frame(cx);
    });
    assert!(step_dual_mode.is_ok());
}

#[gpui_kit::test]
fn step_5_1_include_long_toggle_sub_7d_fresh_survival_and_velocity_multiplier_ui_work(
    cx: &mut TestAppContext,
) {
    use outspike_core::models::{ScanParams, SearchOrder};

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_temp, _paths, window, _ws) = mount_isolated_workspace(cx);

    // 1. Sub-7d (6h old) surging AI breakout on a 320K-sub channel:
    //    cumulative outlier_multiplier = 0.45x (< 1.5x, previously killed!), velocity_multiplier = 42.5x!
    let mut v_sub7d_surge = (*make_fixture_outlier(
        "vid_s5_surge_6h",
        "AI Coding Agent Architecture Benchmark",
        "UC_S5_BIG_AI",
        PACK_TECH_AI,
        320_000,
        45_000,
        0.45,
    ))
    .clone();
    v_sub7d_surge.median_views = 100_000;
    v_sub7d_surge.age_hours = 6.0;
    v_sub7d_surge.age_days = 0.25;
    v_sub7d_surge.views_per_hour = 7_500;
    v_sub7d_surge.views_per_day = 180_000;
    v_sub7d_surge.views_to_subs = 0.14;
    v_sub7d_surge.velocity_multiplier = 42.5;

    // 2. >20min (34:10) deep systems breakdown with higher total views & higher VPH (`9,000/h`),
    //    but lower relative velocity_multiplier (`12.0x`) on a giant channel -> proves VelocityMultiplier sort!
    let mut v_deep_long = (*make_fixture_outlier(
        "vid_s5_long_34m",
        "34-Minute Systems Engineering Deep Breakdown",
        "UC_S5_GIANT_CS",
        PACK_TECH_AI,
        850_000,
        90_000,
        0.90,
    ))
    .clone();
    v_deep_long.duration_sec = 2_050;
    v_deep_long.duration_fmt = "34:10".to_owned();
    v_deep_long.median_views = 100_000;
    v_deep_long.age_hours = 10.0;
    v_deep_long.age_days = 0.42;
    v_deep_long.views_per_hour = 9_000;
    v_deep_long.views_per_day = 216_000;
    v_deep_long.views_to_subs = 0.11;
    v_deep_long.velocity_multiplier = 12.0;

    // 3. Low-sub 20-day evergreen outlier (`18K` subs, `8.5x` median, `9.2x` velocity_multiplier)
    let mut v_low_sub = (*make_fixture_outlier(
        "vid_s5_low_sub",
        "How This Solo Rust App Quietly Makes $40K/Month",
        "UC_S5_SMALL_DEV",
        PACK_TECH_AI,
        18_000,
        85_000,
        8.5,
    ))
    .clone();
    v_low_sub.age_hours = 480.0;
    v_low_sub.age_days = 20.0;
    v_low_sub.views_per_hour = 177;
    v_low_sub.views_per_day = 4_250;
    v_low_sub.velocity_multiplier = 9.2;

    let step = cx.update_window(window.into(), |_, window, cx| {
        let fixtures = [
            Arc::new(v_sub7d_surge),
            Arc::new(v_deep_long),
            Arc::new(v_low_sub),
        ];
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.set_auto_network_fetch(false);
            store.seed_test_outliers_for_mode(RadarMode::Outlier, &fixtures, cx);
            store.seed_test_outliers_for_mode(RadarMode::FreshBreakout, &fixtures, cx);
        });
        window.render_frame(cx);

        // Verify `btn-filter-include-long` obeys exact FILTER_CONTROL_HEIGHT and compact top header bounds
        let long_btn_b = window.find("btn-filter-include-long").bounds();
        assert_eq!(long_btn_b.size.height, FILTER_CONTROL_HEIGHT);
        assert!(
            long_btn_b.bottom() <= px(176.0),
            "include_long toggle must fit within compact top header: {long_btn_b:?}"
        );
        assert!(!cx.global::<GlobalStore>().read(cx).filters.include_long);

        // In default Outlier mode, only the <=50K / >=3.5x low-sub video is visible;
        // verify card & Inspector render velocity_multiplier selectors cleanly
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::Outlier);
            assert_eq!(store.visible_outliers.len(), 1);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_low_sub");
        }
        assert!(window.find("outlier-vel-mult-vid_s5_low_sub").visible());
        window.click("outlier-card-vid_s5_low_sub", cx);
        window.render_frame(cx);
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-velocity-multiplier-row",
            cx,
        );
        assert!(window.find("inspector-velocity-multiplier-row").visible());
        window.click("btn-detail-back", cx);
        window.render_frame(cx);

        // Switch into Fresh Breakouts via left sidebar + Grid view: default min_multiplier == 0.0 rescues BOTH <1.0x cumulative <24h surges!
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);
        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.radar_mode, RadarMode::FreshBreakout);
            assert!(store.filters.min_multiplier.abs() < 0.01);
            assert!(!store.filters.include_long);
            // Default VPH sort puts 9,000/h (`vid_s5_long_34m`) ahead of 7,500/h (`vid_s5_surge_6h`)
            assert_eq!(store.visible_outliers.len(), 2);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_long_34m");
            assert_eq!(store.visible_outliers[1].video_id, "vid_s5_surge_6h");
        }
        assert!(window.find("outlier-vel-mult-vid_s5_surge_6h").visible());
        assert!(window.find("outlier-vel-mult-vid_s5_long_34m").visible());

        // Click `btn-filter-include-long` in Fresh Breakouts -> enables include_long + shows Reset button
        window.click("btn-filter-include-long", cx);
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert!(store.filters.include_long);
            assert!(
                !store.filters_for_mode(RadarMode::Outlier).include_long,
                "toggling include_long in FreshBreakout must not mutate Outlier mode's state"
            );
            let pack = store
                .active_pack()
                .unwrap_or_else(|| panic!("expected active pack"));
            let scan_params = ScanParams::for_pack_with_mode(
                &pack,
                store.radar_mode,
                &store.filters,
                store.search_lang.as_ref(),
            );
            assert_eq!(scan_params.search_order, SearchOrder::ViewCount);
            assert!(scan_params.include_long);
        }
        assert!(window.find("filter-bar-reset").visible());
        assert!(
            window.find("filter-select-sort").bounds().bottom() <= px(176.0),
            "filter-select-sort must stay inside compact top header even when Reset is visible"
        );

        // Sort by VelocityMultiplier: 42.5x (`vid_s5_surge_6h`) jumps ahead of 12.0x (`vid_s5_long_34m`)!
        GlobalStore::get(cx).update(cx, |store, cx| {
            let mut next = store.filters.clone();
            next.sort_by = SortBy::VelocityMultiplier;
            store.update_filters(next, cx);
        });
        window.render_frame(cx);
        {
            let store = cx.global::<GlobalStore>().read(cx);
            assert_eq!(store.visible_outliers[0].video_id, "vid_s5_surge_6h");
            assert_eq!(store.visible_outliers[1].video_id, "vid_s5_long_34m");
        }

        // Click `vid_s5_surge_6h` to open VideoDetail and verify Math tab renders `inspector-velocity-multiplier-row`
        window.click("outlier-card-vid_s5_surge_6h", cx);
        window.render_frame(cx);
        scroll_into_view(
            window,
            "inspector-tab-scroll-body",
            "inspector-velocity-multiplier-row",
            cx,
        );
        assert!(window.find("inspector-velocity-multiplier-row").visible());

        // Return to Radar Grid list mode before auditing 5-locale filter bar geometry
        window.click("btn-detail-back", cx);
        window.render_frame(cx);

        // Switch across all 5 locales and verify `btn-filter-include-long` still fits strictly inside compact top header
        for loc in Locale::ALL {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(loc, cx));
            window.render_frame(cx);
            let long_b = window.find("btn-filter-include-long").bounds();
            assert_eq!(long_b.size.height, FILTER_CONTROL_HEIGHT);
            assert!(
                long_b.bottom() <= px(176.0),
                "[{loc:?}] btn-filter-include-long overflowed compact top header: {long_b:?}"
            );
        }

        // Reset restores include_long = false and SortBy::ViewsPerHour
        window.click("filter-bar-reset", cx);
        window.render_frame(cx);
        assert!(!cx.global::<GlobalStore>().read(cx).filters.include_long);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).filters.sort_by,
            SortBy::ViewsPerHour
        );

        // Restore English locale
        GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(Locale::En, cx));
        window.render_frame(cx);
    });
    assert!(step.is_ok());
}

#[gpui_kit::test]
fn step_5_3_mode_context_banner_pack_editor_seed_toggles_and_compact_table_view(
    cx: &mut TestAppContext,
) {
    use image::{ImageFormat, Rgb, RgbImage};
    use outspike::core::models::{RadarViewMode, ScanParams};
    use outspike::states::PoolSourceKind;
    use outspike::storage::db::commit_scan_results_at;

    let _locale_guard = GLOBAL_LOCALE_LOCK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (temp_dir, paths, window, workspace) = mount_isolated_workspace(cx);

    // Prepare 20 real local PNG thumbnail fixtures so Compact Table tests 15--20 visible rows + BoundedImageCache
    let thumb_paths: Vec<std::path::PathBuf> = (0..20)
        .map(|ix| {
            let p = temp_dir.path().join(format!("s53_thumb_{ix:02}.png"));
            let img = RgbImage::from_pixel(
                320,
                180,
                Rgb([
                    24 + (ix as u8) * 8,
                    96,
                    210_u8.saturating_sub((ix as u8) * 4),
                ]),
            );
            img.save_with_format(&p, ImageFormat::Png)
                .unwrap_or_else(|e| panic!("write s53 png fixture {ix}: {e}"));
            p
        })
        .collect();

    let seeded_twenty: Vec<Arc<VideoOutlier>> = (0..20)
        .map(|ix| {
            let vid = format!("vid_s53_row_{ix:02}");
            let cid = format!("UC_S53_CH_{ix:02}");
            let mut base = (*make_fixture_outlier(
                &vid,
                &format!("Step 5.3 Breakout Case #{ix:02}: High-VPH Architecture"),
                &cid,
                PACK_TECH_AI,
                8_000 + (ix as u64) * 2_000,
                60_000 + (ix as u64) * 15_000,
                4.0 + (ix as f64) * 0.5,
            ))
            .clone();
            let hours = 6.0 + (ix as f64) * 6.0;
            base.age_hours = hours;
            base.age_days = hours / 24.0;
            base.views_per_hour = (base.views as f64 / hours).round() as u64;
            base.velocity_multiplier = 2.2 + ((19 - ix) as f64) * 0.4;
            base.local_thumb_path = Some(thumb_paths[ix].clone());
            Arc::new(base)
        })
        .collect();

    // Pre-commit a fresh SQLite cache snapshot for `(PACK_TECH_AI, FreshBreakout, 7d)` so clicking
    // `btn-context-scan-mode` verifies 0-unit SQLite cache hydration and provenance transition end-to-end.
    let tech_builtin = outspike::core::niche_presets::find_builtin_pack(PACK_TECH_AI)
        .unwrap_or_else(|| panic!("PACK_TECH_AI builtin must exist"));
    let fresh_default_filters = RadarMode::FreshBreakout.default_filter_spec();
    let fresh_params = ScanParams::for_pack_with_mode(
        &tech_builtin,
        RadarMode::FreshBreakout,
        &fresh_default_filters,
        "en",
    );
    let fresh_cache_key =
        fresh_params.pack_scan_cache_key(&tech_builtin, RadarMode::FreshBreakout, "en");
    let now_utc = chrono::Utc::now();
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open isolated db: {e}"));
        commit_scan_results_at(&conn, &fresh_cache_key, &seeded_twenty, &[], now_utc)
            .unwrap_or_else(|e| panic!("commit fresh 7d snapshot: {e}"));
    }

    // 1. Seed initial 90d merged pool & verify Mode Context Bar transitions (`90d 低粉合并池` -> `~660` -> `0 点缓存命中` -> `最新 7d 实扫结果`)
    let step_ctx_1 = cx.update_window(window.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.quota.used_units = 660;
            store.seed_test_outliers(&seeded_twenty, cx);
            store.select_niche_pack(&pack_id, cx);
        });
        window.render_frame(cx);

        for selector in [
            "radar-scope-bar",
            "radar-context-pool-badge",
            "radar-context-quota-pill",
            "btn-scout-active-pack",
            "radar-view-switcher",
            "btn-view-grid",
            "btn-view-table",
        ] {
            assert!(
                window.find(selector).visible(),
                "expected {selector} to be visible in center discovery workbench"
            );
        }

        // Before switching mode, pool is classified as `90d Low-Sub Merged Pool`
        let ctx_outlier = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected active_discovery_context on NichePack"));
        assert!(matches!(
            ctx_outlier.pool_source,
            PoolSourceKind::MergedOrMismatchedPool { .. }
        ));
        assert_eq!(
            ctx_outlier.source_badge_label(Locale::ZhCn),
            "90d 低粉合并池"
        );

        // Switch to Fresh Breakouts (7d, order=viewCount, Top-45 guardrail) & select tech_ai scope: uncached estimate = ~660 units
        window.click("sidebar-nav-fresh", cx);
        window.render_frame(cx);
        window.click("scope-pill-tech_ai", cx);
        window.render_frame(cx);
        let ctx_fresh_uncached = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected active_discovery_context in FreshBreakout"));
        assert_eq!(ctx_fresh_uncached.radar_mode, RadarMode::FreshBreakout);
        assert!(!ctx_fresh_uncached.quota_estimate.cache_hit);
        assert_eq!(ctx_fresh_uncached.quota_estimate.estimated_units, 660);
        assert_eq!(
            ctx_fresh_uncached
                .quota_estimate
                .format_with_remaining(Locale::ZhCn),
            "~660 点 · 剩余 9,340 点"
        );

        // Register the SQLite snapshot timestamp -> estimate switches to 0-unit cache hit, then click scan CTA!
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_pack_scan_snapshot(
                fresh_cache_key.clone(),
                now_utc.timestamp(),
                None,
                cx,
            );
        });
        window.render_frame(cx);
        let ctx_fresh_cached = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected cached discovery context"));
        assert!(ctx_fresh_cached.quota_estimate.cache_hit);
        assert_eq!(ctx_fresh_cached.quota_estimate.estimated_units, 0);
        assert_eq!(
            ctx_fresh_cached
                .quota_estimate
                .format_compact_cost(Locale::ZhCn),
            "0 点缓存命中"
        );

        window.click("btn-scout-active-pack", cx);
        window.render_frame(cx);
    });
    assert!(step_ctx_1.is_ok());

    cx.run_until_parked();

    let step_ctx_2 = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let ctx_loaded = cx
            .global::<GlobalStore>()
            .read(cx)
            .active_discovery_context()
            .unwrap_or_else(|| panic!("expected loaded discovery context"));
        assert!(ctx_loaded.is_exact_mode_loaded());
        assert_eq!(
            ctx_loaded.source_badge_label(Locale::ZhCn),
            "最新 7d 实扫结果"
        );
        assert_eq!(
            ctx_loaded.source_badge_label(Locale::En),
            "Latest 7d Live Scan"
        );
    });
    assert!(step_ctx_2.is_ok());

    // 2. Pack Editor Per-Seed Enable/Pause Toggles, Live Quota Preview & BC-07 Stability
    let step_pack_editor = cx.update_window(window.into(), |_, window, cx| {
        let form = open_pack_editor_dialog_with_handle(None, window, cx);
        window.render_frame(cx);

        window.click("pack-tpl-tpl_ai_agents_radar", cx);
        window.render_frame(cx);

        let queries_entity_id = form.read(cx).queries_state().entity_id();
        assert!(window.find("pack-editor-seed-toggles").visible());
        assert!(window.find("pack-editor-quota-preview").visible());
        for ix in 0..5 {
            let toggle_id = gpui::SharedString::from(format!("pack-seed-toggle-{ix}"));
            assert!(window.find(toggle_id).visible());
        }

        let (est_outlier_before, est_fresh_before) = form.read(cx).quota_estimates_both_modes(cx);
        assert_eq!(est_outlier_before.total_seed_count, 5);
        assert_eq!(est_outlier_before.enabled_seed_count, 5);
        assert_eq!(est_fresh_before.total_seed_count, 5);
        assert_eq!(est_fresh_before.enabled_seed_count, 5);

        // Pause 2 individual Outlier seed phrases (`1` and `3`) across multiple redraws (BC-07 check)
        window.click("pack-seed-toggle-1", cx);
        window.render_frame(cx);
        window.click("pack-seed-toggle-3", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(
            form.read(cx).queries_state().entity_id(),
            queries_entity_id,
            "BC-07: TextareaState entity must remain stable across per-seed toggle redraws"
        );
        let (est_outlier_after, _) = form.read(cx).quota_estimates_both_modes(cx);
        assert_eq!(est_outlier_after.total_seed_count, 5);
        assert_eq!(est_outlier_after.enabled_seed_count, 3);
        assert!(est_outlier_after.estimated_units < est_outlier_before.estimated_units);

        let draft_before_save = form.read(cx).build_draft(None, cx);
        assert_eq!(
            draft_before_save.queries.len(),
            5,
            "pausing seeds must never delete original phrases from queries"
        );
        assert_eq!(draft_before_save.disabled_queries.len(), 2);

        window.click("save-pack-editor", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    });
    assert!(step_pack_editor.is_ok());

    cx.run_until_parked();

    // Verify custom pack persisted both 5 original queries and 2 disabled queries in SQLite
    {
        let conn =
            open_db(&paths.sqlite_db_path()).unwrap_or_else(|e| panic!("open db check: {e}"));
        let saved_custom = list_niche_packs(&conn)
            .unwrap_or_else(|e| panic!("list_niche_packs: {e}"))
            .into_iter()
            .find(|p| !p.is_builtin)
            .unwrap_or_else(|| panic!("expected saved custom pack in SQLite"));
        assert_eq!(saved_custom.queries.len(), 5);
        assert_eq!(saved_custom.disabled_queries.len(), 2);
        assert_eq!(saved_custom.enabled_query_count(), 3);
    }

    // 3. Grid vs 120Hz Virtualized Compact Leaderboard Table (15--20 visible rows, BoundedImageCache, selection/compare/bookmark)
    let step_table_1 = cx.update_window(window.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.select_niche_pack(&pack_id, cx);
        });
        window.render_frame(cx);

        // FreshBreakouts defaults to CompactTable; toggle to Grid first to verify card rendering, then back to Table
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).radar_view_mode,
            RadarViewMode::CompactTable
        );
        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).radar_view_mode,
            RadarViewMode::Grid
        );
        assert!(window.find("outlier-card-vid_s53_row_00").visible());

        // Switch to Compact Leaderboard Table
        window.click("btn-view-table", cx);
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(
            cx.global::<GlobalStore>().read(cx).radar_view_mode,
            RadarViewMode::CompactTable
        );
        assert!(window.find("radar-table-header").visible());

        let visible_table_rows = (0..20)
            .filter(|ix| {
                let sel = gpui::SharedString::from(format!("table-row-vid_s53_row_{ix:02}"));
                window.find_all(sel.clone()).len() == 1 && window.find(sel).visible()
            })
            .count();
        assert!(
            (15..=20).contains(&visible_table_rows),
            "Compact Leaderboard Table must display 15--20 rows on a single screen (got {visible_table_rows})"
        );

        // Sort by Velocity Multiplier via clickable table column header
        window.click("radar-th-vel-mult", cx);
        window.render_frame(cx);
        assert_eq!(
            cx.global::<GlobalStore>().read(cx).filters.sort_by,
            SortBy::VelocityMultiplier
        );

        // Click row to open Focused Video Detail Studio, then return losslessly to Compact Table
        window.click("table-row-vid_s53_row_03", cx);
        window.render_frame(cx);
        assert!(workspace.read(cx).is_inspector_open());
        assert_eq!(
            cx.global::<GlobalStore>()
                .read(cx)
                .selected_video
                .as_ref()
                .map(|v| v.video_id.as_str()),
            Some("vid_s53_row_03")
        );
        window.click("btn-detail-back", cx);
        window.render_frame(cx);
        assert!(!workspace.read(cx).is_inspector_open());

        // Check 2 videos for Topic Compare & toggle Bookmark without entering VideoDetail or clobbering selected_video
        window.click("table-cmp-vid_s53_row_01", cx);
        window.click("table-cmp-vid_s53_row_02", cx);
        window.click("table-bm-vid_s53_row_01", cx);
        window.render_frame(cx);

        assert!(!workspace.read(cx).is_inspector_open());
        assert!(window.find("compare-action-bar").visible());
        let store = cx.global::<GlobalStore>().read(cx);
        assert_eq!(store.compare_selected_ids.len(), 2);
        assert_eq!(store.saved_bookmarks_count(), 1);
        assert_eq!(
            store.selected_video.as_ref().map(|v| v.video_id.as_str()),
            Some("vid_s53_row_03"),
            "compare/bookmark clicks inside table row must stop propagation and preserve active selection"
        );
    });
    assert!(step_table_1.is_ok());

    // Wait for backgroundBoundedImageCache decoding of table micro-thumbnails and assert zero global leak
    cx.run_until_parked();
    let step_table_cache_and_bilingual = cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let grid_entity = workspace.read(cx).radar_grid_view().clone();
        let cache_entity = grid_entity.read(cx).thumb_cache().clone();
        assert!(
            cache_entity.read(cx).loaded_image_count() > 0,
            "Compact Table micro-thumbnails must decode through RadarGridView's BoundedImageCache"
        );
        for p in &thumb_paths {
            assert!(
                !ImageSource::from(p.clone()).is_asset_cached(cx),
                "micro-thumbnail {} leaked into unbounded global App::loading_assets!",
                p.display()
            );
        }

        // Hot-switch across all 5 locales on both Compact Table and Grid views without panic
        for loc in [Locale::ZhCn, Locale::ZhTw, Locale::Ja, Locale::Ko] {
            GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(loc, cx));
            window.render_frame(cx);
            assert_eq!(cx.global::<GlobalStore>().read(cx).locale, loc);
            assert!(window.find("radar-scope-bar").visible());
            assert!(window.find("radar-table-header").visible());
        }

        window.click("btn-view-grid", cx);
        window.render_frame(cx);
        assert!(window.find("outlier-card-vid_s53_row_00").visible());

        window.click("btn-view-table", cx);
        window.render_frame(cx);
        assert!(window.find("table-row-vid_s53_row_00").visible());

        GlobalStore::get(cx).update(cx, |store, cx| store.set_locale(Locale::En, cx));
        window.render_frame(cx);
        assert_eq!(cx.global::<GlobalStore>().read(cx).locale, Locale::En);
    });
    assert!(step_table_cache_and_bilingual.is_ok());

    // 4. 1120x640 Minimum Window Width Layout Fit Verification (both left sidebar & right inspector open)
    let (_narrow_tmp, _narrow_paths, narrow_win, _narrow_ws) =
        mount_isolated_workspace_with_size(cx, size(px(1120.0), px(640.0)));
    let narrow_check = cx.update_window(narrow_win.into(), |_, window, cx| {
        let pack_id: gpui::SharedString = PACK_TECH_AI.into();
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.seed_test_outliers(&seeded_twenty[..6], cx);
            store.select_niche_pack(&pack_id, cx);
            store.set_radar_view_mode(RadarViewMode::CompactTable, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        let pane_bounds = window.find("center-radar-pane").bounds();
        let scope_bar_bounds = window.find("radar-scope-bar").bounds();
        let scan_btn_bounds = window.find("btn-scout-active-pack").bounds();
        let row_bounds = window.find("table-row-vid_s53_row_00").bounds();

        assert!(
            scan_btn_bounds.right() <= pane_bounds.right() + px(1.5),
            "1120px min-width: scope bar scan button ({scan_btn_bounds:?}) must not overflow center pane ({pane_bounds:?})"
        );
        assert!(
            scope_bar_bounds.size.width <= pane_bounds.size.width + px(1.5),
            "1120px min-width: scope bar must fit inside center pane"
        );
        assert!(
            row_bounds.right() <= pane_bounds.right() + px(1.5),
            "1120px min-width: compact table row ({row_bounds:?}) must fit inside 464px center pane ({pane_bounds:?}) without horizontal overflow"
        );
    });
    assert!(narrow_check.is_ok());
}
