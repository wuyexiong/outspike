//! 24-hour YouTube API response cache (`api_cache`) and DST-aware `America/Los_Angeles`
//! Pacific Time daily quota ledger (`quota_ledger`).

use super::{PACK_RESULT_CACHE_PREFIX, now_unix, sync_bookmark_flags};
use crate::StorageResult;
use chrono::{DateTime, Utc};
use outspike_core::{
    models::{QuotaSpendEntry, QuotaStatus, VideoOutlier},
    youtube_api::ApiCacheStore,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashMap, sync::Arc};

/// Default Time-To-Live (24 hours) for cached YouTube API responses and pack scan snapshots.
pub const DEFAULT_CACHE_TTL_SECS: i64 = 86_400; // 24 hours

// -- 24h API Cache (`api_cache`) --

/// Reads a cached JSON response from `api_cache` if its age relative to `now_unix` is within `ttl_secs`.
/// When `ttl_secs <= 0` (explicit `--refresh` / force-live mode) or `fetched_at > now_unix` (backward clock skew),
/// always returns `Ok(None)`.
pub fn get_api_cache_at(
    conn: &Connection,
    cache_key: &str,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<Option<String>> {
    if ttl_secs <= 0 {
        return Ok(None);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT response_json, fetched_at_unix FROM api_cache WHERE cache_key = ?1",
    )?;
    let row: Option<(String, i64)> = stmt
        .query_row(params![cache_key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;

    if let Some((payload, fetched_at)) = row
        && fetched_at <= now_unix
        && (now_unix - fetched_at) <= ttl_secs
    {
        return Ok(Some(payload));
    }
    Ok(None)
}

/// Reads a cached JSON response from `api_cache` using [`DEFAULT_CACHE_TTL_SECS`] (24 hours).
pub fn get_api_cache(conn: &Connection, cache_key: &str) -> StorageResult<Option<String>> {
    get_api_cache_at(conn, cache_key, now_unix(), DEFAULT_CACHE_TTL_SECS)
}

/// Upserts a JSON response into `api_cache` stamped with an explicit `now_unix` epoch timestamp.
pub fn put_api_cache_at(
    conn: &Connection,
    cache_key: &str,
    endpoint: &str,
    response_json: &str,
    now_unix: i64,
) -> StorageResult<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO api_cache (cache_key, endpoint, response_json, fetched_at_unix)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET
            endpoint = excluded.endpoint,
            response_json = excluded.response_json,
            fetched_at_unix = excluded.fetched_at_unix",
    )?;
    stmt.execute(params![cache_key, endpoint, response_json, now_unix])?;
    Ok(())
}

/// Upserts a JSON response into `api_cache` stamped with the current UTC epoch timestamp.
pub fn put_api_cache(
    conn: &Connection,
    cache_key: &str,
    endpoint: &str,
    response_json: &str,
) -> StorageResult<()> {
    put_api_cache_at(conn, cache_key, endpoint, response_json, now_unix())
}

/// Deletes `api_cache` entries older than `now_unix - ttl_secs` and returns the removed row count.
pub fn purge_expired_api_cache(
    conn: &Connection,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<usize> {
    let cutoff = now_unix.saturating_sub(ttl_secs);
    let removed = conn.execute(
        "DELETE FROM api_cache WHERE fetched_at_unix < ?1",
        params![cutoff],
    )?;
    Ok(removed)
}

/// Clears all rows from `api_cache` and returns the removed row count.
pub fn clear_all_api_cache(conn: &Connection) -> StorageResult<usize> {
    let removed = conn.execute("DELETE FROM api_cache", [])?;
    Ok(removed)
}

/// Lists all stored `pack_outliers:*` snapshot timestamps (`cache_pack_key -> fetched_at_unix`)
/// from `api_cache` so the UI workbench can evaluate mode-context cache freshness and 0-unit
/// cache-hit quota estimates synchronously at 120Hz without blocking on SQLite.
pub fn list_pack_scan_cache_timestamps(conn: &Connection) -> StorageResult<HashMap<String, i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT cache_key, fetched_at_unix
         FROM api_cache
         WHERE cache_key >= 'pack_outliers:' AND cache_key < 'pack_outliers;'",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (raw_key, ts) = row?;
        if let Some(stripped) = raw_key.strip_prefix(PACK_RESULT_CACHE_PREFIX)
            && !stripped.is_empty()
        {
            out.insert(stripped.to_owned(), ts);
        }
    }
    Ok(out)
}

/// Loads a cached outlier list for `pack_id` if its snapshot age relative to `now_unix` is within `ttl_secs`.
pub fn load_cached_pack_outliers_at(
    conn: &Connection,
    pack_id: &str,
    now_unix: i64,
    ttl_secs: i64,
) -> StorageResult<Option<Vec<Arc<VideoOutlier>>>> {
    let cache_key = format!("{PACK_RESULT_CACHE_PREFIX}{pack_id}");
    let Some(json_str) = get_api_cache_at(conn, &cache_key, now_unix, ttl_secs)? else {
        return Ok(None);
    };

    let mut parsed: Vec<VideoOutlier> = serde_json::from_str(&json_str)?;
    sync_bookmark_flags(conn, &mut parsed)?;
    Ok(Some(parsed.into_iter().map(Arc::new).collect()))
}

