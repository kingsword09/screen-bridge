use screenbridge_signaling::{router, SignalHub, TurnCredentialIssuer};
use std::{env, net::SocketAddr, time::Duration};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let bind: SocketAddr = env::var("SCREENBRIDGE_SIGNAL_BIND")
        .unwrap_or_else(|_| "0.0.0.0:8787".into())
        .parse()?;
    let turn_urls = env::var("SCREENBRIDGE_TURN_URLS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let turn = if turn_urls.is_empty() {
        tracing::warn!("TURN is not configured; only direct ICE can be negotiated");
        None
    } else {
        let secret = env::var("SCREENBRIDGE_TURN_SHARED_SECRET")?;
        Some(TurnCredentialIssuer::new(
            turn_urls,
            secret.into_bytes(),
            Duration::from_secs(600),
        )?)
    };

    let app = router(
        SignalHub::new(
            10_000,
            Duration::from_secs(120),
            Duration::from_secs(300),
            Duration::from_secs(3600),
        ),
        turn,
    );
    let listener = TcpListener::bind(bind).await?;
    tracing::info!(%bind, "ScreenBridge signaling API listening; terminate TLS at the self-hosted reverse proxy");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
