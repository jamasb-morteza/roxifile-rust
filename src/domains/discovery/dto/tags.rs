use serde::{Deserialize, Serialize};

const TAG_COLORS: [&str; 10] = [
    "slate", "red", "orange", "amber", "emerald", "teal", "sky", "blue", "violet", "rose",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TagSummary {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub category: Option<String>,
    pub color: Option<String>,
    pub aliases: Vec<String>,
    pub item_count: i64,
}

#[derive(Clone, Debug)]
pub struct CreateTagInput {
    pub name: String,
    pub parent_id: Option<i64>,
    pub category: Option<String>,
    pub color: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpdateTagInput {
    pub name: Option<String>,
    pub parent_id: Option<Option<i64>>,
    pub category: Option<Option<String>>,
    pub color: Option<Option<String>>,
}

#[derive(Clone, Debug)]
pub struct TagTarget {
    pub kind: String,
    pub id: i64,
}

#[derive(Clone, Debug)]
pub struct BulkTagInput {
    pub tag_ids: Vec<i64>,
    pub items: Vec<TagTarget>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuplicateCleanupResult {
    pub merged_tags: i64,
    pub reassigned_items: i64,
}

pub fn validate_tag_text(raw: &str, max_chars: usize, max_bytes: usize, label: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.len() > max_bytes
        || trimmed.chars().any(char::is_control)
    {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_tag_name(raw: &str) -> laravel::Result<String> {
    validate_tag_text(raw, 64, 256, "tag name")
}

pub fn validate_category(raw: &str) -> laravel::Result<String> {
    validate_tag_text(raw, 48, 192, "tag category")
}

pub fn validate_alias(raw: &str) -> laravel::Result<String> {
    validate_tag_text(raw, 64, 256, "tag alias")
}

pub fn validate_color(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if !TAG_COLORS.contains(&trimmed) {
        return Err(laravel::abort_with(422, "Invalid tag color."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_positive(id: i64, label: &str) -> laravel::Result<i64> {
    if id <= 0 {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(id)
}

pub fn validate_bulk(input: &BulkTagInput) -> laravel::Result<()> {
    if input.tag_ids.is_empty() || input.tag_ids.len() > 20 {
        return Err(laravel::abort_with(422, "Provide between 1 and 20 tags."));
    }
    if input.items.is_empty() || input.items.len() > 100 {
        return Err(laravel::abort_with(422, "Provide between 1 and 100 items."));
    }
    for &id in &input.tag_ids {
        validate_positive(id, "tag identifier")?;
    }
    for item in &input.items {
        if !matches!(item.kind.as_str(), "file" | "directory") {
            return Err(laravel::abort_with(422, "Invalid item kind."));
        }
        validate_positive(item.id, "item identifier")?;
    }
    Ok(())
}
