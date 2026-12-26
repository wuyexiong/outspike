use crate::{CoreResult, models::VideoOutlier};
use serde::{Deserialize, Serialize};
use std::{fmt::Write as _, sync::Arc};

/// Supported tabular & structured export formats for filtered outlier lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Json,
    Csv,
}

impl ExportFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => "csv",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Csv => "CSV",
        }
    }
}

/// Clean, host-path-free outlier row serialized to `.json` and `.csv` exports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlierExportRow {
    pub rank: usize,
    pub video_id: String,
    pub url: String,
    pub title: String,
    pub channel_title: String,
    pub channel_handle: String,
    pub channel_id: String,
    pub channel_url: String,
    pub subs: u64,
    pub views: u64,
    pub median_views: u64,
    pub outlier_multiplier: f64,
    #[serde(default)]
    pub velocity_multiplier: f64,
    pub views_to_subs: f64,
    pub views_per_day: u64,
    #[serde(default)]
    pub views_per_hour: u64,
    pub likes: u64,
    pub comments: u64,
    pub duration_sec: u32,
    pub duration_fmt: String,
    pub published_at: String,
    pub age_days: f64,
    #[serde(default)]
    pub age_hours: f64,
    pub is_consistent_winner: bool,
    pub source_mode: String,
    pub content_style: String,
    pub pack_id: String,
    pub lane_label: String,
    pub matched_query: String,
    pub teardown_priority_score: f64,
    pub is_bookmarked: bool,
    pub thumbnail_url: String,
}

pub fn build_export_rows(outliers: &[Arc<VideoOutlier>]) -> Vec<OutlierExportRow> {
    outliers
        .iter()
        .enumerate()
        .map(|(idx, v)| OutlierExportRow {
            rank: idx + 1,
            video_id: v.video_id.clone(),
            url: v.url.clone(),
            title: v.title.clone(),
            channel_title: v.channel_title.clone(),
            channel_handle: v.channel_handle.clone(),
            channel_id: v.channel_id.clone(),
            channel_url: v.channel_url.clone(),
            subs: v.subs,
            views: v.views,
            median_views: v.median_views,
            outlier_multiplier: (v.outlier_multiplier * 100.0).round() / 100.0,
            velocity_multiplier: (v.effective_velocity_multiplier() * 100.0).round() / 100.0,
            views_to_subs: (v.views_to_subs * 100.0).round() / 100.0,
            views_per_day: v.views_per_day,
            views_per_hour: v.effective_views_per_hour(),
            likes: v.likes,
            comments: v.comments,
            duration_sec: v.duration_sec,
            duration_fmt: v.duration_fmt.clone(),
            published_at: v.published_at.clone(),
            age_days: (v.age_days * 100.0).round() / 100.0,
            age_hours: (v.effective_age_hours() * 100.0).round() / 100.0,
            is_consistent_winner: v.is_consistent_winner,
            source_mode: v.source_mode.as_code().to_owned(),
            content_style: v.content_style.as_code().to_owned(),
            pack_id: v.pack_id.clone(),
            lane_label: v.lane_label.clone(),
            matched_query: v.matched_query.clone(),
            teardown_priority_score: (v.teardown_priority_score * 100.0).round() / 100.0,
            is_bookmarked: v.is_bookmarked,
            thumbnail_url: v.thumbnail_url.clone(),
        })
        .collect()
}

/// Serializes the filtered outlier list to pretty-printed UTF-8 JSON.
pub fn serialize_outliers_json(outliers: &[Arc<VideoOutlier>]) -> CoreResult<String> {
    let rows = build_export_rows(outliers);
    let mut payload = serde_json::to_string_pretty(&rows)?;
    payload.push('\n');
    Ok(payload)
}

