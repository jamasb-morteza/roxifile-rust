use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;
use crate::domains::sharing::models::link::SharingLink;

#[model(table = "sharing_creator_offers")]
pub struct SharingCreatorOffer {
    pub id: i64,
    pub owner_id: u64,
    pub share_link_id: i64,
    pub offer_kind: String,
    pub slug: String,
    pub title: String,
    #[default]
    pub description: String,
    pub market: String,
    pub currency: String,
    pub price_minor: i64,
    pub platform_fee_bps: i32,
    #[default]
    pub original_content_attested: bool,
    pub original_content_attested_at: Timestamp,
    #[default]
    pub active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "share_link_id")]
    pub share_link: BelongsTo<SharingLink>,
    #[has_many(foreign_key = "offer_id")]
    pub purchases: HasMany<SharingCreatorPurchase>,
}

pub struct SharingCreatorOfferPolicy;

#[policy]
impl SharingCreatorOfferPolicy {
    pub fn view(user: &User, offer: &SharingCreatorOffer) -> bool {
        user.id == offer.owner_id || offer.active
    }

    pub fn update(user: &User, offer: &SharingCreatorOffer) -> bool {
        user.id == offer.owner_id
    }

    pub fn delete(user: &User, offer: &SharingCreatorOffer) -> bool {
        user.id == offer.owner_id
    }
}

#[model(table = "sharing_creator_purchases")]
pub struct SharingCreatorPurchase {
    pub id: i64,
    pub offer_id: i64,
    pub buyer_user_id: u64,
    pub status: String,
    pub market: String,
    pub payment_rail: String,
    pub currency: String,
    pub gross_amount_minor: i64,
    pub platform_fee_bps: i32,
    pub platform_fee_minor: i64,
    pub creator_net_minor: i64,
    pub idempotency_key: String,
    pub provider_reference: Option<String>,
    pub completed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "offer_id")]
    pub offer: BelongsTo<SharingCreatorOffer>,
    #[belongs_to(foreign_key = "buyer_user_id")]
    pub buyer: BelongsTo<User>,
}
