use crate::actions::ToggleInspector;
use crate::components::resolve_youtube_channel_url;
use crate::dialogs::{open_settings_dialog, open_swipe_atom_dialog};
use crate::image_cache::{
    BoundedImageCache, BoundedImageCacheConfig, crop_storyboard_frame_to_disk,
};
use crate::states::{
    CommentsLoadState, ForensicsLoadState, GlobalStore, StoreEvent, TranscriptLoadState,
};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, INSPECTOR_DEFAULT_WIDTH, OutspikePalette, PANEL_HEADER_HEIGHT,
    PRIMARY_CTA_HEIGHT, card_radius, control_radius, fixed_height_input, full_width_select_box,
    pill_radius, scaled_f32, scaled_px, ui_scale_factor,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, IndexPath, Sizable as _, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    chart::BarChart,
    clipboard::Clipboard,
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    select::{Select, SelectEvent, SelectItem, SelectState},
    spinner::Spinner,
    tab::{Tab, TabBar},
    text::TextView,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Corners, Div, Entity, Focusable as _, Hsla,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Subscription, TestSupportExt as _, Window, div, img, point, px, relative,
};
use outspike_core::{
    briefing::suggest_title_formula_template,
    forensics::{
        CommentInsights, DemandSignalKind, VideoChapter, extract_comment_insights,
        find_transcript_excerpt_at, parse_description_chapters, parse_timestamp_token,
    },
    i18n::{Locale, PRIMARY_MOD},
    models::{
        ChannelRecentUpload, HotComment, PLATFORM_YOUTUBE, PromptTemplateKind, SourceMode,
        StudyWorkflowStatus, SwipeAtom, SwipeAtomKind, TeardownMaterials, TranscriptSegment,
        VideoOutlier,
    },
    prompt_builder::{PromptContext, TranscriptBudget, build_forensic_prompt},
    retention::{
        HeatmapCurve, VideoForensicsExt, bind_retention_peaks, compute_pacing_telemetry,
        extract_production_hints, summarize_sponsor_segments,
    },
    scoring::{format_compact_views, format_duration},
    youtube_api::build_proxied_agent,
};
use outspike_storage::{
    paths::{storyboard_frame_path_in, storyboard_sheet_path_in},
    thumb_cache::fetch_or_cache_storyboard_sheet,
};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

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

/// Datum rendered by the `gpui-kit 1.0.0` `BarChart` in Tab 1 (`Math`).
#[derive(Clone, Debug, PartialEq)]
pub struct UploadBarDatum {
    pub slot_label: SharedString,
    pub title: SharedString,
    pub views: f64,
    pub is_target_outlier: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TemplateSelectOption {
    label: SharedString,
    value: PromptTemplateKind,
}

impl SelectItem for TemplateSelectOption {
    type Value = PromptTemplateKind;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

fn build_prompt_template_options(locale: Locale) -> Vec<TemplateSelectOption> {
    PromptTemplateKind::ALL
        .into_iter()
        .map(|kind| TemplateSelectOption {
            label: kind.title(locale).into(),
            value: kind,
        })
        .collect()
}

/// Builds up to 15 chronological long-form upload bars for a channel, guaranteeing
/// the selected outlier video is present and flagged with `is_target_outlier = true`.
pub fn build_upload_chart_bars(video: &VideoOutlier, locale: Locale) -> Vec<UploadBarDatum> {
    if video.recent_uploads.is_empty() {
        return vec![
            UploadBarDatum {
                slot_label: locale.pick("Median", "基线").into(),
                title: locale
                    .pick("Channel Long-Form Median", "频道长视频平时中位数")
                    .into(),
                views: video.median_views as f64,
                is_target_outlier: false,
            },
            UploadBarDatum {
                slot_label: locale.pick("Outlier", "爆款").into(),
                title: video.title.clone().into(),
                views: video.views as f64,
                is_target_outlier: true,
            },
        ];
    }

    let mut items: Vec<ChannelRecentUpload> =
        video.recent_uploads.iter().take(15).cloned().collect();
    let contains_target = items.iter().any(|u| u.video_id == video.video_id);
    if !contains_target {
        if items.len() >= 15 {
            items.pop();
        }
        items.push(ChannelRecentUpload {
            video_id: video.video_id.clone(),
            title: video.title.clone(),
            views: video.views,
            duration_sec: video.duration_sec,
            published_at: video.published_at.clone(),
        });
    }

    // `playlistItems.list` returns newest-first; reverse or sort by `published_at` ascending
    // so time flows naturally left-to-right (#1 oldest .. #N newest).
    items.reverse();
    items.sort_by(|a, b| a.published_at.cmp(&b.published_at));

    items
        .into_iter()
        .enumerate()
        .map(|(ix, u)| {
            let is_target = u.video_id == video.video_id;
            let views = if is_target {
                video.views.max(u.views)
            } else {
                u.views
            };
            let tooltip_header = if u.published_at.is_empty() {
                u.title
            } else {
                let short_date = u.published_at.get(..10).unwrap_or(&u.published_at);
                format!("[{short_date}] {}", u.title)
            };
            UploadBarDatum {
                slot_label: format!("#{}", ix + 1).into(),
                title: tooltip_header.into(),
                views: views as f64,
                is_target_outlier: is_target,
            }
        })
        .collect()
}

/// Formats timeline transcript segments into plain `[MM:SS] line` text for 1-click clipboard export.
pub fn format_raw_transcript(segments: &[TranscriptSegment]) -> String {
    let mut out = String::with_capacity(segments.len() * 64);
    for seg in segments {
        let _ = writeln!(out, "[{}] {}", seg.timestamp_label(), seg.text);
    }
    out
}

/// Filters transcript segments by case-insensitive keyword (matching spoken text or `[MM:SS]`),
/// or by a `+-15s` timeline window when the filter parses as a timestamp token (e.g. `02:15`),
/// returning `(golden_hook_0_to_45s, full_timeline_segments)`.
pub fn filter_transcript_segments<'a>(
    segments: &'a [TranscriptSegment],
    keyword: &str,
) -> (Vec<&'a TranscriptSegment>, Vec<&'a TranscriptSegment>) {
    let needle = keyword.trim().to_lowercase();
    let ts_window_target = parse_timestamp_token(needle.trim_matches(['[', ']']));
    let matches_kw = |seg: &&TranscriptSegment| {
        if needle.is_empty() {
            return true;
        }
        if let Some(target_sec) = ts_window_target {
            let target = f64::from(target_sec);
            let seg_end = seg.start_sec + seg.duration_sec.max(2.0);
            if seg_end >= (target - 15.0).max(0.0) && seg.start_sec <= target + 15.0 {
                return true;
            }
        }
        seg.text.to_lowercase().contains(&needle) || seg.timestamp_label().contains(&needle)
    };

    let hook = segments
        .iter()
        .filter(|s| s.is_golden_hook)
        .filter(matches_kw)
        .collect();
    let full = segments.iter().filter(matches_kw).collect();
    (hook, full)
}

/// Escapes Markdown control characters so arbitrary YouTube viewer comments render verbatim
/// inside a mouse-selectable `TextView::markdown` without accidental formatting or HTML stripping.
fn escape_markdown_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for (line_ix, line) in raw.lines().enumerate() {
        if line_ix > 0 {
            out.push_str("  \n");
        }
        for ch in line.chars() {
            match ch {
                '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-'
                | '!' | '|' | '~' | '<' | '>' => {
                    out.push('\\');
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        }
    }
    out
}

struct InspectorVideoSnapshot<'a> {
    video: &'a VideoOutlier,
    materials: Option<&'a TeardownMaterials>,
    forensics: Option<&'a VideoForensicsExt>,
    comments_state: &'a CommentsLoadState,
    transcript_state: &'a TranscriptLoadState,
    forensics_state: &'a ForensicsLoadState,
}

struct InspectorRenderTheme<'a> {
    locale: Locale,
    has_api_key: bool,
    mono_font: SharedString,
    pal: &'a OutspikePalette,
    scale: f32,
    r_ctrl: Pixels,
    r_card: Pixels,
}

