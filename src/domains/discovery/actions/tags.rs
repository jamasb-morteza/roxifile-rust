//! Owner-scoped tags, categories, hierarchies, aliases, merging, and bulk assignments.
use std::collections::BTreeSet;

use crate::domains::discovery::dto::tags::{
    BulkTagInput, CreateTagInput, DuplicateCleanupResult, TagSummary, UpdateTagInput, validate_alias, validate_bulk,
    validate_category, validate_color, validate_positive, validate_tag_name,
};
use crate::domains::{catalog, identity};
use crate::models::{Directory, DiscoveryTag, DiscoveryTagPolicy, File, User};
use crate::observability::cache::{get_or_load, invalidate_tags, metadata_ttl, tags_key};
use laravel::auth::Authorizable;
use laravel::db;

const MAX_TAG_DEPTH: i32 = 8;

async fn load_tag(owner: i64, id: i64) -> laravel::Result<TagSummary> {
    let row = db::query!(
        "SELECT t.id, t.parent_id, t.name, t.category, t.color,
            COALESCE((SELECT jsonb_agg(a.alias ORDER BY a.alias, a.id) FROM discovery_tag_aliases a WHERE a.user_id = t.user_id AND a.tag_id = t.id), '[]'::jsonb)::text AS aliases,
            (SELECT count(*)::bigint FROM discovery_tag_assignments s WHERE s.user_id = t.user_id AND s.tag_id = t.id) AS item_count
         FROM discovery_tags t
         WHERE t.user_id = {owner} AND t.id = {id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Tag unavailable."))?;

    let aliases: Vec<String> = serde_json::from_str(&row.try_get::<String>("aliases")?)?;
    Ok(TagSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        parent_id: row.try_get::<Option<i64>>("parent_id")?.map(|v| v.to_string()),
        name: row.try_get("name")?,
        category: row.try_get("category")?,
        color: row.try_get("color")?,
        aliases,
        item_count: row.try_get("item_count")?,
    })
}

async fn ensure_name_and_alias_free(
    owner: i64,
    value: &str,
    except_tag_id: Option<i64>,
    except_alias_id: Option<i64>,
) -> laravel::Result<()> {
    let tag_conflict = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM discovery_tags
            WHERE user_id = {owner}
              AND normalized_name = roxi_search_normalize({value})
              AND ({except_tag_id}::bigint IS NULL OR id <> {except_tag_id}::bigint)
        )"
    )
    .scalar::<bool>()
    .await?;
    if tag_conflict == Some(true) {
        return Err(laravel::abort_with(409, "Tag name or alias already exists."));
    }

    let alias_conflict = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM discovery_tag_aliases
            WHERE user_id = {owner}
              AND normalized_alias = roxi_search_normalize({value})
              AND ({except_alias_id}::bigint IS NULL OR id <> {except_alias_id}::bigint)
        )"
    )
    .scalar::<bool>()
    .await?;
    if alias_conflict == Some(true) {
        return Err(laravel::abort_with(409, "Tag name or alias already exists."));
    }

    Ok(())
}

async fn validate_parent_and_depth(owner: i64, tag_id: Option<i64>, parent_id: i64) -> laravel::Result<()> {
    validate_positive(parent_id, "parent tag identifier")?;
    if tag_id == Some(parent_id) {
        return Err(laravel::abort_with(409, "Tag hierarchy cannot contain cycles."));
    }

    let parent_row = db::query!(
        "WITH RECURSIVE ancestors AS (
            SELECT id, parent_id, ARRAY[id] AS visited, 1 AS depth
            FROM discovery_tags
            WHERE id = {parent_id} AND user_id = {owner}
            UNION ALL
            SELECT t.id, t.parent_id, a.visited || t.id, a.depth + 1
            FROM discovery_tags t
            JOIN ancestors a ON t.id = a.parent_id
            WHERE t.user_id = {owner} AND a.depth < 32 AND NOT t.id = ANY(a.visited)
        )
        SELECT
            count(*)::bigint AS ancestor_count,
            COALESCE(max(depth), 0)::integer AS parent_depth,
            COALESCE(bool_or({tag_id}::bigint IS NOT NULL AND id = {tag_id}::bigint), false) AS has_cycle
        FROM ancestors"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Parent tag unavailable."))?;

    let ancestor_count: i64 = parent_row.try_get("ancestor_count")?;
    if ancestor_count == 0 {
        return Err(laravel::abort_with(404, "Parent tag unavailable."));
    }
    if parent_row.try_get::<bool>("has_cycle")? {
        return Err(laravel::abort_with(409, "Tag hierarchy cannot contain cycles."));
    }
    let parent_depth: i32 = parent_row.try_get("parent_depth")?;

    let subtree_depth = if let Some(id) = tag_id {
        db::query!(
            "WITH RECURSIVE descendants AS (
                SELECT id, ARRAY[id] AS visited, 1 AS depth
                FROM discovery_tags
                WHERE id = {id} AND user_id = {owner}
                UNION ALL
                SELECT t.id, d.visited || t.id, d.depth + 1
                FROM discovery_tags t
                JOIN descendants d ON t.parent_id = d.id
                WHERE t.user_id = {owner} AND d.depth < 32 AND NOT t.id = ANY(d.visited)
            )
            SELECT COALESCE(max(depth), 1)::integer FROM descendants"
        )
        .scalar::<i32>()
        .await?
        .unwrap_or(1)
    } else {
        1
    };

    if parent_depth + subtree_depth > MAX_TAG_DEPTH {
        return Err(laravel::abort_with(422, "Tag hierarchy depth cannot exceed 8."));
    }
    Ok(())
}

