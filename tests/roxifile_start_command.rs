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

#[laravel::test]
async fn roxifile_start_executes_preflight_and_services_via_laravel_process(app: Application) -> laravel::Result<()> {
    let processes = laravel::process::fake()
        .with("cargo build", "Compiling...\n")
        .with("target/debug/roxifile-rust migrate", "Migrated.\n")
        .with("target/debug/roxifile-rust serve *", "Listening\n")
        .with("npm run dev:vite", "VITE ready\n")
        .with("target/debug/roxifile-rust queue:work *", "Queue ready\n")
        .with("target/debug/roxifile-rust schedule:work", "Schedule ready\n")
        .prevent_stray_processes();

    app.command("roxifile:start --preset lite --no-interaction")
        .await
        .assert_successful()
        .assert_error_output_contains("All RoxiFile services stopped cleanly.");

    processes.assert_ran("cargo build");
    processes.assert_ran("target/debug/roxifile-rust migrate");
    processes.assert_ran("target/debug/roxifile-rust serve --host 127.0.0.1 --port 8000");
    processes.assert_ran("npm run dev:vite");
    processes.assert_ran("target/debug/roxifile-rust queue:work --concurrency 1 --sleep 5");
    processes.assert_ran("target/debug/roxifile-rust schedule:work");

    Ok(())
}

#[laravel::test]
async fn roxifile_start_aborts_before_launching_services_when_preflight_fails(app: Application) -> laravel::Result<()> {
    let processes = laravel::process::fake()
        .with("cargo build", laravel::process::result().exit_code(101))
        .prevent_stray_processes();

    app.command("roxifile:start --preset lite --no-interaction")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("exit code 101");

    processes.assert_ran("cargo build");
    processes.assert_not_ran("target/debug/roxifile-rust migrate");
    processes.assert_not_ran("npm run dev:vite");

    Ok(())
}

#[laravel::test]
async fn roxifile_start_returns_error_when_critical_service_fails(app: Application) -> laravel::Result<()> {
    let processes = laravel::process::fake()
        .with(
            "target/debug/roxifile-rust serve *",
            laravel::process::result().exit_code(2).error_output("bind failed\n"),
        )
        .with("npm run dev:vite", "")
        .with("target/debug/roxifile-rust queue:work *", "")
        .with("target/debug/roxifile-rust schedule:work", "")
        .prevent_stray_processes();

    app.command("roxifile:start --preset lite --no-interaction --skip-build --no-migrate")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("A critical RoxiFile service exited unexpectedly");

    processes.assert_not_ran("cargo build");
    processes.assert_ran("target/debug/roxifile-rust serve --host 127.0.0.1 --port 8000");

    Ok(())
}
