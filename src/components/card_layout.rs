use gpui_kit::{Pixels, px};

/// Baseline 16:9 thumbnail stage height for a ~286px reference card.
pub const CARD_THUMB_HEIGHT: Pixels = px(160.0);

/// Responsive geometry & typography tokens derived from the live column card width
/// across 1, 2, 3, 4, and 5+ horizontal columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLayoutMetrics {
    pub card_width: Pixels,
    pub thumb_height: Pixels,
    pub thumb_aspect_ratio: f32,
    pub row_height: Pixels,
    pub card_radius: Pixels,
    pub top_radius: Pixels,
    pub overlay_inset: Pixels,
    pub pill_scale: f32,
    pub show_mined_pill: bool,
    pub bookmark_pad: Pixels,
    pub bookmark_icon_size: Pixels,
    pub body_px: Pixels,
    pub body_py: Pixels,
    pub body_gap: Pixels,
    pub title_font_size: Pixels,
    pub title_box_height: Pixels,
    pub meta_font_size: Pixels,
    pub metrics_px: Pixels,
    pub metrics_py: Pixels,
    pub metric_val_size: Pixels,
    pub metric_lbl_size: Pixels,
}

impl Default for CardLayoutMetrics {
    fn default() -> Self {
        Self::from_card_width(286.0)
    }
}

impl CardLayoutMetrics {
    pub fn from_card_width(card_w: f32) -> Self {
        Self::from_card_width_and_scale(card_w, 1.0, px(10.0))
    }

    pub fn from_card_width_and_scale(
        card_w: f32,
        ui_scale: f32,
        active_card_radius: Pixels,
    ) -> Self {
        let clamped_w = card_w.max(220.0);
        let inner_w = (clamped_w - 2.0).max(160.0);
        let thumb_h = (inner_w * 9.0 / 16.0).round();
        let thumb_aspect_ratio = inner_w / thumb_h.max(1.0);
        let scale = (clamped_w / 300.0).clamp(0.86, 1.18);
        let factor = ui_scale.clamp(0.90, 1.25);
        let is_default_scale = (factor - 1.0).abs() < 0.001;
        let is_default_radius = (active_card_radius.as_f32() - 10.0).abs() < 0.01;

        let card_r = if active_card_radius.as_f32() <= 0.01 {
            0.0
        } else if is_default_radius {
            (10.0 * scale).round().clamp(8.0, 12.0)
        } else {
            active_card_radius.as_f32().clamp(0.0, 16.0)
        };
        let top_r = if card_r <= 0.01 {
            0.0
        } else {
            (card_r - 1.0).max(1.0)
        };

        let title_fs_base = (13.0 * scale).clamp(11.8, 14.5);
        let title_fs = if is_default_scale {
            title_fs_base
        } else {
            (title_fs_base * factor).clamp(11.0, 18.0)
        };
        let title_box_h = (title_fs * 1.35 * 2.0).ceil();
        let body_h_base = (136.0 * scale).round().clamp(118.0, 162.0);
        let body_h = if is_default_scale {
            body_h_base
        } else {
            (body_h_base * factor).round().clamp(112.0, 210.0)
        };

        let meta_fs_base = (11.2 * scale).clamp(10.2, 12.4);
        let val_fs_base = (11.5 * scale).clamp(10.2, 12.8);
        let lbl_fs_base = (9.5 * scale).clamp(8.5, 10.5);

        Self {
            card_width: px(clamped_w),
            thumb_height: px(thumb_h),
            thumb_aspect_ratio,
            row_height: px(thumb_h + body_h),
            card_radius: px(card_r),
            top_radius: px(top_r),
            overlay_inset: px((8.0 * scale).round().clamp(6.0, 10.0)),
            pill_scale: scale.clamp(0.86, 1.12),
            show_mined_pill: clamped_w >= 268.0,
            bookmark_pad: px((4.0 * scale).round().clamp(3.5, 5.5)),
            bookmark_icon_size: px((12.0 * scale).clamp(10.5, 13.5)),
            body_px: px((12.0 * scale).round().clamp(9.0, 15.0)),
            body_py: px((10.0 * scale).round().clamp(8.0, 12.5)),
            body_gap: px((6.0 * scale).round().clamp(4.5, 8.0)),
            title_font_size: px(title_fs),
            title_box_height: px(title_box_h),
            meta_font_size: px(if is_default_scale {
                meta_fs_base
            } else {
                (meta_fs_base * factor).clamp(9.5, 15.5)
            }),
            metrics_px: px((8.0 * scale).round().clamp(6.0, 11.0)),
            metrics_py: px((5.5 * scale).clamp(4.5, 7.2)),
            metric_val_size: px(if is_default_scale {
                val_fs_base
            } else {
                (val_fs_base * factor).clamp(9.5, 16.0)
            }),
            metric_lbl_size: px(if is_default_scale {
                lbl_fs_base
            } else {
                (lbl_fs_base * factor).clamp(8.5, 13.5)
            }),
        }
    }

    /// Compact `180px` mobile-feed geometry for Step 3.1 Feed Shadow-Boxing blind tests.
    /// Locks exact 180px card width (`178x100` 16:9 thumbnail stage) so creators judge real
    /// mobile-feed thumb-stopping legibility alongside real niche outliers.
    pub fn compact_180px(ui_scale: f32, active_card_radius: Pixels) -> Self {
        let card_w = 180.0_f32;
        let inner_w = card_w - 2.0; // 178px
        let thumb_h = (inner_w * 9.0 / 16.0).round(); // 100px
        let thumb_aspect_ratio = inner_w / thumb_h.max(1.0);
        let factor = ui_scale.clamp(0.90, 1.25);
        let card_r = if active_card_radius.as_f32() <= 0.01 {
            0.0
        } else {
            active_card_radius.as_f32().min(8.0)
        };
        let top_r = if card_r <= 0.01 {
            0.0
        } else {
            (card_r - 1.0).max(1.0)
        };
        let title_fs = (11.2 * factor).clamp(10.4, 13.2);
        let title_box_h = (title_fs * 1.32 * 2.0).ceil();
        let body_h = (104.0 * factor).round().clamp(96.0, 134.0);

        Self {
            card_width: px(card_w),
            thumb_height: px(thumb_h),
            thumb_aspect_ratio,
            row_height: px(thumb_h + body_h),
            card_radius: px(card_r),
            top_radius: px(top_r),
            overlay_inset: px(5.0),
            pill_scale: 0.78,
            show_mined_pill: false,
            bookmark_pad: px(3.0),
            bookmark_icon_size: px(10.0),
            body_px: px(8.0),
            body_py: px(7.0),
            body_gap: px(4.0),
            title_font_size: px(title_fs),
            title_box_height: px(title_box_h),
            meta_font_size: px((9.8 * factor).clamp(9.0, 11.8)),
            metrics_px: px(5.5),
            metrics_py: px(4.0),
            metric_val_size: px((9.8 * factor).clamp(9.0, 11.8)),
            metric_lbl_size: px((8.2 * factor).clamp(7.8, 10.2)),
        }
    }
}
