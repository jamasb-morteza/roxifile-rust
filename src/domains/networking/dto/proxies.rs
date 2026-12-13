use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ProxySummary {
    pub id: String,
    pub name: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub has_auth: bool,
    pub enabled: bool,
    pub scheduled: bool,
    pub revision: i64,
    pub latest: Option<String>,
    pub mtproto: Option<String>,
    pub availability_pct: Option<f64>,
    pub assigned_session_count: i64,
}

#[derive(Clone, Debug)]
pub struct CreateProxyDto {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct UpdateProxyDto {
    pub name: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProxyProbeRunSummary {
    pub token: String,
    pub revision: i64,
    pub source: String,
    pub mode: String,
    pub state: String,
    pub result: Option<String>,
    pub failure_layer: Option<String>,
    pub failure_code: Option<String>,
    pub started_ms: i64,
    pub finished_ms: Option<i64>,
    pub duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProxyAvailabilitySummary {
    pub revision: i64,
    pub enabled: bool,
    pub scheduled: bool,
    pub next_due_ms: i64,
    pub reachable: i64,
    pub unreachable: i64,
    pub unknown: i64,
    pub running: i64,
    pub latest_ms: Option<i64>,
    pub percent: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProbeSampleSummary {
    pub layer: String,
    pub outcome: String,
    pub destination: String,
    pub duration_ms: i64,
    pub finished_ms: i64,
    pub http_status: Option<i16>,
    pub answer_count: Option<i32>,
    pub out_segments: Option<i64>,
    pub retransmitted_segments: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProxyDetailResponse {
    pub proxy: ProxySummary,
    pub availability: ProxyAvailabilitySummary,
    pub runs: Vec<ProxyProbeRunSummary>,
    pub samples: Vec<ProbeSampleSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunProbeResponse {
    pub cooldown_or_busy: bool,
    pub samples: Vec<ProbeSampleSummary>,
    pub diagnostics: ProxyDetailResponse,
}
