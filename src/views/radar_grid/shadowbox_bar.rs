use super::{GRID_GAP, RadarGridView, SHADOWBOX_180PX_CARD_WIDTH};
use crate::components::{CardLayoutMetrics, OutlierCard, ShadowBoxDraft, ShadowBoxDraftCard};
use crate::image_cache::BoundedImageCache;
use crate::states::GlobalStore;
use crate::theme::{
    FILTER_CONTROL_HEIGHT, OutspikePalette, control_radius, fixed_height_input, pill_radius,
    scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Resource, SharedString, Styled as _,
    TestSupportExt as _, Window, div, point, px,
};
use outspike_core::{
    i18n::{Locale, tr::radar},
    models::{RadarViewMode, StudyWorkflowStatus, VideoOutlier},
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum GridSlot {
    Real(Arc<VideoOutlier>),
    Draft(ShadowBoxDraft),
}

pub(super) struct GridSlotRenderCtx {
    pub selected_id: Option<SharedString>,
    pub compare_selected_set: Arc<HashSet<String>>,
    pub watched_id_set: Arc<HashSet<String>>,
    pub watched_handle_set: Arc<HashSet<String>>,
    pub study_badges: Arc<HashMap<String, (StudyWorkflowStatus, bool)>>,
    pub thumb_cache: Entity<BoundedImageCache>,
    pub card_layout: CardLayoutMetrics,
    pub locale: Locale,
    pub emphasize_vph: bool,
    pub compact_180px: bool,
    pub show_hidden_videos: bool,
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Computes deterministic, distinct insertion indices inside the top fold of the live grid
/// (`0..min(real_count + draft_count, 12)`) for Step 3.1 Feed Shadow-Boxing blind tests.
pub fn compute_shadowbox_insert_indices(
    real_count: usize,
    draft_count: usize,
    seed: u64,
) -> Vec<usize> {
    if draft_count == 0 {
        return Vec::new();
    }
    let total = real_count.saturating_add(draft_count);
    let fold_cap = total.min(12).max(draft_count);
    let mut pool: Vec<usize> = (0..fold_cap).collect();
    let mut state = splitmix64(seed.wrapping_add(0x517c_c1b7_2722_0a95));
    let mut chosen = Vec::with_capacity(draft_count);

    for _ in 0..draft_count {
        if pool.is_empty() {
            break;
        }
        state = splitmix64(state);
        let pick_ix = usize::try_from(state % (pool.len() as u64)).unwrap_or(0);
        chosen.push(pool.remove(pick_ix));
    }
    chosen.sort_unstable();
    chosen
}

pub(super) fn mix_shadowbox_slots(
    outliers: &[Arc<VideoOutlier>],
    drafts: &[ShadowBoxDraft],
    seed: u64,
) -> Vec<GridSlot> {
    if drafts.is_empty() {
        return outliers.iter().cloned().map(GridSlot::Real).collect();
    }
    let insert_positions = compute_shadowbox_insert_indices(outliers.len(), drafts.len(), seed);
    let total = outliers.len() + drafts.len();
    let mut mixed = Vec::with_capacity(total);
    let mut real_iter = outliers.iter().cloned();
    let mut draft_iter = drafts.iter().cloned();
    let mut pos_cursor = 0usize;

    for slot_ix in 0..total {
        if pos_cursor < insert_positions.len() && insert_positions[pos_cursor] == slot_ix {
            pos_cursor += 1;
            if let Some(mut d) = draft_iter.next() {
                d.feed_position_one_based = slot_ix + 1;
                mixed.push(GridSlot::Draft(d));
                continue;
            }
        }
        if let Some(real) = real_iter.next() {
            mixed.push(GridSlot::Real(real));
        } else if let Some(mut d) = draft_iter.next() {
            d.feed_position_one_based = slot_ix + 1;
            mixed.push(GridSlot::Draft(d));
        }
    }
    mixed
}

impl RadarGridView {
    pub(super) fn resolve_grid_slots(
        &mut self,
        outliers_arc: &Arc<Vec<Arc<VideoOutlier>>>,
        visible_revision: u64,
        shadowbox_drafts: &[ShadowBoxDraft],
    ) -> Arc<Vec<GridSlot>> {
        if shadowbox_drafts.is_empty() {
            if let Some((rev, slots)) = &self.cached_plain_grid_slots
                && *rev == visible_revision
            {
                return Arc::clone(slots);
            }
            let built = Arc::new(
                outliers_arc
                    .iter()
                    .cloned()
                    .map(GridSlot::Real)
                    .collect::<Vec<_>>(),
            );
            self.cached_plain_grid_slots = Some((visible_revision, Arc::clone(&built)));
            built
        } else {
            Arc::new(mix_shadowbox_slots(
                outliers_arc,
                shadowbox_drafts,
                self.shadowbox_shuffle_seed,
            ))
        }
    }
}

fn is_supported_draft_image(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
}

fn render_grid_slot(slot: Option<&GridSlot>, ctx: &GridSlotRenderCtx) -> AnyElement {
    match slot {
        Some(GridSlot::Real(item)) => {
            let is_sel = ctx.selected_id.as_deref() == Some(item.video_id.as_str());
            let is_cmp = ctx.compare_selected_set.contains(&item.video_id);
            let is_ch_watched = ctx.watched_id_set.contains(&item.channel_id)
                || (item.channel_handle.trim().starts_with('@')
                    && ctx
                        .watched_handle_set
                        .contains(&item.channel_handle.trim().to_ascii_lowercase()));
            let badge = ctx.study_badges.get(&item.video_id).copied();
            let card = OutlierCard::new(Arc::clone(item), is_sel, ctx.locale)
                .with_compare_selected(is_cmp)
                .with_channel_watched(is_ch_watched)
                .with_hidden(ctx.show_hidden_videos)
                .with_emphasize_vph(ctx.emphasize_vph)
                .with_layout(ctx.card_layout)
                .with_image_cache(ctx.thumb_cache.clone())
                .with_study_badge(badge);
            if ctx.compact_180px {
                div()
                    .w(px(SHADOWBOX_180PX_CARD_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .child(card)
                    .into_any_element()
            } else {
                card.into_any_element()
            }
        }
        Some(GridSlot::Draft(draft)) => {
            let card = ShadowBoxDraftCard::new(draft.clone(), ctx.locale)
                .with_layout(ctx.card_layout)
                .with_image_cache(ctx.thumb_cache.clone());
            if ctx.compact_180px {
                div()
                    .w(px(SHADOWBOX_180PX_CARD_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .child(card)
                    .into_any_element()
            } else {
                card.into_any_element()
            }
        }
        None => {
            if ctx.compact_180px {
                div()
                    .w(px(SHADOWBOX_180PX_CARD_WIDTH))
                    .flex_shrink_0()
                    .into_any_element()
            } else {
                // Empty flex_1 slot keeps last partial row aligned to columns
                div().flex_1().min_w_0().into_any_element()
            }
        }
    }
}

impl RadarGridView {
    pub(super) fn render_virtual_grid_canvas(
        &self,
        slots_for_list: Arc<Vec<GridSlot>>,
        cols: usize,
        slot_ctx: GridSlotRenderCtx,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row_height = slot_ctx.card_layout.row_height;
        div()
            .image_cache(self.thumb_cache.clone())
            .relative()
            .flex_1()
            .min_h_0()
            .size_full()
            .child(
                v_virtual_list(
                    cx.entity(),
                    "outlier-radar-grid",
                    self.row_sizes.clone(),
                    move |_view, visible_rows, _window, _cx| {
                        visible_rows
                            .map(|row_ix| {
                                let start = row_ix * cols;
                                h_flex().w_full().h(row_height).gap(GRID_GAP).children(
                                    (0..cols).map(|col_ix| {
                                        render_grid_slot(
                                            slots_for_list.get(start + col_ix),
                                            &slot_ctx,
                                        )
                                    }),
                                )
                            })
                            .collect()
                    },
                )
                .track_scroll(&self.scroll_handle)
                .px(px(16.0))
                .py(px(14.0))
                .gap(GRID_GAP),
            )
            .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
            .into_any_element()
    }

    pub(super) fn shadowbox_title_a_placeholder(locale: Locale) -> &'static str {
        radar::shadowbox_title_a_placeholder(locale)
    }

    pub(super) fn shadowbox_title_b_placeholder(locale: Locale) -> &'static str {
        radar::shadowbox_title_b_placeholder(locale)
    }

    pub const fn is_shadowbox_open(&self) -> bool {
        self.shadowbox_open
    }

    pub const fn is_shadowbox_180px_mode(&self) -> bool {
        self.shadowbox_180px_mode
    }

    pub const fn is_shadowbox_blind_mode(&self) -> bool {
        self.shadowbox_blind_mode
    }

    pub const fn shadowbox_shuffle_seed(&self) -> u64 {
        self.shadowbox_shuffle_seed
    }

    pub const fn shadowbox_title_a_state(&self) -> &Entity<InputState> {
        &self.shadowbox_title_a
    }

    pub const fn shadowbox_title_b_state(&self) -> &Entity<InputState> {
        &self.shadowbox_title_b
    }

    pub fn set_shadowbox_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.shadowbox_open == open {
            return;
        }
        self.shadowbox_open = open;
        if open {
            GlobalStore::get(cx).update(cx, |store, cx| {
                store.set_radar_view_mode(RadarViewMode::Grid, cx);
            });
        } else {
            self.shadowbox_180px_mode = false;
        }
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn set_shadowbox_180px_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.shadowbox_180px_mode == enabled {
            return;
        }
        self.shadowbox_180px_mode = enabled;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub fn set_shadowbox_blind_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.shadowbox_blind_mode == enabled {
            return;
        }
        self.shadowbox_blind_mode = enabled;
        cx.notify();
    }

    pub fn set_shadowbox_draft_image(
        &mut self,
        next_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(prev) = self.shadowbox_image_path.take() {
            let resource = Resource::Path(Arc::from(prev));
            self.thumb_cache
                .update(cx, |cache, cx| cache.remove(&resource, window, cx));
        }
        if let Some(ref incoming) = next_path {
            let resource = Resource::Path(Arc::from(incoming.clone()));
            self.thumb_cache
                .update(cx, |cache, cx| cache.remove(&resource, window, cx));
        }
        self.shadowbox_image_path = next_path;
        cx.notify();
    }

    pub fn shuffle_shadowbox(&mut self, real_count: usize, cx: &mut Context<Self>) {
        let draft_count = self.active_shadowbox_draft_count(cx);
        let prev_positions =
            compute_shadowbox_insert_indices(real_count, draft_count, self.shadowbox_shuffle_seed);
        let mut next_seed = self.shadowbox_shuffle_seed.wrapping_add(1);
        if real_count > 0 && draft_count > 0 {
            for _ in 0..8 {
                let candidate =
                    compute_shadowbox_insert_indices(real_count, draft_count, next_seed);
                if candidate != prev_positions {
                    break;
                }
                next_seed = next_seed.wrapping_add(1);
            }
        }
        self.shadowbox_shuffle_seed = next_seed;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn active_shadowbox_draft_count(&self, cx: &App) -> usize {
        if !self.shadowbox_open {
            return 0;
        }
        let has_b = !self.shadowbox_title_b.read(cx).value().trim().is_empty();
        if has_b { 2 } else { 1 }
    }

    pub fn shadowbox_draft_positions(&self, real_count: usize, cx: &App) -> Vec<usize> {
        let draft_count = self.active_shadowbox_draft_count(cx);
        compute_shadowbox_insert_indices(real_count, draft_count, self.shadowbox_shuffle_seed)
    }

    pub(super) fn build_shadowbox_drafts(&self, locale: Locale, cx: &App) -> Vec<ShadowBoxDraft> {
        if !self.shadowbox_open {
            return Vec::new();
        }
        let (channel_title, subs) = {
            let store = cx.global::<GlobalStore>().read(cx);
            if let Some(self_id) = store.self_channel_id.as_deref()
                && let Some(profile) = store.channel_dna_profiles.get(self_id)
            {
                (
                    SharedString::from(profile.channel_title.clone()),
                    profile.subs.max(1_000),
                )
            } else {
                (
                    SharedString::new_static(radar::shadowbox_your_channel(locale)),
                    12_400,
                )
            }
        };

        let raw_a = self.shadowbox_title_a.read(cx).value();
        let title_a: SharedString = if raw_a.trim().is_empty() {
            SharedString::new_static(radar::shadowbox_default_title_a(locale))
        } else {
            raw_a.trim().to_owned().into()
        };

        let mut drafts = vec![ShadowBoxDraft {
            slot_key: "a",
            variant_label: SharedString::new_static(radar::shadowbox_draft_a(locale)),
            title: title_a,
            channel_title: channel_title.clone(),
            subs,
            image_path: self.shadowbox_image_path.clone(),
            blind_mode: self.shadowbox_blind_mode,
            feed_position_one_based: 1,
        }];

        let raw_b = self.shadowbox_title_b.read(cx).value();
        if !raw_b.trim().is_empty() {
            drafts.push(ShadowBoxDraft {
                slot_key: "b",
                variant_label: SharedString::new_static(radar::shadowbox_draft_b(locale)),
                title: raw_b.trim().to_owned().into(),
                channel_title,
                subs,
                image_path: self.shadowbox_image_path.clone(),
                blind_mode: self.shadowbox_blind_mode,
                feed_position_one_based: 2,
            });
        }
        drafts
    }

    fn pick_shadowbox_image(locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_title: SharedString = radar::shadowbox_file_prompt(locale).into();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt_title),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(chosen) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                if is_supported_draft_image(&chosen) {
                    view.set_shadowbox_draft_image(Some(chosen), window, cx);
                } else {
                    window.push_notification(
                        (
                            NotificationType::Warning,
                            radar::shadowbox_invalid_image_toast(locale),
                        ),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(super) fn render_shadowbox_bar(
        &self,
        real_count: usize,
        is_dark: bool,
        locale: Locale,
        pal: &OutspikePalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);
        let fs_hdr = scaled_f32(11.5, cx);
        let fs_meta = scaled_f32(10.8, cx);

        let image_name: Option<String> = self
            .shadowbox_image_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|name| {
                let mut chars = name.chars();
                let head: String = chars.by_ref().take(24).collect();
                if chars.next().is_some() {
                    format!("{head}...")
                } else {
                    head
                }
            });

        v_flex()
            .id("shadowbox-workbench-bar")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py(px(9.0))
            .bg(pal.bg_panel)
            .border_b_1()
            .border_color(pal.accent)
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
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(7.0))
                                    .py(px(2.5))
                                    .rounded(r_pill)
                                    .bg(pal.accent)
                                    .text_color(pal.accent_fg)
                                    .text_size(fs_hdr)
                                    .font_bold()
                                    .child(Icon::new(IconName::Image).size(px(12.0)))
                                    .child(radar::shadowbox_header(locale)),
                            )
                            .child(
                                Button::new("btn-shadowbox-pick-image")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::FolderOpen)
                                    .label(image_name.clone().unwrap_or_else(|| {
                                        radar::shadowbox_pick_cover_btn(locale).to_owned()
                                    }))
                                    .on_click(cx.listener(move |_this, _, window, cx| {
                                        Self::pick_shadowbox_image(locale, window, cx);
                                    })),
                            )
                            .when(image_name.is_some(), |el| {
                                el.child(
                                    Button::new("btn-shadowbox-clear-image")
                                        .ghost()
                                        .h(ctrl_h)
                                        .icon(IconName::Trash)
                                        .tooltip(radar::shadowbox_clear_cover_tooltip(locale))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_shadowbox_draft_image(None, window, cx);
                                        })),
                                )
                            })
                            .when(real_count == 0, |el| {
                                el.child(
                                    div()
                                        .text_size(fs_meta)
                                        .text_color(pal.text_muted)
                                        .child(radar::shadowbox_empty_pack_tip(locale)),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .child(
                                Button::new("btn-shadowbox-shuffle")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(IconName::Shuffle)
                                    .label(radar::shadowbox_btn_shuffle(locale))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.shuffle_shadowbox(real_count, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-180px")
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .when(self.shadowbox_180px_mode, Button::primary)
                                    .when(!self.shadowbox_180px_mode, Button::outline)
                                    .icon(IconName::Smartphone)
                                    .label(radar::shadowbox_btn_180px(locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_180px_mode(
                                            !this.shadowbox_180px_mode,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-blind-mask")
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .when(self.shadowbox_blind_mode, Button::primary)
                                    .when(!self.shadowbox_blind_mode, Button::outline)
                                    .icon(if self.shadowbox_blind_mode {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    })
                                    .label(if self.shadowbox_blind_mode {
                                        radar::shadowbox_btn_blind_on(locale)
                                    } else {
                                        radar::shadowbox_btn_blind_off(locale)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_blind_mode(
                                            !this.shadowbox_blind_mode,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-shadowbox-theme")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(9.0))
                                    .icon(if is_dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .label(if is_dark {
                                        radar::shadowbox_btn_light(locale)
                                    } else {
                                        radar::shadowbox_btn_dark(locale)
                                    })
                                    .on_click(|_, _, cx| {
                                        GlobalStore::get(cx)
                                            .update(cx, crate::states::AppStore::toggle_theme);
                                    }),
                            )
                            .child(
                                Button::new("btn-shadowbox-close")
                                    .ghost()
                                    .h(ctrl_h)
                                    .icon(IconName::X)
                                    .tooltip(radar::shadowbox_close_tooltip(locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_shadowbox_open(false, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(fs_meta)
                                    .font_bold()
                                    .text_color(pal.accent)
                                    .child("A"),
                            )
                            .child(
                                div()
                                    .id("shadowbox-title-a-box")
                                    .flex_1()
                                    .min_w_0()
                                    .h(ctrl_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this
                                            .shadowbox_title_a
                                            .focus_handle(cx)
                                            .is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.shadowbox_title_a)
                                            .id("shadowbox-title-a")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.bg_elevated)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_size(fs_meta)
                                    .font_bold()
                                    .text_color(pal.cyan)
                                    .child("B"),
                            )
                            .child(
                                div()
                                    .id("shadowbox-title-b-box")
                                    .flex_1()
                                    .min_w_0()
                                    .h(ctrl_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this
                                            .shadowbox_title_b
                                            .focus_handle(cx)
                                            .is_focused(window)
                                        {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.shadowbox_title_b)
                                            .id("shadowbox-title-b")
                                            .cleanable(true),
                                        ctrl_h,
                                    )),
                            ),
                    ),
            )
    }
}