/// Loads 24h cached outlier list for a `pack_id` (0 API quota spent).
pub fn load_cached_pack_outliers(
    conn: &Connection,
    pack_id: &str,
) -> StorageResult<Option<Vec<Arc<VideoOutlier>>>> {
    load_cached_pack_outliers_at(conn, pack_id, now_unix(), DEFAULT_CACHE_TTL_SECS)
}

/// Adapter bridging `rusqlite::Connection` directly into `outspike_core`'s 4-stage YouTube API funnel.
pub struct SqliteApiCache<'a> {
    conn: &'a Connection,
    ttl_secs: i64,
}

impl<'a> SqliteApiCache<'a> {
    /// Creates a SQLite-backed [`ApiCacheStore`] adapter with [`DEFAULT_CACHE_TTL_SECS`].
    pub const fn new(conn: &'a Connection) -> Self {
        Self {
            conn,
            ttl_secs: DEFAULT_CACHE_TTL_SECS,
        }
    }

    /// Overrides the cache freshness window in seconds.
    #[must_use]
    pub const fn with_ttl_secs(mut self, ttl_secs: i64) -> Self {
        self.ttl_secs = ttl_secs;
        self
    }
}

impl ApiCacheStore for SqliteApiCache<'_> {
    fn get_cached(&mut self, cache_key: &str) -> Option<String> {
        get_api_cache_at(self.conn, cache_key, now_unix(), self.ttl_secs)
            .ok()
            .flatten()
    }

    fn put_cached(&mut self, cache_key: &str, endpoint: &str, response_json: &str) {
        let _ = put_api_cache_at(self.conn, cache_key, endpoint, response_json, now_unix());
    }

    fn record_live_spend(&mut self, entry: &mut QuotaSpendEntry) {
        if entry.persisted || entry.units == 0 {
            return;
        }
        let dt = DateTime::from_timestamp(entry.created_at_unix, 0).unwrap_or_else(Utc::now);
        if record_quota_spend_at(self.conn, &entry.endpoint, entry.units, dt).is_ok() {
            entry.persisted = true;
        }
    }
}

// -- Pacific Time (`America/Los_Angeles`) Daily Quota Ledger (`quota_ledger`) --

/// Computes the Pacific Time calendar date (`YYYY-MM-DD`) and seconds remaining until next PT midnight (`00:00:00 America/Los_Angeles`).
pub fn pt_date_and_seconds_until_reset(now_utc: DateTime<Utc>) -> (String, u64) {
    outspike_core::scoring::pacific_date_and_seconds_until_reset(now_utc)
}

/// Records a single API quota expenditure stamped with its Pacific Time date.
pub fn record_quota_spend_at(
    conn: &Connection,
    endpoint: &str,
    units: u32,
    at_utc: DateTime<Utc>,
) -> StorageResult<()> {
    if units == 0 {
        return Ok(());
    }
    let (pt_date, _) = pt_date_and_seconds_until_reset(at_utc);
    let mut stmt = conn.prepare_cached(
        "INSERT INTO quota_ledger (pt_date, endpoint, units, created_at_unix)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    stmt.execute(params![
        pt_date,
        endpoint,
        i64::from(units),
        at_utc.timestamp()
    ])?;
    Ok(())
}

/// Prunes historical `quota_ledger` rows from previous Pacific Time dates (`pt_date < today_pt`).
pub fn purge_stale_quota_ledger(conn: &Connection, now_utc: DateTime<Utc>) -> StorageResult<usize> {
    let (pt_date, _) = pt_date_and_seconds_until_reset(now_utc);
    let removed = conn.execute(
        "DELETE FROM quota_ledger WHERE pt_date < ?1",
        params![pt_date],
    )?;
    Ok(removed)
}

/// Records a [`QuotaSpendEntry`] unless it was already persisted immediately by [`SqliteApiCache`].
pub fn record_quota_spend_entry_at(
    conn: &Connection,
    entry: &QuotaSpendEntry,
    fallback_utc: DateTime<Utc>,
) -> StorageResult<()> {
    if entry.persisted || entry.units == 0 {
        return Ok(());
    }
    let dt = DateTime::from_timestamp(entry.created_at_unix, 0).unwrap_or(fallback_utc);
    record_quota_spend_at(conn, &entry.endpoint, entry.units, dt)
}

/// Reads aggregated quota usage for the Pacific Time day containing `now_utc`.
/// Crosses over to `0` automatically when `America/Los_Angeles` enters a new date.
pub fn read_pt_quota_at(conn: &Connection, now_utc: DateTime<Utc>) -> StorageResult<QuotaStatus> {
    let (pt_date, seconds_until_reset) = pt_date_and_seconds_until_reset(now_utc);
    let mut stmt =
        conn.prepare_cached("SELECT COALESCE(SUM(units), 0) FROM quota_ledger WHERE pt_date = ?1")?;
    let total_i64: i64 = stmt.query_row(params![pt_date], |r| r.get(0))?;
    let used_units = u32::try_from(total_i64.max(0)).unwrap_or(u32::MAX);

    Ok(QuotaStatus {
        pt_date,
        used_units,
        daily_limit: QuotaStatus::DAILY_FREE_LIMIT,
        seconds_until_reset,
    })
}

/// Reads today's Pacific Time YouTube API quota status.
pub fn read_today_pt_quota(conn: &Connection) -> StorageResult<QuotaStatus> {
    read_pt_quota_at(conn, Utc::now())
}
