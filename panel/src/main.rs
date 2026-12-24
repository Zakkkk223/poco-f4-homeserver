use std::net::SocketAddr;

use poco_panel::drivers::{build_driver, detect_mode};
use poco_panel::models::APP_VERSION;
use poco_panel::{build_router, AppState};

#[tokio::main]
async fn main() {
    let host = std::env::var("POCO_PANEL_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("POCO_PANEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7777);

    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("POCO_PANEL_HOST / POCO_PANEL_PORT tidak valid");

    let state = AppState::new(build_driver());
    state.start_background_tasks();
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Gagal bind TCP listener untuk POCO Panel");

    eprintln!(
        "POCO Panel v{APP_VERSION} (Rust/Axum, mode={}) berjalan di http://{addr}",
        detect_mode()
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server error");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    eprintln!("POCO Panel berhenti dengan aman.");
}