impl InspectorRenderTheme<'_> {
    fn fs(&self, base: f32) -> Pixels {
        if (self.scale - 1.0).abs() < 0.001 {
            px(base)
        } else {
            px((base * self.scale * 2.0).round() / 2.0)
        }
    }

    fn sp(&self, base: Pixels) -> Pixels {
        if (self.scale - 1.0).abs() < 0.001 {
            base
        } else {
            px((base.as_f32() * self.scale).round())
        }
    }

    fn r_pill(&self, base: f32) -> Pixels {
        let ctrl = self.r_ctrl.as_f32();
        if ctrl <= 0.01 {
            px(0.0)
        } else if (ctrl - 6.0).abs() < 0.01 {
            px(base)
        } else {
            px((base * (ctrl / 6.0)).clamp(2.0, 99.0))
        }
    }

    fn r_box(&self, base: f32) -> Pixels {
        let ctrl = self.r_ctrl.as_f32();
        if ctrl <= 0.01 {
            px(0.0)
        } else if (ctrl - 6.0).abs() < 0.01 {
            px(base)
        } else if base >= 7.0 {
            self.r_card
        } else {
            self.r_ctrl
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PromptSyncSignature {
    video_id: String,
    materials_revision: u64,
    study_notes_revision: u64,
    kind: PromptTemplateKind,
    transcript_budget: TranscriptBudget,
    target_niche: String,
    locale: Locale,
}

/// Number of interactive time bins across the Step 3.2 Progressive Film-Study Strip.
pub const FILM_STRIP_BIN_COUNT: usize = 40;

/// Single scrubbed timeline bin uniting `Most Replayed` heat intensity, official chapter
/// boundaries, and `CommentTimeAnchor` hotspots for Step 3.2.
#[derive(Clone, Debug, PartialEq)]
pub struct FilmStudyBin {
    pub index: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub center_sec: f64,
    pub intensity: f64,
    pub has_heatmap_data: bool,
    pub chapter_title: Option<String>,
    pub is_chapter_start: bool,
    pub comment_mentions: usize,
    pub comment_likes: u64,
    pub comment_author: Option<String>,
    pub comment_quote: Option<String>,
}

impl FilmStudyBin {
    pub fn timestamp_label(&self) -> String {
        format_duration(self.center_sec.max(0.0).floor() as u32)
    }

    pub fn intensity_pct(&self) -> u32 {
        (self.intensity.clamp(0.0, 1.0) * 100.0).round() as u32
    }
}

/// Builds 40 deterministic timeline bins combining `Most Replayed` buckets, official chapters,
/// and comment timestamp clusters with graceful degradation when any signal is absent.
pub fn build_film_study_strip_bins(
    duration_sec: u32,
    heatmap: Option<&HeatmapCurve>,
    chapters: &[VideoChapter],
    comment_insights: &CommentInsights,
) -> Vec<FilmStudyBin> {
    let total_sec = f64::from(duration_sec.max(1));
    let bin_width = total_sec / (FILM_STRIP_BIN_COUNT as f64);
    let has_heatmap = heatmap.is_some_and(|h| !h.buckets.is_empty());

    let mut bins: Vec<FilmStudyBin> = (0..FILM_STRIP_BIN_COUNT)
        .map(|ix| {
            let start_sec = (ix as f64) * bin_width;
            let end_sec = ((ix + 1) as f64) * bin_width;
            let center_sec = f64::midpoint(start_sec, end_sec);

            let intensity = if let Some(curve) = heatmap
                && !curve.buckets.is_empty()
            {
                let mut peak = 0.0_f64;
                let mut matched = false;
                for bucket in &curve.buckets {
                    let b_end = bucket.start_sec + bucket.duration_sec.max(0.5);
                    if b_end >= start_sec && bucket.start_sec <= end_sec {
                        peak = peak.max(bucket.intensity.clamp(0.0, 1.0));
                        matched = true;
                    }
                }
                if matched {
                    peak
                } else {
                    let nearest = (ix * curve.buckets.len()) / FILM_STRIP_BIN_COUNT;
                    curve
                        .buckets
                        .get(nearest.min(curve.buckets.len() - 1))
                        .map_or(0.18, |b| b.intensity.clamp(0.0, 1.0))
                }
            } else {
                0.20
            };

            let chapter_title = chapters
                .iter()
                .rfind(|ch| f64::from(ch.start_sec) <= center_sec + 0.5)
                .map(|ch| ch.title.clone());

            FilmStudyBin {
                index: ix,
                start_sec,
                end_sec,
                center_sec,
                intensity,
                has_heatmap_data: has_heatmap,
                chapter_title,
                is_chapter_start: false,
                comment_mentions: 0,
                comment_likes: 0,
                comment_author: None,
                comment_quote: None,
            }
        })
        .collect();

    for ch in chapters {
        let ratio = (f64::from(ch.start_sec) / total_sec).clamp(0.0, 0.999_999);
        let idx = ((ratio * (FILM_STRIP_BIN_COUNT as f64)).floor() as usize)
            .min(FILM_STRIP_BIN_COUNT - 1);
        if let Some(bin) = bins.get_mut(idx) {
            bin.is_chapter_start = true;
            bin.chapter_title = Some(ch.title.clone());
        }
    }

    for anchor in &comment_insights.timestamp_anchors {
        let ratio = (f64::from(anchor.anchor_sec) / total_sec).clamp(0.0, 0.999_999);
        let idx = ((ratio * (FILM_STRIP_BIN_COUNT as f64)).floor() as usize)
            .min(FILM_STRIP_BIN_COUNT - 1);
        if let Some(bin) = bins.get_mut(idx) {
            bin.comment_mentions = bin.comment_mentions.saturating_add(anchor.mention_count);
            bin.comment_likes = bin.comment_likes.saturating_add(anchor.total_likes);
            if bin.comment_quote.is_none()
                && let Some(first_q) = anchor.sample_quotes.first()
            {
                bin.comment_author = Some(first_q.author.clone());
                bin.comment_quote = Some(first_q.excerpt.clone());
            }
        }
    }

    bins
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

    pub const fn active_film_strip_bin(&self) -> Option<usize> {
        match self.strip_active_bin {
            Some(b) => Some(b),
            None => self.strip_pinned_bin,
        }
    }

    pub const fn strip_preview_frame_path(&self) -> Option<&PathBuf> {
        self.strip_preview_frame_path.as_ref()
    }

    fn reset_film_study_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.storyboard_generation = self.storyboard_generation.wrapping_add(1);
        self.strip_active_bin = None;
        self.strip_pinned_bin = None;
        self.strip_preview_video_id = None;
        self.strip_preview_frame_key = None;
        self.strip_preview_frame_path = None;
        self.strip_preview_loading = false;
        self.strip_preview_error = None;
        self.storyboard_cache
            .update(cx, |cache, cx| cache.clear(window, cx));
    }

    /// Updates the hovered or pinned bin on the Step 3.2 Film-Study Strip and lazily resolves
    /// and crops the corresponding Storyboard preview frame off the UI thread.
    pub fn preview_film_strip_bin(
        &mut self,
        bin_idx: usize,
        pin: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped_bin = bin_idx.min(FILM_STRIP_BIN_COUNT.saturating_sub(1));
        self.strip_active_bin = Some(clamped_bin);
        if pin {
            self.strip_pinned_bin = Some(clamped_bin);
        }

        let snapshot = {
            let store = cx.global::<GlobalStore>().read(cx);
            let Some(video) = store.selected_video.as_ref() else {
                return;
            };
            let storyboard = store
                .active_forensics
                .as_ref()
                .filter(|f| f.video_id == video.video_id)
                .and_then(|f| f.storyboard.clone());
            (
                video.video_id.clone(),
                video.duration_sec,
                storyboard,
                store.paths.storyboard_cache_dir(),
                store.proxy_uri.to_string(),
                store.is_auto_network_fetch_enabled(),
            )
        };

        let (video_id, duration_sec, storyboard_opt, sb_dir, proxy_uri, allow_network) = snapshot;
        let total_sec = f64::from(duration_sec.max(1));
        let target_sec = (((clamped_bin as f64) + 0.5) / (FILM_STRIP_BIN_COUNT as f64)) * total_sec;

        let Some(sb_spec) = storyboard_opt else {
            self.strip_preview_video_id = Some(video_id);
            self.strip_preview_frame_key = None;
            self.strip_preview_frame_path = None;
            self.strip_preview_loading = false;
            self.strip_preview_error = None;
            cx.notify();
            return;
        };

        let Some(frame_ref) = sb_spec.resolve_frame_at(target_sec, duration_sec) else {
            self.strip_preview_loading = false;
            cx.notify();
            return;
        };

        let frame_key = (frame_ref.sheet_index, frame_ref.frame_index);
        if self.strip_preview_video_id.as_deref() == Some(video_id.as_str())
            && self.strip_preview_frame_key == Some(frame_key)
            && self.strip_preview_frame_path.is_some()
        {
            cx.notify();
            return;
        }

        let Some(sheet_path) = storyboard_sheet_path_in(&sb_dir, &video_id, frame_ref.sheet_index)
        else {
            cx.notify();
            return;
        };
        let Some(frame_path) = storyboard_frame_path_in(
            &sb_dir,
            &video_id,
            frame_ref.sheet_index,
            frame_ref.frame_index,
        ) else {
            cx.notify();
            return;
        };

        // Instant zero-alloc disk hit if this exact tile was already cropped earlier.
        if let Ok(meta) = std::fs::metadata(&frame_path)
            && meta.is_file()
            && meta.len() > 0
        {
            self.strip_preview_video_id = Some(video_id);
            self.strip_preview_frame_key = Some(frame_key);
            self.strip_preview_frame_path = Some(frame_path);
            self.strip_preview_loading = false;
            self.strip_preview_error = None;
            cx.notify();
            return;
        }

        self.storyboard_generation = self.storyboard_generation.wrapping_add(1);
        let request_gen = self.storyboard_generation;
        self.strip_preview_video_id = Some(video_id.clone());
        self.strip_preview_frame_key = Some(frame_key);
        self.strip_preview_loading = true;
        self.strip_preview_error = None;
        cx.notify();

        let vid_for_bg = video_id.clone();
        cx.spawn(async move |this, cx| {
            let outcome: Result<Option<PathBuf>, String> = cx
                .background_executor()
                .spawn(async move {
                    let local_sheet = if std::fs::metadata(&sheet_path)
                        .is_ok_and(|m| m.is_file() && m.len() > 0)
                    {
                        sheet_path
                    } else if allow_network {
                        let agent = build_proxied_agent(&proxy_uri).map_err(|e| e.to_string())?;
                        fetch_or_cache_storyboard_sheet(
                            &agent,
                            &sb_dir,
                            &vid_for_bg,
                            frame_ref.sheet_index,
                            &frame_ref.sheet_url,
                        )
                        .map_err(|e| e.to_string())?
                    } else {
                        return Ok(None);
                    };

                    let cropped =
                        crop_storyboard_frame_to_disk(&local_sheet, &frame_ref, &frame_path)
                            .map_err(|e| e.to_string())?;
                    Ok(Some(cropped))
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                if view.storyboard_generation != request_gen {
                    return;
                }
                view.strip_preview_loading = false;
                match outcome {
                    Ok(Some(path)) => {
                        view.strip_preview_frame_path = Some(path);
                        view.strip_preview_error = None;
                    }
                    Ok(None) => {
                        view.strip_preview_frame_path = None;
                        view.strip_preview_error = None;
                    }
                    Err(err) => {
                        view.strip_preview_frame_path = None;
                        view.strip_preview_error = Some(err.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub const fn transcript_filter_state(&self) -> &Entity<InputState> {
        &self.transcript_filter_input
    }

    pub const fn target_niche_state(&self) -> &Entity<InputState> {
        &self.target_niche_input
    }

    pub const fn active_tab(&self) -> InspectorTab {
        self.active_tab
    }

    pub const fn is_feed_180px_mode(&self) -> bool {
        self.feed_180px_mode
    }

    pub const fn prompt_kind(&self) -> PromptTemplateKind {
        self.prompt_kind
    }

    pub const fn transcript_budget(&self) -> TranscriptBudget {
        self.transcript_budget
    }

    pub fn set_transcript_budget(
        &mut self,
        budget: TranscriptBudget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_budget == budget {
            return;
        }
        self.transcript_budget = budget;
        self.sync_prompt_preview(window, cx);
        cx.notify();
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

    fn jump_to_script_timestamp(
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

    pub fn set_prompt_template(
        &mut self,
        kind: PromptTemplateKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_kind = kind;
        self.prompt_template_select.update(cx, |s, cx| {
            s.set_selected_value(&kind, window, cx);
        });
        self.sync_prompt_preview(window, cx);
        cx.notify();
    }

    pub fn set_target_niche(
        &mut self,
        niche: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val: SharedString = niche.into();
        self.target_niche_input.update(cx, |s, cx| {
            s.set_value(val, window, cx);
        });
        self.sync_prompt_preview(window, cx);
        cx.notify();
    }

    /// Assembles the live Markdown forensic prompt for the currently selected outlier.
    pub fn build_current_forensic_prompt(&self, cx: &App) -> String {
        let store = cx.global::<GlobalStore>().read(cx);
        let Some(ref video) = store.selected_video else {
            return String::new();
        };
        let target_niche = self.target_niche_input.read(cx).value();
        let mut prompt_ctx =
            PromptContext::new(video, store.locale).with_transcript_budget(self.transcript_budget);
        if let Some(ref mats) = store.active_materials
            && mats.video_id == video.video_id
        {
            prompt_ctx = prompt_ctx.with_materials(mats.as_ref());
        }
        if let Some(ref ext) = store.active_forensics
            && ext.video_id == video.video_id
        {
            prompt_ctx = prompt_ctx.with_forensics(ext.as_ref());
        }
        if let Some(note) = store.study_note_for(&video.video_id) {
            prompt_ctx = prompt_ctx.with_study_note(note);
        }
        if !target_niche.trim().is_empty() {
            prompt_ctx = prompt_ctx.with_target_niche(target_niche.as_ref());
        }
        build_forensic_prompt(self.prompt_kind, &prompt_ctx)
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

    fn build_swipe_atom_prefill(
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

    fn open_clip_dialog_from_selected(kind: SwipeAtomKind, window: &mut Window, cx: &mut App) {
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

    fn sync_prompt_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (opt_vid, materials_revision, study_notes_revision, locale) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.selected_video.as_ref().map(|v| v.video_id.clone()),
                store.materials_revision,
                store.study_notes_revision,
                store.locale,
            )
        };

        let Some(video_id) = opt_vid else {
            if self.last_prompt_sig.take().is_some() {
                self.prompt_preview_state.update(cx, |s, cx| {
                    s.set_value(SharedString::default(), window, cx);
                });
            }
            return;
        };

        let target_niche = self.target_niche_input.read(cx).value().to_string();
        let next_sig = PromptSyncSignature {
            video_id,
            materials_revision,
            study_notes_revision,
            kind: self.prompt_kind,
            transcript_budget: self.transcript_budget,
            target_niche,
            locale,
        };

        if self.last_prompt_sig.as_ref() == Some(&next_sig) {
            return;
        }

        let markdown = self.build_current_forensic_prompt(cx);
        self.last_prompt_sig = Some(next_sig);
        self.prompt_preview_state.update(cx, |s, cx| {
            s.set_value(markdown, window, cx);
        });
    }

    // ── Top Thumbnail Legibility Stage & Quick Actions (§6.8) ──

    fn render_thumbnail_legibility_stage(
        &self,
        video: &Arc<VideoOutlier>,
        is_watched: bool,
        study_status: StudyWorkflowStatus,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let is_180 = self.feed_180px_mode;
        let local_path: Option<PathBuf> = video.local_thumb_path.clone();

        // Full HD fills 100% of the inspector preview stage at an exact 16:9 ratio;
        // 180px Feed locks exact 180x101.25px (16:9) mobile feed size.
        let pane_w = self
            .measured_width
            .filter(|w| *w > px(160.0))
            .unwrap_or(INSPECTOR_DEFAULT_WIDTH);
        let stage_inner_w = (pane_w.as_f32() - 41.5).max(180.0);
        let full_hd_h = (stage_inner_w * 9.0 / 16.0).round();
        let (thumb_w, thumb_h, thumb_aspect) = if is_180 {
            (Some(px(180.0)), px(101.25), 16.0 / 9.0)
        } else {
            (None, px(full_hd_h), stage_inner_w / full_hd_h.max(1.0))
        };
        let thumb_radius = control_radius(cx);
        let thumb_cache = self.thumb_cache.clone();
        let fallback_bg = pal.bg_elevated;
        let fallback_ink = pal.text_muted;
        let dur_label = video.duration_fmt.clone();

        let thumb_slot = div()
            .id("inspector-thumb-frame")
            .relative()
            .overflow_hidden()
            .when_some(thumb_w, gpui_kit::Styled::w)
            .when(thumb_w.is_none(), gpui_kit::Styled::w_full)
            .h(thumb_h)
            .max_h(thumb_h)
            .flex_shrink_0()
            .rounded(thumb_radius)
            .bg(fallback_bg)
            .map(|slot| match local_path {
                Some(path) => slot.child(
                    // CRITICAL BC-09 + explicit 16:9 aspect_ratio lock so 4:3 hqdefault & 16:9 covers
                    // span 100% left-to-right of the stage without Taffy intrinsic-ratio shrinkage.
                    // Bound to InspectorView's tiny 4-entry LRU cache so selected HD previews never
                    // accumulate in GPUI's unbounded global App::loading_assets map.
                    img(path)
                        .image_cache(&thumb_cache)
                        .id("inspector-thumb-img")
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full()
                        .aspect_ratio(thumb_aspect)
                        .rounded(thumb_radius)
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || {
                            v_flex()
                                .size_full()
                                .rounded(thumb_radius)
                                .bg(fallback_bg)
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Video)
                                        .size(px(22.0))
                                        .text_color(fallback_ink),
                                )
                                .into_any_element()
                        })
                        .test_support(),
                ),
                None => slot.child(
                    v_flex()
                        .size_full()
                        .rounded(thumb_radius)
                        .bg(fallback_bg)
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Video)
                                .size(px(22.0))
                                .text_color(fallback_ink),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(scaled_f32(10.5, cx))
                                .text_color(fallback_ink)
                                .child(dur_label),
                        ),
                ),
            })
            .test_support();

        let yt_url = video.url.clone();
        let channel_url = resolve_youtube_channel_url(video);
        let channel_badge = if video.channel_handle.trim().is_empty() {
            format!(
                "{} · {} {}",
                video.channel_title,
                format_compact_views(video.subs),
                s.metric_subs,
            )
        } else {
            format!(
                "{} ({}) · {} {}",
                video.channel_title,
                video.channel_handle,
                format_compact_views(video.subs),
                s.metric_subs,
            )
        };
        let video_for_save = Arc::clone(video);
        let video_for_watch = Arc::clone(video);

        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_2p5()
            .px_3p5()
            .py_3()
            .border_b_1()
            .border_color(pal.border)
            .child(
                // Switch bar: Thumbnail Legibility Audit + [Full HD | 180px Feed] segmented toggle
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(scaled_f32(11.0, cx))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(
                                Icon::new(if is_180 {
                                    IconName::Smartphone
                                } else {
                                    IconName::Monitor
                                })
                                .size(px(12.5)),
                            )
                            .child(
                                locale.pick("Thumbnail Legibility Audit", "封面手机端可读性检验"),
                            )
                            .when(is_180, |el| {
                                el.child(
                                    div()
                                        .px(px(4.5))
                                        .py(px(0.5))
                                        .rounded(pill_radius(3.5, cx))
                                        .bg(pal.accent_soft)
                                        .font_family(mono_font.clone())
                                        .text_size(scaled_f32(9.5, cx))
                                        .text_color(pal.text)
                                        .child("180x101"),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .rounded(pill_radius(5.0, cx))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("btn-thumb-full-hd")
                                    .test_support()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .cursor_pointer()
                                    .text_size(scaled_f32(10.5, cx))
                                    .font_bold()
                                    .when(!is_180, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                                    .when(is_180, |el| {
                                        el.text_color(pal.text_sec)
                                            .hover(|h| h.text_color(pal.text))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_thumb_180px_mode(false, cx);
                                    }))
                                    .child(s.thumb_full_hd),
                            )
                            .child(
                                div()
                                    .id("btn-thumb-180px-feed")
                                    .test_support()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .cursor_pointer()
                                    .text_size(scaled_f32(10.5, cx))
                                    .font_bold()
                                    .when(is_180, |el| el.bg(pal.accent).text_color(pal.accent_fg))
                                    .when(!is_180, |el| {
                                        el.text_color(pal.text_sec)
                                            .hover(|h| h.text_color(pal.text))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_thumb_180px_mode(true, cx);
                                    }))
                                    .child(s.thumb_180px_feed),
                            ),
                    ),
            )
            .child(
                // Preview Stage
                div()
                    .w_full()
                    .p_2()
                    .rounded(card_radius(cx))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(thumb_slot),
            )
            .child(
                // Title + Clickable Channel Subtitle
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(scaled_f32(13.5, cx))
                            .font_bold()
                            .line_height(relative(1.32))
                            .line_clamp(2)
                            .text_color(pal.text)
                            .child(video.title.clone()),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .font_family(mono_font)
                            .text_size(scaled_f32(11.2, cx))
                            .text_color(pal.text_sec)
                            .child(
                                h_flex()
                                    .id("inspector-channel-link")
                                    .test_support()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .hover(|el| el.text_color(pal.accent))
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&channel_url);
                                    })
                                    .child(div().min_w_0().truncate().child(channel_badge))
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .size(px(10.5))
                                            .flex_shrink_0(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(pal.text_muted)
                                    .child(video.duration_fmt.clone()),
                            ),
                    ),
            )
            .child(
                // Quick Actions: YouTube | Save/Saved | + Watchlist/Watching
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        Button::new("insp-open-yt")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                            .flex_1()
                            .icon(IconName::Play)
                            .label(s.action_open_youtube)
                            .on_click(move |_, _, cx| {
                                cx.open_url(&yt_url);
                            }),
                    )
                    .child(
                        Button::new("insp-toggle-save")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                            .flex_1()
                            .icon(if video.is_bookmarked {
                                IconName::BookmarkCheck
                            } else {
                                IconName::Bookmark
                            })
                            .label(if video.is_bookmarked {
                                s.action_saved_video
                            } else {
                                s.action_save_video
                            })
                            .on_click(move |_, _, cx| {
                                let target = Arc::clone(&video_for_save);
                                GlobalStore::get(cx)
                                    .update(cx, |store, cx| store.toggle_bookmark(&target, cx));
                            }),
                    )
                    .child(
                        Button::new("insp-toggle-watch")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                            .flex_1()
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
                                let target = Arc::clone(&video_for_watch);
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.toggle_watch_channel_from_video(&target, cx);
                                });
                            }),
                    )
                    .child({
                        let creator_cid = video.channel_id.clone();
                        Button::new("insp-open-creator-lab")
                            .outline()
                            .h(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                            .px(px(8.0))
                            .icon(IconName::ChartColumn)
                            .tooltip(locale.pick(
                                "Open Creator Lab (50-upload DNA & Packaging Wall)",
                                "打开作者实验室（近50期对照与封面视觉墙）",
                            ))
                            .label(locale.pick("Lab", "作者档案"))
                            .on_click(move |_, _, cx| {
                                let cid = creator_cid.clone();
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.open_creator_lab_for_channel_id(&cid, false, cx);
                                });
                            })
                    }),
            )
            .child(
                // Compact One-Line Study Note & Production Workflow Status Strip (Step 1.2)
                v_flex()
                    .id("inspector-study-note-strip")
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(rt.r_box(7.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .text_size(rt.fs(10.5))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(Icon::new(IconName::Pencil).size(px(11.0)))
                                    .child(locale.pick("Study Note", "复盘笔记")),
                            )
                            .child(h_flex().items_center().gap_1().children(
                                StudyWorkflowStatus::ALL.into_iter().map(|st| {
                                    let is_active = study_status == st;
                                    let pill_id = match st {
                                        StudyWorkflowStatus::ToStudy => "insp-status-to-study",
                                        StudyWorkflowStatus::Adaptable => "insp-status-adaptable",
                                        StudyWorkflowStatus::Produced => "insp-status-produced",
                                    };
                                    let (bg_col, fg_col, border_col) = if is_active {
                                        match st {
                                            StudyWorkflowStatus::ToStudy => {
                                                (pal.bg_elevated, pal.text, pal.text_muted)
                                            }
                                            StudyWorkflowStatus::Adaptable => {
                                                (pal.accent, pal.accent_fg, pal.accent)
                                            }
                                            StudyWorkflowStatus::Produced => {
                                                (pal.cyan, pal.spike_badge_fg, pal.cyan)
                                            }
                                        }
                                    } else {
                                        (pal.bg_panel, pal.text_muted, pal.border)
                                    };
                                    div()
                                        .id(pill_id)
                                        .test_support()
                                        .px(px(6.5))
                                        .py(px(1.5))
                                        .rounded(rt.r_pill(4.5))
                                        .bg(bg_col)
                                        .border_1()
                                        .border_color(border_col)
                                        .cursor_pointer()
                                        .text_size(rt.fs(10.0))
                                        .font_bold()
                                        .text_color(fg_col)
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.commit_study_note(Some(st), true, cx);
                                        }))
                                        .child(st.label(locale))
                                }),
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("inspector-study-note-box")
                                    .flex_1()
                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.study_note_input.focus_handle(cx).is_focused(window)
                                        {
                                            this.commit_study_note(None, false, cx);
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.study_note_input)
                                            .id("inspector-study-note-input")
                                            .cleanable(true),
                                        rt.sp(FILTER_CONTROL_HEIGHT),
                                    )),
                            )
                            .child(
                                Button::new("btn-save-study-note")
                                    .outline()
                                    .size(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .icon(IconName::Check)
                                    .tooltip(locale.pick("Save study note", "保存复盘笔记"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.commit_study_note(None, true, cx);
                                        if this.study_note_input.focus_handle(cx).is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("btn-insp-clip-atom")
                                    .outline()
                                    .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                    .px(px(8.0))
                                    .icon(IconName::Scissors)
                                    .label(locale.pick("Clip", "剪藏"))
                                    .tooltip(locale.pick(
                                        "Clip hook, title formula, thumbnail frame, or peak into Atomic Swipe Library",
                                        "一键剪藏开头钩子、标题母版、封面骨架或留存波峰到爆款元件库",
                                    ))
                                    .dropdown_menu_with_anchor(
                                        gpui_kit::Anchor::TopRight,
                                        move |menu, _window, _cx| {
                                            menu.item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::Hook.label(locale),
                                                )
                                                .icon(IconName::Zap)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::Hook,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::TitleFormula.label(locale),
                                                )
                                                .icon(IconName::FileText)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::TitleFormula,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::ThumbnailFrame.label(locale),
                                                )
                                                .icon(IconName::Image)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::ThumbnailFrame,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(
                                                    SwipeAtomKind::PeakClip.label(locale),
                                                )
                                                .icon(IconName::Film)
                                                .on_click(|_, window, cx| {
                                                    Self::open_clip_dialog_from_selected(
                                                        SwipeAtomKind::PeakClip,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
    }

    // ── Tab 1 · Math (15-Upload BarChart + Tabular Metric Cards, §6.7) ──

    fn render_kv_metric_row(
        label: &str,
        value: String,
        value_color: Hsla,
        trailing: Option<gpui_kit::AnyElement>,
        rt: &InspectorRenderTheme<'_>,
    ) -> impl IntoElement {
        let pal = rt.pal;
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .px(px(10.0))
            .py(px(6.5))
            .rounded(rt.r_ctrl)
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
            .text_size(rt.fs(12.0))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(pal.text_sec)
                    .child(label.to_owned()),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_family(rt.mono_font.clone())
                            .font_bold()
                            .text_color(value_color)
                            .truncate()
                            .child(value),
                    )
                    .when_some(trailing, gpui_kit::ParentElement::child),
            )
    }

    fn render_math_tab(
        video: &VideoOutlier,
        materials: Option<&TeardownMaterials>,
        forensics: Option<&VideoForensicsExt>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let bars = build_upload_chart_bars(video, locale);
        let spike_fill = pal.hot;
        // TI-BC-03: neutral baseline bar color sourced from active OutspikePalette
        let baseline_fill: Hsla = pal.bar_base;
        let bar_top_r = rt.r_pill(3.5);
        let top_rounded = Corners {
            top_left: bar_top_r,
            top_right: bar_top_r,
            bottom_right: px(0.0),
            bottom_left: px(0.0),
        };
        let video_key: SharedString = video.video_id.clone().into();
        let series_name: SharedString = s.metric_views.into();

        let (like_status_label, like_color) = if video.likes == 0 {
            (
                locale
                    .pick("Likes Hidden (Views Audited)", "作者隐藏点赞 (播放已验真)")
                    .to_owned(),
                pal.text_sec,
            )
        } else {
            let like_pct = if video.views > 0 {
                (video.likes as f64 / video.views as f64) * 100.0
            } else {
                0.0
            };
            if like_pct >= 0.15 {
                (
                    format!(
                        "{like_pct:.2}% ({})",
                        locale.pick("Organic Verified", "自然推荐验真")
                    ),
                    pal.status_ok,
                )
            } else {
                (
                    format!(
                        "{like_pct:.2}% ({})",
                        locale.pick("<0.15% Paid-Ad Risk", "<0.15% 疑似投流")
                    ),
                    pal.hot,
                )
            }
        };

        let seed_display = if video.source_mode == SourceMode::Mined {
            format!("{} ({})", video.matched_query, s.badge_mined)
        } else {
            video.matched_query.clone()
        };
        let copy_seed_el =
            Clipboard::new(SharedString::from(format!("copy-seed-{}", video.video_id)))
                .value(video.matched_query.clone())
                .into_any_element();

        v_flex()
            .w_full()
            .gap_3()
            .p_3p5()
            .child(
                // 15-Upload BarChart Card
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(rt.r_box(8.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(rt.fs(11.5))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(s.chart_last_15_uploads),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(11.5))
                                    .font_bold()
                                    .text_color(pal.hot)
                                    .child(format!(
                                        "{:.1}x {}",
                                        video.outlier_multiplier,
                                        locale.pick("vs Median", "均值倍数")
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(176.0))
                            .p_1p5()
                            .rounded(rt.r_box(6.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                BarChart::new(bars)
                                    .id("channel-15-uploads-bar-chart")
                                    .appear_key(video_key)
                                    .band(|d| d.slot_label.clone())
                                    .value(|d| d.views)
                                    .min_length(5.0)
                                    .name(series_name)
                                    .tooltip_title(|d| d.title.clone())
                                    .tooltip_value(|_d, v| format_compact_views(v as u64).into())
                                    .fill(move |d, _bar_bounds, _chart_bounds, _align| {
                                        if d.is_target_outlier {
                                            spike_fill
                                        } else {
                                            baseline_fill
                                        }
                                    })
                                    .corner_radii(top_rounded)
                                    .padding_inner(0.32)
                                    .tick_margin(2)
                                    .value_axis(true)
                                    .value_tick_count(3)
                                    .value_tick_format(|v| format_compact_views(v as u64))
                                    .grid_dashed(true),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(11.0))
                            .text_color(pal.text_muted)
                            .child(format!(
                                "{}: {}",
                                locale.pick("Baseline Median", "频道平时中位数"),
                                format_compact_views(video.median_views)
                            ))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(div().size(px(7.0)).rounded(rt.r_pill(2.0)).bg(pal.hot))
                                    .child(format!(
                                        "{}: {}",
                                        locale.pick("This Outlier", "当前爆款"),
                                        format_compact_views(video.views)
                                    )),
                            ),
                    ),
            )
            .child(
                // Tabular Forensic Metric Cards
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(Self::render_kv_metric_row(
                        locale.pick("Baseline Median", "平时长片中位数"),
                        format!(
                            "{} ({} {})",
                            format_compact_views(video.median_views),
                            video.recent_longform_count.max(1),
                            locale.pick("uploads", "期样本")
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Outlier Multiplier", "中位数异常倍数"),
                        format!(
                            "{:.1}x ({} vs {})",
                            video.outlier_multiplier,
                            format_compact_views(video.views),
                            format_compact_views(video.median_views)
                        ),
                        pal.hot,
                        None,
                        rt,
                    ))
                    .child({
                        let vel_mult = video.effective_velocity_multiplier();
                        let vph = video.effective_views_per_hour();
                        let is_fresh = video.is_fresh_hot_video();
                        div()
                            .id("inspector-velocity-multiplier-row")
                            .test_support()
                            .w_full()
                            .child(Self::render_kv_metric_row(
                                locale.pick("Velocity Multiplier", "相对流速倍数"),
                                format!(
                                    "{vel_mult:.1}x ({}/{} {})",
                                    format_compact_views(vph),
                                    locale.pick("hr", "时"),
                                    locale.pick("vs 15-upload VPH", "对比近15期流速")
                                ),
                                if is_fresh || vel_mult >= 3.0 {
                                    pal.hot
                                } else {
                                    pal.cyan
                                },
                                None,
                                rt,
                            ))
                    })
                    .child(Self::render_kv_metric_row(
                        locale.pick("Views / Subs Ratio", "播粉比 (播放/订阅)"),
                        format!(
                            "{:.1}x ({} {})",
                            video.views_to_subs,
                            format_compact_views(video.subs),
                            s.metric_subs
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child({
                        let age_h = video.effective_age_hours();
                        let vph = video.effective_views_per_hour();
                        let is_fresh = video.is_fresh_hot_video();
                        let age_fmt = if age_h < 48.0 {
                            format!("{age_h:.1}h")
                        } else {
                            format!("{:.0}d", video.age_days)
                        };
                        Self::render_kv_metric_row(
                            locale.pick("Hourly Velocity (VPH)", "小时增速 (VPH)"),
                            format!(
                                "{} / {} ({age_fmt})",
                                format_compact_views(vph),
                                locale.pick("hr", "时")
                            ),
                            if is_fresh { pal.hot } else { pal.cyan },
                            None,
                            rt,
                        )
                    })
                    .child(Self::render_kv_metric_row(
                        locale.pick("Daily Velocity", "日均自然增速"),
                        format!(
                            "{} / {} ({})",
                            format_compact_views(video.views_per_day),
                            locale.pick("day", "天"),
                            if video.effective_age_hours() < 48.0 {
                                format!("{:.1}h", video.effective_age_hours())
                            } else {
                                format!("{:.0}d", video.age_days)
                            }
                        ),
                        pal.text,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Organic / Ad Check", "有机推荐健康度核验"),
                        like_status_label,
                        like_color,
                        None,
                        rt,
                    ))
                    .child(Self::render_kv_metric_row(
                        locale.pick("Matched Seed Phrase", "命中的种子搜索词"),
                        seed_display,
                        pal.cyan,
                        Some(copy_seed_el),
                        rt,
                    ))
                    .when_some(
                        forensics
                            .and_then(|f| f.heatmap.as_ref())
                            .and_then(|h| h.peak_windows.first())
                            .cloned(),
                        |el, peak1| {
                            let jump_btn = Button::new("btn-math-jump-retention")
                                .ghost()
                                .xsmall()
                                .label(locale.pick("Script ->", "看原话 ->"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.switch_tab(InspectorTab::Script, window, cx);
                                }))
                                .into_any_element();
                            el.child(Self::render_kv_metric_row(
                                locale.pick("Most Replayed #1", "真实留存波峰 #1"),
                                format!(
                                    "[{}] ({}%)",
                                    peak1.time_range_label(),
                                    peak1.intensity_pct()
                                ),
                                pal.hot,
                                Some(jump_btn),
                                rt,
                            ))
                        },
                    )
                    .when_some(
                        forensics.and_then(|f| {
                            summarize_sponsor_segments(&f.sponsor_segments, video.duration_sec)
                        }),
                        |el, sb| {
                            let cut_in = sb
                                .first_sponsor_timestamp_label()
                                .unwrap_or_else(|| "-".to_owned());
                            let ratio_str = sb
                                .effective_content_ratio_pct
                                .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
                            el.child(Self::render_kv_metric_row(
                                locale.pick("SponsorBlock Purity", "SponsorBlock 干货占比"),
                                format!("{ratio_str} ({} {cut_in})", locale.pick("cut-in", "切入")),
                                pal.cyan,
                                None,
                                rt,
                            ))
                        },
                    )
                    .map(|el| {
                        let chapters = {
                            let parsed = parse_description_chapters(
                                &video.description,
                                Some(video.duration_sec),
                            );
                            if parsed.is_empty() {
                                forensics.map_or_else(Vec::new, |f| f.chapters.clone())
                            } else {
                                parsed
                            }
                        };
                        let transcript = materials.map_or(&[][..], |m| m.transcript.as_slice());
                        let hints = forensics
                            .filter(|f| !f.production_hints.is_empty())
                            .map_or_else(
                                || extract_production_hints(video, &chapters, transcript),
                                |f| f.production_hints.clone(),
                            );
                        if hints.is_empty() {
                            el
                        } else {
                            let labels: Vec<&str> = hints.iter().map(|h| h.label(locale)).collect();
                            el.child(Self::render_kv_metric_row(
                                locale.pick("Format Hints", "制作形态参考"),
                                labels.join(" · "),
                                pal.text_sec,
                                None,
                                rt,
                            ))
                        }
                    }),
            )
    }

    // ── Tab 2 · Hot (20) (Audience High-Signal Comments + Dual-Track Signal Mine) ──

    fn render_comment_insights_card(
        video_id: &str,
        insights: &CommentInsights,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        v_flex()
            .id("inspector-comment-insights-card")
            .w_full()
            .gap_2()
            .p_3()
            .rounded(rt.r_box(8.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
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
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::Sparkles)
                                    .size(px(12.5))
                                    .text_color(pal.cyan),
                            )
                            .child(locale.pick("COMMENT SIGNAL MINE", "评论区信号矿脉")),
                    )
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_muted)
                            .child(locale.pick("0 Extra Quota", "0 额外配额")),
                    ),
            )
            .when(!insights.timestamp_anchors.is_empty(), |el| {
                el.child(
                    v_flex()
                        .w_full()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .text_size(rt.fs(10.5))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(Icon::new(IconName::Clock).size(px(11.5)))
                                .child(locale.pick(
                                    "Timestamp Hotspots (click to inspect script)",
                                    "时间戳共鸣热点（点击跳转字幕窗口）",
                                )),
                        )
                        .child(h_flex().w_full().flex_wrap().gap_1p5().children(
                            insights.timestamp_anchors.iter().take(6).enumerate().map(
                                |(ix, anchor)| {
                                    let ts_label = anchor.timestamp_label();
                                    let jump_ts = ts_label.clone();
                                    let pill_id = SharedString::from(format!(
                                        "comment-anchor-pill-{video_id}-{ix}"
                                    ));
                                    let chip_text = format!(
                                        "[{}] x{} · {}",
                                        ts_label,
                                        anchor.mention_count,
                                        format_compact_views(anchor.total_likes)
                                    );
                                    div()
                                        .id(pill_id)
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(rt.r_pill(5.0))
                                        .bg(pal.bg_app)
                                        .border_1()
                                        .border_color(pal.border)
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(pal.cyan))
                                        .font_family(mono_font.clone())
                                        .text_size(rt.fs(10.5))
                                        .font_semibold()
                                        .text_color(pal.cyan)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.jump_to_script_timestamp(&jump_ts, window, cx);
                                        }))
                                        .child(chip_text)
                                },
                            ),
                        )),
                )
            })
            .when(!insights.demand_signals.is_empty(), |el| {
                el.child(
                    v_flex()
                        .w_full()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .text_size(rt.fs(10.5))
                                .font_semibold()
                                .text_color(pal.text_sec)
                                .child(Icon::new(IconName::MessageSquare).size(px(11.5)))
                                .child(locale.pick(
                                    "Audience Questions, Gaps & Follow-Up Ideas",
                                    "观众追问、遗漏争议与下期选题弹药",
                                )),
                        )
                        .children(insights.demand_signals.iter().take(4).enumerate().map(
                            |(ix, sig)| {
                                let kind_color = match sig.kind {
                                    DemandSignalKind::FollowUpRequest => pal.accent,
                                    DemandSignalKind::OmissionOrDebate => pal.hot,
                                    DemandSignalKind::UnansweredQuestion => pal.cyan,
                                };
                                let copy_id = SharedString::from(format!(
                                    "copy-demand-signal-{video_id}-{ix}"
                                ));
                                let copy_val = format!(
                                    "[{}] @{}: {}",
                                    sig.kind.label(locale),
                                    sig.author,
                                    sig.excerpt
                                );

                                v_flex()
                                    .w_full()
                                    .gap_1()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_1p5()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .px(px(5.5))
                                                            .py(px(1.0))
                                                            .rounded(rt.r_pill(4.0))
                                                            .bg(pal.bg_elevated)
                                                            .border_1()
                                                            .border_color(kind_color)
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(9.8))
                                                            .font_bold()
                                                            .text_color(kind_color)
                                                            .child(sig.kind.label(locale)),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(10.0))
                                                            .text_color(pal.text_muted)
                                                            .truncate()
                                                            .child(format!(
                                                                "{} {} · {} {}",
                                                                format_compact_views(
                                                                    sig.like_count
                                                                ),
                                                                locale.pick("likes", "赞"),
                                                                sig.reply_count,
                                                                locale.pick("replies", "回复")
                                                            )),
                                                    ),
                                            )
                                            .child(Clipboard::new(copy_id).value(copy_val)),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_size(rt.fs(11.4))
                                            .line_height(relative(1.4))
                                            .text_color(pal.text)
                                            .child(sig.excerpt.clone()),
                                    )
                            },
                        )),
                )
            })
    }

    fn render_hot_comments_tab(
        video: &VideoOutlier,
        comments_state: &CommentsLoadState,
        materials: Option<&TeardownMaterials>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_api_key = rt.has_api_key;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        match comments_state {
            CommentsLoadState::Loading => v_flex()
                .w_full()
                .items_center()
                .justify_center()
                .gap_2p5()
                .p_8()
                .child(Spinner::new())
                .child(
                    div()
                        .text_size(rt.fs(12.2))
                        .text_color(pal.text_sec)
                        .text_center()
                        .child(locale.pick(
                            "Fetching Top 20 hot comments via commentThreads.list (1 quota unit)...",
                            "正在通过 commentThreads.list 拉取 Top 20 高赞观众热评（耗 1 点配额）...",
                        )),
                )
                .into_any_element(),

            CommentsLoadState::DisabledByCreator => v_flex()
                .w_full()
                .gap_2()
                .p_3p5()
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .p_4()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .text_size(rt.fs(12.5))
                                .font_bold()
                                .text_color(pal.text)
                                .child(Icon::new(IconName::Info).size(px(14.0)))
                                .child(locale.pick(
                                    "Comments Disabled on This Video",
                                    "该视频已被创作者关闭评论区",
                                )),
                        )
                        .child(
                            div()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(locale.pick(
                                    "YouTube returned commentsDisabled for this upload. You can still generate full teardown prompts from packaging + 15-upload baseline + transcript.",
                                    "YouTube 接口返回 commentsDisabled。你依然可以基于封面标题、近 15 期异常数据图谱与时间轴字幕生成拆解 Prompt。",
                                )),
                        ),
                )
                .into_any_element(),

            CommentsLoadState::NotLoaded
            | CommentsLoadState::MissingApiKey
            | CommentsLoadState::Failed(_) => {
                let err_detail = match comments_state {
                    CommentsLoadState::Failed(msg) => Some(msg.clone()),
                    _ => None,
                };
                let missing_key =
                    !has_api_key || matches!(comments_state, CommentsLoadState::MissingApiKey);

                v_flex()
                    .w_full()
                    .gap_3()
                    .p_3p5()
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2p5()
                            .p_4()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(rt.fs(12.5))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(Icon::new(IconName::MessageSquare).size(px(14.0)))
                                    .child(locale.pick(
                                        "Top 20 High-Signal Viewer Comments",
                                        "按需提取 Top 20 高赞观众热评",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(rt.fs(11.8))
                                    .text_color(pal.text_sec)
                                    .child(if missing_key {
                                        match locale {
                                            Locale::En => format!(
                                                "Configure your YouTube Data API v3 Key in Settings ({PRIMARY_MOD}+,) to pull Top 20 hot comments (1 quota unit, cached in SQLite)."
                                            ),
                                            Locale::ZhCn => format!(
                                                "请先在系统设置 ({PRIMARY_MOD}+,) 填入 YouTube Data API v3 密钥，即可耗 1 点配额拉取 Top 20 高赞评论并离线缓存至 SQLite。"
                                            ),
                                        }
                                    } else {
                                        locale
                                            .pick(
                                                "Pulls the 20 highest-relevance viewer comments via commentThreads.list (costs 1 quota unit) and caches them permanently in SQLite.",
                                                "调用 commentThreads.list 拉取最受认同的 Top 20 高赞评论（仅耗 1 点配额），写入本地 SQLite 供后续零配额秒读与 AI 情绪透视。",
                                            )
                                            .to_owned()
                                    }),
                            )
                            .when_some(err_detail, |el, msg| {
                                el.child(
                                    div()
                                        .p_2()
                                        .rounded(rt.r_pill(5.0))
                                        .bg(pal.bg_app)
                                        .font_family(mono_font)
                                        .text_size(rt.fs(11.0))
                                        .text_color(pal.hot)
                                        .child(msg),
                                )
                            })
                            .child(if missing_key {
                                Button::new("btn-comments-open-settings")
                                    .primary()
                                    .small()
                                    .icon(IconName::Settings)
                                    .label(format!(
                                        "{} ({PRIMARY_MOD}+,)",
                                        locale.pick("Open Settings", "打开设置")
                                    ))
                                    .on_click(|_, window, cx| {
                                        if !window.has_active_dialog(cx) {
                                            open_settings_dialog(window, cx);
                                        }
                                    })
                            } else {
                                Button::new("btn-fetch-hot-comments")
                                    .primary()
                                    .small()
                                    .icon(IconName::MessageSquare)
                                    .label(locale.pick(
                                        "Fetch Top 20 Hot Comments (1 Quota Unit)",
                                        "一键拉取 Top 20 高赞热评 (耗 1 点配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fetch_hot_comments_for_selected(false, cx);
                                        });
                                    })
                            }),
                    )
                    .into_any_element()
            }

            CommentsLoadState::Loaded { from_cache } => {
                let comments: &[HotComment] = materials.map_or(&[], |m| m.comments.as_slice());
                let comment_insights = extract_comment_insights(comments, Some(video.duration_sec));
                let cache_badge = if *from_cache {
                    locale.pick("SQLite Cached · 0 Quota", "SQLite 离线秒读 · 0 配额")
                } else {
                    locale.pick("Fetched · 1 Quota Unit", "已拉取落盘 · 1 点配额")
                };

                let all_comments_dump: String = comments
                    .iter()
                    .enumerate()
                    .map(|(ix, c)| {
                        format!(
                            "{}. [{} likes] {}: {}",
                            ix + 1,
                            format_compact_views(c.like_count),
                            c.author,
                            c.text
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");

                v_flex()
                    .w_full()
                    .gap_2p5()
                    .p_3p5()
                    .child(
                        // Top summary + Copy All + Refresh bar
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.0))
                                            .font_bold()
                                            .text_color(pal.text_sec)
                                            .child(format!(
                                                "{} ({})",
                                                locale.pick("HOT COMMENTS", "高赞热评样本"),
                                                comments.len()
                                            )),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(rt.r_pill(4.0))
                                            .bg(pal.bg_elevated)
                                            .border_1()
                                            .border_color(pal.border)
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(10.0))
                                            .text_color(pal.status_ok)
                                            .truncate()
                                            .child(cache_badge),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .when(!comments.is_empty(), |el| {
                                        el.child(
                                            Clipboard::new("copy-all-hot-comments")
                                                .value(all_comments_dump)
                                                .on_copied(move |_, window, cx| {
                                                    window.push_notification(
                                                        (
                                                            NotificationType::Success,
                                                            locale.pick(
                                                                "Copied all hot comments",
                                                                "已复制全部高赞热评",
                                                            ),
                                                        ),
                                                        cx,
                                                    );
                                                }),
                                        )
                                    })
                                    .child(
                                        Button::new("btn-refresh-hot-comments")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::RefreshCw)
                                            .on_click(|_, _, cx| {
                                                GlobalStore::get(cx).update(cx, |store, cx| {
                                                    store.fetch_hot_comments_for_selected(true, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .when(!comment_insights.is_empty(), |el| {
                        el.child(Self::render_comment_insights_card(
                            &video.video_id,
                            &comment_insights,
                            rt,
                            cx,
                        ))
                    })
                    .when(comments.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .p_4()
                                .rounded(rt.r_box(7.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .text_size(rt.fs(12.0))
                                .text_color(pal.text_muted)
                                .text_center()
                                .child(locale.pick(
                                    "No public comments found on this video.",
                                    "该视频下暂无公开评论。",
                                )),
                        )
                    })
                    .children(comments.iter().enumerate().map(|(ix, c)| {
                        let author_handle = if c.author.starts_with('@') {
                            c.author.clone()
                        } else {
                            format!("@{}", c.author)
                        };
                        let escaped = escape_markdown_literal(&c.text);
                        let tv_id =
                            SharedString::from(format!("comment-tv-{}-{ix}", video.video_id));
                        let copy_id =
                            SharedString::from(format!("copy-comment-{}-{ix}", video.video_id));
                        let single_copy_payload = format!("{author_handle}: {}", c.text);

                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .p_2p5()
                            .rounded(rt.r_box(7.0))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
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
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(10.5))
                                                    .text_color(pal.text_muted)
                                                    .child(format!("#{}", ix + 1)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(rt.fs(11.5))
                                                    .font_bold()
                                                    .text_color(pal.text)
                                                    .truncate()
                                                    .child(author_handle),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .flex_shrink_0()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .font_family(mono_font.clone())
                                                    .text_size(rt.fs(11.0))
                                                    .font_semibold()
                                                    .text_color(pal.cyan)
                                                    .child(
                                                        Icon::new(IconName::ThumbsUp)
                                                            .size(px(11.5)),
                                                    )
                                                    .child(format_compact_views(c.like_count)),
                                            )
                                            .child(
                                                Clipboard::new(copy_id).value(single_copy_payload),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(rt.fs(12.2))
                                    .text_color(pal.text)
                                    .child(TextView::markdown(tv_id, escaped).selectable(true)),
                            )
                    }))
                    .into_any_element()
            }
        }
    }

    // ── Tab 3 · Script (0-Quota Timeline Transcript + 00:00 - 00:45 Golden Hook Zone) ──

    fn render_transcript_row(
        seg: &TranscriptSegment,
        row_id: SharedString,
        rt: &InspectorRenderTheme<'_>,
    ) -> impl IntoElement {
        let pal = rt.pal;
        let ts_label = seg.timestamp_label();
        let line_to_copy = format!("[{ts_label}] {}", seg.text);
        let toast_label = match rt.locale {
            Locale::En => format!("Copied [{ts_label}] transcript line"),
            Locale::ZhCn => format!("已复制 [{ts_label}] 字幕行"),
        };
        h_flex()
            .id(row_id)
            .w_full()
            .items_start()
            .gap_2()
            .py(px(2.5))
            .px(px(4.0))
            .rounded(rt.r_pill(4.0))
            .cursor_pointer()
            .hover(|el| el.bg(pal.bg_elevated))
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(line_to_copy.clone()));
                window.push_notification((NotificationType::Success, toast_label.clone()), cx);
            })
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(rt.mono_font.clone())
                    .text_size(rt.fs(11.0))
                    .font_semibold()
                    .text_color(pal.cyan)
                    .child(format!("[{}]", seg.timestamp_label())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rt.fs(12.2))
                    .line_height(relative(1.45))
                    .text_color(pal.text)
                    .child(seg.text.clone()),
            )
    }

    fn render_chapters_card(
        video_id: &str,
        chapters: &[VideoChapter],
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let chapters_dump: String = chapters
            .iter()
            .map(|ch| format!("[{}] {}", ch.timestamp_label(), ch.title))
            .collect::<Vec<_>>()
            .join("\n");

        v_flex()
            .id("inspector-chapters-card")
            .w_full()
            .gap_1p5()
            .p_3()
            .rounded(rt.r_box(8.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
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
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::BookOpen)
                                    .size(px(12.5))
                                    .text_color(pal.cyan),
                            )
                            .child(format!(
                                "{} ({})",
                                locale.pick("OFFICIAL CHAPTERS", "官方章节骨架"),
                                chapters.len()
                            )),
                    )
                    .child(
                        Clipboard::new(SharedString::from(format!("copy-chapters-{video_id}")))
                            .value(chapters_dump)
                            .on_copied(move |_, window, cx| {
                                window.push_notification(
                                    (
                                        NotificationType::Success,
                                        locale.pick(
                                            "Official chapters outline copied",
                                            "已复制官方章节大纲",
                                        ),
                                    ),
                                    cx,
                                );
                            }),
                    ),
            )
            .children(chapters.iter().enumerate().map(|(ix, ch)| {
                let ts_label = ch.timestamp_label();
                let dur_text = ch.duration_sec().map(format_duration);
                let row_id = SharedString::from(format!("chapter-row-{video_id}-{ix}"));
                let click_ts = ts_label.clone();
                let copy_line = format!("[{ts_label}] {}", ch.title);

                h_flex()
                    .id(row_id)
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(px(5.0))
                    .py(px(2.5))
                    .rounded(rt.r_pill(4.5))
                    .cursor_pointer()
                    .hover(|s| s.bg(pal.bg_app))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if transcript_loaded {
                            this.jump_to_script_timestamp(&click_ts, window, cx);
                        } else {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_line.clone()));
                            window.push_notification(
                                (
                                    NotificationType::Success,
                                    locale.pick("Chapter timestamp copied", "已复制章节时间点"),
                                ),
                                cx,
                            );
                        }
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.8))
                                    .font_semibold()
                                    .text_color(pal.cyan)
                                    .child(format!("[{ts_label}]")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(rt.fs(11.6))
                                    .text_color(pal.text)
                                    .truncate()
                                    .child(ch.title.clone()),
                            ),
                    )
                    .when_some(dur_text, |el, dur| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_muted)
                                .child(dur),
                        )
                    })
            }))
    }

    fn render_retention_peaks_card(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        chapters: &[VideoChapter],
        comment_insights: &CommentInsights,
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let forensics_state = snap.forensics_state;
        let forensics = snap.forensics;
        let transcript: &[TranscriptSegment] =
            snap.materials.map_or(&[], |m| m.transcript.as_slice());
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let badge_label: Option<&'static str> = match forensics_state {
            ForensicsLoadState::Loaded {
                from_cache: true, ..
            } => Some(locale.pick("SQLite Cached · 0 Quota", "SQLite 离线秒读 · 0 配额")),
            ForensicsLoadState::Loaded {
                from_cache: false, ..
            } => Some(locale.pick("Fetched · 0 Quota", "已提取落盘 · 0 配额")),
            ForensicsLoadState::Degraded { .. } => {
                Some(locale.pick("Offline Fallback", "已离线降级"))
            }
            _ => None,
        };
        let show_refresh = matches!(
            forensics_state,
            ForensicsLoadState::Loaded { .. } | ForensicsLoadState::Degraded { .. }
        );

        let body: gpui_kit::AnyElement = match forensics_state {
            ForensicsLoadState::Loading => h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .p_2()
                .rounded(rt.r_box(6.0))
                .bg(pal.bg_app)
                .child(Spinner::new().xsmall())
                .child(
                    div()
                        .text_size(rt.fs(11.4))
                        .text_color(pal.text_sec)
                        .child(locale.pick(
                            "Loading Most Replayed retention peaks & Storyboard metadata (0 quota)...",
                            "正在懒加载 Most Replayed 留存波峰与 Storyboard 规格（0 API 配额）...",
                        )),
                )
                .into_any_element(),

            ForensicsLoadState::NotLoaded => v_flex()
                .w_full()
                .gap_2()
                .p_2p5()
                .rounded(rt.r_box(6.0))
                .bg(pal.bg_app)
                .border_1()
                .border_color(pal.border)
                .child(
                    div()
                        .text_size(rt.fs(11.4))
                        .line_height(relative(1.4))
                        .text_color(pal.text_sec)
                        .child(locale.pick(
                            "On-demand single-video probe for YouTube's Most Replayed heatmap (Top 3 replay peaks bound to script), Storyboard sprite spec, and optional SponsorBlock.",
                            "单视频按需懒加载 YouTube Most Replayed 真实回看热力曲线（自动绑定 Top 3 波峰原话）、Storyboard 预览规格与可选 SponsorBlock 标注（0 API 配额）。",
                        )),
                )
                .child(
                    Button::new("btn-fetch-forensics")
                        .outline()
                        .xsmall()
                        .icon(IconName::Activity)
                        .label(locale.pick(
                            "Fetch Retention Peaks & Signals (0 Quota)",
                            "按需提取真实留存波峰与信号 (0 配额)",
                        ))
                        .on_click(|_, _, cx| {
                            GlobalStore::get(cx).update(cx, |store, cx| {
                                store.fetch_forensics_for_selected(false, cx);
                            });
                        }),
                )
                .into_any_element(),

            ForensicsLoadState::Loaded {
                has_heatmap: true, ..
            } => {
                if let Some(raw_curve) = forensics.and_then(|f| f.heatmap.as_ref())
                    && !raw_curve.buckets.is_empty()
                {
                    let mut curve = raw_curve.clone();
                    bind_retention_peaks(&mut curve, transcript, chapters, comment_insights);

                    v_flex()
                        .w_full()
                        .gap_2()
                        .when_some(
                            self.render_progressive_film_study_strip(
                                snap,
                                chapters,
                                comment_insights,
                                transcript_loaded,
                                rt,
                                cx,
                            ),
                            gpui_kit::ParentElement::child,
                        )
                        .children(curve.peak_windows.iter().enumerate().map(|(ix, peak)| {
                            let rank_color = match peak.rank {
                                1 => pal.hot,
                                2 => pal.accent,
                                _ => pal.cyan,
                            };
                            let range_lbl = peak.time_range_label();
                            let jump_ts = peak.peak_timestamp_label();
                            let row_id = SharedString::from(format!(
                                "retention-peak-row-{}-{ix}",
                                video.video_id
                            ));
                            let copy_id = SharedString::from(format!(
                                "copy-retention-peak-{}-{ix}",
                                video.video_id
                            ));
                            let copy_val = match peak.transcript_excerpt.as_deref() {
                                Some(q) if !q.trim().is_empty() => format!(
                                    "#{} [{}] ({}%): {}",
                                    peak.rank,
                                    range_lbl,
                                    peak.intensity_pct(),
                                    q.trim()
                                ),
                                _ => format!(
                                    "#{} [{}] ({}%)",
                                    peak.rank,
                                    range_lbl,
                                    peak.intensity_pct()
                                ),
                            };
                            let copy_fallback = copy_val.clone();

                            v_flex()
                                .id(row_id)
                                .test_support()
                                .w_full()
                                .gap_1()
                                .p_2()
                                .rounded(rt.r_box(6.0))
                                .bg(pal.bg_app)
                                .border_1()
                                .border_color(pal.border)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_1p5()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .min_w_0()
                                                .flex_1()
                                                .flex_wrap()
                                                .child(
                                                    div()
                                                        .px(px(5.0))
                                                        .py(px(1.0))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.bg_elevated)
                                                        .border_1()
                                                        .border_color(rank_color)
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(9.8))
                                                        .font_bold()
                                                        .text_color(rank_color)
                                                        .child(format!("#{}", peak.rank)),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "retention-peak-jump-{}-{ix}",
                                                            video.video_id
                                                        )))
                                                        .px(px(5.5))
                                                        .py(px(1.0))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.bg_elevated)
                                                        .cursor_pointer()
                                                        .hover(|s| s.text_color(pal.accent))
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.2))
                                                        .font_semibold()
                                                        .text_color(pal.cyan)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if transcript_loaded {
                                                                    this.jump_to_script_timestamp(
                                                                        &jump_ts, window, cx,
                                                                    );
                                                                } else {
                                                                    cx.write_to_clipboard(
                                                                        ClipboardItem::new_string(
                                                                            copy_fallback.clone(),
                                                                        ),
                                                                    );
                                                                    window.push_notification(
                                                                        (
                                                                            NotificationType::Success,
                                                                            locale.pick(
                                                                                "Retention peak copied",
                                                                                "已复制留存波峰时间窗",
                                                                            ),
                                                                        ),
                                                                        cx,
                                                                    );
                                                                }
                                                            },
                                                        ))
                                                        .child(format!("[{range_lbl}]")),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.0))
                                                        .font_bold()
                                                        .text_color(pal.text_sec)
                                                        .child(format!("{}%", peak.intensity_pct())),
                                                )
                                                .when_some(
                                                    peak.comment_anchor_sec,
                                                    |el, _anchor_sec| {
                                                        el.child(
                                                            div()
                                                                .font_family(mono_font.clone())
                                                                .text_size(rt.fs(9.6))
                                                                .text_color(pal.cyan)
                                                                .child(format!(
                                                                    "x{} · {}",
                                                                    peak.comment_anchor_mentions,
                                                                    format_compact_views(
                                                                        peak.comment_anchor_likes
                                                                    )
                                                                )),
                                                        )
                                                    },
                                                )
                                                .when_some(
                                                    peak.chapter_title.clone(),
                                                    |el, ch_title| {
                                                        el.child(
                                                            div()
                                                                .min_w_0()
                                                                .text_size(rt.fs(10.0))
                                                                .text_color(pal.text_muted)
                                                                .truncate()
                                                                .child(ch_title),
                                                        )
                                                    },
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child({
                                                    let vid_for_peak = video.clone();
                                                    let peak_title = format!(
                                                        "Peak #{} [{}]: {}",
                                                        peak.rank,
                                                        range_lbl,
                                                        peak.chapter_title
                                                            .as_deref()
                                                            .unwrap_or(&video.title)
                                                    );
                                                    let peak_body = peak
                                                        .transcript_excerpt
                                                        .clone()
                                                        .unwrap_or_else(|| copy_val.clone());
                                                    let peak_note = format!(
                                                        "Most Replayed {}% intensity",
                                                        peak.intensity_pct()
                                                    );
                                                    let peak_start = peak.start_sec;
                                                    let peak_end = peak.end_sec;
                                                    Button::new(SharedString::from(format!(
                                                        "btn-clip-peak-{ix}"
                                                    )))
                                                    .ghost()
                                                    .xsmall()
                                                    .icon(IconName::Scissors)
                                                    .tooltip(locale.pick(
                                                        "Clip peak to Swipe Library",
                                                        "剪藏此留存波峰到元件库",
                                                    ))
                                                    .on_click(move |_, window, cx| {
                                                        if !window.has_active_dialog(cx) {
                                                            let draft =
                                                                Self::build_swipe_atom_prefill(
                                                                    &vid_for_peak,
                                                                    SwipeAtomKind::PeakClip,
                                                                    peak_title.clone(),
                                                                    peak_body.clone(),
                                                                    peak_note.clone(),
                                                                    Some(peak_start),
                                                                    Some(peak_end),
                                                                );
                                                            let _ = open_swipe_atom_dialog(
                                                                draft, false, window, cx,
                                                            );
                                                        }
                                                    })
                                                })
                                                .child(Clipboard::new(copy_id).value(copy_val)),
                                        ),
                                )
                                .when_some(peak.transcript_excerpt.clone(), |el, quote| {
                                    el.child(
                                        div()
                                            .w_full()
                                            .text_size(rt.fs(11.4))
                                            .line_height(relative(1.4))
                                            .text_color(pal.text)
                                            .child(format!("\"{quote}\"")),
                                    )
                                })
                        }))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            }

            ForensicsLoadState::Loaded {
                has_heatmap: false, ..
            }
            | ForensicsLoadState::Degraded { .. } => {
                let degraded_reason = match forensics_state {
                    ForensicsLoadState::Degraded { reason } if !reason.is_empty() => {
                        Some(reason.clone())
                    }
                    _ => None,
                };
                v_flex()
                    .id("inspector-retention-fallback-notice")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2p5()
                    .rounded(rt.r_box(6.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(rt.fs(11.4))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::Info).size(px(12.5)))
                            .child(locale.pick(
                                "Official Most Replayed curve unavailable on this video",
                                "该视频暂未生成官方 Most Replayed 热力曲线",
                            )),
                    )
                    .child(
                        div()
                            .text_size(rt.fs(10.8))
                            .line_height(relative(1.4))
                            .text_color(pal.text_muted)
                            .child(locale.pick(
                                "Gracefully falling back to official chapters & comment timestamp hotspots (common on newer or smaller-volume uploads).",
                                "已平滑降级：请参考官方章节与评论区时间戳共鸣热点（新片或播放量较小的视频常见此情况）。",
                            )),
                    )
                    .when_some(degraded_reason, |el, msg| {
                        el.child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_muted)
                                .truncate()
                                .child(msg),
                        )
                    })
                    .when_some(
                        self.render_progressive_film_study_strip(
                            snap,
                            chapters,
                            comment_insights,
                            transcript_loaded,
                            rt,
                            cx,
                        ),
                        gpui_kit::ParentElement::child,
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .id("inspector-retention-peaks-card")
            .test_support()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(rt.r_box(8.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border)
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
                            .min_w_0()
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.5))
                            .font_bold()
                            .text_color(pal.text)
                            .child(
                                Icon::new(IconName::Flame)
                                    .size(px(12.5))
                                    .text_color(pal.hot),
                            )
                            .child(locale.pick("MOST REPLAYED PEAKS", "真实留存波峰 (TOP 3)")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .when_some(badge_label, |el, lbl| {
                                el.child(
                                    div()
                                        .font_family(mono_font)
                                        .text_size(rt.fs(9.8))
                                        .text_color(pal.text_muted)
                                        .child(lbl),
                                )
                            })
                            .when(show_refresh, |el| {
                                el.child(
                                    Button::new("btn-refresh-forensics")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::RefreshCw)
                                        .tooltip(locale.pick(
                                            "Refresh Most Replayed & Storyboard (0 Quota)",
                                            "重新拉取留存曲线与预览规格 (0 配额)",
                                        ))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.fetch_forensics_for_selected(true, cx);
                                            });
                                        }),
                                )
                            }),
                    ),
            )
            .child(body)
    }

    fn render_pacing_and_signals_card(
        video: &VideoOutlier,
        forensics: Option<&VideoForensicsExt>,
        transcript: &[TranscriptSegment],
        chapters: &[VideoChapter],
        rt: &InspectorRenderTheme<'_>,
    ) -> Option<impl IntoElement> {
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let pacing = forensics
            .and_then(|f| f.pacing.clone())
            .or_else(|| compute_pacing_telemetry(transcript));
        let sponsor_summary = forensics
            .and_then(|f| summarize_sponsor_segments(&f.sponsor_segments, video.duration_sec));
        let prod_hints = forensics
            .filter(|f| !f.production_hints.is_empty())
            .map_or_else(
                || extract_production_hints(video, chapters, transcript),
                |f| f.production_hints.clone(),
            );

        if pacing.is_none() && sponsor_summary.is_none() && prod_hints.is_empty() {
            return None;
        }

        Some(
            v_flex()
                .id("inspector-pacing-reference-card")
                .test_support()
                .w_full()
                .gap_2()
                .p_3()
                .rounded(rt.r_box(8.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border)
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
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.5))
                                .font_bold()
                                .text_color(pal.text)
                                .child(
                                    Icon::new(IconName::Activity)
                                        .size(px(12.5))
                                        .text_color(pal.cyan),
                                )
                                .child(
                                    locale.pick("PACING & FORMAT REFERENCE", "节奏与制作形态参考"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(9.6))
                                .text_color(pal.text_muted)
                                .child(locale.pick("Neutral · Not a Score", "客观参考 · 非打分")),
                        ),
                )
                .when_some(pacing, |el, p| {
                    let unit_lbl = p.unit.short_label(locale);
                    el.child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("0-45s Hook", "前45秒语速")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.6))
                                            .font_bold()
                                            .text_color(pal.cyan)
                                            .truncate()
                                            .child(format!("{} {unit_lbl}", p.hook_pace as u64)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("0:45+ Body", "正片语速")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.6))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .truncate()
                                            .child(format!("{} {unit_lbl}", p.body_pace as u64)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded(rt.r_box(6.0))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        div()
                                            .text_size(rt.fs(9.8))
                                            .text_color(pal.text_muted)
                                            .child(locale.pick("Proof / Gap", "实证 / 停顿")),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(11.2))
                                            .font_bold()
                                            .text_color(pal.text_sec)
                                            .truncate()
                                            .child(format!(
                                                "{:.1}/m · {:.1}s",
                                                p.numeric_density_per_min, p.avg_gap_sec
                                            )),
                                    ),
                            ),
                    )
                    .when(!p.opening_15s_excerpt.trim().is_empty(), |inner| {
                        inner.child(
                            v_flex()
                                .w_full()
                                .gap_0p5()
                                .px_2()
                                .py_1p5()
                                .rounded(rt.r_box(6.0))
                                .bg(pal.bg_app)
                                .border_1()
                                .border_color(pal.border)
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(rt.fs(9.6))
                                        .font_semibold()
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "00:00 - 00:15 CLICK-TO-HOOK CHECK",
                                            "前 15 秒标题承诺兑现速览",
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(rt.fs(11.0))
                                        .line_height(relative(1.38))
                                        .text_color(pal.text_sec)
                                        .child(format!("\"{}\"", p.opening_15s_excerpt.trim())),
                                ),
                        )
                    })
                })
                .when_some(sponsor_summary, |el, sb| {
                    let cut_in = sb
                        .first_sponsor_timestamp_label()
                        .unwrap_or_else(|| "-".to_owned());
                    let ratio_txt = sb
                        .effective_content_ratio_pct
                        .map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"));
                    el.child(
                        h_flex()
                            .id("inspector-sponsorblock-strip")
                            .test_support()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(rt.r_box(6.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.streak_bg)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .min_w_0()
                                    .text_size(rt.fs(10.6))
                                    .font_semibold()
                                    .text_color(pal.text)
                                    .child(
                                        Icon::new(IconName::ShieldCheck)
                                            .size(px(12.0))
                                            .text_color(pal.streak_bg),
                                    )
                                    .child(format!(
                                        "SponsorBlock · {} {cut_in} ({:.0}s)",
                                        locale.pick("cut-in", "首次切入"),
                                        sb.total_skippable_sec
                                    )),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.4))
                                    .font_bold()
                                    .text_color(pal.cyan)
                                    .child(format!(
                                        "{} {ratio_txt}",
                                        locale.pick("Effective", "干货占比")
                                    )),
                            ),
                    )
                })
                .when(!prod_hints.is_empty(), |el| {
                    el.child(
                        h_flex()
                            .id("inspector-production-hints-row")
                            .test_support()
                            .w_full()
                            .flex_wrap()
                            .gap_1()
                            .children(prod_hints.into_iter().map(|hint| {
                                div()
                                    .px(px(6.5))
                                    .py(px(1.5))
                                    .rounded(rt.r_pill(4.5))
                                    .bg(pal.bg_app)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(rt.fs(10.0))
                                    .text_color(pal.text_sec)
                                    .child(hint.label(locale))
                            })),
                    )
                }),
        )
    }

    // ── Step 3.2: Progressive Retention Curve & Storyboard Hover Strip ──

    fn render_progressive_film_study_strip(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        chapters: &[VideoChapter],
        comment_insights: &CommentInsights,
        transcript_loaded: bool,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let video = snap.video;
        let forensics = snap.forensics;
        let transcript: &[TranscriptSegment] =
            snap.materials.map_or(&[], |m| m.transcript.as_slice());
        let heatmap = forensics.and_then(|f| f.heatmap.as_ref());
        let has_storyboard = forensics.and_then(|f| f.storyboard.as_ref()).is_some();

        if heatmap.is_none()
            && chapters.is_empty()
            && comment_insights.timestamp_anchors.is_empty()
            && !has_storyboard
        {
            return None;
        }

        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;

        let bins =
            build_film_study_strip_bins(video.duration_sec, heatmap, chapters, comment_insights);

        // Choose active hovered/pinned bin, or default highlight the highest replay bin for instant glanceability
        let default_peak_idx = bins
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                a.intensity
                    .partial_cmp(&b.intensity)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map_or(0, |(ix, _)| ix);
        let selected_idx = self
            .strip_active_bin
            .or(self.strip_pinned_bin)
            .unwrap_or(default_peak_idx)
            .min(bins.len().saturating_sub(1));
        let active_bin = &bins[selected_idx];

        let active_ts = active_bin.timestamp_label();
        let active_ts_for_jump = active_ts.clone();
        let active_spoken =
            find_transcript_excerpt_at(transcript, active_bin.center_sec.max(0.0).floor() as u32);
        let active_chapter = active_bin.chapter_title.clone();
        let active_comment =
            active_bin
                .comment_quote
                .as_ref()
                .map(|q| match active_bin.comment_author.as_deref() {
                    Some(author) if !author.is_empty() => format!("@{author}: {q}"),
                    _ => q.clone(),
                });
        let sb_cache = self.storyboard_cache.clone();
        let preview_path =
            if self.strip_preview_video_id.as_deref() == Some(video.video_id.as_str()) {
                self.strip_preview_frame_path.clone()
            } else {
                None
            };
        let is_loading_frame = self.strip_preview_loading
            && self.strip_preview_video_id.as_deref() == Some(video.video_id.as_str());
        let sb_frame_r = rt.r_box(5.0);
        let fallback_bg = pal.bg_elevated;
        let fallback_ink = pal.text_muted;
        let ts_badge_for_fb = active_ts.clone();
        let mono_for_fb = mono_font.clone();

        let storyboard_slot = div()
            .id("inspector-storyboard-frame-box")
            .test_support()
            .relative()
            .w(px(144.0))
            .h(px(81.0))
            .flex_shrink_0()
            .rounded(sb_frame_r)
            .overflow_hidden()
            .bg(fallback_bg)
            .border_1()
            .border_color(pal.border)
            .map(|slot| {
                if let Some(frame_path) = preview_path {
                    slot.child(
                        img(frame_path)
                            .image_cache(&sb_cache)
                            .id("inspector-storyboard-frame-img")
                            .absolute()
                            .inset_0()
                            .w_full()
                            .h_full()
                            .aspect_ratio(16.0 / 9.0)
                            .rounded(sb_frame_r)
                            .object_fit(ObjectFit::Cover)
                            .with_fallback(move || {
                                v_flex()
                                    .size_full()
                                    .rounded(sb_frame_r)
                                    .bg(fallback_bg)
                                    .items_center()
                                    .justify_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(IconName::Film)
                                            .size(px(16.0))
                                            .text_color(fallback_ink),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_for_fb.clone())
                                            .text_size(px(10.0))
                                            .text_color(fallback_ink)
                                            .child(ts_badge_for_fb.clone()),
                                    )
                                    .into_any_element()
                            })
                            .test_support(),
                    )
                } else if is_loading_frame {
                    slot.child(
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .child(Spinner::new().xsmall())
                            .child(
                                div()
                                    .font_family(mono_for_fb)
                                    .text_size(px(9.5))
                                    .text_color(fallback_ink)
                                    .child(ts_badge_for_fb),
                            ),
                    )
                } else {
                    slot.child(
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .px_1p5()
                            .child(Icon::new(IconName::Film).size(px(16.0)).text_color(
                                if has_storyboard {
                                    pal.accent
                                } else {
                                    fallback_ink
                                },
                            ))
                            .child(
                                div()
                                    .font_family(mono_for_fb)
                                    .text_size(px(9.5))
                                    .text_color(fallback_ink)
                                    .text_center()
                                    .child(if has_storyboard {
                                        locale.pick("Hover bar -> frame", "悬停条看画面帧")
                                    } else {
                                        locale.pick("No storyboard", "暂无雪碧图")
                                    }),
                            ),
                    )
                }
            });

        let has_heatmap_any = heatmap.is_some_and(|h| !h.buckets.is_empty());
        let storyboard_meta = forensics
            .and_then(|f| f.storyboard.as_ref())
            .and_then(|sb| sb.best_level())
            .map(|lvl| {
                format!(
                    "Storyboard {}x{} ({}f)",
                    lvl.frame_width, lvl.frame_height, lvl.frame_count
                )
            });

        Some(
            v_flex()
                .id("inspector-film-study-strip")
                .test_support()
                .w_full()
                .gap_1p5()
                .child(
                    // 40-bin 120Hz interactive retention scrubber (Zero-Green palette)
                    v_flex()
                        .id("inspector-heatmap-sparkline")
                        .test_support()
                        .w_full()
                        .gap_1()
                        .p_2()
                        .rounded(rt.r_box(6.0))
                        .bg(pal.bg_app)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .id("inspector-film-strip-track")
                                .w_full()
                                .h(px(34.0))
                                .items_end()
                                .gap(px(1.5))
                                .children(bins.iter().map(|bin| {
                                    let ix = bin.index;
                                    let is_selected = ix == selected_idx;
                                    let bar_h = ((bin.intensity as f32) * 24.0).clamp(3.0, 24.0);
                                    let bar_col = if is_selected {
                                        pal.accent
                                    } else if bin.has_heatmap_data && bin.intensity >= 0.80 {
                                        pal.hot
                                    } else if bin.has_heatmap_data && bin.intensity >= 0.50 {
                                        pal.cyan
                                    } else {
                                        pal.bar_base
                                    };
                                    let jump_ts = bin.timestamp_label();

                                    v_flex()
                                        .id(SharedString::from(format!("film-strip-bin-{ix}")))
                                        .test_support()
                                        .flex_1()
                                        .h_full()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(2.0))
                                        .cursor_pointer()
                                        .when(bin.is_chapter_start, |el| {
                                            el.border_l_1().border_color(pal.text_sec)
                                        })
                                        .on_hover(cx.listener(
                                            move |this, hovered: &bool, window, cx| {
                                                if *hovered {
                                                    this.preview_film_strip_bin(
                                                        ix, false, window, cx,
                                                    );
                                                }
                                            },
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.preview_film_strip_bin(ix, true, window, cx);
                                            if transcript_loaded {
                                                this.jump_to_script_timestamp(&jump_ts, window, cx);
                                            }
                                        }))
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(bar_h.round()))
                                                .rounded_t(px(1.5))
                                                .bg(bar_col),
                                        )
                                        .child(
                                            div()
                                                .h(px(4.0))
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(bin.comment_mentions > 0, |el| {
                                                    el.child(
                                                        div().size(px(4.0)).rounded(px(99.0)).bg(
                                                            if is_selected {
                                                                pal.accent
                                                            } else {
                                                                pal.cyan
                                                            },
                                                        ),
                                                    )
                                                }),
                                        )
                                })),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(9.4))
                                .text_color(pal.text_muted)
                                .child("00:00")
                                .child(storyboard_meta.unwrap_or_else(|| {
                                    locale
                                        .pick(
                                            "Hover -> frame · Click -> jump",
                                            "悬停看帧 · 点击跳字幕",
                                        )
                                        .to_owned()
                                }))
                                .child(video.duration_fmt.clone()),
                        ),
                )
                .child(
                    // Live Hover / Pinned Storyboard + Spoken Line + Comment Anchor Bubble
                    h_flex()
                        .id("inspector-storyboard-preview")
                        .test_support()
                        .w_full()
                        .items_start()
                        .gap_2p5()
                        .p_2()
                        .rounded(rt.r_box(6.0))
                        .bg(pal.bg_app)
                        .border_1()
                        .border_color(if self.strip_active_bin.is_some() {
                            pal.accent
                        } else {
                            pal.border
                        })
                        .child(storyboard_slot)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_1p5()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .flex_wrap()
                                                .child(
                                                    div()
                                                        .px(px(5.5))
                                                        .py(px(1.0))
                                                        .rounded(rt.r_pill(4.0))
                                                        .bg(pal.accent)
                                                        .font_family(mono_font.clone())
                                                        .text_size(rt.fs(10.0))
                                                        .font_bold()
                                                        .text_color(pal.accent_fg)
                                                        .child(format!("[{active_ts}]")),
                                                )
                                                .when(has_heatmap_any, |el| {
                                                    el.child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(10.0))
                                                            .font_bold()
                                                            .text_color(
                                                                if active_bin.intensity >= 0.80 {
                                                                    pal.hot
                                                                } else {
                                                                    pal.cyan
                                                                },
                                                            )
                                                            .child(format!(
                                                                "{}%",
                                                                active_bin.intensity_pct()
                                                            )),
                                                    )
                                                })
                                                .when(active_bin.comment_mentions > 0, |el| {
                                                    el.child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(rt.fs(9.6))
                                                            .text_color(pal.cyan)
                                                            .child(format!(
                                                                "x{} · {}",
                                                                active_bin.comment_mentions,
                                                                format_compact_views(
                                                                    active_bin.comment_likes
                                                                )
                                                            )),
                                                    )
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child({
                                                    let vid_for_strip = video.clone();
                                                    let strip_title = format!(
                                                        "Clip [{active_ts}]: {}",
                                                        active_chapter
                                                            .as_deref()
                                                            .unwrap_or(&video.title)
                                                    );
                                                    let strip_body = active_spoken
                                                        .clone()
                                                        .or_else(|| active_comment.clone())
                                                        .unwrap_or_default();
                                                    let strip_note = if has_heatmap_any {
                                                        format!(
                                                            "Film-study strip [{active_ts}] · {}% replay intensity",
                                                            active_bin.intensity_pct()
                                                        )
                                                    } else {
                                                        format!("Film-study strip [{active_ts}]")
                                                    };
                                                    let s_start = active_bin.start_sec;
                                                    let s_end = active_bin.end_sec;
                                                    Button::new("btn-strip-clip-peak")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::Scissors)
                                                        .label(locale.pick("Clip", "剪藏"))
                                                        .on_click(move |_, window, cx| {
                                                            if !window.has_active_dialog(cx) {
                                                                let draft =
                                                                    Self::build_swipe_atom_prefill(
                                                                        &vid_for_strip,
                                                                        SwipeAtomKind::PeakClip,
                                                                        strip_title.clone(),
                                                                        strip_body.clone(),
                                                                        strip_note.clone(),
                                                                        Some(s_start),
                                                                        Some(s_end),
                                                                    );
                                                                let _ = open_swipe_atom_dialog(
                                                                    draft, false, window, cx,
                                                                );
                                                            }
                                                        })
                                                })
                                                .when(transcript_loaded, |el| {
                                                    el.child(
                                                        Button::new("btn-strip-jump-script")
                                                            .outline()
                                                            .xsmall()
                                                            .label(locale.pick("Jump", "跳转"))
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.jump_to_script_timestamp(
                                                                        &active_ts_for_jump,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    )
                                                }),
                                        ),
                                )
                                .when_some(active_chapter, |el, ch_title| {
                                    el.child(
                                        div()
                                            .text_size(rt.fs(10.6))
                                            .font_semibold()
                                            .text_color(pal.text)
                                            .truncate()
                                            .child(ch_title),
                                    )
                                })
                                .when_some(active_spoken, |el, quote| {
                                    el.child(
                                        div()
                                            .text_size(rt.fs(10.8))
                                            .line_height(relative(1.35))
                                            .line_clamp(2)
                                            .text_color(pal.text_sec)
                                            .child(quote),
                                    )
                                })
                                .when_some(active_comment, |el, cmt| {
                                    el.child(
                                        div()
                                            .text_size(rt.fs(10.2))
                                            .line_height(relative(1.3))
                                            .line_clamp(2)
                                            .text_color(pal.cyan)
                                            .child(cmt),
                                    )
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_script_tab(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let transcript_state = snap.transcript_state;
        let materials = snap.materials;
        let forensics = snap.forensics;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let chapters = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
            if parsed.is_empty() {
                forensics.map_or_else(Vec::new, |f| f.chapters.clone())
            } else {
                parsed
            }
        };
        let comments_slice: &[HotComment] = materials.map_or(&[], |m| m.comments.as_slice());
        let comment_insights = extract_comment_insights(comments_slice, Some(video.duration_sec));
        let transcript_slice: &[TranscriptSegment] =
            materials.map_or(&[], |m| m.transcript.as_slice());

        match transcript_state {
            TranscriptLoadState::Extracting => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
                    rt,
                    cx,
                ))
                .when_some(
                    Self::render_pacing_and_signals_card(
                        video,
                        forensics,
                        transcript_slice,
                        &chapters,
                        rt,
                    ),
                    gpui_kit::ParentElement::child,
                )
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    h_flex()
                        .id("inspector-transcript-extracting-card")
                        .test_support()
                        .w_full()
                        .items_center()
                        .gap_2p5()
                        .p_3p5()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(Spinner::new().small())
                        .child(
                            div()
                                .flex_1()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(locale.pick(
                                    "Extracting timeline transcript & 00:00 - 00:45 Golden Hook (0 API quota)...",
                                    "正在零配额提取时间轴逐字稿与 00:00 - 00:45 黄金开场区...",
                                )),
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::NotLoaded => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
                    rt,
                    cx,
                ))
                .when_some(
                    Self::render_pacing_and_signals_card(
                        video,
                        forensics,
                        transcript_slice,
                        &chapters,
                        rt,
                    ),
                    gpui_kit::ParentElement::child,
                )
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap_2p5()
                        .p_4()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .text_size(rt.fs(12.5))
                                .font_bold()
                                .text_color(pal.text)
                                .child(Icon::new(IconName::FileText).size(px(14.0)))
                                .child(locale.pick(
                                    "Zero-Quota Timeline Transcript",
                                    "零配额时间轴字幕与黄金前 45 秒提取",
                                )),
                        )
                        .child(
                            div()
                                .text_size(rt.fs(11.8))
                                .text_color(pal.text_sec)
                                .child(locale.pick(
                                    "Extracts timedtext captions directly (with yt-dlp fallback), isolates the 00:00 - 00:45 opening retention hook, and caches offline in SQLite.",
                                    "直接提取视频公开时间轴字幕（含本地 yt-dlp 兜底），自动隔离前 45 秒黄金留存钩子并写入 SQLite 离线缓存（0 API 配额消耗）。",
                                )),
                        )
                        .child(
                            Button::new("btn-extract-transcript")
                                .primary()
                                .small()
                                .icon(IconName::FileText)
                                .label(locale.pick(
                                    "Extract Timeline Transcript (0 Quota)",
                                    "立即提取时间轴逐字稿 (0 配额)",
                                ))
                                .on_click(|_, _, cx| {
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        store.fetch_transcript_for_selected(false, cx);
                                    });
                                }),
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::Unavailable { reason } => v_flex()
                .w_full()
                .gap_3()
                .p_3p5()
                .child(self.render_retention_peaks_card(
                    snap,
                    &chapters,
                    &comment_insights,
                    false,
                    rt,
                    cx,
                ))
                .when_some(
                    Self::render_pacing_and_signals_card(
                        video,
                        forensics,
                        transcript_slice,
                        &chapters,
                        rt,
                    ),
                    gpui_kit::ParentElement::child,
                )
                .when(!chapters.is_empty(), |el| {
                    el.child(Self::render_chapters_card(
                        &video.video_id,
                        &chapters,
                        false,
                        rt,
                        cx,
                    ))
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap_2p5()
                        .p_4()
                        .rounded(rt.r_box(8.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .text_size(rt.fs(12.5))
                                .font_bold()
                                .text_color(pal.text)
                                .child(Icon::new(IconName::Info).size(px(14.0)))
                                .child(locale.pick(
                                    "No Public Captions on This Video",
                                    "该视频暂无公开时间轴字幕",
                                )),
                        )
                        .child(
                            div()
                                .text_size(rt.fs(11.8))
                                .line_height(relative(1.45))
                                .text_color(pal.text_sec)
                                .child(locale.pick(
                                    "No open or auto-generated caption track was found. Forensic teardown degrades cleanly: switch to the Prompt tab to generate a complete teardown using the Thumbnail, Title, 15-Upload Math, and Hot Comments.",
                                    "未检测到公开字幕轨或自动字幕。系统已平滑降级：你仍可直接前往「AI 指令」标签页，基于封面、标题、近 15 期异常数据与高赞热评生成完整拆解 Prompt。",
                                )),
                        )
                        .when(!reason.is_empty(), |el| {
                            el.child(
                                div()
                                    .p_2()
                                    .rounded(rt.r_pill(5.0))
                                    .bg(pal.bg_app)
                                    .font_family(mono_font)
                                    .text_size(rt.fs(10.5))
                                    .text_color(pal.text_muted)
                                    .child(reason.clone()),
                            )
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    Button::new("btn-retry-transcript")
                                        .outline()
                                        .small()
                                        .icon(IconName::RefreshCw)
                                        .label(locale.pick("Retry Extract", "重试提取"))
                                        .on_click(|_, _, cx| {
                                            GlobalStore::get(cx).update(cx, |store, cx| {
                                                store.fetch_transcript_for_selected(true, cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("btn-fallback-go-prompt")
                                        .primary()
                                        .small()
                                        .icon(IconName::Terminal)
                                        .label(locale.pick(
                                            "Open Prompt Studio",
                                            "前往 AI 指令生成",
                                        ))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.switch_tab(InspectorTab::Prompt, window, cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),

            TranscriptLoadState::Loaded { from_cache } => {
                let segments: &[TranscriptSegment] = transcript_slice;
                let filter_kw = self.transcript_filter_input.read(cx).value();
                let (hook_segs, full_segs) =
                    filter_transcript_segments(segments, filter_kw.as_ref());
                let raw_all = format_raw_transcript(segments);
                let hook_only_raw: String = segments
                    .iter()
                    .filter(|seg| seg.is_golden_hook)
                    .map(|seg| format!("[{}] {}", seg.timestamp_label(), seg.text))
                    .collect::<Vec<_>>()
                    .join("\n");

                v_flex()
                    .w_full()
                    .gap_3()
                    .p_3p5()
                    .child(
                        // Filter Input + Copy Raw Transcript Button
                        v_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .id("inspector-transcript-filter-box")
                                            .flex_1()
                                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                            .on_mouse_down_out(cx.listener(
                                                |this, _, window, cx| {
                                                    if this
                                                        .transcript_filter_input
                                                        .focus_handle(cx)
                                                        .is_focused(window)
                                                    {
                                                        window.blur(cx);
                                                    }
                                                },
                                            ))
                                            .child(fixed_height_input(
                                                Input::new(&self.transcript_filter_input)
                                                    .id("inspector-transcript-filter")
                                                    .cleanable(true)
                                                    .prefix(
                                                        Icon::new(IconName::Search).size(px(13.5)),
                                                    ),
                                                rt.sp(FILTER_CONTROL_HEIGHT),
                                            )),
                                    )
                                    .child(
                                        Button::new("btn-copy-raw-transcript")
                                            .outline()
                                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                                            .icon(IconName::Copy)
                                            .label(locale.pick("Copy Raw", "复制全文"))
                                            .on_click(move |_, window, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    raw_all.clone(),
                                                ));
                                                window.push_notification(
                                                    (
                                                        NotificationType::Success,
                                                        locale.pick(
                                                            "Raw timeline transcript copied to clipboard",
                                                            "已将完整带时间戳逐字稿复制到剪贴板",
                                                        ),
                                                    ),
                                                    cx,
                                                );
                                            }),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.5))
                                    .text_color(pal.text_muted)
                                    .child(format!(
                                        "{} / {} {}",
                                        full_segs.len(),
                                        segments.len(),
                                        locale.pick("timeline lines", "行时间轴字幕")
                                    ))
                                    .child(if *from_cache {
                                        locale.pick("SQLite Cached · 0 Quota", "SQLite 缓存 · 0 配额")
                                    } else {
                                        locale.pick("Extracted · 0 Quota", "已提取落盘 · 0 配额")
                                    }),
                            ),
                    )
                    .child(self.render_retention_peaks_card(
                        snap,
                        &chapters,
                        &comment_insights,
                        true,
                        rt,
                        cx,
                    ))
                    .when_some(
                        Self::render_pacing_and_signals_card(
                            video, forensics, segments, &chapters, rt,
                        ),
                        gpui_kit::ParentElement::child,
                    )
                    .when(!chapters.is_empty(), |el| {
                        el.child(Self::render_chapters_card(
                            &video.video_id,
                            &chapters,
                            true,
                            rt,
                            cx,
                        ))
                    })
                    .child(
                        // Isolated Highlight Box: 00:00 - 00:45 OPENING HOOK ZONE
                        v_flex()
                            .id("golden-hook-zone-box")
                            .w_full()
                            .gap_1p5()
                            .p_3()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.accent_soft)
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
                                            .font_family(mono_font.clone())
                                            .text_size(rt.fs(10.5))
                                            .font_bold()
                                            .text_color(pal.text)
                                            .child(
                                                Icon::new(IconName::Zap)
                                                    .size(px(12.5))
                                                    .text_color(pal.hot),
                                            )
                                            .child(s.transcript_golden_hook),
                                    )
                                    .when(!hook_only_raw.is_empty(), |el| {
                                        let vid_for_hook = video.clone();
                                        let hook_body_clip = hook_only_raw.clone();
                                        let hook_title_clip =
                                            format!("Opening Hook: {}", video.title);
                                        el.child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    Button::new("btn-clip-golden-hook")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::Scissors)
                                                        .label(locale.pick("Clip", "剪藏"))
                                                        .on_click(move |_, window, cx| {
                                                            if !window.has_active_dialog(cx) {
                                                                let draft =
                                                                    Self::build_swipe_atom_prefill(
                                                                        &vid_for_hook,
                                                                        SwipeAtomKind::Hook,
                                                                        hook_title_clip.clone(),
                                                                        hook_body_clip.clone(),
                                                                        String::new(),
                                                                        Some(0.0),
                                                                        Some(45.0),
                                                                    );
                                                                let _ = open_swipe_atom_dialog(
                                                                    draft, false, window, cx,
                                                                );
                                                            }
                                                        }),
                                                )
                                                .child(
                                                    Clipboard::new("copy-golden-hook-zone")
                                                        .value(hook_only_raw)
                                                        .on_copied(move |_, window, cx| {
                                                            window.push_notification(
                                                                (
                                                                    NotificationType::Success,
                                                                    locale.pick(
                                                                        "00:00 - 00:45 opening hook copied",
                                                                        "已复制 00:00 - 00:45 黄金开场钩子逐字稿",
                                                                    ),
                                                                ),
                                                                cx,
                                                            );
                                                        }),
                                                ),
                                        )
                                    }),
                            )
                            .when(hook_segs.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(rt.fs(11.5))
                                        .text_color(pal.text_muted)
                                        .child(locale.pick(
                                            "No matching lines in 00:00 - 00:45 window.",
                                            "00:00 - 00:45 区间内无匹配字幕行。",
                                        )),
                                )
                            })
                            .children(hook_segs.iter().enumerate().map(|(ix, seg)| {
                                Self::render_transcript_row(
                                    seg,
                                    SharedString::from(format!(
                                        "hook-seg-{}-{ix}",
                                        video.video_id
                                    )),
                                    rt,
                                )
                            })),
                    )
                    .child(
                        // Full [MM:SS] Timeline Transcript Body
                        v_flex()
                            .w_full()
                            .gap_1()
                            .p_2p5()
                            .rounded(rt.r_box(8.0))
                            .bg(pal.bg_app)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .px(px(4.0))
                                    .pb_1()
                                    .border_b_1()
                                    .border_color(pal.border)
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.5))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(s.transcript_full_body),
                            )
                            .when(full_segs.is_empty(), |el| {
                                el.child(
                                    div()
                                        .p_3()
                                        .text_size(rt.fs(11.8))
                                        .text_color(pal.text_muted)
                                        .text_center()
                                        .child(locale.pick(
                                            "No transcript lines match current keyword filter.",
                                            "当前过滤关键词未命中任何字幕行。",
                                        )),
                                )
                            })
                            .children(full_segs.iter().enumerate().map(|(ix, seg)| {
                                Self::render_transcript_row(
                                    seg,
                                    SharedString::from(format!(
                                        "full-seg-{}-{ix}",
                                        video.video_id
                                    )),
                                    rt,
                                )
                            })),
                    )
                    .into_any_element()
            }
        }
    }

    // ── Tab 4 · Prompt (4 Bilingual Perspectives + Target Niche + Live Markdown Preview + Toast Copy, §6.10) ──

    fn render_prompt_tab(
        &self,
        snap: &InspectorVideoSnapshot<'_>,
        rt: &InspectorRenderTheme<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = snap.video;
        let comments_state = snap.comments_state;
        let transcript_state = snap.transcript_state;
        let forensics_state = snap.forensics_state;
        let materials = snap.materials;
        let forensics = snap.forensics;
        let has_api_key = rt.has_api_key;
        let locale = rt.locale;
        let mono_font = rt.mono_font.clone();
        let pal = rt.pal;
        let s = locale.strings();
        let comment_cnt = materials.map_or(0, |m| m.comments.len());
        let transcript_cnt = materials.map_or(0, |m| m.transcript.len());
        let comments_ready = matches!(comments_state, CommentsLoadState::Loaded { .. });
        let comments_loading = matches!(comments_state, CommentsLoadState::Loading);
        let transcript_ready =
            matches!(transcript_state, TranscriptLoadState::Loaded { .. }) && transcript_cnt > 0;
        let chapters_cnt = {
            let parsed = parse_description_chapters(&video.description, Some(video.duration_sec));
            if parsed.is_empty() {
                forensics.map_or(0, |f| f.chapters.len())
            } else {
                parsed.len()
            }
        };
        let comment_insights = extract_comment_insights(
            materials.map_or(&[], |m| m.comments.as_slice()),
            Some(video.duration_sec),
        );
        let signal_cnt =
            comment_insights.timestamp_anchors.len() + comment_insights.demand_signals.len();
        let retention_peak_cnt = forensics
            .and_then(|f| f.heatmap.as_ref())
            .map_or(0, |h| h.peak_windows.len());
        let forensics_loading = matches!(forensics_state, ForensicsLoadState::Loading);
        let forensics_not_loaded = matches!(forensics_state, ForensicsLoadState::NotLoaded);
        let has_pacing = forensics.and_then(|f| f.pacing.as_ref()).is_some() || transcript_ready;
        let has_sponsor = forensics.is_some_and(|f| !f.sponsor_segments.is_empty());
        let budget = self.transcript_budget;

        v_flex()
            .w_full()
            .gap_3()
            .p_3p5()
            .child(
                // 1. Forensic Perspective Template Dropdown (4 Bilingual Templates)
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(rt.fs(11.2))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(locale.pick(
                                "Forensic Teardown Perspective (4 Templates)",
                                "专业法医拆解视角模板（4 套双语母版）",
                            )),
                    )
                    .child(full_width_select_box(
                        rt.sp(FILTER_CONTROL_HEIGHT),
                        Select::new(&self.prompt_template_select)
                            .id("inspector-prompt-template-select")
                            .w_full()
                            .h(rt.sp(FILTER_CONTROL_HEIGHT)),
                    )),
            )
            .child(
                // 2. Target Adaptation Niche Optional Input
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_size(rt.fs(11.2))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(locale.pick(
                                "My Target Adaptation Niche (Optional)",
                                "我的目标改编赛道（可选）",
                            )),
                    )
                    .child(
                        div()
                            .id("inspector-target-niche-box")
                            .w_full()
                            .h(rt.sp(FILTER_CONTROL_HEIGHT))
                            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                if this.target_niche_input.focus_handle(cx).is_focused(window) {
                                    window.blur(cx);
                                }
                            }))
                            .child(fixed_height_input(
                                Input::new(&self.target_niche_input)
                                    .id("inspector-target-niche")
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Crosshair).size(px(13.5))),
                                rt.sp(FILTER_CONTROL_HEIGHT),
                            )),
                    ),
            )
            .child(
                // 3. Bundled Evidence Status Bar (with 1-click Hot Comments loader if not yet loaded)
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_sec)
                            .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.status_ok))
                            .child(locale.pick("15-Upload Math", "15期基线数据")),
                    )
                    .child(if comments_ready {
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_sec)
                            .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.status_ok))
                            .child(format!(
                                "{} ({comment_cnt})",
                                locale.pick("Hot Comments", "热评")
                            ))
                            .into_any_element()
                    } else if has_api_key {
                        Button::new("prompt-quick-load-comments")
                            .outline()
                            .xsmall()
                            .loading(comments_loading)
                            .icon(IconName::MessageSquare)
                            .label(locale.pick("+ Load Hot 20 (1 unit)", "+ 拉取热评 (1点)"))
                            .on_click(|_, _, cx| {
                                GlobalStore::get(cx).update(cx, |store, cx| {
                                    store.fetch_hot_comments_for_selected(false, cx);
                                });
                            })
                            .into_any_element()
                    } else {
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(pal.text_muted)
                            .child(locale.pick("Comments: Unloaded", "热评: 未加载"))
                            .into_any_element()
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(rt.r_pill(4.5))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .font_family(mono_font.clone())
                            .text_size(rt.fs(10.0))
                            .text_color(if transcript_ready {
                                pal.text_sec
                            } else {
                                pal.text_muted
                            })
                            .child(
                                div()
                                    .size(px(5.5))
                                    .rounded(px(99.0))
                                    .bg(if transcript_ready {
                                        pal.status_ok
                                    } else {
                                        pal.text_muted
                                    }),
                            )
                            .child(if transcript_ready {
                                format!(
                                    "{} ({transcript_cnt})",
                                    locale.pick("Hook+Script", "钩子+字幕")
                                )
                            } else {
                                locale
                                    .pick("No Captions (Degraded)", "无字幕 (已平滑降级)")
                                    .to_owned()
                            }),
                    )
                    .when(chapters_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.cyan))
                                .child(format!(
                                    "{} ({chapters_cnt})",
                                    locale.pick("Chapters", "官方章节")
                                )),
                        )
                    })
                    .when(signal_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.hot))
                                .child(format!(
                                    "{} ({signal_cnt})",
                                    locale.pick("Comment Signals", "评论矿脉")
                                )),
                        )
                    })
                    .when(retention_peak_cnt > 0, |el| {
                        el.child(
                            h_flex()
                                .id("prompt-evidence-retention-peaks")
                                .test_support()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.hot))
                                .child(format!(
                                    "{} ({retention_peak_cnt})",
                                    locale.pick("Retention Peaks", "留存波峰")
                                )),
                        )
                    })
                    .when(
                        retention_peak_cnt == 0 && (forensics_not_loaded || forensics_loading),
                        |el| {
                            el.child(
                                Button::new("prompt-quick-load-forensics")
                                    .outline()
                                    .xsmall()
                                    .loading(forensics_loading)
                                    .icon(IconName::Flame)
                                    .label(locale.pick(
                                        "+ Load Retention (0 Quota)",
                                        "+ 提取留存波峰 (0配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.fetch_forensics_for_selected(false, cx);
                                        });
                                    }),
                            )
                        },
                    )
                    .when(has_pacing, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.cyan))
                                .child(locale.pick("Pacing Ref", "语速参考")),
                        )
                    })
                    .when(has_sponsor, |el| {
                        el.child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .px(px(7.0))
                                .py(px(2.5))
                                .rounded(rt.r_pill(4.5))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .font_family(mono_font.clone())
                                .text_size(rt.fs(10.0))
                                .text_color(pal.text_sec)
                                .child(div().size(px(5.5)).rounded(px(99.0)).bg(pal.streak_bg))
                                .child("SponsorBlock"),
                        )
                    }),
            )
            .child(
                // 3b. Transcript Context Budget Toggle (Full Script vs Compact 12K)
                h_flex()
                    .id("inspector-transcript-budget-row")
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(rt.fs(11.0))
                            .font_semibold()
                            .text_color(pal.text_sec)
                            .child(locale.pick("Transcript Context", "逐字稿注入长度")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("btn-prompt-budget-full")
                                    .xsmall()
                                    .when(budget == TranscriptBudget::Full, Button::primary)
                                    .when(budget != TranscriptBudget::Full, Button::outline)
                                    .label(TranscriptBudget::Full.label(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_transcript_budget(
                                            TranscriptBudget::Full,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-prompt-budget-compact")
                                    .xsmall()
                                    .when(budget == TranscriptBudget::Compact12k, Button::primary)
                                    .when(budget != TranscriptBudget::Compact12k, Button::outline)
                                    .label(TranscriptBudget::Compact12k.label(locale))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_transcript_budget(
                                            TranscriptBudget::Compact12k,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(
                // 4. Primary CTA: Write to System Clipboard + Push Notification (§6.10)
                // Placed immediately below controls & evidence pills so 1-click copy requires zero extra scroll.
                Button::new("btn-copy-forensic-prompt")
                    .primary()
                    .w_full()
                    .h(rt.sp(PRIMARY_CTA_HEIGHT))
                    .icon(IconName::Copy)
                    .label(s.action_copy_prompt)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let prompt_markdown = this.build_current_forensic_prompt(cx);
                        let toast_msg = cx
                            .global::<GlobalStore>()
                            .read(cx)
                            .locale
                            .strings()
                            .toast_prompt_copied;
                        cx.write_to_clipboard(ClipboardItem::new_string(prompt_markdown));
                        window.push_notification((NotificationType::Success, toast_msg), cx);
                    })),
            )
            .child(
                // 4b. Tool-Agnostic Source Dossier 1-Click Copy / Export Strip (Step 4.3, 0 Extra Quota)
                v_flex()
                    .id("inspector-source-dossier-strip")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .p_2()
                    .rounded(rt.r_box(7.0))
                    .bg(pal.bg_app)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .text_size(rt.fs(10.8))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(Icon::new(IconName::Database).size(px(11.5)))
                                    .child(locale.pick(
                                        "Source Dossier (Tool-Agnostic)",
                                        "原始素材档案（工具无关事实包）",
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(9.8))
                                    .text_color(pal.text_muted)
                                    .child("0 quota"),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("btn-insp-dossier-copy-md")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .label(locale.pick("Copy MD", "复制 MD"))
                                    .tooltip(locale.pick(
                                        "Copy tool-agnostic Source Dossier (Markdown, 0 quota)",
                                        "复制工具无关原始素材档案 (Markdown，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_selected_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-copy-json")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Code)
                                    .label(locale.pick("Copy JSON", "复制 JSON"))
                                    .tooltip(locale.pick(
                                        "Copy tool-agnostic Source Dossier (JSON, 0 quota)",
                                        "复制工具无关原始素材档案 (JSON，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.copy_selected_source_dossier(true, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-export-md")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::Download)
                                    .label(locale.pick("Export .md", "导出 .md"))
                                    .tooltip(locale.pick(
                                        "Export tool-agnostic Source Dossier (.md to Downloads, 0 quota)",
                                        "导出工具无关原始素材档案 (.md 至下载目录，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_selected_source_dossier(false, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-insp-dossier-export-json")
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::FileText)
                                    .label(locale.pick("Export .json", "导出 .json"))
                                    .tooltip(locale.pick(
                                        "Export tool-agnostic Source Dossier (.json to Downloads, 0 quota)",
                                        "导出工具无关原始素材档案 (.json 至下载目录，0 额外配额)",
                                    ))
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_selected_source_dossier(true, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                // 5. Live Structured Markdown Preview Box (auto-grows inside unified inspector scroll — zero nested scroll trap)
                v_flex()
                    .id("inspector-prompt-preview-box")
                    .w_full()
                    .gap_1()
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        if this
                            .prompt_preview_state
                            .focus_handle(cx)
                            .is_focused(window)
                        {
                            window.blur(cx);
                        }
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(rt.fs(11.2))
                                    .font_bold()
                                    .text_color(pal.text_sec)
                                    .child(locale.pick(
                                        "Assembled Markdown Prompt Preview",
                                        "实时组装 Markdown 拆解指令预览",
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(rt.fs(10.2))
                                    .text_color(pal.text_muted)
                                    .child("Claude / GPT / Gemini"),
                            ),
                    )
                    .child(
                        Textarea::new(&self.prompt_preview_state)
                            .accessibility_id("inspector-prompt-preview")
                            .readonly(true)
                            .bg(pal.bg_app)
                            .font_family(mono_font)
                            .text_size(rt.fs(11.3)),
                    ),
            )
    }

    fn render_tab_strip(
        &self,
        tab_bar_id: &'static str,
        hot_tab_label: SharedString,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = locale.strings();
        div()
            .w_full()
            .flex_shrink_0()
            .px_2()
            .bg(pal.bg_sidebar)
            .border_b_1()
            .border_color(pal.border)
            .child(
                TabBar::new(tab_bar_id)
                    .w_full()
                    .underline()
                    .small()
                    .last_empty_space(div())
                    .selected_index(self.active_tab.index())
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.switch_tab(InspectorTab::from_index(*ix), window, cx);
                    }))
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::ChartColumn)
                            .label(s.tab_outlier_math),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::MessageSquare)
                            .label(hot_tab_label),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::FileText)
                            .label(s.tab_transcript),
                    )
                    .child(
                        Tab::new()
                            .flex_1()
                            .icon(IconName::Terminal)
                            .label(s.tab_prompt_studio),
                    ),
            )
    }
}

