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
