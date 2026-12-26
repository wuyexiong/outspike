use crate::sample_outlier;
use outspike_core::{
    i18n::Locale,
    models::{ContentStyle, FilterSpec, RadarMode, SortBy, UNLIMITED_MAX_SUBS},
    niche_presets::{
        CURATED_PACK_ICONS, DEFAULT_PINNED_BUILTIN_PACKS, builtin_niche_packs,
        contains_forbidden_emoji, fresh_breakout_queries_for_pack, is_default_pinned_builtin_pack,
        starter_niche_templates,
    },
    scoring::apply_local_filters,
};
use std::sync::Arc;

#[test]
fn dual_mode_filters_vph_sorting_and_curated_ai_cs_app_startup_presets() {
    assert!(SortBy::ALL.contains(&SortBy::ViewsPerHour));
    assert!(SortBy::ALL.contains(&SortBy::TotalViews));
    for sort in SortBy::ALL {
        let en = sort.label(Locale::En);
        let zh = sort.label(Locale::ZhCn);
        assert!(!en.is_empty() && !zh.is_empty() && en != zh);
        assert!(!contains_forbidden_emoji(en));
        assert!(!contains_forbidden_emoji(zh));
    }

    let mut v_fresh_big = (*sample_outlier(
        "v_fresh_big",
        "ch_big",
        60_000,
        240_000,
        2.2,
        0.25,
        ContentStyle::Teardown,
    ))
    .clone();
    v_fresh_big.age_hours = 4.0;
    v_fresh_big.age_days = 0.17;
    v_fresh_big.views_per_hour = 15_000;
    v_fresh_big.views_per_day = 360_000;

    let mut v_fresh_mid = (*sample_outlier(
        "v_fresh_mid",
        "ch_mid",
        40_000,
        85_000,
        1.2,
        0.47,
        ContentStyle::Teardown,
    ))
    .clone();
    v_fresh_mid.age_hours = 10.0;
    v_fresh_mid.age_days = 0.42;
    v_fresh_mid.views_per_hour = 4_000;
    v_fresh_mid.views_per_day = 96_000;

    let mut v_outlier_small = (*sample_outlier(
        "v_outlier_small",
        "ch_small",
        420_000,
        9_000,
        55.0,
        46.6,
        ContentStyle::Teardown,
    ))
    .clone();
    v_outlier_small.age_hours = 600.0;
    v_outlier_small.age_days = 25.0;
    v_outlier_small.views_per_hour = 700;
    v_outlier_small.views_per_day = 16_800;

    let pool = vec![
        Arc::new(v_fresh_big),
        Arc::new(v_fresh_mid),
        Arc::new(v_outlier_small),
    ];

    let outlier_hits = apply_local_filters(&pool, &RadarMode::Outlier.default_filter_spec());
    assert_eq!(outlier_hits.len(), 1);
    assert_eq!(outlier_hits[0].video_id, "v_outlier_small");

    let fresh_hits = apply_local_filters(&pool, &RadarMode::FreshBreakout.default_filter_spec());
    assert_eq!(fresh_hits.len(), 2);
    assert_eq!(fresh_hits[0].video_id, "v_fresh_big");
    assert_eq!(fresh_hits[1].video_id, "v_fresh_mid");

    let open_24h = FilterSpec {
        max_subs: UNLIMITED_MAX_SUBS,
        min_views: 5_000,
        min_multiplier: 0.0,
        min_views_to_subs: 0.0,
        max_age_days: 1,
        sort_by: SortBy::ViewsPerHour,
        ..FilterSpec::default()
    };
    let vph_sorted = apply_local_filters(&pool, &open_24h);
    assert_eq!(vph_sorted.len(), 2);
    assert_eq!(vph_sorted[0].video_id, "v_fresh_big");
    assert_eq!(vph_sorted[1].video_id, "v_fresh_mid");

    let cap_100k = FilterSpec {
        max_subs: 100_000,
        min_views: 5_000,
        min_multiplier: 0.0,
        min_views_to_subs: 0.0,
        max_age_days: 30,
        sort_by: SortBy::TotalViews,
        ..FilterSpec::default()
    };
    let total_sorted = apply_local_filters(&pool, &cap_100k);
    assert_eq!(total_sorted.len(), 2);
    assert_eq!(total_sorted[0].video_id, "v_outlier_small");
    assert_eq!(total_sorted[1].video_id, "v_fresh_mid");

    let builtins = builtin_niche_packs();
    let pinned_builtin_ids: Vec<&str> = builtins
        .iter()
        .filter(|p| p.is_pinned)
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(pinned_builtin_ids.as_slice(), DEFAULT_PINNED_BUILTIN_PACKS);
    for pack in &builtins {
        assert_eq!(pack.is_pinned, is_default_pinned_builtin_pack(&pack.id));
        let fresh_qs = fresh_breakout_queries_for_pack(&pack.id);
        assert!(
            fresh_qs.is_some_and(|qs| !qs.is_empty()),
            "missing Fresh Breakout queries for built-in pack {}",
            pack.id
        );
        if let Some(qs) = fresh_qs {
            for q in qs {
                assert_ne!(q.trim(), "");
                assert!(!contains_forbidden_emoji(q));
            }
        }
    }

    let templates = starter_niche_templates();
    assert_eq!(templates.len(), 8);
    for tpl in &templates {
        assert!(
            CURATED_PACK_ICONS.contains(&tpl.icon.as_str()),
            "starter template {} icon `{}` must be registered in CURATED_PACK_ICONS",
            tpl.id,
            tpl.icon
        );
        for loc in Locale::ALL {
            let localized = tpl.display_name(loc);
            assert_ne!(localized, "");
            assert!(!contains_forbidden_emoji(localized));
        }
        assert!(!contains_forbidden_emoji(&tpl.name_en));
        assert!(!contains_forbidden_emoji(&tpl.name_zh));
        assert_eq!(tpl.queries.len(), 5);
        assert_eq!(tpl.fresh_queries.len(), 5);
        for q in tpl.queries.iter().chain(tpl.fresh_queries.iter()) {
            assert!(!contains_forbidden_emoji(q));
        }
    }
}
