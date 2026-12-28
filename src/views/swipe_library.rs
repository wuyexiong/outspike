mod atom_card;

use crate::dialogs::open_swipe_atom_dialog;
use crate::image_cache::{BoundedImageCache, BoundedImageCacheConfig};
use crate::states::{GlobalStore, StoreEvent};
use crate::theme::{
    FILTER_CONTROL_HEIGHT, FORM_CONTROL_HEIGHT, OutspikePalette, card_radius, control_radius,
    fixed_height_input, pill_radius, scaled_f32, scaled_px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable as _, Icon, StyledExt as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogFooter,
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};
use outspike_core::{
    i18n::{
        Locale,
        tr::{common, radar, swipe_notes},
    },
    models::{PLATFORM_YOUTUBE, SwipeAtom, SwipeAtomKind},
    scoring::contains_case_insensitive_fast,
};
use std::{cmp::Reverse, collections::HashMap, fmt::Write as _, sync::Arc};

fn build_swipe_tag_element_id(tag: &str) -> ElementId {
    if !tag.is_empty()
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return ElementId::Name(format!("swipe-tag-{}", tag.to_ascii_lowercase()).into());
    }
    let mut slug = String::with_capacity(tag.len() * 2 + 12);
    slug.push_str("swipe-tag-");
    for ch in tag.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else {
            let _ = write!(slug, "u{:x}_", u32::from(ch));
        }
    }
    ElementId::Name(slug.into())
}

/// Center-pane Atomic Swipe Library workbench (Step 3.3):
/// - Browse, search, filter by kind (`hook | title_formula | thumbnail_frame | peak_clip`) and tags
/// - Create new atoms, edit clipped atoms, copy snippets, jump back to source videos at 0 quota
/// - One-way clean `.md` / `.json` Downloads export sharing the same SQLite `swipe_atoms` table as `outspike-cli`
const SWIPE_INITIAL_PAGE: usize = 80;
const SWIPE_PAGE_STEP: usize = 80;

