mod blueprint_panel;
mod description_refs;
mod film_strip;
mod legibility_stage;
mod render_shell;
mod retention_cards;
mod study_note_panel;
mod tab_comments;
mod tab_math;
mod tab_prompt;
mod tab_script;
#[cfg(test)]
mod tests;

pub use blueprint_panel::youtube_url_at_seconds;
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
    i18n::{Locale, tr::inspector},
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

/// Full-width Focused Video Detail Studio (`V1` Hero Stage + 4 Wide Tabs).
pub type VideoDetailView = InspectorView;

pub(super) struct CachedScriptForensics {
    pub(super) key: (String, u64, Option<i64>),
    pub(super) chapters: std::sync::Arc<[outspike_core::forensics::VideoChapter]>,
    pub(super) comment_insights: std::sync::Arc<outspike_core::forensics::CommentInsights>,
    pub(super) film_strip_bins: std::sync::Arc<[FilmStudyBin]>,
}

pub(super) const TRANSCRIPT_INITIAL_WINDOW: usize = 160;
pub(super) const TRANSCRIPT_WINDOW_STEP: usize = 240;

/// Focused Video Detail Studio & Forensic Teardown Workbench.
pub struct InspectorView {
    scroll_handle: ScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    storyboard_cache: Entity<BoundedImageCache>,
    active_tab: InspectorTab,
    displayed_video_id: Option<String>,
    feed_180px_mode: bool,
    prompt_kind: PromptTemplateKind,
    transcript_budget: TranscriptBudget,
    study_note_textarea: Entity<TextareaState>,
    study_note_video_id: Option<String>,
    study_note_video_target: Option<std::sync::Arc<VideoOutlier>>,
    tag_input: Entity<InputState>,
    clipped_drawer_open: bool,
    raw_description_open: bool,
    pub(super) transcript_visible_limit: usize,
    transcript_filter_input: Entity<InputState>,
    prompt_template_select: Entity<SelectState<Vec<TemplateSelectOption>>>,
    target_niche_input: Entity<InputState>,
    prompt_preview_state: Entity<TextareaState>,
    last_prompt_sig: Option<PromptSyncSignature>,
    cached_script_forensics: Option<CachedScriptForensics>,
    known_cropped_frames: std::collections::HashSet<PathBuf>,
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

