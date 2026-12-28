use serde::{Deserialize, Serialize};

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
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_tags: Option<Vec<String>>,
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
    Tag {
        value: String,
        #[serde(default)]
        negate: bool,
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
            Self::Tag { value, .. } => valid_text(value, 64),
        }
    }
}
pub(in crate::domains::discovery) fn invalid() -> laravel::Error {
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
        let tag_list_ok = |list: &Option<Vec<String>>| {
            list.as_ref()
                .is_none_or(|items| !items.is_empty() && items.len() <= 16 && items.iter().all(|v| valid_text(v, 64)))
        };
        if self.version != Some(1)
            || !allowed(&self.mode, &["contains", "exact", "prefix", "fuzzy", "fulltext"])
            || !allowed(&self.kind, &["file", "directory"])
            || !allowed(&self.sort, &["name", "created", "updated", "size", "id"])
            || !allowed(&self.direction, &["asc", "desc"])
            || !allowed(&self.provider, &["telegram", "s3"])
            || !allowed(&self.encryption, &["not_managed"])
            || !allowed(&self.tag_mode, &["all", "any"])
            || !tag_list_ok(&self.tags)
            || !tag_list_ok(&self.exclude_tags)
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
#[derive(Serialize)]
pub struct Entry {
    pub(in crate::domains::discovery) id: String,
    pub(in crate::domains::discovery) kind: String,
    pub(in crate::domains::discovery) name: String,
    pub(in crate::domains::discovery) original_name: Option<String>,
    pub(in crate::domains::discovery) directory_id: Option<String>,
    pub(in crate::domains::discovery) size_bytes: Option<String>,
    pub(in crate::domains::discovery) mime_type: Option<String>,
    pub(in crate::domains::discovery) created_at_unix: String,
    pub(in crate::domains::discovery) updated_at_unix: String,
    pub(in crate::domains::discovery) trashed: bool,
}
#[derive(Serialize)]
pub struct SearchPage {
    pub(in crate::domains::discovery) data: Vec<Entry>,
    pub(in crate::domains::discovery) next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct SavedSearch {
    pub(in crate::domains::discovery) id: String,
    pub(in crate::domains::discovery) name: String,
    pub(in crate::domains::discovery) kind: String,
    pub(in crate::domains::discovery) definition: Definition,
}