pub async fn list_tags(user: &User) -> laravel::Result<Vec<TagSummary>> {
    let owner = identity::owner(user)?;
    let user_id = user.id;
    get_or_load(&tags_key(owner), metadata_ttl(), || async move {
        let rows = DiscoveryTag::query()
            .filter(DiscoveryTag::user_id.eq(user_id))
            .with(DiscoveryTag::aliases)
            .order_by(DiscoveryTag::category.asc())
            .order_by(DiscoveryTag::name.asc())
            .order_by(DiscoveryTag::id.asc())
            .get()
            .await?;

        let counts = db::query!(
            "SELECT tag_id, count(*)::bigint AS item_count
             FROM discovery_tag_assignments
             WHERE user_id = {owner}
             GROUP BY tag_id"
        )
        .select()
        .await?;
        let mut count_map = std::collections::BTreeMap::new();
        for c in counts {
            count_map.insert(c.try_get::<i64>("tag_id")?, c.try_get::<i64>("item_count")?);
        }

        let mut tags = rows;
        tags.sort_by(|a, b| {
            a.category
                .as_deref()
                .unwrap_or("")
                .cmp(b.category.as_deref().unwrap_or(""))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });

        Ok(tags
            .into_iter()
            .map(|tag| {
                let mut aliases: Vec<(String, i64)> =
                    tag.aliases.iter().map(|a| (a.alias.clone(), a.id)).collect();
                aliases.sort();
                let item_count = count_map.get(&tag.id).copied().unwrap_or(0);
                TagSummary {
                    id: tag.id.to_string(),
                    parent_id: tag.parent_id.map(|v| v.to_string()),
                    name: tag.name,
                    category: tag.category,
                    color: tag.color,
                    aliases: aliases.into_iter().map(|(a, _)| a).collect(),
                    item_count,
                }
            })
            .collect())
    })
    .await
}

