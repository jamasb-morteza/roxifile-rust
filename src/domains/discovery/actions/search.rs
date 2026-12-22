//! Search only independently verified, owner-scoped logical entries.
use crate::domains::discovery::dto::{Definition, Entry, SavedSearch, SearchPage, invalid};
use crate::observability::cache::{get_or_load, invalidate_saved_searches, metadata_ttl, saved_searches_key};
use crate::{
    domains::{catalog, identity},
    models::{SavedFileSearch, SavedFileSearchPolicy, TelegramSession, User},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    definition_digest: String,
    owner: i64,
    text: String,
    number: i64,
    kind: String,
    id: i64,
}
pub async fn search(user: &User, d: Definition, cursor: Option<&str>) -> laravel::Result<SearchPage> {
    d.validate()?;
    let owner = identity::owner(user)?;
    let spec = serde_json::to_string(&d)?;
    let definition_digest = URL_SAFE_NO_PAD.encode(Sha256::digest(spec.as_bytes()));
    let c = cursor
        .map(|raw| {
            if raw.len() > 8192 {
                return Err(invalid());
            }
            let bytes = URL_SAFE_NO_PAD.decode(raw).map_err(|_| invalid())?;
            let c: Cursor = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if c.definition_digest != definition_digest
                || c.owner != owner
                || c.id <= 0
                || !matches!(c.kind.as_str(), "file" | "directory")
                || c.text.len() > 1024
            {
                return Err(invalid());
            }
            Ok(c)
        })
        .transpose()?;
    let before = c.is_some();
    let ct = c.as_ref().map(|c| c.text.as_str()).unwrap_or("");
    let cn = c.as_ref().map(|c| c.number).unwrap_or(0);
    let ck = c.as_ref().map(|c| c.kind.as_str()).unwrap_or("");
    let ci = c.as_ref().map(|c| c.id).unwrap_or(0);
    // One MVCC statement; custom plans allow selective search modes to use their expression indexes.
    let rows = db::default_connection()?
        .transaction(async |tx| {
            tx.query("SET LOCAL statement_timeout = '3s'").statement().await?;
            tx.query("SET LOCAL pg_trgm.similarity_threshold = '0.3'")
                .statement()
                .await?;
            tx.query("SET LOCAL plan_cache_mode = force_custom_plan")
                .statement()
                .await?;
            tx.query(include_str!("../queries/search.sql"))
                .bind(spec)
                .bind(owner)
                .bind(before)
                .bind(ct)
                .bind(cn)
                .bind(ck)
                .bind(ci)
                .select()
                .await
        })
        .await?;
    let more = rows.len() > 50;
    let mut data = Vec::new();
    let mut next_cursor = None;
    for r in rows.into_iter().take(50) {
        let id: i64 = r.try_get("id")?;
        let kind: String = r.try_get("kind")?;
        if more {
            next_cursor = Some(URL_SAFE_NO_PAD.encode(serde_json::to_vec(&Cursor {
                definition_digest: definition_digest.clone(),
                owner,
                text: r.try_get("sk_text")?,
                number: r.try_get("sk_num")?,
                kind: kind.clone(),
                id,
            })?));
        }
        data.push(Entry {
            id: id.to_string(),
            kind,
            name: r.try_get("name")?,
            original_name: r.try_get("original_name")?,
            directory_id: r.try_get::<Option<i64>>("directory_id")?.map(|v| v.to_string()),
            size_bytes: r.try_get::<Option<i64>>("size_bytes")?.map(|v| v.to_string()),
            mime_type: r.try_get("mime_type")?,
            created_at_unix: r.try_get::<i64>("created")?.to_string(),
            updated_at_unix: r.try_get::<i64>("updated")?.to_string(),
            trashed: r.try_get("trashed")?,
        });
    }
    Ok(SearchPage { data, next_cursor })
}

