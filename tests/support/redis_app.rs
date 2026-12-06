//! Opt-in integration fixture: an isolated Valkey/Redis child, no TCP port,
//! persistence disabled, with all application Redis routes explicitly isolated.
use app::config::SpoolStorage;
use laravel::Application;
use std::{
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub struct PrivateRedis {
    root: tempfile::TempDir,
    child: Mutex<Option<Child>>,
    _spool: tempfile::TempDir,
}

impl PrivateRedis {
    fn socket(&self) -> PathBuf {
        self.root.path().join("redis.sock")
    }

    pub fn start(&self) -> std::io::Result<()> {
        let mut child = self.child.lock().unwrap();
        assert!(child.is_none(), "test Redis already started");
        let socket = self.socket();
        assert!(!socket.exists());
        let process = Command::new("redis-server")
            .args(["--port", "0", "--unixsocket"])
            .arg(&socket)
            .args([
                "--unixsocketperm",
                "700",
                "--save",
                "",
                "--appendonly",
                "no",
                "--daemonize",
                "no",
                "--dir",
            ])
            .arg(self.root.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        *child = Some(process);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if child.as_mut().unwrap().try_wait()?.is_some() {
                return Err(std::io::Error::other("private Redis exited during startup"));
            }
            if UnixStream::connect(&socket).is_ok() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(std::io::Error::other("private Redis socket startup timed out"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn stop(&self) -> std::io::Result<()> {
        if let Some(mut child) = self.child.lock().unwrap().take() {
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
        }
        let socket = self.socket();
        if socket.exists() {
            std::fs::remove_file(socket)?;
        }
        Ok(())
    }
}

impl Drop for PrivateRedis {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub fn create() -> Application {
    create_with_playback(false)
}

#[allow(dead_code)]
pub fn playback_app() -> Application {
    create_with_playback(true)
}

fn create_with_playback(playback: bool) -> Application {
    let root = tempfile::tempdir().expect("private Redis root");
    let spool = tempfile::tempdir().expect("private spool root");
    for path in [root.path(), spool.path()] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let fixture = PrivateRedis {
        root,
        child: Mutex::new(None),
        _spool: spool,
    };
    fixture
        .start()
        .expect("redis-server must be installed for opt-in integration");
    let url = format!("redis+unix://{}", fixture.socket().display());
    let path = fixture._spool.path().to_str().unwrap().to_owned();
    app::testing::configure()
        .with_envs([
            ("CACHE_STORE", "redis".to_owned()),
            ("ROXIFILE_MUSIC_AWARE_ADAPTIVE", playback.to_string()),
            ("CACHE_PREFIX", "roxi_redis_failure_fixture_".to_owned()),
            ("QUEUE_CONNECTION", "redis".to_owned()),
            ("REDIS_QUEUE_CONNECTION", "default".to_owned()),
            ("REDIS_CACHE_CONNECTION", "cache".to_owned()),
            ("REDIS_CACHE_LOCK_CONNECTION", "default".to_owned()),
            ("REDIS_DB", "12".to_owned()),
            ("REDIS_CACHE_DB", "13".to_owned()),
            ("REDIS_URL", url),
        ])
        .with_config(move |config, _| {
            config.set(SpoolStorage {
                path,
                global_limit_bytes: 64 * 1024 * 1024,
                user_limit_bytes: 64 * 1024 * 1024,
                min_free_bytes: 0,
            });
            config.set(fixture);
        })
        .create()
}
