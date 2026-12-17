use tentickets::{Config, router};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // glibc's adaptive threshold can retain a 19 MiB Argon2 allocation
    // in a worker arena after the second login. Prefer a dedicated mapping
    // for large requests, so freeing that scratch releases its pages.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: documented option and positive argument, called before
    // constructing the runtime or starting any threads in this binary.
    unsafe {
        if libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024) == 0 {
            eprintln!("Could not set the allocator threshold; idle memory may be higher");
        }
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(4)
        .build()?
        .block_on(run())
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = Config::load()?;
    let listener = tokio::net::TcpListener::bind(cfg.bind).await?;
    let cancel = tokio_util::sync::CancellationToken::new();
    let app = router(cfg)?.layer(axum::Extension(cancel.clone()));
    eprintln!("10Tickets listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown().await;
            cancel.cancel();
        })
        .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {_=term.recv()=>(),_=tokio::signal::ctrl_c()=>()}
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
