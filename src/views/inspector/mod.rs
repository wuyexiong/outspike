mod film_strip;
mod legibility_stage;
mod render_shell;
mod retention_cards;
mod tab_comments;
mod tab_math;
mod tab_prompt;
mod tab_script;

pub use film_strip::{FILM_STRIP_BIN_COUNT, FilmStudyBin, build_film_study_strip_bins};
pub use tab_math::{UploadBarDatum, build_upload_chart_bars};
pub use tab_script::{filter_transcript_segments, format_raw_transcript};

use crate::dialogs::open_swipe_atom_dialog;
use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{
    CommentsLoadState, ForensicsLoadState, GlobalStore, StoreEvent, TranscriptLoadState,
};
use gpui_kit::component::{
    IndexPath, WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    select::{SelectEvent, SelectState},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, Pixels, ScrollHandle, SharedString,
    Subscription, Window, point, px,
};
use outspike_core::{
    briefing::suggest_title_formula_template,
    i18n::Locale,
    models::{
        PLATFORM_YOUTUBE, PromptTemplateKind, StudyWorkflowStatus, SwipeAtom, SwipeAtomKind,
        TranscriptSegment, VideoOutlier,
    },
    prompt_builder::TranscriptBudget,
    scoring::format_compact_views,
};
use std::path::PathBuf;
use tab_prompt::{PromptSyncSignature, TemplateSelectOption, build_prompt_template_options};

/// Active forensic tab inside the right-hand `Teardown Inspector` workbench.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InspectorTab {
    #[default]
    Math,
    HotComments,
    Script,
    Prompt,
}

impl InspectorTab {
    pub const fn index(self) -> usize {
        match self {
            Self::Math => 0,
            Self::HotComments => 1,
            Self::Script => 2,
            Self::Prompt => 3,
        }
    }

    pub const fn from_index(ix: usize) -> Self {
        match ix {
            1 => Self::HotComments,
            2 => Self::Script,
            3 => Self::Prompt,
            _ => Self::Math,
        }
    }
}

/// Milestone 3 Right-Pane Forensic `Teardown Inspector` Workbench.
pub struct InspectorView {
    scroll_handle: ScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    storyboard_cache: Entity<BoundedImageCache>,
    measured_width: Option<Pixels>,
    active_tab: InspectorTab,
    feed_180px_mode: bool,
    prompt_kind: PromptTemplateKind,
    transcript_budget: TranscriptBudget,
    study_note_input: Entity<InputState>,
    study_note_video_id: Option<String>,
    transcript_filter_input: Entity<InputState>,
    prompt_template_select: Entity<SelectState<Vec<TemplateSelectOption>>>,
    target_niche_input: Entity<InputState>,
    prompt_preview_state: Entity<TextareaState>,
    last_prompt_sig: Option<PromptSyncSignature>,
    // Step 3.2: Progressive Film-Study Strip & Storyboard Hover State
    strip_active_bin: Option<usize>,
    strip_pinned_bin: Option<usize>,
    strip_preview_video_id: Option<String>,
    strip_preview_frame_key: Option<(u32, u32)>,
    strip_preview_frame_path: Option<PathBuf>,
    strip_preview_loading: bool,
    strip_preview_error: Option<SharedString>,
    storyboard_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl InspectorView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_locale = store_entity.read(cx).locale;
        let thumb_cache = BoundedImageCache::new(BoundedImageCacheConfig::inspector_preview(), cx);
        let storyboard_cache =
            BoundedImageCache::new(BoundedImageCacheConfig::storyboard_frames(), cx);

