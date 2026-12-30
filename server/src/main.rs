use std::process::ExitCode;

use flow_server::{VERSION, api, config};
use tokio::signal::unix::{SignalKind, signal};

const USAGE: &str = "usage: flow-server serve | --version";

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version"] => {
            println!("flow-server {VERSION}");
            ExitCode::SUCCESS
        }
        ["serve"] => match serve().await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("flow-server: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let address = config::address(|name| std::env::var(name).ok())?;
    // Listened for before the socket is open, so that a stop can never arrive unheard.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let listener = tokio::net::TcpListener::bind(address).await?;
    println!("flow-server {VERSION} listens on http://{address}");
    axum::serve(listener, api::router())
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
        })
        .await?;
    Ok(())
}
