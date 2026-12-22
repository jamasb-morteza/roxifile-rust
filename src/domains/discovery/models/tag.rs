use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "discovery_tags")]
pub struct DiscoveryTag {
    pub id: i64,
    pub user_id: u64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub normalized_name: String,
    pub category: Option<String>,
    pub color: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "parent_id")]
    pub parent: BelongsTo<Option<DiscoveryTag>>,
    #[has_many(foreign_key = "parent_id")]
    pub children: HasMany<DiscoveryTag>,
    #[has_many(foreign_key = "tag_id")]
    pub aliases: HasMany<DiscoveryTagAlias>,
}

pub struct DiscoveryTagPolicy;

#[policy]
impl DiscoveryTagPolicy {
    pub fn view(user: &User, tag: &DiscoveryTag) -> bool {
        user.id == tag.user_id
    }

    pub fn update(user: &User, tag: &DiscoveryTag) -> bool {
        user.id == tag.user_id
    }

    pub fn delete(user: &User, tag: &DiscoveryTag) -> bool {
        user.id == tag.user_id
    }
}

#[model(table = "discovery_tag_aliases")]
pub struct DiscoveryTagAlias {
    pub id: i64,
    pub user_id: u64,
    pub tag_id: i64,
    pub alias: String,
    pub normalized_alias: String,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "tag_id")]
    pub tag: BelongsTo<DiscoveryTag>,
}
