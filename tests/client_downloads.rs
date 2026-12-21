use app::models::User;
use laravel::{Application, testing::prelude::*};

#[laravel::test]
async fn client_download_manifest_and_install_scripts_are_public_and_safe(app: Application) -> laravel::Result<()> {
    let manifest = app.get("/clients/manifest.json").await;
    manifest.assert_ok();
    manifest.assert_header("x-content-type-options", "nosniff");
    let body = manifest.json();
    let platforms = body["platforms"].as_array().expect("platforms array");
    assert!(
        platforms
            .iter()
            .any(|p| p["platform"] == "linux" && p["supported"] == true)
    );
    assert!(
        platforms
            .iter()
            .any(|p| p["platform"] == "windows" && p["supported"] == true)
    );
    assert!(
        platforms
            .iter()
            .any(|p| p["platform"] == "macos" && p["supported"] == true)
    );
    assert!(
        platforms
            .iter()
            .any(|p| p["platform"] == "android" && p["supported"] == true)
    );
    assert!(
        platforms
            .iter()
            .any(|p| p["platform"] == "ios" && p["supported"] == false)
    );

    for platform in ["linux", "nas", "macos"] {
        let script = app.get(format!("/clients/{platform}/install.sh")).await;
        script.assert_ok();
        script.assert_header("x-content-type-options", "nosniff");
        let text = script.text();
        assert!(text.starts_with("#!/bin/sh\n"));
        assert!(text.contains("roxifile-mesh-agent"));
        assert!(text.contains("download?arch="));
    }

    let win = app.get("/clients/windows/install.ps1").await;
    win.assert_ok();
    win.assert_header("x-content-type-options", "nosniff");
    assert!(win.text().contains("HKCU:\\Software\\Classes\\roxifile"));

    app.get("/clients/windows/install.sh").await.assert_not_found();
    app.get("/clients/linux/install.ps1").await.assert_not_found();
    app.get("/clients/unknown/install.sh").await.assert_not_found();
    app.get("/clients/ios/download").await.assert_not_found();
    app.get("/clients/linux/download?arch=../../etc/passwd")
        .await
        .assert_not_found();

    // Verify missing artifacts return structured 404 JSON rather than 500.
    let missing_dl = app.get("/clients/linux/download").await;
    missing_dl.assert_not_found();
    assert_eq!(missing_dl.json()["platform"].as_str(), Some("linux"));
    app.get("/clients/linux/download.sha256").await.assert_not_found();

    // Verify authenticated /storage-network page includes the `clients` catalog prop.
    let owner = User::factory().create().await?;
    app.get("/storage-network")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("StorageNetwork/Index")
        .has("network")
        .has("clients");
    Ok(())
}
