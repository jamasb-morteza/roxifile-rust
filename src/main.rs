use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    // Laravel 0.4 creates its own Tokio runtime. In debug builds the scheduler's
    // nested futures plus a cold PostgreSQL connection exceed the default 2 MiB.
    #[cfg(debug_assertions)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "schedule:run" || arg == "schedule:work")
        && std::env::var_os("RUST_MIN_STACK").is_none()
    {
        // SAFETY: synchronous startup, before Laravel or any worker thread starts.
        unsafe { std::env::set_var("RUST_MIN_STACK", "8388608") };
    }
    app::configure().run()
}
