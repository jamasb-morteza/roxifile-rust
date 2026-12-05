//! Every HTTP/provider test gets an independent spool directory whose lifetime
//! is owned by its application configuration, never the development spool.
use app::config::SpoolStorage;
use laravel::Application;
use std::os::unix::fs::PermissionsExt;

struct TestSpoolRoot {
    _directory: tempfile::TempDir,
}

pub fn isolated_tus_app() -> Application {
    tus_app(false, false)
}

#[allow(dead_code)]
pub fn protected_registration_app() -> Application {
    tus_app(true, false)
}

#[allow(dead_code)]
pub fn protected_header_app() -> Application {
    tus_app(true, true)
}

fn tus_app(protected: bool, header_ingress: bool) -> Application {
    app::testing::configure()
        .with_envs([
            (
                "ROXIFILE_TUS_PROTECTED_REGISTRATION",
                if protected { "true" } else { "false" },
            ),
            (
                "ROXIFILE_TUS_PROTECTED_HEADER_INGRESS",
                if header_ingress { "true" } else { "false" },
            ),
        ])
        .with_config(|config, _| {
            let directory = tempfile::tempdir().expect("private test spool");
            std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private spool permissions");
            config.set(SpoolStorage {
                path: directory.path().to_str().expect("UTF-8 test path").to_owned(),
                global_limit_bytes: 64 * 1024 * 1024,
                user_limit_bytes: 64 * 1024 * 1024,
                min_free_bytes: 0,
            });
            config.set(TestSpoolRoot { _directory: directory });
        })
        .create()
}
