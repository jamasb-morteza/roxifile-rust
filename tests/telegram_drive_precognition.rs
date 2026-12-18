use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn telegram_drive_creation_supports_live_validation_without_side_effects(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    app.post("/account/telegram-connections/1/drives")
        .acting_as(&owner)
        .precognitive()
        .header("Precognition-Validate-Only", "label")
        .json(json!({ "label": "Personal archive" }))
        .await
        .assert_successful_precognition();

    app.assert_database_count("telegram_drives", 0).await;

    Ok(())
}

#[laravel::test]
async fn telegram_drive_creation_precognition_reports_invalid_fields(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    app.post("/account/telegram-connections/1/drives")
        .acting_as(&owner)
        .precognitive()
        .header("Precognition-Validate-Only", "label")
        .json(json!({ "label": "x".repeat(121) }))
        .await
        .assert_status(422);

    app.assert_database_count("telegram_drives", 0).await;

    Ok(())
}

#[laravel::test]
async fn telegram_drive_creation_precognition_requires_authentication(app: Application) -> laravel::Result<()> {
    app.post("/account/telegram-connections/1/drives")
        .precognitive()
        .header("Precognition-Validate-Only", "label")
        .json(json!({ "label": "Personal archive" }))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn drive_preview_rejects_an_unknown_destination(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    app.post("/account/telegram-connections/1/drives")
        .acting_as(&owner)
        .precognitive()
        .header("Precognition-Validate-Only", "destination_kind")
        .json(json!({ "destination_kind": "other" }))
        .await
        .assert_status(422);
    Ok(())
}
