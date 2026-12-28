use super::InspectorView;
use super::blueprint_panel::youtube_url_at_seconds;
use super::render_shell::{InspectorRenderTheme, InspectorVideoSnapshot};
use crate::dialogs::open_swipe_atom_dialog;
use crate::image_cache::crop_storyboard_frame_to_disk;
use crate::states::GlobalStore;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _, WindowExt as _, button::Button, h_flex, spinner::Spinner,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement as _, ObjectFit, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, Window, div, img, px, relative,
};
use outspike_core::{
    forensics::{CommentInsights, VideoChapter, find_transcript_excerpt_at},
    i18n::tr::inspector,
    models::{SwipeAtomKind, TranscriptSegment},
    retention::HeatmapCurve,
    scoring::{format_compact_views, format_duration},
    youtube_api::build_proxied_agent,
};
use outspike_storage::{
    paths::{storyboard_frame_path_in, storyboard_sheet_path_in},
    thumb_cache::fetch_or_cache_storyboard_sheet,
};
use std::path::PathBuf;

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

impl InspectorView {
    pub const fn active_film_strip_bin(&self) -> Option<usize> {
        match self.strip_active_bin {
            Some(b) => Some(b),
            None => self.strip_pinned_bin,
        }
    }

    pub const fn strip_preview_frame_path(&self) -> Option<&PathBuf> {
        self.strip_preview_frame_path.as_ref()
    }

    pub(super) fn reset_film_study_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.load_film_strip_bin_frame(clamped_bin, cx);
    }

    /// Clears transient hover highlight when the pointer leaves `bin_idx`, restoring any pinned bin
    /// (or the default highest-replay peak bin when no bin was explicitly pinned).
    pub fn clear_hovered_film_strip_bin(
        &mut self,
        bin_idx: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped_bin = bin_idx.min(FILM_STRIP_BIN_COUNT.saturating_sub(1));
        if self.strip_active_bin != Some(clamped_bin) {
            return;
        }
        self.strip_active_bin = None;
        if let Some(pinned_bin) = self.strip_pinned_bin {
            self.load_film_strip_bin_frame(pinned_bin, cx);
        } else {
            self.storyboard_generation = self.storyboard_generation.wrapping_add(1);
            self.strip_preview_frame_key = None;
            self.strip_preview_frame_path = None;
            self.strip_preview_loading = false;
            self.strip_preview_error = None;
            cx.notify();
        }
    }

    fn load_film_strip_bin_frame(&mut self, clamped_bin: usize, cx: &mut Context<Self>) {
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

        // Instant zero-syscall RAM hit if this exact tile was already cropped in the current session.
        if self.known_cropped_frames.contains(&frame_path) {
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
                    if std::fs::metadata(&frame_path).is_ok_and(|m| m.is_file() && m.len() > 0) {
                        return Ok(Some(frame_path));
                    }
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
                if let Ok(Some(ref path)) = outcome {
                    view.known_cropped_frames.insert(path.clone());
                }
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

    // ── Step 3.2: Progressive Retention Curve & Storyboard Hover Strip ──

    pub(super) fn render_progressive_film_study_strip(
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

        let cached_bins = self
            .cached_script_forensics
            .as_ref()
            .filter(|c| c.key.0 == video.video_id)
            .map(|c| std::sync::Arc::clone(&c.film_strip_bins));
        let owned_bins;
        let bins: &[FilmStudyBin] = if let Some(ref arc_bins) = cached_bins {
            arc_bins
        } else {
            owned_bins = build_film_study_strip_bins(
                video.duration_sec,
                heatmap,
                chapters,
                comment_insights,
            );
            &owned_bins
        };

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
        let active_sec = active_bin.center_sec.max(0.0).floor() as u32;
        let active_yt_url = youtube_url_at_seconds(&video.video_id, active_sec);
        let active_spoken = find_transcript_excerpt_at(transcript, active_sec);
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
            .w(px(208.0))
            .h(px(117.0))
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
                                        inspector::strip_hover_bar_frame(locale)
                                    } else {
                                        inspector::strip_no_storyboard(locale)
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
                inspector::storyboard_chip_meta(
                    locale,
                    lvl.frame_width,
                    lvl.frame_height,
                    lvl.frame_count,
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
                                .h(px(52.0))
                                .items_end()
                                .gap(px(2.0))
                                .children(bins.iter().map(|bin| {
                                    let ix = bin.index;
                                    let is_selected = ix == selected_idx;
                                    let bar_h = ((bin.intensity as f32) * 40.0).clamp(4.0, 40.0);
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
                                                } else {
                                                    this.clear_hovered_film_strip_bin(
                                                        ix, window, cx,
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
                                    inspector::strip_hover_click_hint(locale).to_owned()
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
                                                .child(
                                                    Button::new("btn-strip-open-yt-ts")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::ExternalLink)
                                                        .label(inspector::btn_jump_yt_at(
                                                            locale, &active_ts,
                                                        ))
                                                        .tooltip(inspector::tooltip_jump_yt_at(
                                                            locale, active_sec,
                                                        ))
                                                        .on_click(move |_, _, cx| {
                                                            cx.open_url(&active_yt_url);
                                                        }),
                                                )
                                                .child({
                                                    let vid_for_strip =
                                                        std::sync::Arc::clone(snap.video_arc);
                                                    let strip_title =
                                                        inspector::prefill_strip_clip_title(
                                                            locale,
                                                            &active_ts,
                                                            active_chapter
                                                                .as_deref()
                                                                .unwrap_or(&video.title),
                                                        );
                                                    let strip_body = active_spoken
                                                        .clone()
                                                        .or_else(|| active_comment.clone())
                                                        .unwrap_or_default();
                                                    let strip_note = if has_heatmap_any {
                                                        inspector::prefill_strip_note_intensity(
                                                            locale,
                                                            &active_ts,
                                                            active_bin.intensity_pct(),
                                                        )
                                                    } else {
                                                        inspector::prefill_strip_note_plain(
                                                            locale, &active_ts,
                                                        )
                                                    };
                                                    let s_start = active_bin.start_sec;
                                                    let s_end = active_bin.end_sec;
                                                    Button::new("btn-strip-clip-peak")
                                                        .outline()
                                                        .xsmall()
                                                        .icon(IconName::Scissors)
                                                        .label(inspector::btn_clip_frame(locale))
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
                                                            .label(inspector::action_jump(locale))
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
}
