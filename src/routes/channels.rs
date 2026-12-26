use crate::models::{SharingWorkspace, SharingWorkspacePolicy, UploadTransfer, UploadTransferPolicy, User};
use laravel::auth::Authorizable;
use laravel::broadcast::{Channels, Member};
use laravel::prelude::*;
use laravel::routing::Bound;
use serde_json::json;

pub fn routes(channel: &mut Channels) {
    channel.private(
        "users.{user}",
        |auth: Authenticated<User>, Bound(target): Bound<User>| async move { auth.id == target.id },
    );

    channel.private(
        "transfers.{transfer}",
        |auth: Authenticated<User>, request: Request| async move {
            match request.model::<UploadTransfer>("transfer").await {
                Ok(transfer) => auth.can(UploadTransferPolicy::view, &transfer).await,
                Err(err) if err.status() == StatusCode::NOT_FOUND => Ok(false),
                Err(err) => Err(err),
            }
        },
    );

    channel.presence(
        "workspaces.{workspace}",
        |auth: Authenticated<User>, request: Request| async move {
            let workspace = match request.model::<SharingWorkspace>("workspace").await {
                Ok(workspace) => workspace,
                Err(err) if err.status() == StatusCode::NOT_FOUND => return Ok(None),
                Err(err) => return Err(err),
            };
            if !auth.can(SharingWorkspacePolicy::view, &workspace).await? {
                return Ok(None);
            }
            let member = Member::new(
                auth.id.to_string(),
                json!({
                    "id": auth.id.to_string(),
                    "name": auth.name,
                }),
            )?;
            Ok(Some(member))
        },
    );
}