pub struct SwipeLibraryView {
    scroll_handle: ScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    kind_filter: Option<SwipeAtomKind>,
    tag_filter: Option<String>,
    visible_cap: usize,
    search_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl SwipeLibraryView {
    fn search_placeholder(locale: Locale) -> &'static str {
        swipe_notes::search_placeholder(locale)
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_locale = store_entity.read(cx).locale;
        let thumb_cache =
            BoundedImageCache::new(BoundedImageCacheConfig::wall_and_swipe_thumbnails(), cx);

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::search_placeholder(initial_locale))
                .clean_on_escape()
        });

        let mut subs = Vec::with_capacity(2);
        subs.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, store, event: &StoreEvent, window, cx| match event {
                StoreEvent::LocaleChanged(locale) => {
                    this.search_input.update(cx, |s, cx| {
                        s.set_placeholder(Self::search_placeholder(*locale), window, cx);
                    });
                    cx.notify();
                }
                StoreEvent::CachesCleared => {
                    this.thumb_cache
                        .update(cx, |cache, cx| cache.clear(window, cx));
                    cx.notify();
                }
                StoreEvent::SwipeAtomsUpdated => {
                    if let Some(ref active_tag) = this.tag_filter {
                        let active_lower = active_tag.to_lowercase();
                        let still_exists = store.read(cx).swipe_atoms.iter().any(|atom| {
                            atom.tags
                                .iter()
                                .any(|t| t.trim().to_lowercase() == active_lower)
                        });
                        if !still_exists {
                            this.tag_filter = None;
                            this.visible_cap = SWIPE_INITIAL_PAGE;
                        }
                    }
                    cx.notify();
                }
                StoreEvent::ThemeChanged(_) => {
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &search_input,
            window,
            |this, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.visible_cap = SWIPE_INITIAL_PAGE;
                    cx.notify();
                }
            },
        ));

        Self {
            scroll_handle: ScrollHandle::new(),
            thumb_cache,
            kind_filter: None,
            tag_filter: None,
            visible_cap: SWIPE_INITIAL_PAGE,
            search_input,
            _subscriptions: subs,
        }
    }

    pub const fn thumb_cache(&self) -> &Entity<BoundedImageCache> {
        &self.thumb_cache
    }

    pub const fn search_input_state(&self) -> &Entity<InputState> {
        &self.search_input
    }

    pub const fn kind_filter(&self) -> Option<SwipeAtomKind> {
        self.kind_filter
    }

    pub fn tag_filter(&self) -> Option<&str> {
        self.tag_filter.as_deref()
    }

    fn atom_matches(
        atom: &SwipeAtom,
        kind_filter: Option<SwipeAtomKind>,
        tag_filter: Option<&str>,
        query_lower: Option<&str>,
    ) -> bool {
        if let Some(req_kind) = kind_filter
            && atom.atom_kind != req_kind
        {
            return false;
        }
        if let Some(req_tag) = tag_filter
            && !atom.tags.iter().any(|t| {
                t.eq_ignore_ascii_case(req_tag)
                    || (!req_tag.is_ascii() && t.to_lowercase() == req_tag.to_lowercase())
            })
        {
            return false;
        }
        if let Some(q) = query_lower {
            let hit = contains_case_insensitive_fast(&atom.title_or_template, q)
                || contains_case_insensitive_fast(&atom.content_body, q)
                || contains_case_insensitive_fast(&atom.takeaway_note, q)
                || atom
                    .source_video_id
                    .as_deref()
                    .is_some_and(|v| contains_case_insensitive_fast(v, q))
                || atom
                    .source_channel
                    .as_deref()
                    .is_some_and(|c| contains_case_insensitive_fast(c, q))
                || atom
                    .tags
                    .iter()
                    .any(|t| contains_case_insensitive_fast(t, q));
            if !hit {
                return false;
            }
        }
        true
    }

    pub(super) fn format_copy_payload(atom: &SwipeAtom, locale: Locale) -> String {
        let mut out = format!(
            "[{}] {}",
            atom.atom_kind.label(locale),
            atom.title_or_template
        );
        if !atom.content_body.trim().is_empty() {
            out.push('\n');
            out.push_str(atom.content_body.trim());
        }
        if !atom.takeaway_note.trim().is_empty() {
            out.push('\n');
            out.push_str(swipe_notes::copy_note_prefix(locale));
            out.push_str(atom.takeaway_note.trim());
        }
        out
    }

    pub(super) fn request_delete_atom_confirmation(
        atom_id: String,
        atom_title: &str,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let hot_color = OutspikePalette::current(cx).hot;
        let dialog_btn_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let title_str = swipe_notes::delete_dialog_title(locale);
        let desc_str = swipe_notes::delete_dialog_desc(locale, atom_title);

        window.open_alert_dialog(cx, move |alert, _, _| {
            let del_id = atom_id.clone();
            alert
                .centered()
                .width(px(420.0))
                .icon(
                    Icon::new(IconName::TriangleAlert)
                        .size(px(18.0))
                        .text_color(hot_color),
                )
                .title(title_str)
                .description(desc_str.clone())
                .footer(
                    DialogFooter::new()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-delete-swipe-atom")
                                .outline()
                                .h(dialog_btn_h)
                                .label(common::action_cancel(locale))
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-delete-swipe-atom")
                                .danger()
                                .h(dialog_btn_h)
                                .icon(IconName::Trash)
                                .label(swipe_notes::btn_confirm_delete(locale))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    GlobalStore::get(cx).update(cx, |store, cx| {
                                        let _ = store.delete_swipe_atom_by_id(&del_id, cx);
                                    });
                                }),
                        ),
                )
        });
    }
}