pub async fn create_tag(user: &User, input: CreateTagInput) -> laravel::Result<TagSummary> {
    let owner = identity::owner(user)?;
    let name = validate_tag_name(&input.name)?;
    let category = input.category.as_deref().map(validate_category).transpose()?;
    let color = input.color.as_deref().map(validate_color).transpose()?;

    let tag = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if let Some(parent_id) = input.parent_id {
            validate_parent_and_depth(owner, None, parent_id).await?;
        }
        ensure_name_and_alias_free(owner, &name, None, None).await?;

        let id = db::query!(
            "INSERT INTO discovery_tags (user_id, parent_id, name, normalized_name, category, color)
             VALUES ({owner}, {input.parent_id}, {name}, roxi_search_normalize({name}), {category}, {color})
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Tag name or alias already exists."))?
        .try_get::<i64>("id")?;

        load_tag(owner, id).await
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(tag)
}

pub async fn update_tag(user: &User, id: i64, input: UpdateTagInput) -> laravel::Result<TagSummary> {
    let owner = identity::owner(user)?;
    validate_positive(id, "tag identifier")?;
    let next_name = input.name.as_deref().map(validate_tag_name).transpose()?;
    let next_category = match input.category {
        Some(Some(raw)) => Some(Some(validate_category(&raw)?)),
        Some(None) => Some(None),
        None => None,
    };
    let next_color = match input.color {
        Some(Some(raw)) => Some(Some(validate_color(&raw)?)),
        Some(None) => Some(None),
        None => None,
    };

    let tag = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let Some(existing) = DiscoveryTag::find(id).await? else {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        };
        if !user.can(DiscoveryTagPolicy::update, &existing).await? {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }

        let current_parent = existing.parent_id;
        let current_name = existing.name;
        let current_category = existing.category;
        let current_color = existing.color;

        let parent_id = match input.parent_id {
            Some(Some(pid)) => {
                validate_parent_and_depth(owner, Some(id), pid).await?;
                Some(pid)
            }
            Some(None) => None,
            None => current_parent,
        };
        let name = match next_name {
            Some(ref candidate) => {
                ensure_name_and_alias_free(owner, candidate, Some(id), None).await?;
                candidate.clone()
            }
            None => current_name,
        };
        let category = next_category.unwrap_or(current_category);
        let color = next_color.unwrap_or(current_color);

        db::query!(
            "UPDATE discovery_tags
             SET parent_id = {parent_id},
                 name = {name},
                 normalized_name = roxi_search_normalize({name}),
                 category = {category},
                 color = {color},
                 updated_at = clock_timestamp()
             WHERE user_id = {owner} AND id = {id}"
        )
        .update()
        .await?;

        load_tag(owner, id).await
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(tag)
}

pub async fn delete_tag(user: &User, id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    validate_positive(id, "tag identifier")?;
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let Some(tag) = DiscoveryTag::find(id).await? else {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        };
        if !user.can(DiscoveryTagPolicy::delete, &tag).await? {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }
        tag.delete().await?;
        Ok(())
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(())
}

pub async fn add_alias(user: &User, tag_id: i64, alias: &str) -> laravel::Result<TagSummary> {
    let owner = identity::owner(user)?;
    validate_positive(tag_id, "tag identifier")?;
    let alias = validate_alias(alias)?;

    let tag = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let exists = DiscoveryTag::query()
            .filter(DiscoveryTag::user_id.eq(user.id))
            .filter(DiscoveryTag::id.eq(tag_id))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }
        ensure_name_and_alias_free(owner, &alias, None, None).await?;

        db::query!(
            "INSERT INTO discovery_tag_aliases (user_id, tag_id, alias, normalized_alias)
             VALUES ({owner}, {tag_id}, {alias}, roxi_search_normalize({alias}))"
        )
        .insert()
        .await?;

        load_tag(owner, tag_id).await
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(tag)
}

pub async fn remove_alias(user: &User, tag_id: i64, alias: &str) -> laravel::Result<TagSummary> {
    let owner = identity::owner(user)?;
    validate_positive(tag_id, "tag identifier")?;
    let alias = validate_alias(alias)?;

    let tag = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let exists = DiscoveryTag::query()
            .filter(DiscoveryTag::user_id.eq(user.id))
            .filter(DiscoveryTag::id.eq(tag_id))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }
        if db::query!(
            "DELETE FROM discovery_tag_aliases
             WHERE user_id = {owner} AND tag_id = {tag_id} AND normalized_alias = roxi_search_normalize({alias})"
        )
        .delete()
        .await?
            != 1
        {
            return Err(laravel::abort_with(404, "Tag alias unavailable."));
        }

        load_tag(owner, tag_id).await
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(tag)
}