        let study_note_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::study_note_placeholder(initial_locale))
                .clean_on_escape()
        });

        let transcript_filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::transcript_filter_placeholder(initial_locale))
                .clean_on_escape()
        });

        let prompt_template_select = cx.new(|cx| {
            SelectState::new(
                build_prompt_template_options(initial_locale),
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });

        let target_niche_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(initial_locale.strings().prompt_target_niche_placeholder)
                .clean_on_escape()
        });

        let prompt_preview_state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(8, 2_000));

        let mut subscriptions = Vec::with_capacity(5);

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
                StoreEvent::VideoSelected(_) => {
                    this.scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    this.reset_film_study_strip(window, cx);
                    this.sync_study_note_input(true, window, cx);
                    this.sync_prompt_preview(window, cx);
                    if this.active_tab == InspectorTab::HotComments {
                        Self::maybe_auto_fetch_comments_async(cx);
                    }
                    cx.notify();
                }
                StoreEvent::CachesCleared => {
                    this.thumb_cache
                        .update(cx, |cache, cx| cache.clear(window, cx));
                    this.reset_film_study_strip(window, cx);
                    cx.notify();
                }
                StoreEvent::StudyNoteUpdated { .. } => {
                    this.sync_study_note_input(false, window, cx);
                    this.sync_prompt_preview(window, cx);
                    cx.notify();
                }
                StoreEvent::MaterialsLoaded { .. } => {
                    this.sync_prompt_preview(window, cx);
                    if this.active_tab == InspectorTab::Script {
                        Self::maybe_auto_fetch_forensics_async(cx);
                    }
                    cx.notify();
                }
                StoreEvent::ForensicsLoaded { .. }
                | StoreEvent::OutliersUpdated
                | StoreEvent::QuotaUpdated(_)
                | StoreEvent::ThemeChanged(_)
                | StoreEvent::SettingsUpdated => {
                    this.sync_prompt_preview(window, cx);
                    cx.notify();
                }
                StoreEvent::LocaleChanged(locale) => {
                    this.refresh_localized_controls(*locale, window, cx);
                    this.sync_prompt_preview(window, cx);
                    cx.notify();
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &study_note_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.commit_study_note(None, true, cx);
                }
                InputEvent::Blur => {
                    this.commit_study_note(None, false, cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &transcript_filter_input,
            window,
            |_this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &prompt_template_select,
            window,
            |this, _state, event: &SelectEvent<Vec<TemplateSelectOption>>, window, cx| {
                if let SelectEvent::Confirm(Some(kind)) = event {
                    this.prompt_kind = *kind;
                    this.sync_prompt_preview(window, cx);
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &target_niche_input,
            window,
            |this, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.sync_prompt_preview(window, cx);
                    cx.notify();
                }
            },
        ));

        let mut view = Self {
            scroll_handle: ScrollHandle::new(),
            thumb_cache,
            storyboard_cache,
            measured_width: None,
            active_tab: InspectorTab::Math,
            feed_180px_mode: false,
            prompt_kind: PromptTemplateKind::FullForensicTeardown,
            transcript_budget: TranscriptBudget::Full,
            study_note_input,
            study_note_video_id: None,
            transcript_filter_input,
            prompt_template_select,
            target_niche_input,
            prompt_preview_state,
            last_prompt_sig: None,
            strip_active_bin: None,
            strip_pinned_bin: None,
            strip_preview_video_id: None,
            strip_preview_frame_key: None,
            strip_preview_frame_path: None,
            strip_preview_loading: false,
            strip_preview_error: None,
            storyboard_generation: 0,
            _subscriptions: subscriptions,
        };
        view.sync_study_note_input(true, window, cx);
        view.sync_prompt_preview(window, cx);
        view
    }

    pub const fn study_note_input_state(&self) -> &Entity<InputState> {
        &self.study_note_input
    }

    pub const fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll_handle
    }

    pub const fn thumb_cache(&self) -> &Entity<BoundedImageCache> {
        &self.thumb_cache
    }

    pub const fn storyboard_cache(&self) -> &Entity<BoundedImageCache> {
        &self.storyboard_cache
    }

    pub const fn transcript_filter_state(&self) -> &Entity<InputState> {
        &self.transcript_filter_input
    }

    pub const fn active_tab(&self) -> InspectorTab {
        self.active_tab
    }

    pub const fn is_feed_180px_mode(&self) -> bool {
        self.feed_180px_mode
    }

    pub fn commit_study_note(
        &mut self,
        status_override: Option<StudyWorkflowStatus>,
        notify_toast: bool,
        cx: &mut Context<Self>,
    ) {
        let note_text = self.study_note_input.read(cx).value().to_string();
        let (selected, current_status) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let sel = store.selected_video.clone();
            let st = sel.as_ref().map_or(StudyWorkflowStatus::ToStudy, |v| {
                store.workflow_status_for(&v.video_id)
            });
            (sel, st)
        };
        let Some(video) = selected else {
            return;
        };
        let next_status = status_override.unwrap_or(current_status);
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.save_study_note(&video, next_status, &note_text, notify_toast, cx);
        });
    }

    fn sync_study_note_input(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (next_vid, persisted_note) = {
            let store = cx.global::<GlobalStore>().read(cx);
            match &store.selected_video {
                Some(v) => (
                    Some(v.video_id.clone()),
                    store
                        .study_note_for(&v.video_id)
                        .map_or_else(String::new, |n| n.takeaway_note.clone()),
                ),
                None => (None, String::new()),
            }
        };

        let switched_video = self.study_note_video_id != next_vid;
        let is_focused = self.study_note_input.focus_handle(cx).is_focused(window);
        if !force && !switched_video && is_focused {
            return;
        }
        self.study_note_video_id = next_vid;
        let current_val = self.study_note_input.read(cx).value();
        if current_val.as_ref() != persisted_note.as_str() {
            self.study_note_input.update(cx, |s, cx| {
                s.set_value(SharedString::from(persisted_note), window, cx);
            });
        }
    }

    pub(super) fn jump_to_script_timestamp(
        &mut self,
        ts_label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val: SharedString = ts_label.to_owned().into();
        self.transcript_filter_input.update(cx, |s, cx| {
            s.set_value(val, window, cx);
        });
        self.switch_tab(InspectorTab::Script, window, cx);
    }

    /// When the unified inspector scroll container has scrolled upward past the top thumbnail
    /// legibility stage, returns the exact scroll offset (`-stage_height`) where the 4-tab bar
    /// docks flush beneath the 40px header.
    pub fn pinned_tab_scroll_y(&self) -> Option<Pixels> {
        let container_top = self.scroll_handle.bounds().top();
        let threshold = if let Some(tabs_bounds) = self.scroll_handle.bounds_for_item(1) {
            tabs_bounds.top() - container_top
        } else {
            self.scroll_handle.bounds_for_item(0)?.size.height
        };
        if threshold > px(1.0) && -self.scroll_handle.offset().y >= threshold - px(0.5) {
            Some(-threshold)
        } else {
            None
        }
    }

    pub fn is_tab_bar_pinned(&self) -> bool {
        self.pinned_tab_scroll_y().is_some()
    }

    pub fn set_thumb_180px_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.feed_180px_mode == enabled {
            return;
        }
        self.feed_180px_mode = enabled;
        cx.notify();
    }

    pub fn switch_tab(
        &mut self,
        next_tab: InspectorTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != next_tab {
            let docked_y = self.pinned_tab_scroll_y();
            self.active_tab = next_tab;
            if let Some(pinned_y) = docked_y {
                self.scroll_handle.set_offset(point(px(0.0), pinned_y));
            }
        }
        if next_tab == InspectorTab::HotComments {
            Self::maybe_auto_fetch_comments_async(cx);
        }
        if next_tab == InspectorTab::Script {
            Self::maybe_auto_fetch_forensics_async(cx);
        }
        if next_tab == InspectorTab::Prompt {
            self.sync_prompt_preview(window, cx);
        }
        cx.notify();
    }

    fn maybe_auto_fetch_comments_async(cx: &mut Context<Self>) {
        let should_fetch = {
            let store = cx.global::<GlobalStore>().read(cx);
            store.selected_video.is_some()
                && store.has_api_key
                && store.is_auto_network_fetch_enabled()
                && matches!(store.comments_state, CommentsLoadState::NotLoaded)
        };
        if !should_fetch {
            return;
        }
        // Defer out of any active StoreEvent notification frame to avoid Entity re-entrancy.
        cx.spawn(async move |_this, cx| {
            cx.update(|cx| {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.fetch_hot_comments_for_selected(false, cx);
                });
            });
        })
        .detach();
    }

    /// Lazily backfills `video_forensics_ext` (`Most Replayed` + Storyboard) once when the user opens
    /// the `Script` tab on a video that already had a cached transcript from an earlier session.
    fn maybe_auto_fetch_forensics_async(cx: &mut Context<Self>) {
        let should_fetch = {
            let store = cx.global::<GlobalStore>().read(cx);
            store.selected_video.is_some()
                && store.is_auto_network_fetch_enabled()
                && matches!(store.forensics_state, ForensicsLoadState::NotLoaded)
                && matches!(
                    store.transcript_state,
                    TranscriptLoadState::Loaded { .. } | TranscriptLoadState::Unavailable { .. }
                )
        };
        if !should_fetch {
            return;
        }
        cx.spawn(async move |_this, cx| {
            cx.update(|cx| {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.fetch_forensics_for_selected(false, cx);
                });
            });
        })
        .detach();
    }

    pub(super) fn build_swipe_atom_prefill(
        video: &VideoOutlier,
        kind: SwipeAtomKind,
        title_or_template: String,
        content_body: String,
        takeaway_note: String,
        start_sec: Option<f64>,
        end_sec: Option<f64>,
    ) -> SwipeAtom {
        let source_channel = if !video.channel_handle.trim().is_empty() {
            Some(video.channel_handle.clone())
        } else if !video.channel_title.trim().is_empty() {
            Some(video.channel_title.clone())
        } else {
            None
        };
        let niche_pack_id = (!video.pack_id.trim().is_empty()).then(|| video.pack_id.clone());
        let mut tags = Vec::new();
        if !video.lane_label.trim().is_empty() {
            tags.push(video.lane_label.clone());
        }
        tags.push(kind.as_code().to_owned());

        SwipeAtom {
            id: String::new(),
            platform: PLATFORM_YOUTUBE.to_owned(),
            atom_kind: kind,
            source_video_id: Some(video.video_id.clone()),
            source_channel,
            niche_pack_id,
            start_sec,
            end_sec,
            title_or_template,
            content_body,
            takeaway_note,
            tags,
            outlier_multiplier: Some(video.outlier_multiplier),
            created_at_unix: 0,
        }
    }

    pub(super) fn open_clip_dialog_from_selected(
        kind: SwipeAtomKind,
        window: &mut Window,
        cx: &mut App,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let prefill = {
            let store = cx.global::<GlobalStore>().read(cx);
            let Some(video) = store.selected_video.as_ref() else {
                return;
            };
            let existing_note = store
                .study_note_for(&video.video_id)
                .map_or_default(|n| n.takeaway_note.clone());
            let transcript: &[TranscriptSegment] = store
                .active_materials
                .as_ref()
                .filter(|m| m.video_id == video.video_id)
                .map_or(&[], |m| m.transcript.as_slice());

            match kind {
                SwipeAtomKind::Hook => {
                    let hook_body: String = transcript
                        .iter()
                        .filter(|s| s.is_golden_hook)
                        .map(|s| format!("[{}] {}", s.timestamp_label(), s.text.trim()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    Self::build_swipe_atom_prefill(
                        video,
                        SwipeAtomKind::Hook,
                        format!("Opening Hook: {}", video.title),
                        hook_body,
                        existing_note,
                        Some(0.0),
                        Some(45.0),
                    )
                }
                SwipeAtomKind::TitleFormula => {
                    let formula = suggest_title_formula_template(&video.title);
                    Self::build_swipe_atom_prefill(
                        video,
                        SwipeAtomKind::TitleFormula,
                        formula,
                        format!(
                            "Original: {} ({:.1}x outlier · {} views)",
                            video.title,
                            video.outlier_multiplier,
                            format_compact_views(video.views)
                        ),
                        existing_note,
                        None,
                        None,
                    )
                }
                SwipeAtomKind::ThumbnailFrame => Self::build_swipe_atom_prefill(
                    video,
                    SwipeAtomKind::ThumbnailFrame,
                    format!("Cover Frame: {}", video.title),
                    format!(
                        "180px legibility study · {:.1}x outlier · {} views",
                        video.outlier_multiplier,
                        format_compact_views(video.views)
                    ),
                    existing_note,
                    None,
                    None,
                ),
                SwipeAtomKind::PeakClip => {
                    let top_peak = store
                        .active_forensics
                        .as_ref()
                        .filter(|f| f.video_id == video.video_id)
                        .and_then(|f| f.heatmap.as_ref())
                        .and_then(|h| h.peak_windows.first());
                    if let Some(peak) = top_peak {
                        let body = peak.transcript_excerpt.clone().unwrap_or_else(|| {
                            format!(
                                "Most Replayed Peak #{} [{}] ({}%)",
                                peak.rank,
                                peak.time_range_label(),
                                peak.intensity_pct()
                            )
                        });
                        Self::build_swipe_atom_prefill(
                            video,
                            SwipeAtomKind::PeakClip,
                            format!("Peak [{}]: {}", peak.time_range_label(), video.title),
                            body,
                            existing_note,
                            Some(peak.start_sec),
                            Some(peak.end_sec),
                        )
                    } else {
                        Self::build_swipe_atom_prefill(
                            video,
                            SwipeAtomKind::PeakClip,
                            format!("Key Clip: {}", video.title),
                            String::new(),
                            existing_note,
                            None,
                            None,
                        )
                    }
                }
            }
        };
        let _ = open_swipe_atom_dialog(prefill, false, window, cx);
    }

    const fn study_note_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "One-line takeaway (e.g. steal the 02:15 twist)...",
            "一句话复盘（如：学它 02:15 的证据反转结构）...",
        )
    }

    const fn transcript_filter_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "Filter transcript keywords or [MM:SS]...",
            "过滤逐字稿关键词或 [MM:SS] 时间戳...",
        )
    }

    fn refresh_localized_controls(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.study_note_input.update(cx, |state, cx| {
            state.set_placeholder(Self::study_note_placeholder(locale), window, cx);
        });
        self.transcript_filter_input.update(cx, |state, cx| {
            state.set_placeholder(Self::transcript_filter_placeholder(locale), window, cx);
        });
        self.target_niche_input.update(cx, |state, cx| {
            state.set_placeholder(locale.strings().prompt_target_niche_placeholder, window, cx);
        });
        let current_kind = self.prompt_kind;
        self.prompt_template_select.update(cx, |state, cx| {
            state.set_items(build_prompt_template_options(locale), window, cx);
            state.set_selected_value(&current_kind, window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::tab_comments::escape_markdown_literal;
    use super::{
        InspectorTab, build_upload_chart_bars, filter_transcript_segments, format_raw_transcript,
    };
    use outspike_core::{
        i18n::Locale,
        models::{ChannelRecentUpload, ContentStyle, SourceMode, TranscriptSegment, VideoOutlier},
    };

    fn make_outlier_with_uploads(uploads: Vec<ChannelRecentUpload>) -> VideoOutlier {
        VideoOutlier {
            video_id: "vid_spike".to_owned(),
            url: "https://www.youtube.com/watch?v=vid_spike".to_owned(),
            title: "Adobe Charged Him to Cancel".to_owned(),
            description: "FTC complaint breakdown".to_owned(),
            channel_id: "UC_pete".to_owned(),
            channel_title: "Rough Cut Pete".to_owned(),
            channel_handle: "@roughcutpete".to_owned(),
            channel_url: "https://www.youtube.com/@roughcutpete".to_owned(),
            published_at: "2026-11-20".to_owned(),
            age_days: 28.0,
            age_hours: 672.0,
            duration_sec: 969,
            duration_fmt: "16:09".to_owned(),
            views: 1_890_000,
            likes: 77_400,
            comments: 3_100,
            views_per_day: 67_500,
            views_per_hour: 2_813,
            thumbnail_url: "https://i.ytimg.com/vi/vid_spike/hqdefault.jpg".to_owned(),
            local_thumb_path: None,
            pack_id: "biz_finance".to_owned(),
            lane_label: "Biz & Forensics".to_owned(),
            matched_query: "the hidden business model of".to_owned(),
            source_mode: SourceMode::Search,
            content_style: ContentStyle::Teardown,
            subs: 10_500,
            channel_video_count: 32,
            median_views: 7_660,
            recent_longform_count: 15,
            outlier_multiplier: 246.7,
            velocity_multiplier: 246.7,
            views_to_subs: 180.0,
            is_consistent_winner: false,
            effective_outlier_score: 246.7,
            teardown_priority_score: 290.0,
            recent_uploads: uploads,
            is_bookmarked: false,
        }
    }

    #[test]
    fn upload_chart_bars_orders_chronologically_and_highlights_target_outlier() {
        // Fallback when recent_uploads is empty
        let fallback_outlier = make_outlier_with_uploads(Vec::new());
        let two_bars = build_upload_chart_bars(&fallback_outlier, Locale::En);
        assert_eq!(two_bars.len(), 2);
        assert!(!two_bars[0].is_target_outlier);
        assert!(two_bars[1].is_target_outlier);

        // 15 uploads without target video -> target injected and capped at 15 bars
        let mut fifteen: Vec<ChannelRecentUpload> = (1..=15)
            .map(|i| ChannelRecentUpload {
                video_id: format!("vid_base_{i}"),
                title: format!("Baseline Upload {i}"),
                views: 6_000 + (i as u64 * 100),
                duration_sec: 640,
                published_at: format!("2026-11-{i:02}"),
            })
            .collect();
        fifteen.reverse(); // Simulate playlistItems newest-first order

        let outlier = make_outlier_with_uploads(fifteen);
        let bars = build_upload_chart_bars(&outlier, Locale::En);
        assert_eq!(bars.len(), 15);
        assert_eq!(bars[0].slot_label.as_ref(), "#1");
        assert_eq!(bars[14].slot_label.as_ref(), "#15");
        assert_eq!(bars.iter().filter(|b| b.is_target_outlier).count(), 1);
        assert!(bars[14].is_target_outlier);
        assert!((bars[14].views - 1_890_000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn transcript_filter_and_raw_export_isolate_golden_hook_cleanly() {
        let segs = vec![
            TranscriptSegment::new(0.0, 7.0, "When Mark clicked Cancel Plan on Creative Cloud."),
            TranscriptSegment::new(14.0, 9.0, "A red popup demanded $294.80 termination fee."),
            TranscriptSegment::new(68.0, 10.0, "Open page 41 of the FTC complaint filing."),
        ];

        let (hook_all, full_all) = filter_transcript_segments(&segs, "");
        assert_eq!(hook_all.len(), 2);
        assert_eq!(full_all.len(), 3);

        let (hook_ftc, full_ftc) = filter_transcript_segments(&segs, "FTC");
        assert_eq!(hook_ftc.len(), 0);
        assert_eq!(full_ftc.len(), 1);
        assert_eq!(full_ftc[0].timestamp_label(), "01:08");

        // Timestamp filter matches a +-15s neighborhood even when caption starts 3s later
        let (hook_ts, full_ts) = filter_transcript_segments(&segs, "01:05");
        assert_eq!(hook_ts.len(), 0);
        assert_eq!(full_ts.len(), 1);
        assert_eq!(full_ts[0].timestamp_label(), "01:08");

        let raw = format_raw_transcript(&segs);
        assert!(raw.contains("[00:00] When Mark clicked Cancel Plan"));
        assert!(raw.contains("[01:08] Open page 41 of the FTC complaint filing."));

        let escaped = escape_markdown_literal("Great *hook* at <02:14> #1!");
        assert!(escaped.contains("\\*hook\\*"));
        assert!(escaped.contains("\\<02:14\\>"));

        assert_eq!(
            InspectorTab::from_index(InspectorTab::Prompt.index()),
            InspectorTab::Prompt
        );
    }

    #[test]
    fn film_study_strip_bins_align_heatmap_chapters_and_comment_hotspots() {
        use super::{FILM_STRIP_BIN_COUNT, build_film_study_strip_bins};
        use outspike_core::forensics::{
            CommentInsights, CommentQuote, CommentTimeAnchor, VideoChapter,
        };
        use outspike_core::retention::{HeatmapBucket, HeatmapCurve, HeatmapSource};

        let curve = HeatmapCurve {
            source: HeatmapSource::MacroMarkersListEntity,
            buckets: vec![
                HeatmapBucket {
                    start_sec: 0.0,
                    duration_sec: 150.0,
                    intensity: 0.35,
                },
                HeatmapBucket {
                    start_sec: 150.0,
                    duration_sec: 150.0,
                    intensity: 0.94,
                },
                HeatmapBucket {
                    start_sec: 300.0,
                    duration_sec: 300.0,
                    intensity: 0.40,
                },
            ],
            peak_windows: Vec::new(),
        };
        let chapters = vec![
            VideoChapter {
                start_sec: 0,
                end_sec: Some(180),
                title: "Opening Hook".to_owned(),
            },
            VideoChapter {
                start_sec: 180,
                end_sec: Some(600),
                title: "Pricing Reveal".to_owned(),
            },
        ];
        let insights = CommentInsights {
            timestamp_anchors: vec![CommentTimeAnchor {
                bucket_start_sec: 210,
                anchor_sec: 210,
                mention_count: 5,
                total_likes: 320,
                sample_quotes: vec![CommentQuote {
                    comment_id: "c_quote_1".to_owned(),
                    author: "indie_kai".to_owned(),
                    like_count: 180,
                    reply_count: 4,
                    excerpt: "03:30 chart explains everything!".to_owned(),
                }],
            }],
            demand_signals: Vec::new(),
        };

        let bins = build_film_study_strip_bins(600, Some(&curve), &chapters, &insights);
        assert_eq!(bins.len(), FILM_STRIP_BIN_COUNT);
        assert!(bins[0].is_chapter_start);
        assert_eq!(bins[0].chapter_title.as_deref(), Some("Opening Hook"));
        // 180s / 600s = 30% -> bin 12
        assert!(bins[12].is_chapter_start);
        assert_eq!(bins[12].chapter_title.as_deref(), Some("Pricing Reveal"));
        // Peak intensity bucket covers 150..300s (bins 10..20)
        assert!(bins[14].intensity >= 0.93);
        // Comment anchor at 210s -> 35% -> bin 14
        assert_eq!(bins[14].comment_mentions, 5);
        assert_eq!(bins[14].comment_likes, 320);
        assert_eq!(bins[14].comment_author.as_deref(), Some("indie_kai"));
    }
}
