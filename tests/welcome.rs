use app::models::User;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_welcome_page_renders(app: Application) {
    app.get("/").await.assert_ok();
}

#[laravel::test]
async fn help_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/help").await.assert_status(401);
    app.get("/help")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/help")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Help/Index");

    Ok(())
}

#[laravel::test]
async fn offline_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/offline").await.assert_status(401);
    app.get("/offline")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/offline")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Offline/Index")
        .equals("offline_owner", user.id.to_string());

    Ok(())
}

#[laravel::test]
async fn offline_shell_is_public_static_and_contains_no_pii_or_csrf(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for res in [
        app.get("/offline-shell").await,
        app.get("/offline-shell").acting_as(&user).await,
    ] {
        res.assert_ok();
        let content_type = res.header("content-type").unwrap_or_default().to_ascii_lowercase();
        assert!(content_type.contains("text/html"));
        let body = res.text();
        assert!(body.contains(r#""component":"Offline/Index""#));
        assert!(body.contains(r#""offline_shell":true"#));
        assert!(!body.contains("csrf-token"));
        assert!(!body.contains(&user.email));
        assert!(!body.contains(&user.name));
    }

    Ok(())
}