async fn merge_tag_locked(owner: i64, source_id: i64, target_id: i64) -> laravel::Result<(TagSummary, i64)> {
    validate_positive(source_id, "source tag identifier")?;
    validate_positive(target_id, "target tag identifier")?;
    if source_id == target_id {
        return Err(laravel::abort_with(422, "Cannot merge a tag into itself."));
    }

    let source_row =
        db::query!("SELECT name, normalized_name FROM discovery_tags WHERE user_id = {owner} AND id = {source_id}")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Source tag unavailable."))?;
    let source_name: String = source_row.try_get("name")?;
    let source_normalized: String = source_row.try_get("normalized_name")?;

    let target_exists =
        db::query!("SELECT EXISTS(SELECT 1 FROM discovery_tags WHERE user_id = {owner} AND id = {target_id})")
            .scalar::<bool>()
            .await?;
    if target_exists != Some(true) {
        return Err(laravel::abort_with(404, "Target tag unavailable."));
    }

    let source_is_ancestor = db::query!(
        "WITH RECURSIVE ancestors AS (
            SELECT id, parent_id, ARRAY[id] AS visited, 1 AS depth
            FROM discovery_tags
            WHERE id = {target_id} AND user_id = {owner}
            UNION ALL
            SELECT t.id, t.parent_id, a.visited || t.id, a.depth + 1
            FROM discovery_tags t
            JOIN ancestors a ON t.id = a.parent_id
            WHERE t.user_id = {owner} AND a.depth < 32 AND NOT t.id = ANY(a.visited)
        )
        SELECT EXISTS(SELECT 1 FROM ancestors WHERE id = {source_id})"
    )
    .scalar::<bool>()
    .await?;
    if source_is_ancestor == Some(true) {
        return Err(laravel::abort_with(
            409,
            "Cannot merge a parent tag into its descendant.",
        ));
    }

    let reassigned = db::query!(
        "SELECT count(*)::bigint FROM discovery_tag_assignments WHERE user_id = {owner} AND tag_id = {source_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    db::query!(
        "INSERT INTO discovery_tag_assignments (user_id, tag_id, target_kind, target_id)
         SELECT user_id, {target_id}, target_kind, target_id
         FROM discovery_tag_assignments
         WHERE user_id = {owner} AND tag_id = {source_id}
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;

    db::query!("DELETE FROM discovery_tag_assignments WHERE user_id = {owner} AND tag_id = {source_id}")
        .delete()
        .await?;

    db::query!(
        "UPDATE discovery_tag_aliases
         SET tag_id = {target_id}
         WHERE user_id = {owner} AND tag_id = {source_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE discovery_tags
         SET parent_id = {target_id}, updated_at = clock_timestamp()
         WHERE user_id = {owner} AND parent_id = {source_id}"
    )
    .update()
    .await?;

    db::query!("DELETE FROM discovery_tags WHERE user_id = {owner} AND id = {source_id}")
        .delete()
        .await?;

    db::query!(
        "INSERT INTO discovery_tag_aliases (user_id, tag_id, alias, normalized_alias)
         SELECT {owner}, {target_id}, {source_name}, {source_normalized}
         WHERE NOT EXISTS (
             SELECT 1 FROM discovery_tags
             WHERE user_id = {owner} AND normalized_name = {source_normalized}
         )
         ON CONFLICT (user_id, normalized_alias) DO NOTHING"
    )
    .insert()
    .await?;

    Ok((load_tag(owner, target_id).await?, reassigned))
}

pub async fn merge_tag(user: &User, source_id: i64, target_id: i64) -> laravel::Result<TagSummary> {
    let owner = identity::owner(user)?;
    let summary = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let (summary, _) = merge_tag_locked(owner, source_id, target_id).await?;
        Ok(summary)
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(summary)
}

pub async fn assign_tags(user: &User, input: BulkTagInput) -> laravel::Result<i64> {
    let owner = identity::owner(user)?;
    validate_bulk(&input)?;

    let unique_tags: Vec<i64> = input
        .tag_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let inserted = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;

        let tags_json = serde_json::to_string(&unique_tags)?;
        let owned_tags = db::query!(
            "SELECT count(*)::bigint FROM discovery_tags
             WHERE user_id = {owner}
               AND id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tags_json} AS jsonb)))"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if owned_tags != unique_tags.len() as i64 {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }

        let mut unique_items = BTreeSet::new();
        for item in &input.items {
            unique_items.insert((item.kind.as_str(), item.id));
        }

        for &(kind, item_id) in &unique_items {
            if kind == "directory" {
                catalog::require_visible(owner, Some(item_id)).await?;
            } else {
                let f = File::query()
                    .filter(File::id.eq(item_id))
                    .filter(File::user_id.eq(user.id))
                    .filter(File::deleted_at.is_null())
                    .first()
                    .await?
                    .ok_or_else(|| laravel::abort_with(404, "File unavailable."))?;
                catalog::require_visible(owner, f.directory_id).await?;
            }
        }

        let mut inserted = 0_i64;
        for &tag_id in &unique_tags {
            for &(kind, item_id) in &unique_items {
                let added = db::query!(
                    "INSERT INTO discovery_tag_assignments (user_id, tag_id, target_kind, target_id)
                     VALUES ({owner}, {tag_id}, {kind}, {item_id})
                     ON CONFLICT DO NOTHING"
                )
                .insert()
                .await?;
                inserted += i64::try_from(added.rows_affected()).unwrap_or(0);
            }
        }
        Ok(inserted)
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(inserted)
}