impl Render for SwipeLibraryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = OutspikePalette::current(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let (locale, all_atoms, thumb_dir) = {
            let store = cx.global::<GlobalStore>().read(cx);
            (
                store.locale,
                store.swipe_atoms.clone(),
                store.paths.thumb_cache_dir(),
            )
        };

        // Collect case-insensitive deduplicated tag frequencies sorted by (count DESC, tag ASC)
        let mut tag_counts_by_lower: HashMap<String, (String, usize)> = HashMap::new();
        for atom in &all_atoms {
            for tag in &atom.tags {
                let norm = tag.trim();
                if !norm.is_empty() {
                    let key = norm.to_lowercase();
                    let entry = tag_counts_by_lower
                        .entry(key)
                        .or_insert_with(|| (norm.to_owned(), 0));
                    entry.1 += 1;
                }
            }
        }

        // Auto-clear orphaned tag_filter synchronously if its last backing atom was deleted
        let effective_tag_filter = self
            .tag_filter
            .as_deref()
            .filter(|active_tag| {
                let active_key = active_tag.to_lowercase();
                tag_counts_by_lower.contains_key(&active_key)
            })
            .map(str::to_owned);
        if self.tag_filter.is_some() && effective_tag_filter.is_none() {
            self.tag_filter = None;
            self.visible_cap = SWIPE_INITIAL_PAGE;
        }

        let mut all_ranked_tags: Vec<(String, String, usize)> = tag_counts_by_lower
            .into_iter()
            .map(|(lower, (display, cnt))| (lower, display, cnt))
            .collect();
        all_ranked_tags.sort_by(|a, b| (Reverse(a.2), &a.0).cmp(&(Reverse(b.2), &b.0)));

        let active_tag_lower = effective_tag_filter.as_deref().map(str::to_lowercase);
        let mut sorted_tags: Vec<(String, usize)> = all_ranked_tags
            .iter()
            .take(24)
            .map(|(_, display, cnt)| (display.clone(), *cnt))
            .collect();
        if let Some(ref wanted_lower) = active_tag_lower
            && !sorted_tags
                .iter()
                .any(|(disp, _)| disp.to_lowercase() == *wanted_lower)
            && let Some((_, disp, cnt)) = all_ranked_tags
                .iter()
                .find(|(lower, _, _)| lower == wanted_lower)
        {
            sorted_tags.push((disp.clone(), *cnt));
        }

        let raw_query = self.search_input.read(cx).value();
        let query_norm = raw_query.trim().to_lowercase();
        let query_opt = (!query_norm.is_empty()).then_some(query_norm.as_str());

        let filtered: Vec<SwipeAtom> = all_atoms
            .iter()
            .filter(|atom| {
                Self::atom_matches(
                    atom,
                    self.kind_filter,
                    effective_tag_filter.as_deref(),
                    query_opt,
                )
            })
            .cloned()
            .collect();

        let total = all_atoms.len();
        let hook_cnt = all_atoms
            .iter()
            .filter(|a| a.atom_kind == SwipeAtomKind::Hook)
            .count();
        let title_cnt = all_atoms
            .iter()
            .filter(|a| a.atom_kind == SwipeAtomKind::TitleFormula)
            .count();
        let thumb_cnt = all_atoms
            .iter()
            .filter(|a| a.atom_kind == SwipeAtomKind::ThumbnailFrame)
            .count();
        let peak_cnt = all_atoms
            .iter()
            .filter(|a| a.atom_kind == SwipeAtomKind::PeakClip)
            .count();

        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let filter_pills: [(Option<SwipeAtomKind>, &'static str, String); 5] = [
            (
                None,
                "swipe-filter-all",
                format!("{} ({total})", radar::filter_all(locale)),
            ),
            (
                Some(SwipeAtomKind::Hook),
                "swipe-filter-hook",
                format!("{} ({hook_cnt})", SwipeAtomKind::Hook.label(locale)),
            ),
            (
                Some(SwipeAtomKind::TitleFormula),
                "swipe-filter-title",
                format!(
                    "{} ({title_cnt})",
                    SwipeAtomKind::TitleFormula.label(locale)
                ),
            ),
            (
                Some(SwipeAtomKind::ThumbnailFrame),
                "swipe-filter-thumbnail",
                format!(
                    "{} ({thumb_cnt})",
                    SwipeAtomKind::ThumbnailFrame.label(locale)
                ),
            ),
            (
                Some(SwipeAtomKind::PeakClip),
                "swipe-filter-peak",
                format!("{} ({peak_cnt})", SwipeAtomKind::PeakClip.label(locale)),
            ),
        ];

        let filtered_arc = Arc::new(filtered);
        let filtered_empty = filtered_arc.is_empty();
        let export_atoms_md = Arc::clone(&filtered_arc);
        let export_atoms_json = Arc::clone(&filtered_arc);
        let kind_for_md = self.kind_filter;
        let tag_for_md = self.tag_filter.clone();
        let query_for_md = (!raw_query.trim().is_empty()).then(|| raw_query.trim().to_owned());
        let kind_for_json = self.kind_filter;
        let tag_for_json = self.tag_filter.clone();
        let query_for_json = query_for_md.clone();
        let thumb_cache = self.thumb_cache.clone();

        v_flex()
            .id("center-swipe-library-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .bg(pal.bg_app)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .bg(pal.bg_panel)
                    .border_b_1()
                    .border_color(pal.border)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .text_size(scaled_f32(14.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(
                                        Icon::new(IconName::Scissors)
                                            .size(px(15.0))
                                            .text_color(pal.accent),
                                    )
                                    .child(swipe_notes::header_title(locale)),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.2, cx))
                                    .text_color(pal.text_muted)
                                    .child(swipe_notes::header_subtitle(locale)),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("btn-swipe-new-atom")
                                    .primary()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .icon(IconName::Plus)
                                    .label(swipe_notes::btn_new_atom(locale))
                                    .on_click(|_, window, cx| {
                                        if window.has_active_dialog(cx) {
                                            return;
                                        }
                                        let draft = SwipeAtom {
                                            id: String::new(),
                                            platform: PLATFORM_YOUTUBE.to_owned(),
                                            atom_kind: SwipeAtomKind::Hook,
                                            source_video_id: None,
                                            source_channel: None,
                                            niche_pack_id: None,
                                            start_sec: None,
                                            end_sec: None,
                                            title_or_template: String::new(),
                                            content_body: String::new(),
                                            takeaway_note: String::new(),
                                            tags: Vec::new(),
                                            outlier_multiplier: None,
                                            created_at_unix: 0,
                                        };
                                        let _ = open_swipe_atom_dialog(draft, false, window, cx);
                                    }),
                            )
                            .child(
                                Button::new("btn-swipe-export-md")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .disabled(filtered_empty)
                                    .icon(IconName::FileText)
                                    .label(radar::btn_export_md(locale))
                                    .on_click(move |_, _, cx| {
                                        let atoms = (*export_atoms_md).clone();
                                        let tag = tag_for_md.clone();
                                        let query = query_for_md.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_swipe_atoms(
                                                atoms,
                                                kind_for_md,
                                                tag,
                                                query,
                                                false,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-swipe-export-json")
                                    .outline()
                                    .h(ctrl_h)
                                    .px(px(10.0))
                                    .disabled(filtered_empty)
                                    .icon(IconName::Code)
                                    .label(radar::btn_export_json(locale))
                                    .on_click(move |_, _, cx| {
                                        let atoms = (*export_atoms_json).clone();
                                        let tag = tag_for_json.clone();
                                        let query = query_for_json.clone();
                                        GlobalStore::get(cx).update(cx, |store, cx| {
                                            store.export_swipe_atoms(
                                                atoms,
                                                kind_for_json,
                                                tag,
                                                query,
                                                true,
                                                cx,
                                            );
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .gap_2()
                    .px_4()
                    .py(px(10.0))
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
                            .child(h_flex().items_center().flex_wrap().gap_1p5().children(
                                filter_pills.into_iter().map(|(kind_opt, btn_id, label)| {
                                    let active = self.kind_filter == kind_opt
                                        && (kind_opt.is_some() || self.tag_filter.is_none());
                                    Button::new(btn_id)
                                        .h(ctrl_h)
                                        .px(px(10.0))
                                        .when(active, Button::primary)
                                        .when(!active, Button::outline)
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.kind_filter = kind_opt;
                                            if kind_opt.is_none() {
                                                this.tag_filter = None;
                                            }
                                            cx.notify();
                                        }))
                                }),
                            ))
                            .child(
                                div()
                                    .id("swipe-search-box")
                                    .w(px(280.0))
                                    .min_w(px(180.0))
                                    .h(ctrl_h)
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        if this.search_input.focus_handle(cx).is_focused(window) {
                                            window.blur(cx);
                                        }
                                    }))
                                    .child(fixed_height_input(
                                        Input::new(&self.search_input)
                                            .id("swipe-search-input")
                                            .cleanable(true)
                                            .prefix(Icon::new(IconName::Search).size(px(13.5))),
                                        ctrl_h,
                                    )),
                            ),
                    )
                    .when(!sorted_tags.is_empty(), |el| {
                        el.child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .text_size(scaled_f32(10.5, cx))
                                        .font_semibold()
                                        .text_color(pal.text_muted)
                                        .child(Icon::new(IconName::Tag).size(px(11.5)))
                                        .child(swipe_notes::label_tags_colon(locale)),
                                )
                                .children(sorted_tags.into_iter().map(|(tag, cnt)| {
                                    let tag_lower = tag.to_lowercase();
                                    let is_active = self
                                        .tag_filter
                                        .as_deref()
                                        .is_some_and(|t| t.to_lowercase() == tag_lower);
                                    let tag_click = tag.clone();
                                    let tag_id = build_swipe_tag_element_id(&tag);
                                    div()
                                        .id(tag_id)
                                        .test_support()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(r_pill)
                                        .border_1()
                                        .border_color(if is_active {
                                            pal.accent
                                        } else {
                                            pal.border
                                        })
                                        .bg(if is_active {
                                            pal.accent
                                        } else {
                                            pal.bg_elevated
                                        })
                                        .text_size(scaled_f32(10.6, cx))
                                        .font_semibold()
                                        .text_color(if is_active {
                                            pal.accent_fg
                                        } else {
                                            pal.text_sec
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if this.tag_filter.as_deref().is_some_and(|cur| {
                                                cur.to_lowercase() == tag_click.to_lowercase()
                                            }) {
                                                this.tag_filter = None;
                                            } else {
                                                this.tag_filter = Some(tag_click.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(format!("#{tag} ({cnt})"))
                                })),
                        )
                    }),
            )
            .child(if filtered_empty {
                v_flex()
                    .flex_1()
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
                            .child(
                                div()
                                    .size(px(42.0))
                                    .rounded(r_ctrl)
                                    .bg(pal.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Scissors)
                                            .size(px(20.0))
                                            .text_color(pal.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(14.0, cx))
                                    .font_bold()
                                    .text_color(pal.text)
                                    .child(if total == 0 {
                                        swipe_notes::empty_no_atoms(locale)
                                    } else {
                                        swipe_notes::empty_no_match(locale)
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(12.0, cx))
                                    .text_color(pal.text_sec)
                                    .text_center()
                                    .child(swipe_notes::empty_subtitle(locale)),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .image_cache(self.thumb_cache.clone())
                            .id("swipe-library-scroll-area")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_4()
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap_3()
                                    .children(
                                        filtered_arc.iter().take(self.visible_cap).cloned().map(
                                            |atom| {
                                                Self::render_swipe_atom_card(
                                                    atom,
                                                    &thumb_dir,
                                                    &thumb_cache,
                                                    locale,
                                                    &mono_font,
                                                    &pal,
                                                    cx,
                                                )
                                            },
                                        ),
                                    )
                                    .when(filtered_arc.len() > self.visible_cap, |el| {
                                        let remaining =
                                            filtered_arc.len().saturating_sub(self.visible_cap);
                                        let step_cnt = remaining.min(SWIPE_PAGE_STEP);
                                        el.child(
                                            h_flex().w_full().pt_2().justify_center().child(
                                                Button::new("btn-swipe-load-more")
                                                    .outline()
                                                    .h(ctrl_h)
                                                    .px(px(12.0))
                                                    .label(format!(
                                                        "+{step_cnt} ({}/{})",
                                                        self.visible_cap,
                                                        filtered_arc.len()
                                                    ))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.visible_cap = this
                                                            .visible_cap
                                                            .saturating_add(SWIPE_PAGE_STEP);
                                                        cx.notify();
                                                    })),
                                            ),
                                        )
                                    }),
                            ),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
                    .into_any_element()
            })
    }
}