pub async fn saved(user: &User) -> laravel::Result<Vec<SavedSearch>> {
    let owner = identity::owner(user)?;
    let user_id = user.id;
    get_or_load(&saved_searches_key(owner), metadata_ttl(), || async move {
        let rows = SavedFileSearch::query()
            .filter(SavedFileSearch::user_id.eq(user_id))
            .order_by(SavedFileSearch::kind.asc())
            .order_by(SavedFileSearch::name.asc())
            .order_by(SavedFileSearch::id.asc())
            .limit(100)
            .get()
            .await?;
        rows.into_iter()
            .map(|r| {
                let spec = serde_json::to_string(&r.definition)?;
                Ok(SavedSearch {
                    id: r.id.to_string(),
                    name: r.name,
                    kind: r.kind,
                    definition: Definition::parse(&spec)?,
                })
            })
            .collect()
    })
    .await
}
pub async fn save(user: &User, id: Option<i64>, name: &str, kind: &str, mut d: Definition) -> laravel::Result<()> {
    if name.trim() != name
        || name.is_empty()
        || name.len() > 120
        || name.chars().any(char::is_control)
        || !matches!(kind, "search" | "smart_folder")
    {
        return Err(invalid());
    }
    if kind == "smart_folder" {
        if d.kind.as_deref() == Some("directory") {
            return Err(invalid());
        }
        d.kind = Some("file".into());
    }
    d.validate()?;
    let owner = identity::owner(user)?;
    let definition_json = serde_json::to_value(&d)?;
    let result = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if let Some(dir_id) = d.directory {
            catalog::require_visible(owner, Some(dir_id)).await?;
        }
        if let Some(session_id) = d.connection
            && !TelegramSession::query()
                .filter(TelegramSession::id.eq(session_id))
                .filter(TelegramSession::user_id.eq(user.id))
                .exists()
                .await?
        {
            return Err(invalid());
        }
        if let Some(id) = id {
            if id <= 0 {
                return Err(invalid());
            }
            let Some(mut existing) = SavedFileSearch::find(id).await? else {
                return Err(laravel::abort_with(404, "Saved view unavailable."));
            };
            if !user.can(SavedFileSearchPolicy::update, &existing).await? {
                return Err(laravel::abort_with(404, "Saved view unavailable."));
            }
            let duplicate = SavedFileSearch::query()
                .filter(SavedFileSearch::user_id.eq(user.id))
                .filter(SavedFileSearch::kind.eq(kind))
                .filter(SavedFileSearch::name.eq(name))
                .filter(SavedFileSearch::id.ne(id))
                .exists()
                .await?;
            if duplicate {
                return Err(laravel::abort_with(409, "Saved view already exists."));
            }
            update!(existing {
                name: name.to_owned(),
                kind: kind.to_owned(),
                definition: definition_json,
            })
            .await?;
            return Ok(());
        }
        let count = user.saved_searches().count().await?;
        if count >= 100 {
            return Err(laravel::abort_with(409, "Saved view limit reached."));
        }
        let duplicate = SavedFileSearch::query()
            .filter(SavedFileSearch::user_id.eq(user.id))
            .filter(SavedFileSearch::kind.eq(kind))
            .filter(SavedFileSearch::name.eq(name))
            .exists()
            .await?;
        if duplicate {
            return Err(laravel::abort_with(409, "Saved view already exists."));
        }
        create!(SavedFileSearch {
            user,
            name: name.to_owned(),
            kind: kind.to_owned(),
            definition: definition_json,
        })
        .await?;
        Ok(())
    })
    .await;
    if result.is_ok() {
        invalidate_saved_searches(owner).await;
    }
    result
}
pub async fn delete(user: &User, id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if id <= 0 {
        return Err(invalid());
    }
    let Some(saved_search) = SavedFileSearch::find(id).await? else {
        return Err(laravel::abort_with(404, "Saved view unavailable."));
    };
    if !user.can(SavedFileSearchPolicy::delete, &saved_search).await? {
        return Err(laravel::abort_with(404, "Saved view unavailable."));
    }
    saved_search.delete().await?;
    invalidate_saved_searches(owner).await;
    Ok(())
}

pub async fn run_saved(user: &User, id: i64, cursor: Option<&str>) -> laravel::Result<SearchPage> {
    let _owner = identity::owner(user)?;
    if id <= 0 {
        return Err(invalid());
    }
    let Some(saved_search) = SavedFileSearch::find(id).await? else {
        return Err(laravel::abort_with(404, "Saved view unavailable."));
    };
    if !user.can(SavedFileSearchPolicy::view, &saved_search).await? {
        return Err(laravel::abort_with(404, "Saved view unavailable."));
    }
    let spec = serde_json::to_string(&saved_search.definition)?;
    search(user, Definition::parse(&spec)?, cursor).await
}
