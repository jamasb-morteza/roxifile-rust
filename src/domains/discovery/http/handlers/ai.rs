use crate::domains::discovery::actions::ai as actions;
use crate::domains::discovery::dto::ai::{AutoTagInput, IndexFilesInput, TtsInput, UpdateAiPreferencesInput};
use crate::domains::identity::authenticate_bearer_token;
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateAiPreferencesPayload {
    pub enabled: bool,
    #[validate(required, max_length(32))]
    pub provider: String,
    #[validate(required, max_length(255))]
    pub base_url: String,
    #[validate(required, max_length(128))]
    pub embedding_model: String,
    #[validate(required, max_length(128))]
    pub chat_model: String,
    pub auto_tag_enabled: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct IndexFilesPayload {
    pub file_id: Option<i64>,
    #[validate(max_length(8192))]
    pub text_excerpt: Option<String>,
}

#[laravel::query]
pub struct SemanticSearchQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AutoTagPayload {
    pub file_ids: Option<Vec<i64>>,
    pub apply: Option<bool>,
}

#[laravel::query]
pub struct RecommendationQuery {
    pub limit: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ApplySmartOrgPayload {
    pub file_ids: Option<Vec<i64>>,
}

#[laravel::query]
pub struct TtsQuery {
    pub metadata: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct TtsPayload {
    #[validate(required, max_length(2000))]
    pub text: String,
    #[validate(max_length(32))]
    pub voice: Option<String>,
    pub rate: Option<f32>,
}

pub async fn preferences(user: Authenticated<User>) -> laravel::Result<Response> {
    json(actions::get_preferences(&user).await?, StatusCode::OK)
}

pub async fn update_preferences(
    user: Authenticated<User>,
    Valid(input): Valid<UpdateAiPreferencesPayload>,
) -> laravel::Result<Response> {
    let updated = actions::update_preferences(
        &user,
        UpdateAiPreferencesInput {
            enabled: input.enabled,
            provider: input.provider,
            base_url: input.base_url,
            embedding_model: input.embedding_model,
            chat_model: input.chat_model,
            auto_tag_enabled: input.auto_tag_enabled,
        },
    )
    .await?;
    json(updated, StatusCode::OK)
}

pub async fn index(user: Authenticated<User>, Valid(input): Valid<IndexFilesPayload>) -> laravel::Result<Response> {
    let summary = actions::index_files(
        &user,
        IndexFilesInput {
            file_id: input.file_id,
            text_excerpt: input.text_excerpt,
        },
    )
    .await?;
    json(summary, StatusCode::OK)
}

pub async fn search(user: Authenticated<User>, Query(query): Query<SemanticSearchQuery>) -> laravel::Result<Response> {
    let q = query.q.as_deref().unwrap_or("");
    json(actions::semantic_search(&user, q, query.limit).await?, StatusCode::OK)
}

pub async fn auto_tag(user: Authenticated<User>, Valid(input): Valid<AutoTagPayload>) -> laravel::Result<Response> {
    let result = actions::auto_tag_files(
        &user,
        AutoTagInput {
            file_ids: input.file_ids.unwrap_or_default(),
            apply: input.apply.unwrap_or(false),
        },
    )
    .await?;
    json(result, StatusCode::OK)
}

pub async fn media_recommendations(
    user: Authenticated<User>,
    Query(query): Query<RecommendationQuery>,
) -> laravel::Result<Response> {
    json(
        actions::media_recommendations(&user, query.limit).await?,
        StatusCode::OK,
    )
}

pub async fn smart_org_plan(user: Authenticated<User>) -> laravel::Result<Response> {
    json(actions::smart_organization_plan(&user).await?, StatusCode::OK)
}

pub async fn smart_org_apply(
    user: Authenticated<User>,
    Valid(input): Valid<ApplySmartOrgPayload>,
) -> laravel::Result<Response> {
    let res = actions::apply_smart_organization(&user, input.file_ids.unwrap_or_default()).await?;
    json(res, StatusCode::OK)
}

pub async fn tts_synthesize(
    Query(query): Query<TtsQuery>,
    form: ValidRequest<TtsPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let user = authenticate_bearer_token(request.header("authorization"), "tts:synthesize").await?;
    let wants_json = query.metadata.unwrap_or(false);

    let out = actions::synthesize_tts(
        &user,
        TtsInput {
            text: input.text,
            voice: input.voice,
            rate: input.rate,
        },
    )
    .await?;

    if wants_json {
        return json(out.metadata, StatusCode::OK);
    }

    Ok(Response::new(out.wav_bytes)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "audio/wav")
        .with_header("Content-Disposition", "inline; filename=\"speech.wav\"")
        .with_header("Cache-Control", "private, no-store"))
}
