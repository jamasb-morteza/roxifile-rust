use crate::domains::media::dto::playlists::PlaylistSummary;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct TasteClusterRecommendation {
    pub label: String,
    pub contributor_count: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CuratorPlaylistRecommendation {
    pub playlist: PlaylistSummary,
    pub curator_name: String,
    pub match_score: i64,
    pub matched_tags: Vec<String>,
    pub copy_authorized_tracks: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobileRecommendationsResponse {
    pub taste_consent_granted: bool,
    pub taste_signal_count: i64,
    pub collaborative_clusters: Vec<TasteClusterRecommendation>,
    pub curator_playlists: Vec<CuratorPlaylistRecommendation>,
    pub privacy_notice: String,
}

#[derive(Clone, Debug)]
pub struct ClientTasteSignalInput {
    pub fingerprint_hex: String,
    pub play_weight: i32,
    pub completion_ratio_bp: i16,
}

#[derive(Serialize)]
pub struct MobileTasteStatus {
    pub consent_granted: bool,
    pub signal_count: usize,
}
