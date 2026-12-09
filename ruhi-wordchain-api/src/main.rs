use std::net::SocketAddr;
use std::sync::Arc;

use ruhi_wordchain_api::api::build_router_with_guard;
use ruhi_wordchain_api::engine::{
    resolve_default_ruhi_data_dir, resolve_default_wordchain_data_dir, WordChainEngine,
};
use ruhi_wordchain_api::CostGuard;

#[tokio::main]
async fn main() {
    let ruhi_dir = resolve_default_ruhi_data_dir();
    let wc_dir = resolve_default_wordchain_data_dir();
    let threads: usize = std::env::var("RLNM_THREADS")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(2);

    let engine = match WordChainEngine::load(&ruhi_dir, &wc_dir, threads) {
        Ok(e) => Arc::new(e),
        Err(err) => {
            eprintln!(
                "Failed to initialize WordChainEngine (ruhi_dir={}, wc_dir={}): {}",
                ruhi_dir.display(),
                wc_dir.display(),
                err
            );
            std::process::exit(1);
        }
    };

    let guard = Arc::new(CostGuard::from_env());
    let health = engine.health_info();
    eprintln!(
        "[ruhi-wordchain-api] Ready in {:.2} ms | ruhi_core={} | words={} | ngram={} | l2r={} | r2l={} | threads={} | rate_limit_rpm={} | degraded={}",
        health.startup_ms,
        health.ruhi_core_entries,
        health.lexicon_words,
        health.has_ngram,
        health.has_l2r,
        health.has_r2l,
        health.rlnm_threads,
        guard.max_rpm(),
        guard.is_degraded()
    );

    let allowed_origin = std::env::var("ALLOWED_ORIGIN").ok();
    let app = build_router_with_guard(engine, guard, allowed_origin.as_deref());

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    eprintln!("[ruhi-wordchain-api] Listening on http://{}", addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut sig) = signal(SignalKind::terminate()) {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