impl Render for InspectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_prompt_preview(window, cx);

        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let scale = ui_scale_factor(cx);
        let r_ctrl = control_radius(cx);
        let r_card = card_radius(cx);
        let (
            locale,
            has_api_key,
            selected,
            active_materials,
            active_forensics,
            comments_state,
            transcript_state,
            forensics_state,
            is_watched,
            study_status,
        ) = {
            let store = cx.global::<GlobalStore>().read(cx);
            let sel = store.selected_video.clone();
            let watched = sel
                .as_ref()
                .is_some_and(|v| store.is_channel_watched(&v.channel_id));
            let st = sel.as_ref().map_or(StudyWorkflowStatus::ToStudy, |v| {
                store.workflow_status_for(&v.video_id)
            });
            (
                store.locale,
                store.has_api_key,
                sel,
                store.active_materials.clone(),
                store.active_forensics.clone(),
                store.comments_state.clone(),
                store.transcript_state.clone(),
                store.forensics_state.clone(),
                watched,
                st,
            )
        };
        let s = locale.strings();

        let hot_tab_label: SharedString = match &comments_state {
            CommentsLoadState::Loaded { .. } => {
                let cnt = active_materials.as_ref().map_or(0, |m| m.comments.len());
                match locale {
                    Locale::En => format!("Hot ({cnt})").into(),
                    Locale::ZhCn => format!("热评({cnt})").into(),
                }
            }
            _ => s.tab_hot_comments.into(),
        };

        let entity_for_measure = cx.entity();
        let prev_width_bucket = self.measured_width.map_or(0, |w| w.as_f32().round() as i32);
        let rendered_pinned = self.is_tab_bar_pinned();
        let width_sensor = gpui_kit::canvas(
            move |bounds, window, cx| {
                let next_w = bounds.size.width;
                let next_bucket = next_w.as_f32().round() as i32;
                let width_changed = next_w > px(160.0) && next_bucket != prev_width_bucket;
                let pinned_changed =
                    entity_for_measure.read(cx).is_tab_bar_pinned() != rendered_pinned;
                if width_changed || pinned_changed {
                    let entity_next = entity_for_measure.clone();
                    window.on_next_frame(move |_window, cx| {
                        entity_next.update(cx, |this, cx| {
                            if width_changed {
                                this.measured_width = Some(next_w);
                            }
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .w_full()
        .h(px(0.0));

        v_flex()
            .id("right-inspector-pane")
            .test_support()
            .size_full()
            .bg(pal.bg_panel)
            .border_l_1()
            .border_color(pal.border)
            .child(
                // Fixed Inspector Header (scales with UiScale)
                h_flex()
                    .w_full()
                    .h(scaled_px(PANEL_HEADER_HEIGHT, cx))
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .px_3p5()
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_size(scaled_f32(11.0, cx))
                            .font_bold()
                            .text_color(pal.text_sec)
                            .child(Icon::new(IconName::ChartColumn).size(px(13.5)))
                            .child(s.inspector_title),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .when(selected.is_some(), |el| {
                                el.child(
                                    Button::new("btn-insp-dossier-menu")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Database)
                                        .label(locale.pick("Dossier", "素材档案"))
                                        .tooltip(locale.pick(
                                            "Copy or export tool-agnostic Source Dossier (MD / JSON, 0 quota)",
                                            "一键复制或导出工具无关原始素材档案（MD / JSON，0 额外配额）",
                                        ))
                                        .dropdown_menu_with_anchor(
                                            gpui_kit::Anchor::TopRight,
                                            move |menu, _window, _cx| {
                                                menu.item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Copy Source Dossier (.md)",
                                                        "复制原始素材档案 (Markdown)",
                                                    ))
                                                    .icon(IconName::Copy)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    false, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Copy Source Dossier (.json)",
                                                        "复制原始素材档案 (JSON)",
                                                    ))
                                                    .icon(IconName::Code)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store.copy_selected_source_dossier(
                                                                    true, cx,
                                                                );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Export Source Dossier (.md)",
                                                        "导出原始素材档案 (.md)",
                                                    ))
                                                    .icon(IconName::Download)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        false, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                                )
                                                .item(
                                                    PopupMenuItem::new(locale.pick(
                                                        "Export Source Dossier (.json)",
                                                        "导出原始素材档案 (.json)",
                                                    ))
                                                    .icon(IconName::FileText)
                                                    .on_click(|_, _, cx| {
                                                        GlobalStore::get(cx).update(
                                                            cx,
                                                            |store, cx| {
                                                                store
                                                                    .export_selected_source_dossier(
                                                                        true, cx,
                                                                    );
                                                            },
                                                        );
                                                    }),
                                                )
                                            },
                                        ),
                                )
                            })
                            .child(
                                Button::new("btn-close-inspector")
                                    .ghost()
                                    .size(scaled_px(FILTER_CONTROL_HEIGHT, cx))
                                    .icon(IconName::PanelRight)
                                    .tooltip(format!(
                                        "{} ({PRIMARY_MOD}+I)",
                                        locale.pick("Hide Teardown Inspector", "收起拆解工作台")
                                    ))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(ToggleInspector), cx);
                                    }),
                            ),
                    ),
            )
            .map(|root| match selected {
                None => root.child(
                    v_flex()
                        .flex_1()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_2p5()
                        .p_6()
                        .child(
                            Icon::new(IconName::Radar)
                                .size(px(26.0))
                                .text_color(pal.text_muted),
                        )
                        .child(
                            div()
                                .text_size(scaled_f32(12.5, cx))
                                .text_color(pal.text_muted)
                                .text_center()
                                .child(locale.pick(
                                    "Select any outlier card in the center wall to open the 4-Tab Forensic Teardown Studio.",
                                    "点击中栏任意爆款卡片，即可在此唤醒 4 大法医拆解工作台（异常数据图谱 / 热评 Top 20 / 黄金钩子逐字稿 / AI 拆解指令）。",
                                )),
                        ),
                ),
                Some(video) => {
                    let mats_for_vid = active_materials
                        .as_deref()
                        .filter(|m| m.video_id == video.video_id);
                    let forensics_for_vid = active_forensics
                        .as_deref()
                        .filter(|f| f.video_id == video.video_id);
                    let rt = InspectorRenderTheme {
                        locale,
                        has_api_key,
                        mono_font: mono_font.clone(),
                        pal: &pal,
                        scale,
                        r_ctrl,
                        r_card,
                    };

                    let snap = InspectorVideoSnapshot {
                        video: &video,
                        materials: mats_for_vid,
                        forensics: forensics_for_vid,
                        comments_state: &comments_state,
                        transcript_state: &transcript_state,
                        forensics_state: &forensics_state,
                    };

                    let active_tab_body = match self.active_tab {
                        InspectorTab::Math => Self::render_math_tab(
                            &video,
                            mats_for_vid,
                            forensics_for_vid,
                            &rt,
                            cx,
                        )
                        .into_any_element(),
                        InspectorTab::HotComments => Self::render_hot_comments_tab(
                            &video,
                            &comments_state,
                            mats_for_vid,
                            &rt,
                            cx,
                        )
                        .into_any_element(),
                        InspectorTab::Script => {
                            self.render_script_tab(&snap, &rt, cx).into_any_element()
                        }
                        InspectorTab::Prompt => {
                            self.render_prompt_tab(&snap, &rt, cx).into_any_element()
                        }
                    };

                    let is_tabs_pinned = self.is_tab_bar_pinned();
                    let scroll_viewport_h = self.scroll_handle.bounds().size.height;
                    let tabs_h = self
                        .scroll_handle
                        .bounds_for_item(1)
                        .map_or(px(36.0), |b| b.size.height);
                    let body_min_h = (scroll_viewport_h - tabs_h).max(px(0.0));

                    root.child(
                        // Unified Mobile-Style Upward Scroll Stage + Sticky 4-Tab Bar
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("inspector-tab-scroll-body")
                                    .test_support()
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll_handle)
                                    .child(self.render_thumbnail_legibility_stage(
                                        &video,
                                        is_watched,
                                        study_status,
                                        &rt,
                                        cx,
                                    ))
                                    .child(self.render_tab_strip(
                                        "inspector-tabs",
                                        hot_tab_label.clone(),
                                        locale,
                                        &pal,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .w_full()
                                            .min_h(body_min_h)
                                            .flex_shrink_0()
                                            .child(active_tab_body),
                                    ),
                            )
                            .when(is_tabs_pinned, |el| {
                                el.child(
                                    div()
                                        .id("inspector-sticky-tabs-overlay")
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .right_0()
                                        .block_mouse_except_scroll()
                                        .child(self.render_tab_strip(
                                            "inspector-tabs-sticky",
                                            hot_tab_label,
                                            locale,
                                            &pal,
                                            cx,
                                        ))
                                        .test_support(),
                                )
                            })
                            .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical),
                    )
                }
            })
            .child(width_sensor)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        InspectorTab, build_upload_chart_bars, escape_markdown_literal, filter_transcript_segments,
        format_raw_transcript,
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
