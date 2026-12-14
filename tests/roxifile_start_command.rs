use app::roxifile_start::{BuildQuality, NetworkBindMode, PerformanceTier, Preset, ServiceKind};
use laravel::testing::prelude::*;

#[laravel::test]
async fn roxifile_start_dry_run_presets_work(app: Application) -> laravel::Result<()> {
    app.command("roxifile:start --preset lite --dry-run --no-interaction")
        .await
        .assert_successful()
        .assert_output_contains("target/debug/roxifile-rust")
        .assert_output_contains("--concurrency 1")
        .assert_error_output_contains("Build profile: debug")
        .assert_error_output_contains("Dry run complete.");

    app.command("roxifile:start --preset full --dry-run --no-interaction --port 9090")
        .await
        .assert_successful()
        .assert_output_contains("target/release/roxifile-rust")
        .assert_output_contains("--port 9090")
        .assert_error_output_contains("Build profile: release")
        .assert_error_output_contains("Frontend build: yes");

    Ok(())
}

#[laravel::test]
async fn roxifile_start_interactive_custom_wizard_works(app: Application) -> laravel::Result<()> {
    app.command("roxifile:start --dry-run")
        .expects_choice("Select RoxiFile launch profile", Preset::Custom)
        .expects_multiselect(
            "Which services should run?",
            vec![ServiceKind::Web, ServiceKind::Queue, ServiceKind::Schedule],
        )
        .expects_choice("Build & frontend asset quality", BuildQuality::Dev)
        .expects_choice("Worker concurrency & transfer throughput tier", PerformanceTier::Eco)
        .expects_choice("Web server network access", NetworkBindMode::LanAll)
        .expects_confirmation("Run pending database migrations before starting?", false)
        .await
        .assert_successful()
        .assert_output_contains("--host 0.0.0.0 --port 8000")
        .assert_output_contains("--concurrency 1")
        .assert_error_output_contains("Web URL: http://0.0.0.0:8000")
        .assert_error_output_contains("Migrations: skip")
        .assert_error_output_contains("Dry run complete.");

    Ok(())
}

#[laravel::test]
async fn roxifile_start_rejects_invalid_preset(app: Application) -> laravel::Result<()> {
    app.command("roxifile:start --preset invalid_mode --dry-run --no-interaction")
        .await
        .assert_exit_code(2)
        .assert_error_output_contains("Unknown preset");

    Ok(())
}