fn is_csv_formula_trigger(cell: &str) -> bool {
    let trimmed = cell.trim_start_matches(' ');
    matches!(
        trimmed.as_bytes().first().copied(),
        Some(b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r')
    )
}

fn push_csv_cell(buf: &mut String, cell: &str) {
    let neutralize_formula = is_csv_formula_trigger(cell);
    let needs_quotes = neutralize_formula
        || cell.contains(',')
        || cell.contains('"')
        || cell.contains('\n')
        || cell.contains('\r')
        || cell.starts_with(' ')
        || cell.ends_with(' ');
    if needs_quotes {
        buf.push('"');
        if neutralize_formula {
            buf.push('\'');
        }
        for ch in cell.chars() {
            if ch == '"' {
                buf.push('"');
            }
            buf.push(ch);
        }
        buf.push('"');
    } else {
        buf.push_str(cell);
    }
}

/// UTF-8 Byte Order Mark (`EF BB BF`) prepended to CSV exports so Microsoft Excel,
/// WPS Office, and Apple Numbers open Chinese / CJK UTF-8 columns without Mojibake.
pub const CSV_UTF8_BOM: &str = "\u{FEFF}";

/// Serializes the filtered outlier list to RFC 4180 compliant UTF-8 CSV (with UTF-8 BOM).
pub fn serialize_outliers_csv(outliers: &[Arc<VideoOutlier>]) -> String {
    const HEADERS: &[&str] = &[
        "rank",
        "video_id",
        "url",
        "title",
        "channel_title",
        "channel_handle",
        "channel_id",
        "channel_url",
        "subs",
        "views",
        "median_views",
        "outlier_multiplier",
        "velocity_multiplier",
        "views_to_subs",
        "views_per_day",
        "views_per_hour",
        "likes",
        "comments",
        "duration_sec",
        "duration_fmt",
        "published_at",
        "age_days",
        "age_hours",
        "is_consistent_winner",
        "source_mode",
        "content_style",
        "pack_id",
        "lane_label",
        "matched_query",
        "teardown_priority_score",
        "is_bookmarked",
        "thumbnail_url",
    ];

    let rows = build_export_rows(outliers);
    let mut out = String::with_capacity(260 + rows.len() * 280);
    out.push_str(CSV_UTF8_BOM);
    out.push_str(&HEADERS.join(","));
    out.push('\n');

    for r in rows {
        let _ = write!(out, "{},", r.rank);
        push_csv_cell(&mut out, &r.video_id);
        out.push(',');
        push_csv_cell(&mut out, &r.url);
        out.push(',');
        push_csv_cell(&mut out, &r.title);
        out.push(',');
        push_csv_cell(&mut out, &r.channel_title);
        out.push(',');
        push_csv_cell(&mut out, &r.channel_handle);
        out.push(',');
        push_csv_cell(&mut out, &r.channel_id);
        out.push(',');
        push_csv_cell(&mut out, &r.channel_url);
        let _ = write!(
            out,
            ",{},{},{},{:.2},{:.2},{:.2},{},{},{},{},{},",
            r.subs,
            r.views,
            r.median_views,
            r.outlier_multiplier,
            r.velocity_multiplier,
            r.views_to_subs,
            r.views_per_day,
            r.views_per_hour,
            r.likes,
            r.comments,
            r.duration_sec,
        );
        push_csv_cell(&mut out, &r.duration_fmt);
        out.push(',');
        push_csv_cell(&mut out, &r.published_at);
        let _ = write!(
            out,
            ",{:.2},{:.2},{},",
            r.age_days, r.age_hours, r.is_consistent_winner
        );
        push_csv_cell(&mut out, &r.source_mode);
        out.push(',');
        push_csv_cell(&mut out, &r.content_style);
        out.push(',');
        push_csv_cell(&mut out, &r.pack_id);
        out.push(',');
        push_csv_cell(&mut out, &r.lane_label);
        out.push(',');
        push_csv_cell(&mut out, &r.matched_query);
        let _ = write!(
            out,
            ",{:.2},{},",
            r.teardown_priority_score, r.is_bookmarked
        );
        push_csv_cell(&mut out, &r.thumbnail_url);
        out.push('\n');
    }

    out
}

/// Builds a sanitized, collision-resistant filename such as `outspike-indie_saas-20261218-005512.csv`.
pub fn build_scoped_export_filename(scope: &str, extension: &str, timestamp_tag: &str) -> String {
    let mut clean_scope = String::with_capacity(scope.len());
    let mut prev_sep = true;
    for ch in scope.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            clean_scope.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if (ch == '_' || ch == '-' || ch == ' ' || ch == ':') && !prev_sep {
            clean_scope.push('_');
            prev_sep = true;
        }
    }
    while clean_scope.ends_with('_') {
        clean_scope.pop();
    }
    if clean_scope.is_empty() {
        "outliers".clone_into(&mut clean_scope);
    } else if clean_scope.len() > 28 {
        clean_scope.truncate(28);
        while clean_scope.ends_with('_') {
            clean_scope.pop();
        }
    }

    let clean_ext: String = extension
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let ext = if clean_ext.is_empty() {
        "txt"
    } else {
        clean_ext.as_str()
    };

    let clean_ts: String = timestamp_tag
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    let ts = if clean_ts.is_empty() {
        "export"
    } else {
        clean_ts.as_str()
    };

    format!("outspike-{clean_scope}-{ts}.{ext}")
}

/// Builds a sanitized, collision-resistant filename for tabular outlier list exports.
pub fn build_export_filename(scope: &str, format: ExportFormat, timestamp_tag: &str) -> String {
    build_scoped_export_filename(scope, format.extension(), timestamp_tag)
}