pub async fn unassign_tags(user: &User, input: BulkTagInput) -> laravel::Result<i64> {
    let owner = identity::owner(user)?;
    validate_bulk(&input)?;

    let unique_tags: Vec<i64> = input
        .tag_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let deleted = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;

        let tags_json = serde_json::to_string(&unique_tags)?;
        let owned_tags = db::query!(
            "SELECT count(*)::bigint FROM discovery_tags
             WHERE user_id = {owner}
               AND id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tags_json} AS jsonb)))"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if owned_tags != unique_tags.len() as i64 {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }

        let mut unique_items = BTreeSet::new();
        for item in &input.items {
            unique_items.insert((item.kind.as_str(), item.id));
        }

        for &(kind, item_id) in &unique_items {
            let exists = if kind == "directory" {
                Directory::query()
                    .filter(Directory::id.eq(item_id))
                    .filter(Directory::user_id.eq(user.id))
                    .exists()
                    .await?
            } else {
                File::query()
                    .filter(File::id.eq(item_id))
                    .filter(File::user_id.eq(user.id))
                    .exists()
                    .await?
            };
            if !exists {
                return Err(laravel::abort_with(404, "Catalog entry unavailable."));
            }
        }

        let mut deleted = 0_i64;
        for &tag_id in &unique_tags {
            for &(kind, item_id) in &unique_items {
                let count = db::query!(
                    "DELETE FROM discovery_tag_assignments
                     WHERE user_id = {owner} AND tag_id = {tag_id} AND target_kind = {kind} AND target_id = {item_id}"
                )
                .delete()
                .await?;
                deleted += i64::try_from(count).unwrap_or(0);
            }
        }
        Ok(deleted)
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(deleted)
}

pub async fn cleanup_duplicate_tags(user: &User) -> laravel::Result<DuplicateCleanupResult> {
    let owner = identity::owner(user)?;
    let result = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let mut merged_tags = 0_i64;
        let mut reassigned_items = 0_i64;

        loop {
            let pair = db::query!(
                "SELECT t.id AS source_id, a.tag_id AS target_id
                 FROM discovery_tags t
                 JOIN discovery_tag_aliases a
                   ON a.user_id = t.user_id AND a.normalized_alias = t.normalized_name AND a.tag_id <> t.id
                 WHERE t.user_id = {owner}
                 ORDER BY t.id
                 LIMIT 1"
            )
            .select_one()
            .await?;

            let Some(row) = pair else {
                break;
            };
            let source_id: i64 = row.try_get("source_id")?;
            let target_id: i64 = row.try_get("target_id")?;

            // Ensure merging source into target cannot create a cycle if source was an ancestor of target.
            let source_is_ancestor = db::query!(
                "WITH RECURSIVE ancestors AS (
                    SELECT id, parent_id, ARRAY[id] AS visited, 1 AS depth
                    FROM discovery_tags
                    WHERE id = {target_id} AND user_id = {owner}
                    UNION ALL
                    SELECT t.id, t.parent_id, a.visited || t.id, a.depth + 1
                    FROM discovery_tags t
                    JOIN ancestors a ON t.id = a.parent_id
                    WHERE t.user_id = {owner} AND a.depth < 32 AND NOT t.id = ANY(a.visited)
                )
                SELECT EXISTS(SELECT 1 FROM ancestors WHERE id = {source_id})"
            )
            .scalar::<bool>()
            .await?;
            if source_is_ancestor == Some(true) {
                db::query!(
                    "UPDATE discovery_tags SET parent_id = NULL, updated_at = clock_timestamp()
                     WHERE user_id = {owner} AND id = {target_id}"
                )
                .update()
                .await?;
            }

            let (_, moved) = merge_tag_locked(owner, source_id, target_id).await?;
            merged_tags += 1;
            reassigned_items += moved;
        }

        Ok(DuplicateCleanupResult {
            merged_tags,
            reassigned_items,
        })
    })
    .await?;
    invalidate_tags(owner).await;
    Ok(result)
}
