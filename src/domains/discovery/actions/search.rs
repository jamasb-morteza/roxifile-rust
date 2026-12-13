//! Search only independently verified, owner-scoped logical entries.
use crate::domains::discovery::dto::{Definition, Entry, SavedSearch, SearchPage, invalid};
use crate::observability::cache::{get_or_load, invalidate_saved_searches, metadata_ttl, saved_searches_key};
use crate::{
    domains::{catalog, identity},
    models::User,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::db;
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
    get_or_load(&saved_searches_key(owner), metadata_ttl(), || async move {
        let rows=db::query!("SELECT id,name,kind,definition::text AS definition FROM saved_file_searches WHERE user_id={owner} ORDER BY kind,name,id LIMIT 100").select().await?;
        rows.into_iter()
            .map(|r| {
                Ok(SavedSearch {
                    id: r.try_get::<i64>("id")?.to_string(),
                    name: r.try_get("name")?,
                    kind: r.try_get("kind")?,
                    definition: Definition::parse(&r.try_get::<String>("definition")?)?,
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
    let spec = serde_json::to_string(&d)?;
    let result = db::transaction(async |_|{
        catalog::lock_owner(owner).await?;
        if let Some(id)=d.directory { catalog::require_visible(owner,Some(id)).await?; }
        if let Some(id)=d.connection
            && db::query!("SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id={id} AND user_id={owner})").scalar::<bool>().await?!=Some(true) {
            return Err(invalid());
        }
        if let Some(id)=id {
            if id<=0 {return Err(invalid());}
            if db::query!("SELECT EXISTS(SELECT 1 FROM saved_file_searches WHERE user_id={owner} AND id={id})").scalar::<bool>().await?!=Some(true) {
                return Err(laravel::abort_with(404,"Saved view unavailable."));
            }
            if db::query!("UPDATE saved_file_searches SET name={name},kind={kind},definition=CAST({spec} AS jsonb)
                WHERE user_id={owner} AND id={id} AND NOT EXISTS(SELECT 1 FROM saved_file_searches other WHERE other.user_id={owner} AND other.kind={kind} AND other.name={name} AND other.id<>{id})").update().await?!=1 {
                return Err(laravel::abort_with(409,"Saved view already exists."));
            }
            return Ok(());
        }
        let count=db::query!("SELECT count(*) FROM saved_file_searches WHERE user_id={owner}").scalar::<i64>().await?.unwrap_or(0);
        if count>=100 {return Err(laravel::abort_with(409,"Saved view limit reached."));}
        if db::query!("INSERT INTO saved_file_searches(user_id,name,kind,definition) VALUES({owner},{name},{kind},CAST({spec} AS jsonb)) ON CONFLICT(user_id,kind,name) DO NOTHING RETURNING id").insert_returning().await?.is_none() {
            return Err(laravel::abort_with(409,"Saved view already exists."));
        }
        Ok(())
    }).await;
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
    if db::query!("DELETE FROM saved_file_searches WHERE user_id={owner} AND id={id}")
        .delete()
        .await?
        != 1
    {
        return Err(laravel::abort_with(404, "Saved view unavailable."));
    }
    invalidate_saved_searches(owner).await;
    Ok(())
}

pub async fn run_saved(user: &User, id: i64, cursor: Option<&str>) -> laravel::Result<SearchPage> {
    let owner = identity::owner(user)?;
    if id <= 0 {
        return Err(invalid());
    }
    let spec = db::query!("SELECT definition::text FROM saved_file_searches WHERE user_id={owner} AND id={id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Saved view unavailable."))?;
    search(user, Definition::parse(&spec)?, cursor).await
}
