use super::{
    AppStore, CommentsLoadState, ForensicsLoadState, NavTarget, StoreEvent, TranscriptLoadState,
};
use chrono::Utc;
use gpui_kit::{Context, SharedString};
use outspike_core::{
    creator_lab::ChannelDnaProfile,
    models::{
        HotComment, RecentLookup, SwipeAtom, TeardownMaterials, TranscriptSegment, VideoOutlier,
    },
    retention::VideoForensicsExt,
};
use std::sync::Arc;

impl AppStore {
    pub fn seed_test_swipe_atoms(&mut self, atoms: Vec<SwipeAtom>, cx: &mut Context<Self>) {
        self.swipe_atoms = atoms;
        self.swipe_atoms.sort_by(|a, b| {
            b.created_at_unix
                .cmp(&a.created_at_unix)
                .then_with(|| a.id.cmp(&b.id))
        });
        cx.emit(StoreEvent::SwipeAtomsUpdated);
        cx.notify();
    }

    /// Seeds a synthetic Creator Lab `ChannelDnaProfile` for headless UI & unit tests (network disabled).
    pub fn seed_test_creator_profile(
        &mut self,
        profile: ChannelDnaProfile,
        open_in_lab: bool,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let cid = profile.channel_id.clone();
        if profile.is_self_channel {
            for existing in self.channel_dna_profiles.values_mut() {
                if existing.is_self_channel && existing.channel_id != cid {
                    Arc::make_mut(existing).is_self_channel = false;
                }
            }
            self.self_channel_id = Some(cid.clone());
            self.settings
                .my_channel_handle
                .clone_from(&profile.channel_handle);
        }
        let upload_arcs: Vec<Arc<VideoOutlier>> = profile
            .recent_uploads
            .iter()
            .cloned()
            .map(Arc::new)
            .collect();
        self.merge_known_outliers(&upload_arcs);
        self.channel_dna_profiles
            .insert(cid.clone(), Arc::new(profile));
        if open_in_lab {
            self.record_creator_lab_return_nav();
            let shared_cid: SharedString = cid.into();
            self.active_creator_channel_id = Some(shared_cid.clone());
            self.active_nav = NavTarget::CreatorLab(shared_cid);
            cx.emit(StoreEvent::NavChanged(self.active_nav.clone()));
        }
        self.recompute_visible_snapshot();
        cx.emit(StoreEvent::CreatorLabUpdated);
        cx.emit(StoreEvent::OutliersUpdated);
        cx.notify();
    }

    /// Seeds synthetic recent `Cmd+K` lookups for headless UI & unit tests.
    pub fn seed_test_recent_lookups(&mut self, entries: Vec<RecentLookup>, cx: &mut Context<Self>) {
        self.auto_network_fetch = false;
        self.recent_lookups = entries;
        cx.emit(StoreEvent::RecentLookupsUpdated);
        cx.notify();
    }

    /// Seeds synthetic teardown materials (comments + transcript) into `AppStore` for unit and headless UI tests.
    pub fn seed_test_materials(
        &mut self,
        video_id: &str,
        comments: Option<Vec<HotComment>>,
        transcript: Option<Vec<TranscriptSegment>>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        self.comments_state = if comments.is_some() {
            CommentsLoadState::Loaded { from_cache: true }
        } else {
            CommentsLoadState::NotLoaded
        };
        self.transcript_state = match &transcript {
            Some(segs) if !segs.is_empty() => TranscriptLoadState::Loaded { from_cache: true },
            Some(_) => TranscriptLoadState::Unavailable {
                reason: "No public captions on video".into(),
            },
            None => TranscriptLoadState::NotLoaded,
        };
        self.active_materials = Some(Arc::new(TeardownMaterials {
            video_id: video_id.to_owned(),
            comments: comments.unwrap_or_default(),
            transcript: transcript.unwrap_or_default(),
            fetched_at_unix: Utc::now().timestamp(),
        }));
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::MaterialsLoaded {
            video_id: video_id.to_owned().into(),
        });
        cx.notify();
    }

    /// Seeds synthetic Step 2.2 extended forensics (`Most Replayed`, Storyboard, SponsorBlock,
    /// `PacingTelemetry`, production hints) into `AppStore` for unit and headless UI tests.
    pub fn seed_test_forensics(
        &mut self,
        forensics: VideoForensicsExt,
        from_cache: bool,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let vid = forensics.video_id.clone();
        self.forensics_state = ForensicsLoadState::Loaded {
            from_cache,
            has_heatmap: forensics.heatmap.is_some(),
        };
        self.active_forensics = Some(Arc::new(forensics));
        self.materials_revision = self.materials_revision.wrapping_add(1);
        self.cache_active_inspection_snapshot();
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: vid.into(),
        });
        cx.notify();
    }

    /// Seeds a gracefully degraded Step 2.2 forensics state (e.g. network 429 or watch HTML error)
    /// while preserving any offline local signals (`PacingTelemetry`, chapters, production hints).
    pub fn seed_test_forensics_degraded(
        &mut self,
        offline_forensics: Option<VideoForensicsExt>,
        reason: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.auto_network_fetch = false;
        let vid = offline_forensics
            .as_ref()
            .map(|f| f.video_id.clone())
            .or_else(|| self.selected_video.as_ref().map(|v| v.video_id.clone()))
            .unwrap_or_default();
        self.forensics_state = ForensicsLoadState::Degraded {
            reason: reason.into(),
        };
        self.active_forensics = offline_forensics.map(Arc::new);
        self.materials_revision = self.materials_revision.wrapping_add(1);
        cx.emit(StoreEvent::ForensicsLoaded {
            video_id: vid.into(),
        });
        cx.notify();
    }
}