        let study_note_textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .placeholder(Self::study_note_placeholder(initial_locale))
        });

        let tag_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(inspector::tag_input_placeholder(initial_locale))
                .clean_on_escape()
        });

        let transcript_filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::transcript_filter_placeholder(initial_locale))
                .clean_on_escape()
        });

        let prompt_template_select = cx.new(|cx| {
            SelectState::new(
                build_prompt_template_options(),
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });

        let target_niche_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(inspector::prompt_target_niche_placeholder(initial_locale))
                .clean_on_escape()
        });

        let prompt_preview_state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(8, 2_000));

        let mut subscriptions = Vec::with_capacity(6);

        subscriptions.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, store_ent, event: &StoreEvent, window, cx| {
                let detail_open = store_ent.read(cx).is_video_detail_open();
                match event {
                    StoreEvent::VideoSelected(_) => {
                        this.cached_script_forensics = None;
                        if detail_open {
                            this.reconcile_selected_video(window, cx);
                            this.sync_prompt_preview(window, cx);
                            cx.notify();
                        }
                    }
                    StoreEvent::CachesCleared => {
                        this.cached_script_forensics = None;
                        this.known_cropped_frames.clear();
                        this.thumb_cache
                            .update(cx, |cache, cx| cache.clear(window, cx));
                        this.reset_film_study_strip(window, cx);
                        if detail_open {
                            cx.notify();
                        }
                    }
                    StoreEvent::StudyNoteUpdated { .. } => {
                        this.sync_study_note_input(false, window, cx);
                        if detail_open {
                            this.sync_prompt_preview(window, cx);
                            cx.notify();
                        }
                    }
                    StoreEvent::MaterialsLoaded { .. } => {
                        this.cached_script_forensics = None;
                        if detail_open {
                            this.sync_prompt_preview(window, cx);
                            if this.active_tab == InspectorTab::Script {
                                Self::maybe_auto_fetch_forensics_async(cx);
                            }
                            cx.notify();
                        }
                    }
                    StoreEvent::ForensicsLoaded { .. } => {
                        this.cached_script_forensics = None;
                        if detail_open {
                            this.sync_prompt_preview(window, cx);
                            cx.notify();
                        }
                    }
                    StoreEvent::SwipeAtomsUpdated
                    | StoreEvent::CompareSelectionChanged
                    | StoreEvent::OutliersUpdated
                    | StoreEvent::QuotaUpdated(_)
                    | StoreEvent::ThemeChanged(_)
                    | StoreEvent::SettingsUpdated => {
                        if detail_open {
                            this.sync_prompt_preview(window, cx);
                            cx.notify();
                        }
                    }
                    StoreEvent::LocaleChanged(locale) => {
                        this.refresh_localized_controls(*locale, window, cx);
                        if detail_open {
                            this.sync_prompt_preview(window, cx);
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &study_note_textarea,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Blur) {
                    this.commit_study_note(None, false, cx);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &tag_input,
            window,
            |this, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_new_study_tag(window, cx);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &transcript_filter_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.transcript_visible_limit = TRANSCRIPT_INITIAL_WINDOW;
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

        let initial_displayed_id = cx
            .global::<GlobalStore>()
            .read(cx)
            .selected_video
            .as_ref()
            .map(|v| v.video_id.clone());

        let mut view = Self {
            scroll_handle: ScrollHandle::new(),
            thumb_cache,
            storyboard_cache,
            active_tab: InspectorTab::Math,
            displayed_video_id: initial_displayed_id,
            feed_180px_mode: false,
            prompt_kind: PromptTemplateKind::FullForensicTeardown,
            transcript_budget: TranscriptBudget::Full,
            study_note_textarea,
            study_note_video_id: None,
            study_note_video_target: None,
            tag_input,
            clipped_drawer_open: false,
            raw_description_open: false,
            transcript_visible_limit: TRANSCRIPT_INITIAL_WINDOW,
            transcript_filter_input,
            prompt_template_select,
            target_niche_input,
            prompt_preview_state,
            last_prompt_sig: None,
            cached_script_forensics: None,
            known_cropped_frames: std::collections::HashSet::new(),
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

    pub const fn study_note_input_state(&self) -> &Entity<TextareaState> {
        &self.study_note_textarea
    }

    pub const fn tag_input_state(&self) -> &Entity<InputState> {
        &self.tag_input
    }

    pub const fn is_clipped_drawer_open(&self) -> bool {
        self.clipped_drawer_open
    }

    pub const fn is_raw_description_open(&self) -> bool {
        self.raw_description_open
    }

    pub fn has_focused_text_input(&self, window: &Window, cx: &App) -> bool {
        self.study_note_textarea.focus_handle(cx).is_focused(window)
            || self.tag_input.focus_handle(cx).is_focused(window)
            || self
                .transcript_filter_input
                .focus_handle(cx)
                .is_focused(window)
            || self.target_niche_input.focus_handle(cx).is_focused(window)
            || self
                .prompt_preview_state
                .focus_handle(cx)
                .is_focused(window)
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
        let note_text = self.study_note_textarea.read(cx).value().to_string();
        let bound_target = self.study_note_video_target.clone();
        let (target_video, current_status) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let target = match (&bound_target, &store.selected_video) {
                (Some(bound), Some(sel)) if bound.video_id == sel.video_id => {
                    Some(std::sync::Arc::clone(sel))
                }
                (Some(bound), _) => Some(std::sync::Arc::clone(bound)),
                (None, sel) => sel.clone(),
            };
            let st = target.as_ref().map_or(StudyWorkflowStatus::ToStudy, |v| {
                store.workflow_status_for(&v.video_id)
            });
            (target, st)
        };
        let Some(video) = target_video else {
            return;
        };
        let next_status = status_override.unwrap_or(current_status);
        GlobalStore::get(cx).update(cx, |store, cx| {
            store.save_study_note(&video, next_status, &note_text, notify_toast, cx);
        });
    }

    pub(super) fn reconcile_selected_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_id = cx
            .global::<GlobalStore>()
            .read(cx)
            .selected_video
            .as_ref()
            .map(|v| v.video_id.clone());
        let switched_video = self.displayed_video_id != next_id;
        self.displayed_video_id = next_id;
        if switched_video {
            self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
            self.raw_description_open = false;
            self.transcript_visible_limit = TRANSCRIPT_INITIAL_WINDOW;
            self.reset_film_study_strip(window, cx);
            self.sync_study_note_input(true, window, cx);
            if self.active_tab == InspectorTab::HotComments {
                Self::maybe_auto_fetch_comments_async(cx);
            }
        } else {
            self.sync_study_note_input(false, window, cx);
        }
    }

    pub(super) fn sync_study_note_input(
        &mut self,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (next_video, next_vid, persisted_note) = {
            let store = cx.global::<GlobalStore>().read(cx);
            match &store.selected_video {
                Some(v) => (
                    Some(std::sync::Arc::clone(v)),
                    Some(v.video_id.clone()),
                    store
                        .study_note_for(&v.video_id)
                        .map_or_else(String::new, |n| n.takeaway_note.clone()),
                ),
                None => (None, None, String::new()),
            }
        };

        let switched_video = self.study_note_video_id != next_vid;
        if switched_video && let Some(prev_video) = self.study_note_video_target.take() {
            let draft_text = self.study_note_textarea.read(cx).value().trim().to_owned();
            let (prev_persisted, prev_status) = {
                let store = cx.global::<GlobalStore>().read(cx);
                (
                    store
                        .study_note_for(&prev_video.video_id)
                        .map_or_else(String::new, |n| n.takeaway_note.clone()),
                    store.workflow_status_for(&prev_video.video_id),
                )
            };
            if draft_text != prev_persisted {
                GlobalStore::get(cx).update(cx, |store, cx| {
                    store.save_study_note(&prev_video, prev_status, &draft_text, false, cx);
                });
            }
        }

        self.study_note_video_id = next_vid;
        self.study_note_video_target = next_video;

        let is_focused = self.study_note_textarea.focus_handle(cx).is_focused(window);
        if !force && !switched_video && is_focused {
            return;
        }
        let current_val = self.study_note_textarea.read(cx).value();
        if current_val.as_ref() != persisted_note.as_str() {
            self.study_note_textarea.update(cx, |s, cx| {
                s.set_value(SharedString::from(persisted_note), window, cx);
            });
        }
    }

    pub fn commit_new_study_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.tag_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            self.tag_input.focus_handle(cx).focus(window, cx);
            return;
        }
        let Some(video) = cx.global::<GlobalStore>().read(cx).selected_video.clone() else {
            return;
        };
        let res =
            GlobalStore::get(cx).update(cx, |store, cx| store.add_study_note_tag(&video, &raw, cx));
        if res.is_ok() {
            self.tag_input.update(cx, |s, cx| {
                s.set_value(SharedString::default(), window, cx);
            });
        }
        cx.notify();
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
            let locale = store.locale;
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
                        inspector::prefill_hook_title(locale, &video.title),
                        hook_body,
                        existing_note,
                        Some(0.0),
                        Some(45.0),
                    )
                }
                SwipeAtomKind::TitleFormula => {
                    let formula = suggest_title_formula_template(&video.title);
                    let mult_s = format!("{:.1}", video.outlier_multiplier);
                    let views_s = format_compact_views(video.views);
                    Self::build_swipe_atom_prefill(
                        video,
                        SwipeAtomKind::TitleFormula,
                        formula,
                        inspector::prefill_title_formula_body(
                            locale,
                            &video.title,
                            &mult_s,
                            &views_s,
                        ),
                        existing_note,
                        None,
                        None,
                    )
                }
                SwipeAtomKind::ThumbnailFrame => {
                    let mult_s = format!("{:.1}", video.outlier_multiplier);
                    let views_s = format_compact_views(video.views);
                    Self::build_swipe_atom_prefill(
                        video,
                        SwipeAtomKind::ThumbnailFrame,
                        inspector::prefill_cover_frame_title(locale, &video.title),
                        inspector::prefill_cover_frame_body(locale, &mult_s, &views_s),
                        existing_note,
                        None,
                        None,
                    )
                }
                SwipeAtomKind::PeakClip => {
                    let top_peak = store
                        .active_forensics
                        .as_ref()
                        .filter(|f| f.video_id == video.video_id)
                        .and_then(|f| f.heatmap.as_ref())
                        .and_then(|h| h.peak_windows.first());
                    if let Some(peak) = top_peak {
                        let range_lbl = peak.time_range_label();
                        let body = peak.transcript_excerpt.clone().unwrap_or_else(|| {
                            inspector::prefill_peak_fallback_body(
                                locale,
                                peak.rank,
                                &range_lbl,
                                peak.intensity_pct(),
                            )
                        });
                        Self::build_swipe_atom_prefill(
                            video,
                            SwipeAtomKind::PeakClip,
                            inspector::prefill_peak_range_title(locale, &range_lbl, &video.title),
                            body,
                            existing_note,
                            Some(peak.start_sec),
                            Some(peak.end_sec),
                        )
                    } else {
                        Self::build_swipe_atom_prefill(
                            video,
                            SwipeAtomKind::PeakClip,
                            inspector::prefill_key_clip_title(locale, &video.title),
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
        inspector::study_note_multiline_placeholder(locale)
    }

    const fn transcript_filter_placeholder(locale: Locale) -> &'static str {
        inspector::transcript_filter_placeholder(locale)
    }

    fn refresh_localized_controls(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.study_note_textarea.update(cx, |state, cx| {
            state.set_placeholder(Self::study_note_placeholder(locale), window, cx);
        });
        self.tag_input.update(cx, |state, cx| {
            state.set_placeholder(inspector::tag_input_placeholder(locale), window, cx);
        });
        self.transcript_filter_input.update(cx, |state, cx| {
            state.set_placeholder(Self::transcript_filter_placeholder(locale), window, cx);
        });
        self.target_niche_input.update(cx, |state, cx| {
            state.set_placeholder(
                inspector::prompt_target_niche_placeholder(locale),
                window,
                cx,
            );
        });
    }
}
