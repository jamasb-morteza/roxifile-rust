//! Search only independently verified, owner-scoped logical entries.
use crate::{models::User, support::catalog};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::db::{
    self,
    sqlx::{Postgres, Row},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Definition {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_after: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_before: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_after: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_before: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<i64>,
    pub subtree: bool,
    pub trash: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encryption: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Condition>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    All {
        rules: Vec<Condition>,
    },
    Any {
        rules: Vec<Condition>,
    },
    Text {
        field: String,
        value: String,
        mode: String,
    },
    Range {
        field: String,
        min: Option<i64>,
        max: Option<i64>,
    },
    Metadata {
        key: String,
        value: String,
    },
}
fn valid_text(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
impl Condition {
    fn validate(&self, depth: usize, nodes: &mut usize) -> bool {
        *nodes += 1;
        if depth > 4 || *nodes > 32 {
            return false;
        }
        match self {
            Self::All { rules } | Self::Any { rules } => {
                !rules.is_empty() && rules.len() <= 8 && rules.iter().all(|r| r.validate(depth + 1, nodes))
            }
            Self::Text { field, value, mode } => {
                ["name", "description", "mime", "extension", "kind", "provider"].contains(&field.as_str())
                    && ["exact", "prefix", "contains"].contains(&mode.as_str())
                    && valid_text(value, 256)
            }
            Self::Range { field, min, max } => {
                ["size", "created", "updated"].contains(&field.as_str())
                    && (min.is_some() || max.is_some())
                    && min.is_none_or(|v| v >= 0)
                    && max.is_none_or(|v| v >= 0)
                    && !matches!((min,max),(Some(a),Some(b)) if a>b)
                    && (field == "size" || [*min, *max].into_iter().flatten().all(|v| v <= 253402300799))
            }
            Self::Metadata { key, value } => valid_text(key, 64) && valid_text(value, 256),
        }
    }
}
fn invalid() -> laravel::Error {
    laravel::abort_with(422, "Invalid search definition or cursor.")
}
fn allowed(value: &Option<String>, options: &[&str]) -> bool {
    value.as_deref().is_none_or(|v| options.contains(&v))
}
impl Definition {
    pub fn parse(raw: &str) -> laravel::Result<Self> {
        if raw.len() > 4096 {
            return Err(invalid());
        }
        let mut d: Self = serde_json::from_str(raw).map_err(|_| invalid())?;
        d.version = Some(d.version.unwrap_or(1));
        d.validate()?;
        Ok(d)
    }
    pub fn validate(&self) -> laravel::Result<()> {
        let text_ok = |v: &Option<String>, max: usize| {
            v.as_ref()
                .is_none_or(|s| !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        };
        let ranges = [
            (self.min_size, self.max_size),
            (self.created_after, self.created_before),
            (self.updated_after, self.updated_before),
        ];
        if self.version != Some(1)
            || !allowed(&self.mode, &["contains", "exact", "prefix", "fuzzy", "fulltext"])
            || !allowed(&self.kind, &["file", "directory"])
            || !allowed(&self.sort, &["name", "created", "updated", "size", "id"])
            || !allowed(&self.direction, &["asc", "desc"])
            || !allowed(&self.provider, &["telegram"])
            || !allowed(&self.encryption, &["not_managed"])
            || !text_ok(&self.q, 256)
            || !text_ok(&self.mime, 127)
            || !text_ok(&self.extension, 255)
            || !text_ok(&self.description, 256)
            || !text_ok(&self.metadata_key, 64)
            || !text_ok(&self.metadata_value, 256)
            || self.metadata_key.is_some() != self.metadata_value.is_some()
            || self.connection.is_some_and(|x| x <= 0)
            || self.directory.is_some_and(|x| x <= 0)
            || ranges.iter().any(|(a, b)| {
                a.is_some_and(|x| x < 0) || b.is_some_and(|x| x < 0) || matches!((a,b),(Some(a),Some(b)) if a>b)
            })
            || [
                self.created_after,
                self.created_before,
                self.updated_after,
                self.updated_before,
            ]
            .into_iter()
            .flatten()
            .any(|x| x > 253402300799)
        {
            return Err(invalid());
        }
        if self.conditions.as_ref().is_some_and(|r| !r.validate(1, &mut 0)) || serde_json::to_string(self)?.len() > 4096
        {
            return Err(invalid());
        }
        Ok(())
    }
}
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
#[derive(Serialize)]
pub struct Entry {
    id: String,
    kind: String,
    name: String,
    original_name: Option<String>,
    directory_id: Option<String>,
    size_bytes: Option<String>,
    mime_type: Option<String>,
    created_at_unix: String,
    updated_at_unix: String,
    trashed: bool,
}
#[derive(Serialize)]
pub struct SearchPage {
    data: Vec<Entry>,
    next_cursor: Option<String>,
}

pub async fn search(user: &User, d: Definition, cursor: Option<&str>) -> laravel::Result<SearchPage> {
    d.validate()?;
    let owner = catalog::owner(user)?;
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
    let rows = db::default_connection_for::<Postgres>()?
        .transaction(async |tx| {
            tx.query("SET LOCAL statement_timeout = '3s'").statement().await?;
            tx.query("SET LOCAL pg_trgm.similarity_threshold = '0.3'")
                .statement()
                .await?;
            tx.query("SET LOCAL plan_cache_mode = force_custom_plan")
                .statement()
                .await?;
            tx.query(include_str!("search/query.sql"))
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
            directory_id: r.try_get::<Option<i64>, _>("directory_id")?.map(|v| v.to_string()),
            size_bytes: r.try_get::<Option<i64>, _>("size_bytes")?.map(|v| v.to_string()),
            mime_type: r.try_get("mime_type")?,
            created_at_unix: r.try_get::<i64, _>("created")?.to_string(),
            updated_at_unix: r.try_get::<i64, _>("updated")?.to_string(),
            trashed: r.try_get("trashed")?,
        });
    }
    Ok(SearchPage { data, next_cursor })
}

#[derive(Serialize)]
pub struct SavedSearch {
    id: String,
    name: String,
    kind: String,
    definition: Definition,
}
pub async fn saved(user: &User) -> laravel::Result<Vec<SavedSearch>> {
    let owner = catalog::owner(user)?;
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
    let owner = catalog::owner(user)?;
    let spec = serde_json::to_string(&d)?;
    db::transaction(async |_|{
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
    }).await
}
pub async fn delete(user: &User, id: i64) -> laravel::Result<()> {
    let owner = catalog::owner(user)?;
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
    Ok(())
}

pub async fn run_saved(user: &User, id: i64, cursor: Option<&str>) -> laravel::Result<SearchPage> {
    let owner = catalog::owner(user)?;
    if id <= 0 {
        return Err(invalid());
    }
    let spec = db::query!("SELECT definition::text FROM saved_file_searches WHERE user_id={owner} AND id={id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Saved view unavailable."))?;
    search(user, Definition::parse(&spec)?, cursor).await
}
