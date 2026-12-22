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
    notification::NotificationType,
    scroll::{ScrollableElement as _, ScrollbarAxis},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, ElementId, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription,
    TestSupportExt as _, Window, div, img, px, relative,
};
use outspike_core::{
    i18n::Locale,
    models::{PLATFORM_YOUTUBE, SwipeAtom, SwipeAtomKind},
    scoring::format_duration,
};
use outspike_storage::paths::thumb_file_path_in;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Center-pane Atomic Swipe Library workbench (Step 3.3):
/// - Browse, search, filter by kind (`hook | title_formula | thumbnail_frame | peak_clip`) and tags
/// - Create new atoms, edit clipped atoms, copy snippets, jump back to source videos at 0 quota
/// - One-way clean `.md` / `.json` Downloads export sharing the same SQLite `swipe_atoms` table as `outspike-cli`
pub struct SwipeLibraryView {
    scroll_handle: ScrollHandle,
    thumb_cache: Entity<BoundedImageCache>,
    kind_filter: Option<SwipeAtomKind>,
    tag_filter: Option<String>,
    search_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl SwipeLibraryView {
    fn search_placeholder(locale: Locale) -> &'static str {
        locale.pick(
            "Filter swipe atoms by formula, spoken line, note, channel, or tag...",
            "按标题母版、开场原话、复盘要点、频道或标签检索爆款元件...",
        )
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_entity = cx.global::<GlobalStore>().entity();
        let initial_locale = store_entity.read(cx).locale;
        let thumb_cache = BoundedImageCache::new(BoundedImageCacheConfig::grid_thumbnails(), cx);

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(Self::search_placeholder(initial_locale))
                .clean_on_escape()
        });

        let mut subs = Vec::with_capacity(2);
        subs.push(cx.subscribe_in(
            &store_entity,
            window,
            |this, _store, event: &StoreEvent, window, cx| match event {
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
                StoreEvent::SwipeAtomsUpdated | StoreEvent::ThemeChanged(_) => {
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &search_input,
            window,
            |_this, _state, ev: &InputEvent, _window, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        Self {
            scroll_handle: ScrollHandle::new(),
            thumb_cache,
            kind_filter: None,
            tag_filter: None,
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
        if let Some(req_tag) = tag_filter {
            let needle = req_tag.to_lowercase();
            if !atom.tags.iter().any(|t| t.to_lowercase() == needle) {
                return false;
            }
        }
        if let Some(q) = query_lower {
            let hit = atom.title_or_template.to_lowercase().contains(q)
                || atom.content_body.to_lowercase().contains(q)
                || atom.takeaway_note.to_lowercase().contains(q)
                || atom
                    .source_video_id
                    .as_deref()
                    .is_some_and(|v| v.to_lowercase().contains(q))
                || atom
                    .source_channel
                    .as_deref()
                    .is_some_and(|c| c.to_lowercase().contains(q))
                || atom.tags.iter().any(|t| t.to_lowercase().contains(q));
            if !hit {
                return false;
            }
        }
        true
    }

    fn format_copy_payload(atom: &SwipeAtom, locale: Locale) -> String {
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
            out.push_str("\nNote: ");
            out.push_str(atom.takeaway_note.trim());
        }
        out
    }

    fn request_delete_atom_confirmation(
        atom_id: String,
        atom_title: &str,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let s = locale.strings();
        let hot_color = OutspikePalette::current(cx).hot;
        let dialog_btn_h = scaled_px(FORM_CONTROL_HEIGHT, cx);
        let title_str = locale.pick("Delete Swipe Atom?", "确认删除该爆款元件？");
        let desc_str = match locale {
            Locale::En => format!(
                "Permanently delete \"{atom_title}\" from your local SQLite Atomic Swipe Library? Source videos and bookmarks will remain untouched."
            ),
            Locale::ZhCn => format!(
                "将从本地 SQLite 爆款元件库中永久删除「{atom_title}」。原视频缓存与收藏记录不受影响。"
            ),
        };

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
                                .label(s.action_cancel)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("confirm-delete-swipe-atom")
                                .danger()
                                .h(dialog_btn_h)
                                .icon(IconName::Trash)
                                .label(locale.pick("Delete", "确认删除"))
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

        let raw_query = self.search_input.read(cx).value();
        let query_norm = raw_query.trim().to_lowercase();
        let query_opt = (!query_norm.is_empty()).then_some(query_norm.as_str());

        let filtered: Vec<SwipeAtom> = all_atoms
            .iter()
            .filter(|atom| {
                Self::atom_matches(
                    atom,
                    self.kind_filter,
                    self.tag_filter.as_deref(),
                    query_opt,
                )
            })
            .cloned()
            .collect();

        // Count per atom kind across all stored atoms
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

        // Collect sorted tag frequencies across all atoms
        let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
        for atom in &all_atoms {
            for tag in &atom.tags {
                let norm = tag.trim().to_owned();
                if !norm.is_empty() {
                    *tag_counts.entry(norm).or_insert(0) += 1;
                }
            }
        }
        let sorted_tags: Vec<(String, usize)> = tag_counts.into_iter().take(24).collect();

        let ctrl_h = scaled_px(FILTER_CONTROL_HEIGHT, cx);
        let r_card = card_radius(cx);
        let r_ctrl = control_radius(cx);
        let r_pill = pill_radius(4.0, cx);

        let filter_pills: [(Option<SwipeAtomKind>, &'static str, String); 5] = [
            (
                None,
                "swipe-filter-all",
                format!("{} ({total})", locale.pick("All", "全部")),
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

        let export_atoms_md = filtered.clone();
        let export_atoms_json = filtered.clone();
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
                // Top Header Bar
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
                                    .child(locale.pick(
                                        "Atomic Swipe Library",
                                        "原子级爆款元件库",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(11.2, cx))
                                    .text_color(pal.text_muted)
                                    .child(locale.pick(
                                        "Reusable hooks, title formulas, thumbnail frames & retention peak clips · Shared SQLite with `outspike-cli atoms search`.",
                                        "可复用的黄金开头、标题母版、封面骨架与高留存波峰片段 · 与 `outspike-cli atoms search` 共享本地 SQLite。",
                                    )),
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
                                    .label(locale.pick("New Atom", "新建元件"))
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
                                    .disabled(filtered.is_empty())
                                    .icon(IconName::FileText)
                                    .label(locale.pick("Export .md", "导出 .md"))
                                    .on_click(move |_, _, cx| {
                                        let atoms = export_atoms_md.clone();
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
                                    .disabled(filtered.is_empty())
                                    .icon(IconName::Code)
                                    .label(locale.pick("Export .json", "导出 .json"))
                                    .on_click(move |_, _, cx| {
                                        let atoms = export_atoms_json.clone();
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
                // Kind Filter Strip + Search Box + Tag Chips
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
                            .child(
                                h_flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .children(filter_pills.into_iter().map(
                                        |(kind_opt, btn_id, label)| {
                                            let active = self.kind_filter == kind_opt;
                                            Button::new(btn_id)
                                                .h(ctrl_h)
                                                .px(px(10.0))
                                                .when(active, Button::primary)
                                                .when(!active, Button::outline)
                                                .label(label)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.kind_filter = kind_opt;
                                                    cx.notify();
                                                }))
                                        },
                                    )),
                            )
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
                                        .child(locale.pick("Tags:", "标签：")),
                                )
                                .children(sorted_tags.into_iter().map(|(tag, cnt)| {
                                    let is_active = self
                                        .tag_filter
                                        .as_deref()
                                        .is_some_and(|t| t.eq_ignore_ascii_case(&tag));
                                    let tag_click = tag.clone();
                                    let tag_slug: String = tag
                                        .chars()
                                        .map(|c| {
                                            if c.is_ascii_alphanumeric() {
                                                c.to_ascii_lowercase()
                                            } else {
                                                '_'
                                            }
                                        })
                                        .collect();
                                    div()
                                        .id(ElementId::Name(format!("swipe-tag-{tag_slug}").into()))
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
                                            if this
                                                .tag_filter
                                                .as_deref()
                                                .is_some_and(|cur| {
                                                    cur.eq_ignore_ascii_case(&tag_click)
                                                })
                                            {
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
            .child(if filtered.is_empty() {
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
                                        locale.pick(
                                            "No Clipped Viral Atoms Yet",
                                            "暂无剪藏的爆款元件",
                                        )
                                    } else {
                                        locale.pick(
                                            "No Atoms Match Current Filter",
                                            "当前筛选条件下无匹配元件",
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(scaled_f32(12.0, cx))
                                    .text_color(pal.text_sec)
                                    .text_center()
                                    .child(locale.pick(
                                        "Clip opening hooks, title formulas, thumbnail frames, and retention peaks directly from the right Teardown Inspector, or click New Atom above.",
                                        "在右侧法医拆解台即可一键剪藏黄金开头、标题母版、封面骨架与留存波峰，也可点击右上角「新建元件」手动沉淀。",
                                    )),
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
                            .id("swipe-library-scroll-area")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_4()
                            .child(
                                v_flex().w_full().gap_3().children(filtered.into_iter().map(
                                    |atom| {
                                        let kind_color = match atom.atom_kind {
                                            SwipeAtomKind::Hook => pal.hot,
                                            SwipeAtomKind::TitleFormula
                                            | SwipeAtomKind::PeakClip => pal.accent,
                                            SwipeAtomKind::ThumbnailFrame => pal.cyan,
                                        };
                                        let local_thumb: Option<PathBuf> = atom
                                            .source_video_id
                                            .as_deref()
                                            .and_then(|vid| thumb_file_path_in(&thumb_dir, vid))
                                            .filter(|p| {
                                                std::fs::metadata(p)
                                                    .is_ok_and(|m| m.is_file() && m.len() > 0)
                                            });
                                        let show_thumb_preview = atom.atom_kind
                                            == SwipeAtomKind::ThumbnailFrame
                                            && local_thumb.is_some();

                                        let ts_range = match (atom.start_sec, atom.end_sec) {
                                            (Some(s), Some(e)) => Some(format!(
                                                "{} - {}",
                                                format_duration(s.max(0.0).floor() as u32),
                                                format_duration(e.max(0.0).ceil() as u32)
                                            )),
                                            (Some(s), None) => Some(format_duration(
                                                s.max(0.0).floor() as u32,
                                            )),
                                            _ => None,
                                        };

                                        let copy_payload = Self::format_copy_payload(&atom, locale);
                                        let atom_for_edit = atom.clone();
                                        let id_for_del = atom.id.clone();
                                        let title_for_del = atom.title_or_template.clone();
                                        let src_vid_open = atom.source_video_id.clone();
                                        let card_cache = thumb_cache.clone();

                                        v_flex()
                                            .id(ElementId::Name(
                                                format!("swipe-atom-card-{}", atom.id).into(),
                                            ))
                                            .test_support()
                                            .w_full()
                                            .gap_2()
                                            .p_3p5()
                                            .rounded(r_card)
                                            .bg(pal.bg_card)
                                            .border_1()
                                            .border_color(pal.border)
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
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .px(px(7.0))
                                                                    .py(px(2.0))
                                                                    .rounded(r_pill)
                                                                    .bg(pal.bg_elevated)
                                                                    .border_1()
                                                                    .border_color(kind_color)
                                                                    .font_family(mono_font.clone())
                                                                    .text_size(scaled_f32(10.2, cx))
                                                                    .font_bold()
                                                                    .text_color(kind_color)
                                                                    .child(
                                                                        atom.atom_kind
                                                                            .label(locale),
                                                                    ),
                                                            )
                                                            .when_some(
                                                                atom.outlier_multiplier,
                                                                |el, mult| {
                                                                    el.child(
                                                                        div()
                                                                            .px(px(6.0))
                                                                            .py(px(2.0))
                                                                            .rounded(r_pill)
                                                                            .bg(pal.accent_soft)
                                                                            .font_family(
                                                                                mono_font.clone(),
                                                                            )
                                                                            .text_size(scaled_f32(
                                                                                10.2, cx,
                                                                            ))
                                                                            .font_bold()
                                                                            .text_color(pal.accent)
                                                                            .child(format!(
                                                                                "{mult:.1}x"
                                                                            )),
                                                                    )
                                                                },
                                                            )
                                                            .when_some(ts_range, |el, rng| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(6.0))
                                                                        .py(px(2.0))
                                                                        .rounded(r_pill)
                                                                        .bg(pal.bg_elevated)
                                                                        .font_family(
                                                                            mono_font.clone(),
                                                                        )
                                                                        .text_size(scaled_f32(
                                                                            10.0, cx,
                                                                        ))
                                                                        .text_color(pal.cyan)
                                                                        .child(format!("[{rng}]")),
                                                                )
                                                            })
                                                            .when_some(
                                                                atom.source_channel.clone(),
                                                                |el, ch| {
                                                                    el.child(
                                                                        div()
                                                                            .text_size(scaled_f32(
                                                                                10.8, cx,
                                                                            ))
                                                                            .text_color(
                                                                                pal.text_muted,
                                                                            )
                                                                            .child(ch),
                                                                    )
                                                                },
                                                            ),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .child(
                                                                Button::new(SharedString::from(
                                                                    format!(
                                                                        "btn-swipe-copy-{}",
                                                                        atom.id
                                                                    ),
                                                                ))
                                                                .outline()
                                                                .h(ctrl_h)
                                                                .px(px(9.0))
                                                                .icon(IconName::Copy)
                                                                .label(locale.pick("Copy", "复制"))
                                                                .on_click(move |_, window, cx| {
                                                                    cx.write_to_clipboard(
                                                                        ClipboardItem::new_string(
                                                                            copy_payload.clone(),
                                                                        ),
                                                                    );
                                                                    window.push_notification(
                                                                        (
                                                                            NotificationType::Success,
                                                                            locale.pick(
                                                                                "Swipe atom copied to clipboard",
                                                                                "已复制爆款元件到剪贴板",
                                                                            ),
                                                                        ),
                                                                        cx,
                                                                    );
                                                                }),
                                                            )
                                                            .when_some(src_vid_open, |el, vid| {
                                                                el.child(
                                                                    Button::new(
                                                                        SharedString::from(format!(
                                                                            "btn-swipe-source-{}",
                                                                            atom.id
                                                                        )),
                                                                    )
                                                                    .outline()
                                                                    .h(ctrl_h)
                                                                    .px(px(9.0))
                                                                    .icon(IconName::Play)
                                                                    .label(locale.pick(
                                                                        "Source",
                                                                        "原片",
                                                                    ))
                                                                    .on_click(move |_, _, cx| {
                                                                        let target = vid.clone();
                                                                        GlobalStore::get(cx)
                                                                            .update(cx, |s, cx| {
                                                                                let _ = s.open_source_video_from_swipe_atom(&target, cx);
                                                                            });
                                                                    }),
                                                                )
                                                            })
                                                            .child(
                                                                Button::new(SharedString::from(
                                                                    format!(
                                                                        "btn-swipe-edit-{}",
                                                                        atom.id
                                                                    ),
                                                                ))
                                                                .outline()
                                                                .h(ctrl_h)
                                                                .px(px(9.0))
                                                                .icon(IconName::Pencil)
                                                                .label(locale.pick("Edit", "编辑"))
                                                                .on_click(move |_, window, cx| {
                                                                    if !window.has_active_dialog(cx)
                                                                    {
                                                                        let _ =
                                                                            open_swipe_atom_dialog(
                                                                                atom_for_edit
                                                                                    .clone(),
                                                                                true,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                    }
                                                                }),
                                                            )
                                                            .child(
                                                                Button::new(SharedString::from(
                                                                    format!(
                                                                        "btn-swipe-delete-{}",
                                                                        atom.id
                                                                    ),
                                                                ))
                                                                .ghost()
                                                                .h(ctrl_h)
                                                                .px(px(8.0))
                                                                .icon(IconName::Trash)
                                                                .on_click(cx.listener(
                                                                    move |_, _, window, cx| {
                                                                        Self::request_delete_atom_confirmation(
                                                                            id_for_del.clone(),
                                                                            &title_for_del,
                                                                            locale,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_start()
                                                    .gap_3()
                                                    .when(show_thumb_preview, |el| {
                                                        if let Some(thumb_path) = local_thumb {
                                                            el.child(
                                                                div()
                                                                    .w(px(160.0))
                                                                    .h(px(90.0))
                                                                    .flex_shrink_0()
                                                                    .rounded(r_ctrl)
                                                                    .overflow_hidden()
                                                                    .bg(pal.bg_elevated)
                                                                    .border_1()
                                                                    .border_color(pal.border)
                                                                    .child(
                                                                        img(thumb_path)
                                                                            .image_cache(&card_cache)
                                                                            .id(ElementId::Name(
                                                                                format!(
                                                                                    "swipe-thumb-{}",
                                                                                    atom.id
                                                                                )
                                                                                .into(),
                                                                            ))
                                                                            .w_full()
                                                                            .h_full()
                                                                            .aspect_ratio(16.0 / 9.0)
                                                                            .rounded(r_ctrl)
                                                                            .object_fit(
                                                                                ObjectFit::Cover,
                                                                            )
                                                                            .test_support(),
                                                                    ),
                                                            )
                                                        } else {
                                                            el
                                                        }
                                                    })
                                                    .child(
                                                        v_flex()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .text_size(scaled_f32(
                                                                        13.2, cx,
                                                                    ))
                                                                    .font_bold()
                                                                    .text_color(pal.text)
                                                                    .child(
                                                                        atom.title_or_template
                                                                            .clone(),
                                                                    ),
                                                            )
                                                            .when(
                                                                !atom
                                                                    .content_body
                                                                    .trim()
                                                                    .is_empty(),
                                                                |el| {
                                                                    el.child(
                                                                        div()
                                                                            .text_size(scaled_f32(
                                                                                12.0, cx,
                                                                            ))
                                                                            .line_height(relative(
                                                                                1.42,
                                                                            ))
                                                                            .text_color(
                                                                                pal.text_sec,
                                                                            )
                                                                            .child(
                                                                                atom.content_body
                                                                                    .clone(),
                                                                            ),
                                                                    )
                                                                },
                                                            )
                                                            .when(
                                                                !atom
                                                                    .takeaway_note
                                                                    .trim()
                                                                    .is_empty(),
                                                                |el| {
                                                                    el.child(
                                                                        h_flex()
                                                                            .items_start()
                                                                            .gap_1p5()
                                                                            .px(px(8.0))
                                                                            .py(px(5.0))
                                                                            .rounded(r_ctrl)
                                                                            .bg(pal.bg_elevated)
                                                                            .border_1()
                                                                            .border_color(
                                                                                pal.border,
                                                                            )
                                                                            .text_size(scaled_f32(
                                                                                11.4, cx,
                                                                            ))
                                                                            .text_color(pal.text)
                                                                            .child(
                                                                                Icon::new(
                                                                                    IconName::Pencil,
                                                                                )
                                                                                .size(px(11.5))
                                                                                .mt(px(2.5))
                                                                                .text_color(
                                                                                    pal.accent,
                                                                                ),
                                                                            )
                                                                            .child(
                                                                                atom.takeaway_note
                                                                                    .clone(),
                                                                            ),
                                                                    )
                                                                },
                                                            )
                                                            .when(!atom.tags.is_empty(), |el| {
                                                                el.child(
                                                                    h_flex()
                                                                        .flex_wrap()
                                                                        .gap_1()
                                                                        .children(
                                                                            atom.tags
                                                                                .iter()
                                                                                .map(|t| {
                                                                                    div()
                                                                                        .px(px(6.0))
                                                                                        .py(px(1.5))
                                                                                        .rounded(
                                                                                            r_pill,
                                                                                        )
                                                                                        .bg(pal
                                                                                            .bg_elevated)
                                                                                        .border_1()
                                                                                        .border_color(
                                                                                            pal.border,
                                                                                        )
                                                                                        .font_family(
                                                                                            mono_font
                                                                                                .clone(),
                                                                                        )
                                                                                        .text_size(
                                                                                            scaled_f32(
                                                                                                9.8,
                                                                                                cx,
                                                                                            ),
                                                                                        )
                                                                                        .text_color(
                                                                                            pal.text_sec,
                                                                                        )
                                                                                        .child(
                                                                                            format!(
                                                                                                "#{t}"
                                                                                            ),
                                                                                        )
                                                                                }),
                                                                        ),
                                                                )
                                                            }),
                                                    ),
                                            )
                                    },
                                )),
                            ),
                    )
                    .scrollbar(&self.scroll_handle, ScrollbarAxis::Vertical)
                    .into_any_element()
            })
    }
}
